//! Type checker and C generator, in one pass over the tree.
//!
//! Ownership: every expression becomes an `Op`. An owned op is a C temporary that is
//! listed in a scope and released when that scope ends, unless `take` moves it out.
//! A borrowed op points into something that outlives the statement.

use crate::prove::{self, Cond, Kind, Lin, Prover, Range, State, INT};
use crate::syntax::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cap {
    Console,
    Files,
    Net,
    Run,
    Env,
    Clock,
    Random,
    Declassify,
}
pub const CAPS: [Cap; 8] = [Cap::Console, Cap::Files, Cap::Net, Cap::Run, Cap::Env, Cap::Clock, Cap::Random, Cap::Declassify];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Ty {
    Int,
    Float,
    Bool,
    Str,
    Void,
    Secret(Box<Ty>),
    Arr(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Opt(Box<Ty>),
    Res(Box<Ty>),
    Struct(usize),
    Enum(usize),
    Cap(Cap),
    /// A function as a value: what it takes, and what it gives.
    Func(Vec<Ty>, Box<Ty>),
    /// Stands for a variable whose declaration already failed.
    Bad,
}
use Ty::*;

#[derive(Clone)]
enum Sym {
    Const(E),
    Struct(usize),
    Enum(usize),
    Interface(usize),
    Fn(usize),
}

pub struct Module {
    pub file: String,
    /// Part of the compiler. The file name does not tell: a program can have a `std` directory too.
    pub builtin: bool,
    /// Below a directory `vendor`: code from others, which gets no capability without a limit.
    pub package: bool,
    pub items: Vec<(Pos, Item)>,
    /// Alias to module index.
    pub uses: HashMap<String, usize>,
}

impl Module {
    /// Its name in the audit. Only the standard library is called `std/...`.
    pub fn label(&self) -> String {
        if self.builtin || !self.file.starts_with("std/") { self.file.clone() } else { format!("./{}", self.file) }
    }
}

struct StructDef {
    name: String,
    /// The name with its types, like `Queue<int>`, for people.
    label: String,
    module: usize,
    /// Fields that only its module can use.
    private: Vec<String>,
    pos: Pos,
    fields: Vec<(String, Ty)>,
    /// What the type parameters are, if it is generic. In the source each is a struct that nothing is known of, as in `Generic`.
    args: Vec<Ty>,
    /// The struct in the source. Differs from its own index in a version of a generic struct.
    of: usize,
    /// Whether a type parameter is in `args`. Looking inside them each time could take exponential time, as in `Pair<P, P>` where `P` is one too.
    generic: bool,
}
/// Worked out once per struct: nested structs would otherwise be walked exponentially often.
#[derive(Clone, Copy)]
struct Facts {
    size: u64,
    counted: bool,
    wipes: bool,
}
struct EnumDef {
    name: String,
    module: usize,
    variants: Vec<(String, Vec<Ty>)>,
}
/// What a generic function can ask of a type.
struct InterfaceDef {
    name: String,
    /// The type that `Self` is in them.
    own: Ty,
    fns: Vec<Signature>,
}
#[derive(Clone)]
struct Signature {
    pos: Pos,
    name: String,
    params: Vec<(String, bool, Ty)>,
    ret: Ty,
}
#[derive(Clone)]
struct FnDef {
    name: String,
    /// The function in the source. Differs from its own index in a version of a generic function.
    of: usize,
    params: Vec<(String, bool, Ty)>,
    ret: Ty,
    pos: Pos,
    module: usize,
    requires: Vec<E>,
    ensures: Vec<E>,
}

/// A generic function. While its own body is checked, each type parameter is a struct that nothing is known of.
/// So whatever passes there works for every type, and each version for real types is only compiled.
struct Generic<'a> {
    types: Vec<(String, Ty)>,
    body: &'a Block,
}

/// What the arms of a `match` that gives a value have in common.
struct ArmValue {
    /// The C variable that each sets.
    out: String,
    ty: Option<Ty>,
    /// For the prover: the value of each arm, and what holds when that is taken.
    ways: Vec<(Cond, Lin)>,
}

/// What a function gets before the arguments in the parentheses.
enum First<'e> {
    None,
    Value(Op, &'e E),
    /// For a `mut` parameter.
    Place(&'e E),
}

#[derive(Clone)]
struct Local {
    name: String,
    c: String,
    ty: Ty,
    mutable: bool,
    /// What it holds at this point, for the prover.
    v: Lin,
}

#[derive(Clone, Default)]
struct Scope {
    vars: Vec<Local>,
    owned: Vec<(String, Ty)>,
    is_loop: bool,
    broken: bool,
}

#[derive(Clone)]
struct Op {
    c: String,
    ty: Ty,
    owned: bool,
    /// Rooted in something that cannot be reassigned while a block runs.
    stable: bool,
    /// Its value, for the prover. `None` is always safe: nothing is known.
    v: Option<Lin>,
}

/// A loop being generated, and what the prover knows of it.
struct Loop {
    /// Scopes outside the loop: the ones whose variables live on after it.
    depth: usize,
    mark: usize,
    exits: Vec<State>,
    index: Option<Index>,
    invariants: Vec<E>,
    /// Guessed invariants, and whether each still holds after every round so far.
    guesses: Vec<(Guess, bool)>,
}
/// The hidden or named counter of a `for` loop.
#[derive(Clone)]
struct Index {
    name: Option<String>,
    c: String,
    v: Lin,
}
/// `a + gap <= b`
type Guess = (Slot, Slot, i128);
#[derive(Clone, PartialEq)]
enum Slot {
    Fixed(Lin),
    Index,
    /// A number, or the length of an array or string: a local, or a field of one.
    Local(usize, usize, Option<usize>),
}

/// A check that the compiler looked at, and whether it was proved.
pub struct Check {
    pub pos: Pos,
    pub what: String,
    pub proved: bool,
}

enum Space {
    Module(usize),
    Enum(usize),
}

/// A call on a capability.
pub struct Use {
    pub pos: Pos,
    pub call: String,
    /// What was given to `only` or `with_header`, in quotes if it is a literal.
    pub value: Option<String>,
}
/// A capability that came from a parameter of the current function, and how it was narrowed since.
#[derive(Clone, Default)]
struct Via {
    param: Option<usize>,
    steps: Vec<String>,
    /// Whether one of the steps limits what it reaches, or was `in_full`.
    limited: bool,
}
/// A call that hands over a capability, or a value that can hold one.
struct Pass {
    pos: Pos,
    from: usize,
    /// The function and its parameter. None for a value that is put in a struct or enum of a package.
    to: Option<(usize, usize)>,
    /// What gets it, and as what type, for people.
    name: String,
    ty: Ty,
    via: Via,
}
/// What `sotto audit` says of capabilities that one module gives another.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct Grant {
    /// From the program itself to a package.
    pub package: bool,
    pub to: String,
    pub function: String,
    pub index: usize,
    pub param: String,
    pub ty: String,
    /// Set when `ty` only has capabilities inside.
    pub holds: Vec<String>,
    /// All the ways it can be limited, depending on who calls. Empty for a capability that has no limits.
    pub limits: Vec<String>,
    pub from: String,
    pub line: u32,
    pub col: u32,
}
const AT_RUN_TIME: &str = "(decided at run time)";
const IN_FULL: &str = "in full";
const NOT_KNOWN: &str = "limits not known";
const TOO_MANY: &str = "limits not known, too many ways to follow";

/// The variants of `ErrorKind`, which every module knows. The runtime has the same order.
const ERROR_KINDS: &[&str] = &["Missing", "Denied", "Exists", "Invalid", "Timeout", "Unreachable", "Other"];

/// What the compiler learned about a program, for the command line to use.
pub struct Output {
    pub c: String,
    pub caps: Vec<Cap>,
    /// Module and name.
    pub tests: Vec<(usize, String)>,
    pub uses: Vec<Use>,
    pub grants: Vec<Grant>,
    /// Module, and an address in its text.
    pub addresses: Vec<(String, String)>,
    pub checks: Vec<Check>,
    pub warnings: Vec<Error>,
}

pub struct Gen<'a> {
    mods: &'a [Module],
    names: Vec<HashMap<String, Sym>>,
    structs: Vec<StructDef>,
    facts: Vec<Option<Facts>>,
    enums: Vec<EnumDef>,
    error_kind: usize,
    fns: Vec<FnDef>,
    generics: HashMap<usize, Generic<'a>>,
    /// The structs that stand for type parameters.
    opaque: HashSet<usize>,
    interfaces: Vec<InterfaceDef>,
    /// The built-in interface `Ordered`.
    ordered: usize,
    /// For a type parameter with an interface: which one, and functions without a body that stand for those in it.
    limits: HashMap<usize, (usize, HashMap<String, usize>)>,
    /// Types that were found to fit an interface.
    fitting: HashSet<(Ty, usize)>,
    /// What the type parameters mean in the function being generated.
    given: Vec<(String, Ty)>,
    /// The version of a generic function for some types, and those that still need a body.
    versions: HashMap<(usize, Vec<Ty>), usize>,
    queue: Vec<(usize, Vec<Ty>)>,
    /// The same for generic structs, and how many structs have their fields.
    kinds: HashMap<(usize, Vec<Ty>), usize>,
    filled: usize,
    /// While declarations are read: the versions of generic structs that were written, to check once all fields are known.
    asked: Option<Vec<(Pos, usize)>>,
    /// Errors found in passing, perhaps in a trial run that forgets its own.
    late: Vec<(Pos, String)>,
    /// Types of arguments in the function being generated. Without it, nested generic calls take exponential time.
    arg_types: HashMap<(*const E, u32, u32), Option<Ty>>,
    /// Names of functions that change a struct or enum when called as its method. A name can also mean another method:
    /// this is for the passes that run before types are known, which must not miss a change.
    changers: HashSet<String>,
    /// Module and name of what other modules cannot use.
    private: HashSet<(usize, String)>,
    types: Vec<Ty>,
    seen: HashSet<Ty>,
    /// Types that need a generated `==`.
    equal: Vec<Ty>,
    /// Types that need a text form, for a failed `assert`.
    shows: Vec<Ty>,
    /// Types that a test tries values of.
    makes: Vec<Ty>,
    strings: HashMap<Vec<u8>, usize>,
    string_defs: String,
    errors: Vec<Error>,
    uses: Vec<Use>,
    passes: Vec<Pass>,
    /// Where the capability in a C variable came from. What is missing here is not known.
    from: HashMap<String, Via>,
    /// Names given to `env.get`, and to `env.secret`.
    plain_env: Vec<(Pos, String)>,
    secret_env: BTreeSet<String>,
    /// What looks like an address in the text of the program, with the module.
    addresses: BTreeSet<(String, String)>,
    has_secrets: bool,
    /// Erased types whose heap memory can hold secrets that the type itself does not tell of.
    wiped: HashSet<Ty>,
    // Per function.
    module: usize,
    body: String,
    scopes: Vec<Scope>,
    ret: Ty,
    count: usize,
    in_test: bool,
    mut_ok: bool,
    decl: Option<Local>,
    // For the prover.
    p: Prover,
    /// Keep checks that were proved, and say so if one fails.
    doubt: bool,
    /// Prove only what a `prove` asks for.
    quick: bool,
    warnings: Vec<Error>,
    /// Which function calls or names which.
    calls: HashSet<(usize, usize)>,
    checks: Vec<Check>,
    loops: Vec<Loop>,
    /// Trial runs of a loop body: nothing is proved, reported or kept.
    trial: usize,
    trials_left: usize,
    /// Inside a `requires`, `ensures`, `invariant` or `prove`.
    contract: usize,
    /// Whether everything in the contract being looked at can run without a trap.
    safe: bool,
    /// Whether `old(x)` was needed at run time.
    needs_old: bool,
    keep_old: bool,
    /// Arrays that a surrounding loop already made its own.
    unique: Vec<String>,
    /// The entry of a map that the next `m[k] = v` fills again; null when the key was missing.
    slot: Option<String>,
    /// The function being generated, how many parameters it names, and their values at the start.
    current: usize,
    shown: usize,
    old: Vec<Local>,
}

const MAX_STRUCT: u64 = 64 * 1024;
/// Versions of one generic function. More means that it calls itself with an ever larger type.
const MAX_VERSIONS: usize = 100;
/// The same for a generic struct. Each generic function that names one needs a version for its own `T`, so there are more.
const MAX_KINDS: usize = 1000;
const BUILTINS: &[&str] = &[
    "str", "int", "float", "parse_int", "parse_float", "byte", "abs", "min", "max", "sqrt", "floor", "ceil", "sin",
    "cos", "ln", "exp", "pow", "fixed", "select", "panic", "some", "none", "ok", "err",
];
const TYPE_NAMES: &[&str] =
    &["int", "float", "bool", "str", "void", "Console", "Files", "Net", "Run", "Env", "Clock", "Random", "Declassify"];
/// How the name of an environment variable ends that `env.get` refuses, because it holds a secret.
/// What a word in the name of a secret ends in. A leading `_` keeps out names like `BYPASS`, `PWD` and `COMPAT`.
const SECRET_ENDINGS: &[&str] = &[
    "KEY", "KEYS", "TOKEN", "SECRET", "SECRETS", "PASSWORD", "PASSWORDS", "PASSWD", "_PASS", "DBPASS", "PGPASS", "_PWD", "_PAT",
    "PASSPHRASE", "CREDENTIAL", "CREDENTIALS",
];
/// Last words of names that only tell something about a secret, like `API_KEY_FILE`.
const ABOUT_SECRETS: &[&str] = &[
    "_FILE", "_PATH", "_DIR", "_URL", "_URI", "_ENDPOINT", "_HOST", "_NAME", "_ID", "_PREFIX", "_TYPE", "_HEADER", "_LENGTH", "_SIZE",
    "_COUNT", "_LIMIT", "_TTL", "_EXPIRY", "_ENABLED", "_REQUIRED",
];
/// Whether a variable is a secret, going by its name. `env_hides` in runtime.c does the same for names made at run time.
fn names_secret(name: &str) -> bool {
    let name = name.to_ascii_uppercase().into_bytes();
    let word_ends = |i: &usize| name.get(*i).map_or(true, |c| !c.is_ascii_alphabetic());
    !ABOUT_SECRETS.iter().any(|e| name.ends_with(e.as_bytes()))
        && (1..=name.len()).filter(word_ends).any(|i| SECRET_ENDINGS.iter().any(|e| name[..i].ends_with(e.as_bytes())))
}
/// The module behind `Net`, which main.rs adds to programs that use it.
pub const HTTP: &str = "std/http";
/// The same for `Run`.
pub const RUN: &str = "std/run";
/// Structs that every module knows, and the module that they are in.
pub const EVERYWHERE: [(&str, &str); 4] = [("Response", HTTP), ("Request", HTTP), ("Exit", RUN), ("Start", RUN)];

/// Lengths are public, so a secret array is an array of secrets, and there is no `Secret(Arr(_))`.
fn sec(t: Ty) -> Ty {
    match t {
        Secret(_) => t,
        Arr(t) => Arr(Box::new(sec(*t))),
        t => Secret(Box::new(t)),
    }
}
/// What `reveal` makes of a type.
fn revealed(t: &Ty) -> Option<Ty> {
    match t {
        Secret(t) => Some((**t).clone()),
        Arr(t) => Some(Arr(Box::new(revealed(t)?))),
        _ => None,
    }
}
/// The type without `secret`. C sees only this, so a value becomes secret, or is revealed, without a copy.
fn erase(t: &Ty) -> Ty {
    let inner = |t: &Ty| Box::new(erase(t));
    match t {
        Secret(t) => erase(t),
        Arr(t) => Arr(inner(t)),
        Map(k, v) => Map(inner(k), inner(v)),
        Opt(t) => Opt(inner(t)),
        Res(t) => Res(inner(t)),
        t => t.clone(),
    }
}
/// Whether a value of one type can be used as the other, which only hides more of it.
fn hides(from: &Ty, to: &Ty) -> bool {
    match (from, to) {
        (_, Secret(to)) => erase(from) == erase(to),
        (Arr(from), Arr(to)) => hides(from, to),
        _ => from == to,
    }
}
fn is_secret(t: &Ty) -> bool {
    matches!(t, Secret(_))
}
fn bare(t: &Ty) -> &Ty {
    match t {
        Secret(t) => t,
        t => t,
    }
}

fn quote(b: &[u8]) -> String {
    format!("\"{}\"", b.iter().flat_map(|c| std::ascii::escape_default(*c)).map(char::from).collect::<String>())
}

/// Whether a piece of text could be a URL or a host. It may also be the name of a file or a path in JSON:
/// listing one too many is better than missing one.
fn is_address(b: &[u8]) -> bool {
    let s = String::from_utf8_lossy(b);
    if let Some((_, rest)) = s.split_once("://") {
        return !rest.is_empty();
    }
    let host = s.split('/').next().unwrap();
    let (host, port) = host.rsplit_once(':').map_or((host, None), |(h, p)| (h, Some(p)));
    let labels: Vec<&str> = host.split('.').collect();
    let last = labels[labels.len() - 1];
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let files = ["json", "jsonl", "txt", "csv", "tsv", "log", "tmp", "html", "xml", "toml", "yaml", "yml", "ini", "bak", "sot"];
    labels.iter().all(|l| !l.is_empty() && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
        && match port {
            Some(p) => digits(p) && !digits(host),
            None if labels.len() == 1 => false,
            None if digits(last) => labels.len() == 4 && labels.iter().all(|l| digits(l)),
            None => last.len() > 1 && !files.contains(&last),
        }
}

fn c_string(b: &[u8]) -> String {
    let mut s = String::from("\"");
    for &c in b {
        if (32..127).contains(&c) && !matches!(c, b'"' | b'\\' | b'?') {
            s.push(c as char);
        } else {
            write!(s, "\\{:03o}", c).unwrap();
        }
    }
    s + "\""
}

/// Closest candidate within two edits, as a hint for a misspelt name.
fn closest<'b>(name: &str, all: impl Iterator<Item = &'b str>) -> String {
    let dist = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.chars().enumerate() {
            let mut diag = row[0];
            row[0] = i + 1;
            for j in 0..b.len() {
                let next = (diag + (x != b[j]) as usize).min(row[j] + 1).min(row[j + 1] + 1);
                diag = row[j + 1];
                row[j + 1] = next;
            }
        }
        row[b.len()]
    };
    let max = if name.len() < 4 { 1 } else { 2 };
    match all.map(|c| (dist(name, c), c)).filter(|x| x.0 <= max).min() {
        Some((_, c)) => format!("; did you mean `{}`?", c),
        None => String::new(),
    }
}

/// What `--allow` leaves of the capabilities given to `main`.
#[derive(Default)]
pub struct Limits {
    /// For tests, a directory that holds one directory for each: `0`, `1`, ...
    pub files: Option<String>,
    /// Hosts for `Net`; none means any.
    pub hosts: Vec<String>,
    /// Programs for `Run`; none means any.
    pub programs: Vec<String>,
}

pub fn generate(mods: &[Module], testing: bool, doubt: bool, quick: bool, limits: &Limits) -> Result<Output, Vec<Error>> {
    let mut g = Gen {
        mods,
        names: vec![],
        structs: vec![],
        facts: vec![],
        enums: vec![],
        error_kind: 0,
        fns: vec![],
        generics: HashMap::new(),
        opaque: HashSet::new(),
        interfaces: vec![],
        ordered: 0,
        limits: HashMap::new(),
        fitting: HashSet::new(),
        given: vec![],
        versions: HashMap::new(),
        queue: vec![],
        kinds: HashMap::new(),
        filled: 0,
        asked: Some(vec![]),
        late: vec![],
        arg_types: HashMap::new(),
        changers: HashSet::new(),
        private: HashSet::new(),
        types: vec![],
        seen: HashSet::new(),
        equal: vec![],
        shows: vec![],
        makes: vec![],
        strings: HashMap::new(),
        string_defs: String::new(),
        errors: vec![],
        uses: vec![],
        passes: vec![],
        from: HashMap::new(),
        plain_env: vec![],
        secret_env: BTreeSet::new(),
        addresses: BTreeSet::new(),
        has_secrets: false,
        wiped: HashSet::new(),
        module: 0,
        body: String::new(),
        scopes: vec![],
        ret: Void,
        count: 0,
        in_test: false,
        mut_ok: false,
        decl: None,
        p: Prover::default(),
        doubt,
        quick,
        warnings: vec![],
        calls: HashSet::new(),
        checks: vec![],
        loops: vec![],
        trial: 0,
        trials_left: 0,
        contract: 0,
        safe: true,
        needs_old: false,
        keep_old: true,
        unique: vec![],
        slot: None,
        current: 0,
        shown: 0,
        old: vec![],
    };
    g.program(testing, limits).map_err(|e| {
        g.errors.extend(e);
        std::mem::take(&mut g.errors)
    })
}

impl<'a> Gen<'a> {
    // ------------------------------------------------------------ declarations

    fn program(&mut self, testing: bool, limits: &Limits) -> Result<Output, Option<Error>> {
        let mods = self.mods;
        for m in mods {
            let mut names = HashMap::new();
            for (pos, item) in &m.items {
                if let Item::Const { name, private: true, .. } | Item::Struct { name, private: true, .. }
                | Item::Enum { name, private: true, .. } | Item::Interface { name, private: true, .. } | Item::Fn { name, private: true, .. } = item
                {
                    self.private.insert((self.names.len(), name.clone()));
                }
                let (name, sym) = match item {
                    Item::Use { alias, .. } => {
                        if TYPE_NAMES.contains(&&alias[..]) || BUILTINS.contains(&&alias[..]) {
                            self.report(*pos, format!("`{}` is a built-in name", alias));
                        }
                        continue;
                    }
                    Item::Const { name, e, .. } => {
                        if !matches!(e.k, Ex::Int(_) | Ex::Float(_) | Ex::Bool(_) | Ex::Str(_)) {
                            self.report(e.pos, "a const must be a literal");
                        }
                        (name, Sym::Const(e.clone()))
                    }
                    Item::Struct { name, fields, .. } => {
                        let private = fields.iter().filter(|f| f.2).map(|f| f.0.clone()).collect();
                        self.structs.push(StructDef { name: name.clone(), label: name.clone(), module: self.names.len(), private, pos: *pos, fields: vec![], args: vec![], of: self.structs.len(), generic: false });
                        (name, Sym::Struct(self.structs.len() - 1))
                    }
                    Item::Enum { name, .. } => {
                        self.enums.push(EnumDef { name: name.clone(), module: self.names.len(), variants: vec![] });
                        (name, Sym::Enum(self.enums.len() - 1))
                    }
                    Item::Interface { name, .. } => {
                        self.interfaces.push(InterfaceDef { name: name.clone(), own: Bad, fns: vec![] });
                        (name, Sym::Interface(self.interfaces.len() - 1))
                    }
                    Item::Fn { name, is_test, requires, ensures, .. } => {
                        let (module, requires, ensures) = (self.names.len(), requires.clone(), ensures.clone());
                        self.fns.push(FnDef { name: name.clone(), of: self.fns.len(), params: vec![], ret: Void, pos: *pos, module, requires, ensures });
                        if *is_test {
                            continue;
                        }
                        (name, Sym::Fn(self.fns.len() - 1))
                    }
                };
                if name == "_" || TYPE_NAMES.contains(&&name[..]) || BUILTINS.contains(&&name[..]) {
                    self.report(*pos, format!("`{}` is a built-in name", name));
                } else if m.uses.contains_key(name) || names.insert(name.clone(), sym).is_some() {
                    self.report(*pos, format!("`{}` is already defined in this module", name));
                }
            }
            self.names.push(names);
        }
        self.error_kind = self.enums.len();
        let variants = ERROR_KINDS.iter().map(|n| (n.to_string(), vec![])).collect();
        self.enums.push(EnumDef { name: "ErrorKind".into(), module: usize::MAX, variants });
        self.ordered = self.interfaces.len();
        for (names, m) in self.names.iter_mut().zip(mods) {
            for (name, sym) in [("ErrorKind", Sym::Enum(self.error_kind)), ("Ordered", Sym::Interface(self.ordered))].iter() {
                if !m.uses.contains_key(*name) {
                    names.entry(name.to_string()).or_insert(sym.clone());
                }
            }
        }
        // Any type can name a generic struct, so their type parameters come first.
        let mut si = 0;
        for (mi, m) in mods.iter().enumerate() {
            for (pos, item) in &m.items {
                if let Item::Struct { name, types, .. } = item {
                    self.type_params(types.iter(), mi, *pos);
                    let args: Vec<Ty> = std::mem::take(&mut self.given).into_iter().map(|t| t.1).collect();
                    if !args.is_empty() {
                        self.kinds.insert((si, args.clone()), si);
                        self.structs[si].label = self.label(name, &args);
                        self.structs[si].args = args;
                        self.structs[si].generic = true;
                    }
                    si += 1;
                }
            }
        }
        let own = self.unknown_type("Self", 0, Pos::default());
        let params = vec![("a".to_string(), false, own.clone()), ("b".to_string(), false, own.clone())];
        let before = Signature { pos: Pos::default(), name: "before".into(), params, ret: Bool };
        self.interfaces.push(InterfaceDef { name: "Ordered".into(), own, fns: vec![before] });
        let mut ii = 0;
        for (mi, m) in mods.iter().enumerate() {
            self.module = mi;
            for (pos, item) in &m.items {
                if let Item::Interface { name, fns, .. } = item {
                    let own = self.unknown_type("Self", mi, *pos);
                    self.given = vec![("Self".into(), own.clone())];
                    let mut all: Vec<Signature> = vec![];
                    if fns.is_empty() {
                        self.report(*pos, format!("`{}` asks for nothing; an interface needs at least one function", name));
                    }
                    for (pos, n, params, ret) in fns {
                        if all.iter().any(|s| s.name == *n) || n == "_" {
                            self.report(*pos, format!("function `{}` cannot be declared twice", n));
                        }
                        let params: Vec<_> = params.iter().map(|p| (p.name.clone(), false, self.ty_or_bad(&p.ty))).collect();
                        if !matches!(params.first(), Some((_, _, t)) if *t == own || *t == Bad) {
                            self.report(*pos, format!("the first parameter of `{}` must be a `Self`, the type that fits the interface, as it is called like `x.{0}()`", n));
                        }
                        let ret = self.result_ty(ret);
                        all.push(Signature { pos: *pos, name: n.clone(), params, ret });
                    }
                    self.given.clear();
                    self.interfaces[ii].own = own;
                    self.interfaces[ii].fns = all;
                    ii += 1;
                }
            }
        }
        let (mut si, mut ei, mut fi) = (0, 0, 0);
        for (mi, m) in mods.iter().enumerate() {
            self.module = mi;
            for (pos, item) in &m.items {
                match item {
                    Item::Struct { name, fields, .. } => {
                        self.given = self.type_args(si);
                        let mut out: Vec<(String, Ty)> = vec![];
                        for (n, t, _) in fields {
                            if out.iter().any(|f| f.0 == *n) || n == "_" {
                                self.report(*pos, format!("field `{}` cannot be declared twice", n));
                            }
                            out.push((n.clone(), self.ty_or_bad(t)));
                        }
                        for (n, t) in std::mem::take(&mut self.given) {
                            if !out.iter().any(|f| self.holds(&f.1, &t) || f.1 == Bad) {
                                self.report(*pos, format!("no field of `{}` uses `{}`, so it is not needed", name, n));
                            }
                        }
                        self.structs[si].fields = out;
                        si += 1;
                    }
                    Item::Enum { variants, .. } => {
                        let mut out: Vec<(String, Vec<Ty>)> = vec![];
                        if variants.is_empty() {
                            self.report(*pos, "an enum needs at least one variant");
                        }
                        for (n, ts) in variants {
                            if out.iter().any(|v| v.0 == *n) || n == "_" {
                                self.report(*pos, format!("variant `{}` cannot be declared twice", n));
                            }
                            out.push((n.clone(), ts.iter().map(|t| self.ty_or_bad(t)).collect()));
                        }
                        self.enums[ei].variants = out;
                        ei += 1;
                    }
                    Item::Fn { name, types, params, ret, is_test, body, .. } => {
                        self.type_params(types.iter().map(|t| &t.0), mi, *pos);
                        for (n, limit) in types {
                            if let Some(limit) = limit {
                                if let Err(e) = self.limit(n, limit, *pos) {
                                    self.report(e.pos, e.msg);
                                }
                            }
                        }
                        let mut out: Vec<(String, bool, Ty)> = vec![];
                        for p in params {
                            if p.name != "_" && out.iter().any(|q| q.0 == p.name) {
                                self.report(p.pos, format!("parameter `{}` is declared twice", p.name));
                            }
                            self.check_local_name(&p.name, p.pos);
                            let t = self.ty_or_bad(&p.ty);
                            if *is_test && (p.is_mut || matches!(t, Ty::Cap(_)) && out.iter().any(|q| q.2 == t)) {
                                self.report(p.pos, "a test can take each capability once, such as `fs: Files`, and values to try, such as `n: int`; none can be `mut`");
                            }
                            out.push((p.name.clone(), p.is_mut, t));
                        }
                        if matches!(out.first(), Some((_, true, t)) if matches!(bare(t), Struct(_) | Enum(_))) {
                            self.changers.insert(name.clone());
                        }
                        self.fns[fi].params = out;
                        self.fns[fi].ret = self.result_ty(ret);
                        let types = std::mem::take(&mut self.given);
                        for (n, t) in &types {
                            let d = &self.fns[fi];
                            if !d.params.iter().map(|p| &p.2).chain([&d.ret]).any(|p| self.holds(p, t) || *p == Bad) {
                                self.report(*pos, format!("no parameter of `{}` uses `{}`, and neither does its result, so a call could not tell what it is", name, n));
                            }
                        }
                        if !types.is_empty() {
                            if mi == 0 && name == "main" {
                                self.report(*pos, "`main` cannot be generic");
                            }
                            self.versions.insert((fi, types.iter().map(|t| t.1.clone()).collect()), fi);
                            self.generics.insert(fi, Generic { types, body });
                        }
                        fi += 1;
                    }
                    _ => {}
                }
            }
        }
        self.fill_fields();
        self.report_late();
        if !self.errors.is_empty() {
            return Err(None);
        }
        for i in 0..self.structs.len() {
            // Its versions would only say the same again. They are at the end.
            if self.structs[i].of != i && !self.errors.is_empty() {
                break;
            }
            let mut path = vec![];
            if self.contains_itself(&Struct(i), &mut path) {
                let s = &self.structs[i];
                let (pos, msg) = (
                    s.pos,
                    format!("struct `{}` is recursive: it contains itself; go through an array, map or enum", s.name),
                );
                self.report(pos, msg);
            }
        }
        for s in self.interfaces.iter().flat_map(|i| i.fns.clone()).collect::<Vec<_>>() {
            if s.params.iter().map(|p| &p.2).chain([&s.ret]).any(|t| self.has_cap(t)) {
                self.report(s.pos, format!("`{}` takes or gives a capability, which a function in an interface cannot; call such a function by name, so that `sotto audit` shows it", s.name));
            }
        }
        for (pos, i) in self.asked.take().unwrap() {
            for (n, t) in self.type_args(i) {
                if let Err(e) = self.plain_type(&self.structs[i].name, &n, &t, pos) {
                    self.report(e.pos, e.msg);
                }
            }
        }
        if !self.errors.is_empty() {
            return Err(None);
        }
        self.settle();
        self.report_late();
        let mut fi = 0;
        for (mi, m) in mods.iter().enumerate() {
            for (_, item) in &m.items {
                if let Item::Fn { is_test, params, .. } = item {
                    for (p, (_, _, t)) in params.iter().zip(self.fns[fi].params.clone()).filter(|p| *is_test && !matches!(p.1 .2, Ty::Cap(_))) {
                        if let Err(why) = self.can_make(&t, mi) {
                            self.report(p.pos, why);
                        }
                    }
                    fi += 1;
                }
            }
        }
        if !self.errors.is_empty() {
            return Err(None);
        }

        // Bodies.
        let mut code = String::new();
        let mut protos = String::new();
        let mut fi = 0;
        let mut tests = vec![];
        // Checks in versions of generic functions, and in generic functions without any.
        let mut made: Vec<(usize, Check)> = vec![];
        let mut unmade: Vec<(usize, Vec<Check>)> = vec![];
        for (mi, m) in mods.iter().enumerate() {
            self.module = mi;
            for (pos, item) in &m.items {
                if let Item::Fn { name, body, is_test, .. } = item {
                    self.in_test = *is_test;
                    self.given = self.generics.get(&fi).map_or(vec![], |g| g.types.clone());
                    let before = (self.checks.len(), self.types.clone(), self.seen.clone(), self.equal.clone(), self.shows.clone());
                    let head = self.compile(fi, body, *pos);
                    if !self.given.is_empty() {
                        // Only the versions for real types become code.
                        unmade.push((fi, self.checks.split_off(before.0)));
                        self.types = before.1;
                        self.seen = before.2;
                        self.equal = before.3;
                        self.shows = before.4;
                        fi += 1;
                        continue;
                    }
                    // Those of the standard library only run when it is the file being tested.
                    if *is_test && (mi == 0 || !m.builtin) {
                        tests.push((mi, name.clone(), fi));
                    }
                    writeln!(protos, "{};", head).unwrap();
                    writeln!(code, "{} {{\nFrame me = {{ up }};\n{}}}\n", head, self.body).unwrap();
                    fi += 1;
                }
            }
        }

        self.in_test = false;
        let mut n = 0;
        while let (true, Some((f, types))) = (self.errors.is_empty(), self.queue.get(n).cloned()) {
            n += 1;
            let (of, pos) = (self.fns[f].of, self.fns[f].pos);
            self.module = self.fns[f].module;
            self.given = self.generics[&of].types.iter().map(|t| t.0.clone()).zip(types).collect();
            let body = self.generics[&of].body;
            // The generic function itself already gave these.
            let before = (self.uses.len(), self.passes.len(), self.warnings.len(), self.checks.len());
            let head = self.compile(f, body, pos);
            self.uses.truncate(before.0);
            self.passes.truncate(before.1);
            self.warnings.truncate(before.2);
            // A check counts once, and as proved if it is in every version.
            for c in self.checks.split_off(before.3) {
                match made.iter_mut().find(|m: &&mut (usize, Check)| m.0 == of && m.1.pos == c.pos && m.1.what == c.what) {
                    Some(m) => m.1.proved &= c.proved,
                    None => made.push((of, c)),
                }
            }
            unmade.retain(|u| u.0 != of);
            writeln!(protos, "{};", head).unwrap();
            writeln!(code, "{} {{\nFrame me = {{ up }};\n{}}}\n", head, self.body).unwrap();
        }
        self.checks.extend(made.into_iter().map(|m| m.1).chain(unmade.into_iter().flat_map(|u| u.1)));

        // Entry point.
        let mut caps = vec![];
        let programs: String = limits.programs.iter().map(|p| c_string(p.as_bytes()) + ", ").collect();
        let programs = if programs.is_empty() { "0, 0".into() } else { format!("{}, (const char *[]){{ {} }}", limits.programs.len(), programs) };
        let mut start = String::new();
        let mut has_cases = false;
        if testing {
            for (i, (_, _, f)) in tests.iter().enumerate() {
                let params = self.fns[*f].params.clone();
                let tries = params.iter().any(|p| !matches!(p.2, Ty::Cap(_)));
                has_cases |= tries;
                let (mut args, mut made, mut done) = (vec!["0".to_string()], String::new(), String::new());
                // The text of the values, for when the test fails.
                let mut text = String::new();
                for (n, (name, _, t)) in params.iter().enumerate() {
                    let c = if let Ty::Cap(c) = t {
                        *c
                    } else {
                        let (c, x) = (self.ctype(t), format!("v{}", n));
                        write!(made, "{} {} = {}; ", c, x, self.making(t, "0")).unwrap();
                        let label = format!("{}{} = ", if text.is_empty() { "" } else { ", " }, name);
                        write!(text, "out = say(out, str_new({}, {})); {} ", c_string(label.as_bytes()), label.len(), self.shown(t, &x)).unwrap();
                        write!(done, " {}", self.release(t, &x)).unwrap();
                        args.push(x);
                        continue;
                    };
                    if !caps.contains(&c) {
                        caps.push(c);
                    }
                    let arg = match c {
                        Cap::Files => {
                            let dir = c_string(format!("{}/{}", limits.files.as_deref().unwrap_or(""), i).as_bytes());
                            write!(made, "Files *files = files_in({}); ", if tries { format!("case_dir({})", dir) } else { dir }).unwrap();
                            done += " rel_F(files);";
                            "files"
                        }
                        Cap::Net => {
                            made += if tries { "net_forget(); Net *net = net_any(); " } else { "Net *net = net_any(); " };
                            done += " rel_N(net);";
                            "net"
                        }
                        Cap::Run => {
                            made += if tries { "run_forget(); Run *run = run_in(0, 0, 0); " } else { "Run *run = run_in(0, 0, 0); " };
                            done += " rel_P(run);";
                            "run"
                        }
                        Cap::Env => {
                            made += "Env *env = env_new(0); ";
                            done += " rel_V(env);";
                            "env"
                        }
                        _ => "0",
                    };
                    args.push(arg.to_string());
                }
                if tries {
                    made = format!("for (i64 n = 0; n < CASES; n++) {{ case_start(n); {}Str *out = str_alloc(0); {}case_ready(out); ", made, text);
                    done += " }";
                }
                writeln!(start, "  if (which == {}) {{ {}f{}({});{} }}", i, made, f, args.join(", "), done).unwrap();
            }
        } else if let Some(Sym::Fn(f)) = self.names[0].get("main").cloned() {
            let pos = self.fns[f].pos;
            if let Some(at) = self.fns[f].requires.first().map(|e| e.pos) {
                self.report(at, "nothing calls `main`, so nothing can keep its `requires`");
            }
            let mut args = vec!["0".to_string()];
            let files = limits.files.as_ref().map_or("files_root()".to_string(), |d| format!("files_in({})", c_string(d.as_bytes())));
            for (_, is_mut, t) in self.fns[f].params.clone() {
                match t {
                    Ty::Cap(c) if !is_mut && !caps.contains(&c) => {
                        caps.push(c);
                        args.push(match c {
                            Cap::Files => "files".into(),
                            Cap::Net => "net".into(),
                            Cap::Run => "run".into(),
                            Cap::Env => "env".into(),
                            _ => "0".to_string(),
                        });
                    }
                    _ => self.report(pos, "each parameter of `main` must be a different capability, such as `io: Console`"),
                }
            }
            if caps.contains(&Cap::Files) {
                writeln!(start, "  Files *files = {};", files).unwrap();
            }
            if caps.contains(&Cap::Net) {
                let hosts: Vec<_> = limits.hosts.iter().map(|h| c_string(h.as_bytes())).collect();
                let net = if hosts.is_empty() { "net_any()".into() } else { format!("net_in({}, (const char *[]){{ {} }})", hosts.len(), hosts.join(", ")) };
                writeln!(start, "  Net *net = {};", net).unwrap();
            }
            if caps.contains(&Cap::Run) {
                // They start where relative paths mean the same as for `Files`. Without it they cannot read the current directory.
                let dir = match &limits.files {
                    _ if !caps.contains(&Cap::Files) => c_string(b"/"),
                    Some(d) => c_string(d.as_bytes()),
                    None => "0".into(),
                };
                writeln!(start, "  Run *run = run_in({}, {});", programs, dir).unwrap();
            }
            if caps.contains(&Cap::Env) {
                start += "  Env *env = env_new(0);\n";
            }
            let call = format!("f{}({})", f, args.join(", "));
            match self.fns[f].ret.clone() {
                Void => writeln!(start, "  {};", call).unwrap(),
                Int => writeln!(start, "  i64 r = {};\n  if (r < 0 || r > 255) trap(\"main\", \"exit code must be 0 to 255\");\n  code = (int)r;", call).unwrap(),
                Res(t) if *t == Void => {
                    writeln!(start, "  struct Rv r = {};\n  if (r.err) {{ io_err(r.err); rel_s(r.err); code = 1; }}", call).unwrap()
                }
                _ => self.report(pos, "`main` must return `void`, `int` or `void!`"),
            }
            if caps.contains(&Cap::Files) {
                start += "  rel_F(files);\n";
            }
            if caps.contains(&Cap::Net) {
                start += "  rel_N(net);\n";
            }
            if caps.contains(&Cap::Run) {
                start += "  rel_P(run);\n";
            }
            if caps.contains(&Cap::Env) {
                start += "  rel_V(env);\n";
            }
        } else if self.errors.is_empty() {
            self.report(Pos { file: 0, line: 1, col: 1 }, "no `fn main` in this file");
        }
        self.report_late();
        for (pos, name) in std::mem::take(&mut self.plain_env) {
            if self.secret_env.contains(&name) || names_secret(&name) {
                self.report(pos, format!("`{}` may hold a secret; read it with `env.secret`", name));
            }
        }
        for (pos, msg) in self.unlimited() {
            self.report(pos, msg);
        }
        if !self.errors.is_empty() {
            return Err(None);
        }
        caps.sort();
        let list = |names: &mut dyn Iterator<Item = &str>| names.map(|n| c_string(n.as_bytes()) + ", ").collect::<String>();
        let strs = include_str!("array.c")
            .replace("$RELEASE", "rel_s(a->d[i]);")
            .replace("$RETAIN_V", "ret_s(v)")
            .replace("$RETAIN", "ret_s(a->d[i])")
            .replace("$FIN", "$N_fin")
            .replace("$WIPE", "0")
            .replace("$N", "As")
            .replace("$T", "Str *");
        let mut c = include_str!("runtime.c")
            .replace("//ARRAY_OF_STR", &strs)
            .replace("$ENDINGS", &list(&mut SECRET_ENDINGS.iter().copied()))
            .replace("$ABOUT", &list(&mut ABOUT_SECRETS.iter().copied()))
            .replace("$SECRETS", &list(&mut self.secret_env.iter().map(|s| &s[..])));
        if self.seen.contains(&Ty::Cap(Cap::Net)) {
            c += include_str!("net.c");
        }
        if self.seen.contains(&Ty::Cap(Cap::Run)) {
            c += include_str!("run.c");
        }
        if has_cases {
            c += include_str!("cases.c");
        }
        c += &self.string_defs;
        c += &self.type_defs();
        c += &protos;
        c += &code;
        // What the kernel lets the program do on macOS. Reading a secret needs an ioctl on the terminal.
        let mut profile = String::from("(version 1)(deny default)(allow sysctl-read)(allow file-ioctl)");
        match &limits.files {
            _ if !caps.contains(&Cap::Files) => {}
            Some(d) => write!(profile, "(allow file* (subpath \"{}\"))", d.replace('\\', "\\\\").replace('"', "\\\"")).unwrap(),
            None => profile += "(allow file*)",
        }
        if caps.contains(&Cap::Net) && !testing {
            // Looking up names, and judging certificates.
            profile += "(allow network-outbound (remote tcp) (literal \"/private/var/run/mDNSResponder\"))(allow system-socket)(allow mach-lookup (global-name \"com.apple.TrustEvaluationAgent\"))\
                (allow file-read-metadata (literal \"/var\") (literal \"/etc\"))(allow file-read* (literal \"/private/etc/ssl/cert.pem\"))";
        }
        let mut profile = c_string(profile.as_bytes());
        if caps.contains(&Cap::Run) && !testing {
            profile = format!("run_profile({}, {})", profile, programs);
        }
        let load = if caps.contains(&Cap::Net) { "  net_start();\n" } else { "" };
        let which = if testing { "  int which = argc > 1 ? atoi(argv[1]) : -1;\n  testing = 1;\n" } else { "" };
        write!(
            c,
            "int main(int argc, char **argv) {{\n  int code = 0;\n{}  rt_start(argc, argv, {}, {});\n{}{}  rt_flush();\n  return code;\n}}\n",
            load, profile, self.has_secrets as u8, which, start
        )
        .unwrap();
        self.uses.sort_by_key(|u| (u.pos.file, u.pos.line, u.pos.col));
        self.checks.sort_by_key(|u| (u.pos.file, u.pos.line, u.pos.col));
        let mut warnings = std::mem::take(&mut self.warnings);
        warnings.retain(|w| w.pos.file == 0 || !mods[w.pos.file].builtin);
        if let (false, Some(Sym::Fn(main))) = (testing, self.names[0].get("main")) {
            // Another program may import a module, so only the functions of the main file count as unused.
            let mut fi = 0;
            let (mut used, mut own) = (vec![*main], vec![]);
            for (mi, m) in mods.iter().enumerate() {
                for (pos, item) in &m.items {
                    if let Item::Fn { name, is_test, .. } = item {
                        if *is_test { used.push(fi) } else if mi == 0 { own.push((fi, *pos, name)) }
                        fi += 1;
                    }
                }
            }
            let mut n = 0;
            while n < used.len() {
                let next: Vec<_> = self.calls.iter().filter(|c| c.0 == used[n] && !used.contains(&c.1)).map(|c| c.1).collect();
                used.extend(next);
                n += 1;
            }
            let unused = own.into_iter().filter(|f| !used.contains(&f.0));
            warnings.extend(unused.map(|(_, pos, name)| Error { pos, msg: format!("`{}` is never used by `main` or a test", name) }));
        }
        warnings.sort_by_key(|w| (w.pos.file, w.pos.line, w.pos.col));
        let addresses = std::mem::take(&mut self.addresses).into_iter().collect();
        Ok(Output {
            c,
            caps,
            addresses,
            tests: tests.into_iter().map(|t| (t.0, t.1)).collect(),
            grants: self.grants(),
            uses: std::mem::take(&mut self.uses),
            checks: std::mem::take(&mut self.checks),
            warnings,
        })
    }

    /// Capabilities that a package gets from the program without a limit, or with none that can be followed.
    fn unlimited(&self) -> Vec<(Pos, String)> {
        let mut wide: HashSet<(usize, usize)> = HashSet::new();
        if let Some(Sym::Fn(f)) = self.names[0].get("main") {
            wide.extend((0..self.fns[*f].params.len()).map(|n| (*f, n)));
        }
        let is_wide = |p: &Pass, wide: &HashSet<(usize, usize)>| !p.via.limited && p.via.param.map_or(true, |n| wide.contains(&(p.from, n)));
        loop {
            let new: Vec<_> = self.passes.iter().filter(|p| is_wide(p, &wide)).filter_map(|p| p.to).filter(|t| !wide.contains(t)).collect();
            if new.is_empty() {
                break;
            }
            wide.extend(new);
        }
        let mut out = vec![];
        for p in self.passes.iter().filter(|p| is_wide(p, &wide)) {
            let to_package = p.to.map_or(true, |t| self.mods[self.fns[t.0].module].package);
            if !to_package || self.mods[self.fns[p.from].module].package {
                continue;
            }
            for c in self.loose_caps(&p.ty) {
                let how = match c {
                    Cap::Files => "`fs.only(dir)?`",
                    Cap::Net => "`net.none()` or `net.only(host)?`",
                    Cap::Run => "`run.only(program)?`",
                    Cap::Env => "`env.only([...])`",
                    _ => continue,
                };
                let how = if self.one_cap(&p.ty) { format!("pass {}", how) } else { format!("pass it on its own, as {}", how) };
                out.push((p.pos, format!("`{}` is in a package and gets `{:?}` without a limit that the compiler can see; {}", p.name, c, how)));
            }
        }
        out
    }
    /// The capabilities in a value, without those in types of packages: they were judged when they were put there.
    fn loose_caps(&self, t: &Ty) -> BTreeSet<Cap> {
        self.caps_outside(t, |g, m| g.mods[m].package)
    }

    /// Follows capabilities from `main` through every call, and lists the ones that go from one module to another.
    fn grants(&self) -> Vec<Grant> {
        // All the limits that each parameter can have. None at all means that no call from `main` gets there.
        let mut ways: HashMap<(usize, usize), BTreeSet<String>> = HashMap::new();
        if let Some(Sym::Fn(f)) = self.names[0].get("main") {
            for n in 0..self.fns[*f].params.len() {
                ways.insert((*f, n), BTreeSet::from([IN_FULL.to_string()]));
            }
        }
        let limits = |p: &Pass, ways: &HashMap<(usize, usize), BTreeSet<String>>| -> BTreeSet<String> {
            let start = match p.via.param {
                Some(n) => ways.get(&(p.from, n)).cloned().unwrap_or_default(),
                None => BTreeSet::from([NOT_KNOWN.to_string()]),
            };
            let steps = p.via.steps.join(", ");
            start.into_iter().map(|s| match &s[..] {
                _ if steps.is_empty() => s,
                IN_FULL => steps.clone(),
                _ => s + ", " + &steps,
            }).collect()
        };
        let mut changed = true;
        while changed {
            changed = false;
            for p in &self.passes {
                let new = limits(p, &ways);
                let to = if let Some(t) = p.to { t } else { continue };
                let all = ways.entry(to).or_default();
                if all.contains(TOO_MANY) {
                    continue;
                }
                let before = all.len();
                all.extend(new);
                changed |= all.len() > before;
                // Recursion can narrow without end.
                if all.len() > 8 || all.iter().any(|s| s.len() > 400) {
                    *all = BTreeSet::from([TOO_MANY.to_string()]);
                }
            }
        }
        let mut out = vec![];
        for p in &self.passes {
            let (to, index) = if let Some(t) = p.to { t } else { continue };
            let (from, to) = (&self.fns[p.from], &self.fns[to]);
            if from.module == to.module {
                continue;
            }
            let (name, _, t) = &to.params[index];
            let caps = self.caps_in(t);
            let limited = caps.iter().any(|c| matches!(c, Cap::Files | Cap::Net | Cap::Run | Cap::Env));
            let mut all: Vec<_> = if limited { limits(p, &ways).into_iter().collect() } else { vec![] };
            if limited && all.is_empty() {
                all.push("not reached from `main`".into());
            }
            out.push(Grant {
                package: self.mods[to.module].package && !self.mods[from.module].package,
                to: self.mods[to.module].label(),
                function: to.name.clone(),
                index,
                param: name.clone(),
                ty: self.show(t),
                holds: if self.one_cap(t) { vec![] } else { caps.iter().map(|c| format!("{:?}", c)).collect() },
                limits: all,
                from: self.mods[from.module].label(),
                line: p.pos.line,
                col: p.pos.col,
            });
        }
        out.sort();
        out
    }
    /// Notes that a value is put in a struct or enum of a package. `c` is its C text.
    fn put_in(&mut self, module: usize, name: &str, t: &Ty, c: &str, e: &E) {
        let pos = e.pos;
        if !self.in_test && self.mods[module].package && self.has_cap(t) && !holds_nothing(e) {
            let via = if self.one_cap(t) { self.via(c) } else { None };
            self.passes.push(Pass { pos, from: self.current, to: None, name: name.into(), ty: t.clone(), via: via.unwrap_or_default() });
        }
    }
    /// The same for a value that is stored in a place, if a part of the place belongs to a package.
    fn stored_in(&mut self, place: &E, t: &Ty, c: &str, e: &E) {
        let mut at = place;
        while let Ex::Field(b, _) | Ex::Index(b, _) = &at.k {
            if let Some(Struct(i)) = self.peek_type(b) {
                let (module, name) = (self.structs[i].module, self.structs[i].name.clone());
                if self.mods[module].package {
                    return self.put_in(module, &name, t, c, e);
                }
            }
            at = b;
        }
    }
    /// Where the capability in a value came from. An optional or a result shares it with what is inside.
    fn via(&self, c: &str) -> Option<Via> {
        self.from.get(c.trim_end_matches(".v")).cloned()
    }
    fn same_via(&mut self, from: &str, to: &str) {
        if let Some(v) = self.via(from) {
            self.from.insert(to.to_string(), v);
        }
    }
    /// How the audit shows a string that narrows a capability.
    fn quoted(&self, c: &str) -> String {
        self.literal_of(c).map_or(AT_RUN_TIME.into(), |b| quote(b))
    }
    fn literal_of(&self, c: &str) -> Option<&Vec<u8>> {
        self.strings.iter().find(|s| format!("((Str *)&s{})", s.1) == c).map(|s| s.0)
    }
    /// The same for an array of strings.
    fn quoted_list(&self, e: &E) -> String {
        let one = |e: &E| match &e.k {
            Ex::Str(b) => Some(quote(b)),
            Ex::Var(n) if self.local(n).is_none() => match self.names[self.module].get(n) {
                Some(Sym::Const(E { k: Ex::Str(b), .. })) => Some(quote(b)),
                _ => None,
            },
            _ => None,
        };
        let all = if let Ex::Arr(v) = &e.k { v.iter().map(one).collect::<Option<Vec<_>>>() } else { None };
        all.map_or(AT_RUN_TIME.into(), |v| format!("[{}]", v.join(", ")))
    }

    fn report(&mut self, pos: Pos, msg: impl Into<String>) {
        let msg = msg.into();
        // An empty message marks fallout from an error that was already reported.
        if !msg.is_empty() && !self.errors.iter().any(|e| e.pos == pos && e.msg == msg) {
            self.errors.push(Error { pos, msg });
        }
    }

    fn report_late(&mut self) {
        for (pos, msg) in std::mem::take(&mut self.late) {
            self.report(pos, msg);
        }
    }

    fn check_local_name(&mut self, name: &str, pos: Pos) {
        if matches!(name, "none" | "some" | "ok" | "err") {
            self.report(pos, format!("`{}` is a built-in name", name));
        }
    }

    fn fact(&mut self, i: usize) -> Facts {
        if let Some(f) = self.facts[i] {
            return f;
        }
        let mut all = Facts { size: 0, counted: false, wipes: false };
        for f in self.structs[i].fields.clone() {
            let mut inner = &f.1;
            while let Opt(t) | Res(t) | Secret(t) = inner {
                all.size += match inner {
                    Secret(_) => 0,
                    Opt(_) => 8,
                    _ => 16,
                };
                inner = t;
            }
            if let Struct(j) = inner {
                all.size = all.size.saturating_add(self.fact(*j).size);
            }
            all.size = all.size.saturating_add(8);
            all.counted |= self.counted(&f.1);
            all.wipes |= self.wipes(&f.1);
        }
        self.facts[i] = Some(all);
        all
    }

    fn contains_itself(&self, t: &Ty, path: &mut Vec<usize>) -> bool {
        match t {
            Opt(t) | Res(t) | Secret(t) => self.contains_itself(t, path),
            Struct(i) => {
                if path.contains(i) {
                    return path[0] == *i;
                }
                path.push(*i);
                let r = self.structs[*i].fields.iter().any(|f| self.contains_itself(&f.1, path));
                if path.len() > 1 && !r {
                    // Leave it on the path: already explored, and it cannot reach the start.
                    return false;
                }
                r
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------ types

    fn ty_or_bad(&mut self, t: &TyEx) -> Ty {
        self.ty(t).unwrap_or_else(|e| {
            self.report(e.pos, e.msg);
            Bad
        })
    }

    fn result_ty(&mut self, t: &Option<TyEx>) -> Ty {
        match t {
            None => Void,
            Some(TyEx::Name(None, n, _)) if n == "void" => Void,
            Some(t) => self.ty_or_bad(t),
        }
    }

    fn ty(&mut self, t: &TyEx) -> R<Ty> {
        Ok(match t {
            TyEx::Name(None, n, _) if self.given.iter().any(|g| g.0 == *n) => {
                self.given.iter().find(|g| g.0 == *n).unwrap().1.clone()
            }
            TyEx::Name(_, n, pos) => match self.plain_ty(t)? {
                Struct(i) if !self.structs[i].args.is_empty() => {
                    return fail(*pos, format!("`{}` is generic, so say what for, like `{0}<{}>`", n, vec!["int"; self.structs[i].args.len()].join(", ")))
                }
                t => t,
            },
            TyEx::Of(t, args) => {
                let (n, pos) = if let TyEx::Name(_, n, pos) = &**t { (n, *pos) } else { unreachable!("the parser only puts a name here") };
                let i = match if self.given.iter().any(|g| g.0 == *n) { Bad } else { self.plain_ty(t)? } {
                    Struct(i) if !self.structs[i].args.is_empty() => i,
                    _ => return fail(pos, format!("`{}` is not a generic struct, so it takes no types", n)),
                };
                if args.len() != self.structs[i].args.len() {
                    return fail(pos, format!("`{}` takes {} type(s), found {}", n, self.structs[i].args.len(), args.len()));
                }
                let args = args.iter().map(|t| self.ty(t)).collect::<R<Vec<_>>>()?;
                // Finds nothing in structs whose fields are not known yet, so those are looked at again.
                args.iter().zip(self.type_args(i)).try_for_each(|(t, own)| self.plain_type(n, &own.0, t, pos))?;
                let made = self.kind_for(i, args);
                match &mut self.asked {
                    Some(all) => all.push((pos, made)),
                    None => self.settle(),
                }
                Struct(made)
            }
            TyEx::Secret(t, pos) => match self.ty(t)? {
                Ty::Cap(_) => return fail(*pos, "a capability cannot be secret"),
                Func(..) => return fail(*pos, "a function cannot be secret"),
                t if self.generic(&t) => return fail(*pos, format!("`{}` cannot be secret, as its type parameter is never a secret", self.show(&t))),
                t => sec(t),
            },
            TyEx::Func(params, ret, pos) => {
                let params = params.iter().map(|t| self.ty(t)).collect::<R<Vec<_>>>()?;
                let ret = match ret.as_deref() {
                    None => Void,
                    Some(TyEx::Name(None, n, _)) if n == "void" => Void,
                    Some(t) => self.ty(t)?,
                };
                if params.iter().chain([&ret]).any(|t| matches!(t, Ty::Cap(_))) {
                    return fail(*pos, "a function value cannot take or give a capability; call such a function by name, so that `sotto audit` shows it");
                }
                Func(params, Box::new(ret))
            }
            TyEx::Arr(t) => Arr(Box::new(self.ty(t)?)),
            TyEx::Map(k, v, pos) => match self.ty(k)? {
                k @ (Int | Str) => Map(Box::new(k), Box::new(self.ty(v)?)),
                Secret(_) => return fail(*pos, "a map key cannot be secret"),
                _ => return fail(*pos, "a map key must be `int` or `str`"),
            },
            TyEx::Opt(t) => Opt(Box::new(self.ty(t)?)),
            TyEx::Res(t) => match &**t {
                TyEx::Name(None, n, _) if n == "void" => Res(Box::new(Void)),
                t => Res(Box::new(self.ty(t)?)),
            },
        })
    }

    /// The type with this name. For a generic struct, the one in the source.
    fn plain_ty(&self, t: &TyEx) -> R<Ty> {
        Ok(match t {
            TyEx::Name(None, n, pos) => match &n[..] {
                "int" => Int,
                "float" => Float,
                "bool" => Bool,
                "str" => Str,
                "void" => return fail(*pos, "`void` can only be a return type or `void!`"),
                _ => {
                    if let Some(c) = CAPS.iter().find(|c| format!("{:?}", c) == *n) {
                        return Ok(Ty::Cap(*c));
                    }
                    let hint = match &n[..] {
                        "string" | "String" | "bytes" => "; use `str`".to_string(),
                        "i64" | "i32" | "u64" | "u32" | "u8" | "usize" | "integer" | "Int" | "number" | "byte" => "; use `int`".to_string(),
                        "f64" | "f32" | "double" | "Float" => "; use `float`".to_string(),
                        "boolean" | "Bool" => "; use `bool`".to_string(),
                        "Option" | "Optional" => "; an optional is written `T?`".to_string(),
                        "Result" => "; a result is written `T!`".to_string(),
                        "Vec" | "List" | "Array" | "list" => "; an array is written `[T]`".to_string(),
                        "Map" | "HashMap" | "Dict" | "dict" | "map" => "; a map is written `[K: V]`".to_string(),
                        _ => closest(n, self.names[self.module].keys().map(|s| &s[..]).chain(TYPE_NAMES.iter().copied())),
                    };
                    let known = if self.names[self.module].contains_key(n) { None } else { self.everywhere(n) };
                    return self.named(known.unwrap_or(self.module), n, *pos, hint);
                }
            },
            TyEx::Name(Some(a), n, pos) => match self.mods[self.module].uses.get(a) {
                Some(m) => return self.named(*m, n, *pos, String::new()),
                None => return fail(*pos, format!("unknown module `{}`", a)),
            },
            _ => unreachable!("only for names"),
        })
    }

    fn builtin_module(&self, file: &str) -> Option<usize> {
        self.mods.iter().position(|m| m.builtin && m.file == file)
    }
    fn everywhere(&self, n: &str) -> Option<usize> {
        EVERYWHERE.iter().find(|e| e.0 == n).and_then(|e| self.builtin_module(e.1))
    }

    /// Reports a name of another module that is private there.
    fn visible(&self, m: usize, n: &str, pos: Pos) -> R<()> {
        if m != self.module && self.private.contains(&(m, n.to_string())) {
            return fail(pos, format!("`{}` is private to `{}`", n, self.mods[m].file));
        }
        Ok(())
    }
    /// The names that another module can use.
    fn public(&self, m: usize) -> impl Iterator<Item = &str> {
        self.names[m].keys().filter(move |n| !self.private.contains(&(m, n.to_string()))).map(|n| &n[..])
    }

    fn named(&self, m: usize, n: &str, pos: Pos, hint: String) -> R<Ty> {
        self.visible(m, n, pos)?;
        match self.names[m].get(n) {
            Some(Sym::Struct(i)) => Ok(Struct(*i)),
            Some(Sym::Enum(i)) => Ok(Enum(*i)),
            Some(Sym::Interface(_)) => fail(pos, format!("`{}` is an interface, not a type; take any type that fits it with `fn f<T: {0}>(x: T)`. For different types in one list, use an enum", n)),
            _ => fail(pos, format!("unknown type `{}`{}", n, hint)),
        }
    }

    fn show(&self, t: &Ty) -> String {
        match t {
            Int => "int".into(),
            Float => "float".into(),
            Bool => "bool".into(),
            Str => "str".into(),
            Void => "void".into(),
            Secret(t) if matches!(**t, Opt(_) | Res(_)) => format!("secret ({})", self.show(t)),
            Secret(t) => format!("secret {}", self.show(t)),
            Arr(t) => format!("[{}]", self.show(t)),
            Map(k, v) => format!("[{}: {}]", self.show(k), self.show(v)),
            Opt(t) if matches!(**t, Func(..)) => format!("({})?", self.show(t)),
            Res(t) if matches!(**t, Func(..)) => format!("({})!", self.show(t)),
            Opt(t) => self.show(t) + "?",
            Res(t) => self.show(t) + "!",
            Func(params, ret) => {
                let params: Vec<_> = params.iter().map(|t| self.show(t)).collect();
                let ret = if **ret == Void { String::new() } else { format!(" -> {}", self.show(ret)) };
                format!("fn({}){}", params.join(", "), ret)
            }
            Struct(i) => self.structs[*i].label.clone(),
            Enum(i) => self.enums[*i].name.clone(),
            Ty::Cap(c) => format!("{:?}", c),
            Bad => "?".into(),
        }
    }

    /// Unique C identifier for a type. Prefix coded, so two types never collide.
    fn id(&self, t: &Ty) -> String {
        match t {
            Int => "i".into(),
            Float => "f".into(),
            Bool => "b".into(),
            Str => "s".into(),
            Void => "v".into(),
            Secret(t) => self.id(t),
            Arr(t) => "A".to_string() + &self.id(t),
            Map(k, v) => format!("M{}{}", self.id(k), self.id(v)),
            Opt(t) => "O".to_string() + &self.id(t),
            Res(t) => "R".to_string() + &self.id(t),
            Struct(i) => format!("T{}_", i),
            Enum(i) => format!("E{}_", i),
            Ty::Cap(Cap::Files) => "F".into(),
            Ty::Cap(Cap::Net) => "N".into(),
            Ty::Cap(Cap::Run) => "P".into(),
            Ty::Cap(Cap::Env) => "V".into(),
            Ty::Cap(c) => format!("c{}", *c as u8),
            // Other types leave out what is secret, as C does not see it. Here it tells two types apart.
            Func(..) => format!("L{:?}", t).chars().map(|c| if c.is_ascii_alphanumeric() { c.to_string() } else { format!("_{:x}", c as u32) }).collect(),
            Bad => unreachable!("bad type survived checking"),
        }
    }

    fn simple_enum(&self, i: usize) -> bool {
        self.enums[i].variants.iter().all(|v| v.1.is_empty())
    }

    fn ctype(&mut self, t: &Ty) -> String {
        self.need(t);
        match t {
            Int => "i64".into(),
            Float => "double".into(),
            Bool => "bool".into(),
            Str => "Str *".into(),
            Void => "void".into(),
            Secret(t) => self.ctype(t),
            Enum(i) if self.simple_enum(*i) => "i64".into(),
            Arr(_) | Map(..) | Enum(_) => format!("struct {} *", self.id(t)),
            Opt(_) | Res(_) | Struct(_) => format!("struct {}", self.id(t)),
            Ty::Cap(Cap::Files) => "Files *".into(),
            Ty::Cap(Cap::Net) => "Net *".into(),
            Ty::Cap(Cap::Run) => "Run *".into(),
            Ty::Cap(Cap::Env) => "Env *".into(),
            Ty::Cap(_) => "char".into(),
            Func(..) => self.id(t),
            Bad => "int".into(),
        }
    }

    /// Records a type, after every type it holds by value.
    fn need(&mut self, t: &Ty) {
        if self.seen.contains(t) {
            return;
        }
        let erased = erase(t);
        if erased != *t {
            self.seen.insert(t.clone());
            self.has_secrets = true;
            self.wipe_all(t);
            return self.need(&erased);
        }
        match t {
            Opt(x) | Res(x) => self.need(x),
            Struct(i) => {
                for f in self.structs[*i].fields.clone() {
                    self.need(&f.1);
                }
            }
            _ => {}
        }
        if !self.seen.insert(t.clone()) {
            return;
        }
        self.types.push(t.clone());
        match t {
            Arr(x) => self.need(x),
            Func(params, ret) => params.iter().chain([&**ret]).for_each(|t| self.need(t)),
            Map(k, v) => {
                self.need(k);
                self.need(v);
            }
            Enum(i) => {
                for v in self.enums[*i].variants.clone() {
                    for t in &v.1 {
                        self.need(t);
                    }
                }
            }
            _ => {}
        }
    }

    /// Has the memory wiped of everything in a value that is secret by its type, or by the type of what holds it.
    fn wipe_all(&mut self, t: &Ty) {
        let (mut left, mut seen) = (vec![(t.clone(), false)], HashSet::new());
        while let Some((t, hidden)) = left.pop() {
            if !seen.insert((t.clone(), hidden)) {
                continue;
            }
            let inside: Vec<Ty> = match &t {
                Secret(t) => {
                    left.push(((**t).clone(), true));
                    continue;
                }
                Arr(t) | Opt(t) | Res(t) => vec![(**t).clone()],
                Map(k, v) => vec![(**k).clone(), (**v).clone()],
                Struct(i) => self.structs[*i].fields.iter().map(|f| f.1.clone()).collect(),
                Enum(i) => self.enums[*i].variants.iter().flat_map(|v| v.1.iter().cloned()).collect(),
                _ => vec![],
            };
            if matches!(t, Arr(_) | Map(..) | Enum(_)) && (hidden || inside.iter().any(|t| self.wipes(t))) {
                self.wiped.insert(erase(&t));
            }
            left.extend(inside.into_iter().map(|t| (t, hidden)));
        }
    }

    fn counted(&self, t: &Ty) -> bool {
        match t {
            Str | Arr(_) | Map(..) | Res(_) | Ty::Cap(Cap::Files | Cap::Net | Cap::Run | Cap::Env) => true,
            Enum(i) => !self.simple_enum(*i),
            Secret(t) | Opt(t) => self.counted(t),
            Struct(i) => self.facts[*i].map_or(false, |f| f.counted),
            _ => false,
        }
    }

    /// Whether a value holds secret bits inline, so its memory must be wiped.
    fn wipes(&self, t: &Ty) -> bool {
        match t {
            Secret(t) => **t != Str,
            Opt(t) | Res(t) => self.wipes(t),
            Struct(i) => self.facts[*i].map_or(false, |f| f.wipes),
            _ => false,
        }
    }

    fn retain(&self, t: &Ty, c: &str) -> String {
        if self.counted(t) {
            format!("ret_{}({})", self.id(t), c)
        } else {
            c.to_string()
        }
    }
    fn release(&self, t: &Ty, c: &str) -> String {
        if self.counted(t) {
            format!("rel_{}({});", self.id(t), c)
        } else {
            String::new()
        }
    }

    fn type_defs(&mut self) -> String {
        let types = self.types.clone();
        let mut out = String::new();
        let mut fns = String::new();
        for t in &types {
            if matches!(t, Arr(_) | Map(..) | Enum(_) | Opt(_) | Res(_) | Struct(_)) {
                writeln!(out, "struct {};", self.id(t)).unwrap();
            }
        }
        // A function type inside another one is shorter, so this puts it first.
        let mut funcs: Vec<_> = types.iter().filter(|t| matches!(t, Func(..))).collect();
        funcs.sort_by_key(|t| format!("{:?}", t).len());
        for t in funcs {
            if let Func(params, ret) = t {
                let params: String = params.iter().map(|p| format!(", {}", self.ctype(p))).collect();
                writeln!(out, "typedef {} (*{})(const Frame *{});", self.ctype(ret), self.id(t), params).unwrap();
            }
        }
        // Structs held by value come first; `need` has already put them in order.
        for t in &types {
            let id = self.id(t);
            match t {
                Opt(x) => writeln!(out, "struct {} {{ bool has; {} v; }};", id, self.ctype(x)).unwrap(),
                Res(x) if **x == Void => writeln!(out, "struct {} {{ Str *err; i64 kind; }};", id).unwrap(),
                Res(x) => writeln!(out, "struct {} {{ Str *err; i64 kind; {} v; }};", id, self.ctype(x)).unwrap(),
                Struct(i) => {
                    let fields = self.structs[*i].fields.clone();
                    let mut s = String::new();
                    for (n, f) in fields.iter().enumerate() {
                        write!(s, "{} f{}; ", self.ctype(&f.1), n).unwrap();
                    }
                    writeln!(out, "struct {} {{ {}{} }};", id, s, if s.is_empty() { "char none;" } else { "" }).unwrap()
                }
                _ => {}
            }
        }
        for t in &types {
            if self.counted(t) && !matches!(t, Str | Ty::Cap(_)) && *t != Arr(Box::new(Str)) {
                let (id, c) = (self.id(t), self.ctype(t));
                writeln!(out, "static inline {} ret_{}({} x);\nstatic inline void rel_{}({} x);", c, id, c, id, c).unwrap();
                let (keep, drop) = match t {
                    Opt(x) => (format!("if (x.has) {};", self.retain(x, "x.v")), format!("if (x.has) {{ {} }}", self.release(x, "x.v"))),
                    Res(x) => (
                        format!("if (x.err) ret_s(x.err); else {{ {}; }}", if **x == Void { "".into() } else { self.retain(x, "x.v") }),
                        format!("if (x.err) rel_s(x.err); else {{ {} }}", self.release(x, "x.v")),
                    ),
                    Struct(i) => {
                        let (mut k, mut d) = (String::new(), String::new());
                        for (n, f) in self.structs[*i].fields.iter().enumerate() {
                            if self.counted(&f.1) {
                                write!(k, "{}; ", self.retain(&f.1, &format!("x.f{}", n))).unwrap();
                                write!(d, "{} ", self.release(&f.1, &format!("x.f{}", n))).unwrap();
                            }
                        }
                        (k, d)
                    }
                    _ => ("x->rc++;".into(), "if (--x->rc == 0) obj_free(x);".into()),
                };
                writeln!(fns, "static inline {} ret_{}({} x) {{ {} return x; }}", c, id, c, keep).unwrap();
                writeln!(fns, "static inline void rel_{}({} x) {{ {} }}", id, c, drop).unwrap();
            }
        }
        for t in &types {
            let id = self.id(t);
            let wiped = self.wiped.contains(t);
            match t {
                Arr(x) if **x != Str => {
                    let s = include_str!("array.c")
                        .replace("$RELEASE", &self.release(x, "a->d[i]"))
                        .replace("$RETAIN_V", &self.retain(x, "v"))
                        .replace("$RETAIN", &self.retain(x, "a->d[i]"))
                        .replace("$FIN", if self.counted(x) || wiped || self.wipes(x) { "$N_fin" } else { "0" })
                        .replace("$WIPE", if wiped || self.wipes(x) { "1" } else { "0" })
                        .replace("$N", &id)
                        .replace("$T", &self.ctype(x));
                    out += &s;
                }
                Map(k, v) => {
                    let s = include_str!("map.c")
                        .replace("$RELEASE_K", &self.release(k, "m->e[i].k"))
                        .replace("$RELEASE_V", &self.release(v, "m->e[i].v"))
                        .replace("$RETAIN_K", &self.retain(k, "m->e[i].k"))
                        .replace("$RETAIN_V", &self.retain(v, "m->e[i].v"))
                        .replace("$DROP_K", &self.release(k, "k"))
                        .replace("$HASH", if **k == Int { "hash_int" } else { "hash_str" })
                        .replace("$SAME", if **k == Int { "same_int" } else { "str_eq" })
                        .replace("$WIPE", if wiped || self.wipes(v) { "1" } else { "0" })
                        .replace("$N", &id)
                        .replace("$K", &self.ctype(k))
                        .replace("$V", &self.ctype(v));
                    out += &s;
                }
                Enum(i) if !self.simple_enum(*i) => {
                    let variants = self.enums[*i].variants.clone();
                    let (mut u, mut fin, mut units) = (String::new(), String::new(), String::new());
                    let mut wipe = wiped;
                    for (n, (_, ts)) in variants.iter().enumerate() {
                        write!(units, "{{IMMORTAL, 0, {}}}, ", n).unwrap();
                        if ts.is_empty() {
                            continue;
                        }
                        write!(u, "struct {{ ").unwrap();
                        write!(fin, "if (e->tag == {}) {{ ", n).unwrap();
                        for (j, t) in ts.iter().enumerate() {
                            write!(u, "{} a{}; ", self.ctype(t), j).unwrap();
                            fin += &self.release(t, &format!("e->v{}.a{}", n, j));
                            wipe |= self.wipes(t);
                        }
                        write!(u, "}} v{}; ", n).unwrap();
                        fin += "}\n  ";
                    }
                    if wipe {
                        fin += "wipe(&e->tag, sizeof *e - offsetof(struct $N, tag));";
                    }
                    let s = "struct $N { i64 rc; void (*fin)(void *); i64 tag; union { $U}; };\n\
                             static struct $N $N_unit[] = { $UNITS};\n\
                             static void $N_fin(void *p) {\n  struct $N *e = p;\n  $BODY\n}\n\
                             static inline struct $N *$N_new(i64 tag) {\n  struct $N *e = obj_alloc(sizeof *e);\n  \
                             e->rc = 1; e->fin = $N_fin; e->tag = tag;\n  return e;\n}\n";
                    out += &s.replace("$BODY", &fin).replace("$UNITS", &units).replace("$U", &u).replace("$N", &id);
                }
                _ => {}
            }
        }
        // Array, map and enum bodies are complete here, which the release functions need.
        out + &fns + &self.equal_defs() + &self.show_defs() + &self.make_defs()
    }

    /// Every type in a value of type `t`, itself included.
    fn parts(&self, t: &Ty) -> Vec<Ty> {
        let (mut left, mut seen, mut out) = (vec![t.clone()], HashSet::new(), vec![]);
        while let Some(t) = left.pop() {
            if seen.insert(t.clone()) {
                match &t {
                    Arr(t) | Opt(t) | Res(t) | Secret(t) => left.push((**t).clone()),
                    Map(k, v) => left.extend([(**k).clone(), (**v).clone()]),
                    Struct(i) => left.extend(self.structs[*i].fields.iter().map(|f| f.1.clone())),
                    Enum(i) => left.extend(self.enums[*i].variants.iter().flat_map(|v| v.1.iter().cloned())),
                    _ => {}
                }
                out.push(t);
            }
        }
        out
    }
    /// How deep the smallest value of each enum and struct in `t` is. One without an entry has no value that ends.
    fn depths(&self, t: &Ty) -> HashMap<Ty, usize> {
        let (parts, mut out) = (self.parts(t), HashMap::new());
        loop {
            let before = out.len();
            for t in &parts {
                let deepest = |ts: &mut dyn Iterator<Item = &Ty>| ts.map(|t| if let Struct(_) | Enum(_) = t { out.get(t).copied() } else { Some(0) }).try_fold(0, |a, d| Some(d?.max(a)));
                let found = match t {
                    _ if out.contains_key(t) => None,
                    Struct(i) => deepest(&mut self.structs[*i].fields.iter().map(|f| &f.1)),
                    Enum(i) => self.enums[*i].variants.iter().filter_map(|v| deepest(&mut v.1.iter())).min(),
                    _ => None,
                };
                if let Some(d) = found {
                    out.insert(t.clone(), d + 1);
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }
    /// Why a test in `module` cannot be given values of type `t`.
    fn can_make(&self, t: &Ty, module: usize) -> Result<(), String> {
        if !self.comparable(t, &mut vec![]) {
            return Err(format!("a test cannot try values of `{}`; it can be any type that `==` compares, so nothing with a secret, a result, a function or a capability inside", self.show(t)));
        }
        let depths = self.depths(t);
        for p in self.parts(t) {
            if let Struct(i) = p {
                if self.structs[i].module != module && !self.structs[i].private.is_empty() {
                    return Err(format!("`{}` has a private field, so only a test in its own module can try values of it; take what its functions need, and make one with them", self.show(&p)));
                }
            }
            if matches!(p, Struct(_) | Enum(_)) && !depths.contains_key(&p) {
                return Err(format!("no value of `{}` ever ends: each one holds another", self.show(&p)));
            }
        }
        Ok(())
    }
    /// C text that makes a value for a test. `depth` counts what it is inside of.
    fn making(&mut self, t: &Ty, depth: &str) -> String {
        match t {
            Int => "make_int()".into(),
            Float => "make_float()".into(),
            Bool => "make_below(2)".into(),
            Str => "make_str()".into(),
            Enum(i) if self.simple_enum(*i) => format!("make_below({})", self.enums[*i].variants.len()),
            _ => {
                if !self.makes.contains(t) {
                    self.makes.push(t.clone());
                }
                format!("make_{}({})", self.id(t), depth)
            }
        }
    }
    fn make_defs(&mut self) -> String {
        let (mut protos, mut out) = (String::new(), String::new());
        let mut n = 0;
        while let Some(t) = self.makes.get(n).cloned() {
            n += 1;
            let (id, c) = (self.id(&t), self.ctype(&t));
            // One statement for each part, as C does not say which argument or field it works out first.
            let body = match &t {
                Arr(x) => format!("{} x = {}_new(0); for (i64 n = make_len(depth); n > 0; n--) x = {1}_push(x, {});", c, id, self.making(x, "depth + 1")),
                Map(k, v) => format!(
                    "{} x = {}_new(); for (i64 n = make_len(depth); n > 0; n--) {{ {} k = {}; {} v = {}; x = {1}_set(x, k, v); }}",
                    c, id, self.ctype(k), self.making(k, "depth + 1"), self.ctype(v), self.making(v, "depth + 1")
                ),
                Opt(v) => format!("{} x = {{ 0 }}; if (!make_ends(depth) && make_below(4)) {{ x.has = 1; x.v = {}; }}", c, self.making(v, "depth + 1")),
                Struct(i) => {
                    let mut s = format!("{} x = {{ 0 }};", c);
                    for (j, f) in self.structs[*i].fields.clone().iter().enumerate() {
                        write!(s, " x.f{} = {};", j, self.making(&f.1, "depth")).unwrap();
                    }
                    s
                }
                Enum(i) => {
                    let (depths, variants) = (self.depths(&t), self.enums[*i].variants.clone());
                    let depth = |v: &(String, Vec<Ty>)| v.1.iter().map(|t| if let Struct(_) | Enum(_) = t { depths.get(t).copied().unwrap_or(usize::MAX) } else { 0 }).max();
                    let least = (0..variants.len()).min_by_key(|n| depth(&variants[*n])).unwrap_or(0);
                    let mut s = format!("{} x = 0; i64 tag = make_ends(depth) ? {} : make_below({});", c, least, variants.len());
                    for (j, (_, ts)) in variants.iter().enumerate() {
                        if ts.is_empty() {
                            write!(s, "\n  if (tag == {}) x = &{}_unit[{0}];", j, id).unwrap();
                            continue;
                        }
                        write!(s, "\n  if (tag == {}) {{ x = {}_new({0});", j, id).unwrap();
                        for (k, t) in ts.iter().enumerate() {
                            write!(s, " x->v{}.a{} = {};", j, k, self.making(t, "depth + 1")).unwrap();
                        }
                        s += " }";
                    }
                    s
                }
                _ => unreachable!("checked by `can_make`"),
            };
            let head = format!("static {} make_{}(i64 depth)", c, id);
            writeln!(protos, "{};", head).unwrap();
            writeln!(out, "{} {{\n  {}\n  return x;\n}}", head, body).unwrap();
        }
        protos + &out
    }

    /// C text that adds the text form of a value to the string `out`.
    fn shown(&mut self, t: &Ty, x: &str) -> String {
        match t {
            Int => format!("out = say(out, str_int({}));", x),
            Float => format!("out = say(out, str_float({}));", x),
            Bool => format!("out = say(out, str_bool({}));", x),
            Str => format!("out = say_quoted(out, {});", x),
            _ => {
                if !self.shows.contains(t) {
                    self.shows.push(t.clone());
                }
                format!("out = show_{}(out, {});", self.id(t), x)
            }
        }
    }
    fn show_defs(&mut self) -> String {
        let (mut protos, mut out) = (String::new(), String::new());
        let word = |s: &str| format!("out = say(out, str_new({}, {}));", c_string(s.as_bytes()), s.len());
        let mut n = 0;
        while let Some(t) = self.shows.get(n).cloned() {
            n += 1;
            let body = match &t {
                Arr(x) => format!(
                    "{} for (i64 i = 0; i < x->len && !said_enough(out); i++) {{ if (i) {} {} }} {}",
                    word("["), word(", "), self.shown(x, "x->d[i]"), word("]")
                ),
                Map(k, v) => {
                    let (k, v) = (self.shown(k, "x->e[i].k"), self.shown(v, "x->e[i].v"));
                    format!(
                        "{} bool any = 0; for (i64 i = 0; i < x->used && !said_enough(out); i++) if (x->e[i].live) {{ if (any) {} any = 1; {} {} {} }} if (!any) {} {}",
                        word("["), word(", "), k, word(": "), v, word(":"), word("]")
                    )
                }
                Opt(v) => format!("if (!x.has) {} else {{ {} {} {} }}", word("none"), word("some("), self.shown(v, "x.v"), word(")")),
                Struct(i) => {
                    let mut s = word(&format!("{}(", self.structs[*i].name));
                    for (j, (name, t)) in self.structs[*i].fields.clone().iter().enumerate() {
                        s += &word(&format!("{}{}: ", if j > 0 { ", " } else { "" }, name));
                        s += &self.shown(t, &format!("x.f{}", j));
                    }
                    s + &word(")")
                }
                Enum(i) => {
                    let simple = self.simple_enum(*i);
                    let mut s = String::new();
                    for (j, (name, ts)) in self.enums[*i].variants.clone().iter().enumerate() {
                        write!(s, "if ({} == {}) {{ {}", if simple { "x" } else { "x->tag" }, j, word(&format!("{}.{}", self.enums[*i].name, name))).unwrap();
                        for (k, t) in ts.iter().enumerate() {
                            s += &word(if k == 0 { "(" } else { ", " });
                            s += &self.shown(t, &format!("x->v{}.a{}", j, k));
                        }
                        if !ts.is_empty() {
                            s += &word(")");
                        }
                        s += " }\n  ";
                    }
                    s
                }
                _ => unreachable!("not a comparable type"),
            };
            let head = format!("static Str *show_{}(Str *out, {} x)", self.id(&t), self.ctype(&t));
            writeln!(protos, "{};", head).unwrap();
            writeln!(out, "{} {{\n  if (said_enough(out)) return out;\n  {}\n  return out;\n}}", head, body).unwrap();
        }
        protos + &out
    }

    /// Whether `==` works: no secret, capability or `void` anywhere inside.
    fn comparable(&self, t: &Ty, seen: &mut Vec<Ty>) -> bool {
        if seen.contains(t) {
            return true;
        }
        seen.push(t.clone());
        match t {
            Int | Float | Bool | Str => true,
            Arr(t) | Opt(t) => self.comparable(t, seen),
            Map(_, v) => self.comparable(v, seen),
            Struct(i) => self.structs[*i].fields.iter().all(|f| self.comparable(&f.1, seen)),
            Enum(i) => self.enums[*i].variants.iter().all(|v| v.1.iter().all(|t| self.comparable(t, seen))),
            _ => false,
        }
    }

    /// C text comparing two values of a comparable type.
    fn equals(&mut self, t: &Ty, a: &str, b: &str) -> String {
        match t {
            Int | Float | Bool => format!("({} == {})", a, b),
            Enum(i) if self.simple_enum(*i) => format!("({} == {})", a, b),
            Str => format!("str_eq({}, {})", a, b),
            _ => {
                if !self.equal.contains(t) {
                    self.equal.push(t.clone());
                }
                format!("eq_{}({}, {})", self.id(t), a, b)
            }
        }
    }

    fn equal_defs(&mut self) -> String {
        let (mut protos, mut out) = (String::new(), String::new());
        let mut n = 0;
        // Each body can ask for more types.
        while let Some(t) = self.equal.get(n).cloned() {
            n += 1;
            let body = match &t {
                Arr(x) => {
                    let same = self.equals(x, "a->d[i]", "b->d[i]");
                    format!("if (a->len != b->len) return 0;\n  for (i64 i = 0; i < a->len; i++) if (!{}) return 0;\n  return 1;", same)
                }
                Map(_, v) => {
                    let (id, vc) = (self.id(&t), self.ctype(v));
                    let same = self.equals(v, "a->e[i].v", "*p");
                    format!(
                        "if (a->len != b->len) return 0;\n  for (i64 i = 0; i < a->used; i++) if (a->e[i].live) {{\n    \
                         {} *p = {}_get(b, a->e[i].k);\n    if (!p || !{}) return 0;\n  }}\n  return 1;",
                        vc, id, same
                    )
                }
                Opt(x) => format!("return a.has == b.has && (!a.has || {});", self.equals(x, "a.v", "b.v")),
                Struct(i) => {
                    let mut s = "return 1".to_string();
                    for (j, f) in self.structs[*i].fields.clone().iter().enumerate() {
                        s += " && ";
                        s += &self.equals(&f.1, &format!("a.f{}", j), &format!("b.f{}", j));
                    }
                    s + ";"
                }
                Enum(i) => {
                    let mut s = "if (a->tag != b->tag) return 0;\n".to_string();
                    for (j, v) in self.enums[*i].variants.clone().iter().enumerate() {
                        for (k, t) in v.1.iter().enumerate() {
                            let same = self.equals(t, &format!("a->v{}.a{}", j, k), &format!("b->v{}.a{}", j, k));
                            writeln!(s, "  if (a->tag == {} && !{}) return 0;", j, same).unwrap();
                        }
                    }
                    s + "  return 1;"
                }
                _ => unreachable!("not a comparable type"),
            };
            let head = format!("static bool eq_{}({1} a, {1} b)", self.id(&t), self.ctype(&t));
            writeln!(protos, "{};", head).unwrap();
            writeln!(out, "{} {{\n  {}\n}}", head, body).unwrap();
        }
        protos + &out
    }

    // ------------------------------------------------------------ emitting

    fn put(&mut self, s: impl AsRef<str>) {
        self.body.push_str(s.as_ref());
        self.body.push('\n');
    }
    fn fresh(&mut self) -> String {
        self.count += 1;
        format!("t{}", self.count)
    }
    fn temp(&mut self, t: &Ty, value: &str) -> String {
        let n = self.fresh();
        let c = self.ctype(t);
        self.put(format!("{} {} = {};", c, n, value));
        n
    }
    /// A new value held in a temporary of the current scope.
    fn made(&mut self, t: Ty, value: &str) -> Op {
        let c = self.temp(&t, value);
        self.held(t, c)
    }
    fn held(&mut self, ty: Ty, c: String) -> Op {
        let owned = self.counted(&ty);
        if owned {
            self.scopes.last_mut().unwrap().owned.push((c.clone(), ty.clone()));
        }
        Op { c, ty, owned, stable: true, v: None }
    }
    fn own(&mut self, op: Op) -> Op {
        if op.owned || !self.counted(&op.ty) {
            return op;
        }
        let r = self.retain(&op.ty, &op.c);
        let v = op.v;
        let new = Op { v, ..self.made(op.ty, &r) };
        self.same_via(&op.c, &new.c);
        new
    }
    /// Moves an owned value out, so that no scope releases it. Returns its C text.
    fn take(&mut self, op: &Op) -> String {
        if op.owned {
            for s in self.scopes.iter_mut().rev() {
                if let Some(i) = s.owned.iter().rposition(|o| o.0 == op.c) {
                    s.owned.remove(i);
                    break;
                }
            }
        }
        op.c.clone()
    }
    fn give(&mut self, op: Op) -> String {
        let op = self.own(op);
        self.take(&op)
    }
    fn drops(&mut self, from: usize, skip: Option<&str>) {
        let mut s = String::new();
        for scope in self.scopes[from..].iter().rev() {
            for (c, t) in scope.owned.iter().rev() {
                if skip != Some(c) {
                    s += &self.release(t, c);
                }
            }
        }
        if !s.is_empty() {
            self.put(s);
        }
    }
    fn open(&mut self) {
        self.put("{");
        self.scopes.push(Scope::default());
    }
    fn close(&mut self, ended: bool) -> Scope {
        if !ended {
            self.drops(self.scopes.len() - 1, None);
        }
        self.put("}");
        self.scopes.pop().unwrap()
    }
    fn at(&self, pos: Pos) -> String {
        c_string(format!("{}:{}:{}", self.mods[pos.file].file, pos.line, pos.col).as_bytes())
    }
    /// What a function is given to tell how the program got there.
    fn frame(&self, name: &str, pos: Pos) -> String {
        let call = format!("`{}`, called from {}:{}:{}", name, self.mods[pos.file].file, pos.line, pos.col);
        format!("(me.call = {}, &me)", c_string(call.as_bytes()))
    }
    fn trap_if(&mut self, cond: &str, pos: Pos, why: &str) {
        let at = self.at(pos);
        self.put(format!("if (UNLIKELY({})) trap_at(me.up, {}, {});", cond, at, c_string(why.as_bytes())));
    }

    // ------------------------------------------------------------ what the prover knows

    fn range(t: &Ty) -> Range {
        match t {
            Int => INT,
            Bool => prove::BIT,
            _ => None,
        }
    }
    fn kind(&self, t: &Ty) -> Kind {
        let fields = match t {
            Struct(i) => {
                let all = self.structs[*i].fields.iter().enumerate();
                all.filter(|(_, f)| matches!(f.1, Int | Bool)).map(|(n, f)| (n, Self::range(&f.1))).collect()
            }
            _ => vec![],
        };
        Kind { range: Self::range(t), fields }
    }
    /// That two values are equal. Exact for numbers and what is made of them, otherwise a fact of its own.
    fn equal_values(&mut self, a: &Lin, b: &Lin, t: &Ty) -> Cond {
        match t {
            Int => self.p.eq(a, b),
            Bool => {
                let (x, y) = (self.p.truth(a), self.p.truth(b));
                Cond::Or(vec![Cond::And(vec![x.clone(), y.clone()]), Cond::And(vec![x.not(), y.not()])])
            }
            Struct(i) if self.structs[*i].fields.iter().all(|f| matches!(f.1, Int | Bool | Str)) => {
                let fields: Vec<Ty> = self.structs[*i].fields.iter().map(|f| f.1.clone()).collect();
                let mut all = vec![];
                for (n, t) in fields.iter().enumerate() {
                    let (x, y) = (self.p.field(a, n, Self::range(t)), self.p.field(b, n, Self::range(t)));
                    all.push(self.equal_values(&x, &y, t));
                }
                Cond::And(all)
            }
            Opt(t) if matches!(**t, Int | Bool | Str | Struct(_)) => {
                let (x, y) = (self.p.has(a), self.p.has(b));
                let (x, y) = (self.p.truth(&x), self.p.truth(&y));
                let (p, q) = (self.p.inside(a, Self::range(t)), self.p.inside(b, Self::range(t)));
                let same = self.equal_values(&p, &q, t);
                Cond::Or(vec![Cond::And(vec![x.not(), y.not()]), Cond::And(vec![x, y, same])])
            }
            Arr(i) if matches!(**i, Int | Bool) => {
                let max = self.max_len(t);
                let (m, n) = (self.p.len(a, max), self.p.len(b, max));
                let kind = self.kind(i);
                Cond::And(vec![self.p.eq(&m, &n), self.p.same_items(a, b, n, &kind)])
            }
            Str | Arr(_) => {
                let max = self.max_len(t);
                self.p.same(a, b, Some(max))
            }
            _ => self.p.same(a, b, None),
        }
    }
    /// No address space holds more than 2^56 bytes. Elements of an empty struct take none.
    fn max_len(&mut self, t: &Ty) -> i128 {
        match t {
            Arr(t) => match *bare(t) {
                Struct(i) if self.fact(i).size == 0 => i64::MAX as i128,
                _ => 1 << 56,
            },
            _ => 1 << 56,
        }
    }
    fn val(&mut self, op: &Op) -> Lin {
        match &op.v {
            Some(v) => v.clone(),
            None => self.p.fresh(Self::range(&op.ty)),
        }
    }
    fn len(&mut self, op: &Op) -> Lin {
        let v = self.val(op);
        let max = self.max_len(&op.ty);
        self.p.len(&v, max)
    }
    fn truth(&mut self, op: &Op) -> Cond {
        let v = self.val(op);
        self.p.truth(&v)
    }
    /// Emits a check, unless `goal` is proved. Either way it is true from here on.
    fn check(&mut self, goal: Cond, fails: &str, pos: Pos, why: &str) -> bool {
        if self.trial > 0 {
            self.p.assume(goal);
            return false;
        }
        let proved = self.p.prove(&goal);
        if self.contract > 0 {
            self.safe &= proved;
        } else {
            self.checks.push(Check { pos, what: why.into(), proved });
        }
        if !proved {
            self.trap_if(fails, pos, why);
        } else if self.doubt {
            self.trap_if(fails, pos, &format!("the prover was wrong: {}", why));
        }
        self.p.assume(goal);
        proved
    }
    fn in_range(&mut self, i: &Op, xs: &Op) -> Cond {
        let (i, n) = (self.val(i), self.len(xs));
        Cond::And(vec![self.p.le(&Lin::default(), &i), self.p.lt(&i, &n)])
    }
    fn fits(&mut self, v: &Lin) -> Cond {
        let (lo, hi) = INT.unwrap();
        Cond::And(vec![self.p.le(&Lin::int(lo), v), self.p.le(v, &Lin::int(hi))])
    }

    fn values(&self, depth: usize) -> Vec<Lin> {
        self.scopes[..depth].iter().flat_map(|s| s.vars.iter().map(|v| v.v.clone())).collect()
    }
    fn set_values(&mut self, depth: usize, all: &[Lin]) {
        for (l, v) in self.scopes[..depth].iter_mut().flat_map(|s| s.vars.iter_mut()).zip(all) {
            l.v = v.clone();
        }
    }
    /// What is known on this path since `mark`; the path is over.
    fn state(&mut self, depth: usize, mark: usize) -> State {
        (self.values(depth), self.p.facts.split_off(mark))
    }
    /// Continues from several paths that meet here. None at all means this point is never reached.
    fn join(&mut self, depth: usize, mut paths: Vec<State>) {
        if paths.len() < 2 {
            match paths.pop() {
                Some((values, facts)) => {
                    self.set_values(depth, &values);
                    self.p.facts.extend(facts);
                }
                None => self.p.facts.push(prove::NEVER),
            }
            return;
        }
        let types: Vec<Ty> = self.scopes[..depth].iter().flat_map(|s| s.vars.iter().map(|v| v.ty.clone())).collect();
        let mut merged = paths[0].0.clone();
        let mut ways = vec![vec![]; paths.len()];
        for (i, t) in types.iter().enumerate() {
            if paths.iter().all(|p| p.0[i] == paths[0].0[i]) {
                continue;
            }
            let v = self.p.fresh(Self::range(t));
            for (way, path) in ways.iter_mut().zip(&paths) {
                let old = &path.0[i];
                self.link(&v, old, t, way);
                if let Struct(s) = t {
                    let fields: Vec<Ty> = self.structs[*s].fields.iter().map(|f| f.1.clone()).collect();
                    for (n, t) in fields.iter().enumerate() {
                        let (a, b) = (self.p.field(&v, n, Self::range(t)), self.p.field(old, n, Self::range(t)));
                        self.link(&a, &b, t, way);
                    }
                }
            }
            merged[i] = v;
        }
        if ways.iter().any(|w| !w.is_empty()) {
            for (way, path) in ways.iter_mut().zip(paths) {
                // Older facts are dropped when there are many: knowing less is safe.
                let skip = path.1.len().saturating_sub(48);
                way.extend(path.1.into_iter().skip(skip));
            }
            self.p.assume(Cond::Or(ways.into_iter().map(Cond::And).collect()));
        }
        self.set_values(depth, &merged);
    }

    /// What follows for numbers and lengths when `a` and `b` are the same value.
    fn link(&mut self, a: &Lin, b: &Lin, t: &Ty, out: &mut Vec<Cond>) {
        match t {
            Int | Bool => out.push(self.p.eq(a, b)),
            Str | Arr(_) => {
                let max = self.max_len(t);
                let (m, n) = (self.p.len(a, max), self.p.len(b, max));
                out.push(self.p.eq(&m, &n));
                if let Arr(t) = t {
                    let kind = self.kind(t);
                    if kind.range.is_some() || !kind.fields.is_empty() {
                        out.push(self.p.same_items(a, b, n, &kind));
                    }
                }
            }
            _ => {}
        }
    }

    /// Runs `f` and then forgets everything it generated.
    fn dry<X>(&mut self, f: impl FnOnce(&mut Self) -> X) -> X {
        let (body, errors, uses, checks, facts) =
            (self.body.len(), self.errors.len(), self.uses.len(), self.checks.len(), self.p.facts.clone());
        let passes = self.passes.len();
        let (scopes, decl, unique, old) = (self.scopes.clone(), self.decl.take(), self.unique.clone(), self.needs_old);
        let loops = self.loops.len();
        let x = f(self);
        self.body.truncate(body);
        self.errors.truncate(errors);
        self.uses.truncate(uses);
        self.passes.truncate(passes);
        self.checks.truncate(checks);
        self.loops.truncate(loops);
        self.p.facts = facts;
        self.scopes = scopes;
        self.decl = decl;
        self.unique = unique;
        self.needs_old = old;
        x
    }

    /// Proves a contract or emits a check of it. Either way it is true from here on.
    fn clause(&mut self, e: &E, at: Pos, why: &str) -> R<()> {
        self.contract += 1;
        let r = self.clause_inner(e, at, why);
        self.contract -= 1;
        r
    }
    fn clause_inner(&mut self, e: &E, at: Pos, why: &str) -> R<()> {
        let (goal, proved) = self.meaning(e)?;
        if self.trial == 0 {
            if self.contract == 1 {
                let what = format!("{}, from {}:{}", why, self.mods[e.pos.file].file, e.pos.line);
                self.checks.push(Check { pos: at, what, proved });
            }
            if !proved || self.doubt {
                self.needs_old |= mentions(e, "old");
                self.open();
                let mark = self.p.facts.len();
                let (c, _) = self.condition(e, "a contract")?;
                let doubt = if proved { "the prover was wrong: " } else { "" };
                let why = format!("{}{}, from {}:{}", doubt, why, self.mods[e.pos.file].file, e.pos.line);
                self.trap_if(&format!("!{}", c), at, &why);
                self.p.facts.truncate(mark);
                self.close(false);
            }
        }
        self.p.assume(goal);
        Ok(())
    }
    /// What a contract says, and whether that is proved here. Generates nothing.
    fn meaning(&mut self, e: &E) -> R<(Cond, bool)> {
        self.contract += 1;
        let outer = std::mem::replace(&mut self.safe, true);
        let r = self.dry(|g| {
            let (_, c) = g.condition(e, "a contract")?;
            let proved = g.trial == 0 && g.safe && g.p.prove(&c);
            Ok((c, proved))
        });
        self.safe = outer;
        self.contract -= 1;
        r
    }
    /// Runs `f` where only `vars` can be seen, as a contract of function `fi` sees them.
    fn beside<X>(&mut self, fi: usize, vars: Vec<Local>, f: impl FnOnce(&mut Self) -> X) -> X {
        let module = std::mem::replace(&mut self.module, self.fns[fi].module);
        let scopes = std::mem::replace(&mut self.scopes, vec![Scope { vars, ..Scope::default() }]);
        let old = std::mem::take(&mut self.old);
        let x = f(self);
        self.old = old;
        self.scopes = scopes;
        self.module = module;
        x
    }
    /// The `ensures` of the function being generated, where it returns `result`.
    fn ensure(&mut self, result: Option<Op>, at: Pos) -> R<()> {
        let fi = self.current;
        if self.fns[fi].ensures.is_empty() {
            return Ok(());
        }
        let mut vars = self.scopes[0].vars[..self.shown].to_vec();
        vars.extend(self.old.iter().cloned());
        if let Some(op) = result {
            let v = self.val(&op);
            vars.push(Local { name: "result".into(), c: op.c, ty: op.ty, mutable: false, v });
        }
        for e in self.fns[fi].ensures.clone() {
            self.beside(fi, vars.clone(), |g| g.clause(&e, at, "this return breaks an `ensures`"))?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ loops

    fn slot(&mut self, s: &Slot, index: Option<&Lin>) -> Option<Lin> {
        Some(match s {
            Slot::Fixed(v) => v.clone(),
            Slot::Index => index?.clone(),
            Slot::Local(i, j, f) => {
                let l = &self.scopes[*i].vars[*j];
                let (mut v, mut t) = (l.v.clone(), l.ty.clone());
                if let (Some(f), Struct(s)) = (f, &t) {
                    let ft = self.structs[*s].fields[*f].1.clone();
                    v = self.p.field(&v, *f, Self::range(&ft));
                    t = ft;
                }
                match t {
                    Int => v,
                    Str | Arr(_) => {
                        let max = self.max_len(&t);
                        self.p.len(&v, max)
                    }
                    _ => return None,
                }
            }
        })
    }
    fn guess(&mut self, g: &Guess, index: Option<&Lin>) -> Option<Cond> {
        let (a, b) = (self.slot(&g.0, index)?, self.slot(&g.1, index)?);
        let a = self.p.plus(&a, &Lin::int(g.2));
        Some(self.p.le(&a, &b))
    }
    /// Comparisons between numbers and lengths in a loop that are true when it starts.
    fn guesses(&mut self, changed: &HashSet<String>, seen: &HashSet<String>, index: Option<&Lin>) -> Vec<(Guess, bool)> {
        let (mut moving, mut still) = (vec![], vec![Slot::Fixed(Lin::default())]);
        if index.is_some() {
            moving.push(Slot::Index);
        }
        for i in (0..self.scopes.len()).rev() {
            for j in 0..self.scopes[i].vars.len() {
                let l = &self.scopes[i].vars[j];
                if !seen.contains(&l.name) {
                    continue;
                }
                let is_num = |t: &Ty| matches!(t, Int | Str | Arr(_));
                let out = if changed.contains(&l.name) { &mut moving } else { &mut still };
                match &l.ty {
                    t if is_num(t) => out.push(Slot::Local(i, j, None)),
                    Struct(s) => {
                        let fields = self.structs[*s].fields.iter().enumerate();
                        out.extend(fields.filter(|(_, f)| is_num(&f.1)).map(|(f, _)| Slot::Local(i, j, Some(f))));
                    }
                    _ => {}
                }
            }
        }
        // shortcut: only the nearest few are compared, raise when real programs need more.
        moving.truncate(8);
        still.truncate(8);
        let mut pairs = vec![];
        for a in &moving {
            if let Some(start) = self.slot(a, index) {
                pairs.push((a.clone(), Slot::Fixed(start.clone())));
                pairs.push((Slot::Fixed(start), a.clone()));
            }
            for b in moving.iter().filter(|b| *b != a) {
                pairs.push((a.clone(), b.clone()));
            }
            for b in &still {
                pairs.push((a.clone(), b.clone()));
                pairs.push((b.clone(), a.clone()));
            }
        }
        let mut out = vec![];
        for (a, b) in pairs {
            for gap in [0, 1] {
                let g = (a.clone(), b.clone(), gap);
                match self.guess(&g, index) {
                    Some(c) if self.p.prove(&c) => out.push((g, true)),
                    _ => break,
                }
            }
        }
        out
    }

    /// Generates a loop. `run` writes it once, from a state that stands for the start of any round:
    /// it must call `next_round` where the body ends, and `leave` where the loop does.
    fn looping(
        &mut self,
        all: &[Node],
        index: Option<Index>,
        invariants: &[E],
        run: &dyn Fn(&mut Self, Option<&Lin>) -> R<bool>,
    ) -> R<bool> {
        let depth = self.scopes.len();
        let mut changed = HashSet::new();
        let mut seen = HashSet::new();
        for n in all {
            walk(n, &mut |n| {
                changed.extend(changes(n, &self.changers));
                if let Node::E(E { k: Ex::Var(v), .. }) = n {
                    seen.insert(v.clone());
                }
            });
        }
        if let Some(x) = &index {
            self.invariants(invariants, Some(x.clone()), depth, invariants.first().map_or(Pos::default(), |e| e.pos))?;
        } else if let Some(e) = invariants.first() {
            self.invariants(invariants, None, depth, e.pos)?;
        }
        let owned = self.hoist(all, &changed);
        let start = index.as_ref().map(|x| x.v.clone());
        let mut guesses = vec![];
        if self.trials_left > 0 && !self.p.exhausted() && self.contract == 0 {
            guesses = self.guesses(&changed, &seen, start.as_ref());
        }
        // Drop guesses that a round can break, until the rest carry each other.
        while !guesses.is_empty() {
            if self.trials_left == 0 || self.p.exhausted() {
                guesses.clear();
                break;
            }
            let n = guesses.len();
            self.trial += 1;
            guesses = self.dry(|g| g.round(&changed, &index, invariants, guesses, run)).1;
            self.trial -= 1;
            guesses.retain(|g| g.1);
            if guesses.len() == n {
                break;
            }
        }
        let r = self.round(&changed, &index, invariants, guesses, run).0;
        self.unique.truncate(self.unique.len() - owned);
        r
    }

    /// Arrays that the loop only indexes are made its own once, not at every write.
    fn hoist(&mut self, all: &[Node], changed: &HashSet<String>) -> usize {
        let mut names: Vec<&String> = changed.iter().collect();
        names.sort();
        let mut n = 0;
        for name in names {
            let (c, ty) = match self.local(name) {
                Some(l) if l.mutable && matches!(l.ty, Arr(_)) && !self.unique.contains(name) => (l.c.clone(), l.ty.clone()),
                _ => continue,
            };
            let (mut uses, mut indexed, mut hidden) = (0, 0, false);
            for x in all {
                walk(x, &mut |x| match x {
                    Node::E(E { k, .. }) => match k {
                        Ex::Var(v) if v == name => uses += 1,
                        Ex::Index(b, _) | Ex::Slice(b, ..) if is_var(b, name) => indexed += 1,
                        Ex::Call(f, _) => {
                            if let Ex::Field(b, m) = &f.k {
                                indexed += (m == "len" && is_var(b, name)) as i32;
                            }
                        }
                        _ => {}
                    },
                    Node::S(s) => hidden |= declares(s, name),
                });
                walk(x, &mut |x| if let Node::E(E { k: Ex::Match(_, arms), .. }) = x {
                    hidden |= binds(arms, name);
                });
            }
            if uses == indexed && !hidden {
                self.put(format!("{0} = {1}_unique({0});", c, self.id(&ty)));
                self.unique.push(name.clone());
                n += 1;
            }
        }
        n
    }

    fn round(
        &mut self,
        changed: &HashSet<String>,
        index: &Option<Index>,
        invariants: &[E],
        guesses: Vec<(Guess, bool)>,
        run: &dyn Fn(&mut Self, Option<&Lin>) -> R<bool>,
    ) -> (R<bool>, Vec<(Guess, bool)>) {
        let depth = self.scopes.len();
        for i in 0..depth {
            for j in 0..self.scopes[i].vars.len() {
                let l = &self.scopes[i].vars[j];
                if changed.contains(&l.name) {
                    let v = self.p.fresh(Self::range(&l.ty));
                    self.scopes[i].vars[j].v = v;
                }
            }
        }
        let index = index.clone().map(|x| {
            let v = self.p.fresh(INT);
            let c = self.p.le(&x.v, &v);
            self.p.assume(c);
            Index { v, ..x }
        });
        let v = index.as_ref().map(|x| x.v.clone());
        for (g, _) in &guesses {
            if let Some(c) = self.guess(g, v.as_ref()) {
                self.p.assume(c);
            }
        }
        let vars: Vec<Local> = index.iter().filter_map(Self::index_local).collect();
        for e in invariants {
            self.scopes.push(Scope { vars: vars.clone(), ..Scope::default() });
            let r = self.meaning(e);
            self.scopes.pop();
            match r {
                Ok((c, _)) => self.p.assume(c),
                Err(e) => return (Err(e), guesses),
            }
        }
        let mark = self.p.facts.len();
        self.loops.push(Loop { depth, mark, exits: vec![], index, invariants: invariants.to_vec(), guesses });
        let r = run(self, v.as_ref());
        let l = self.loops.pop().unwrap();
        if r.is_ok() {
            self.p.facts.truncate(mark);
            self.join(depth, l.exits);
        }
        (r, l.guesses)
    }
    fn index_local(x: &Index) -> Option<Local> {
        let name = x.name.clone()?;
        Some(Local { name, c: x.c.clone(), ty: Int, mutable: false, v: x.v.clone() })
    }

    /// The loop ends here, on this path.
    fn leave(&mut self) {
        if let Some(l) = self.loops.last() {
            let (depth, mark) = (l.depth, l.mark);
            let exit = (self.values(depth), self.p.facts[mark..].to_vec());
            self.loops.last_mut().unwrap().exits.push(exit);
        }
        self.p.facts.push(prove::NEVER);
    }

    /// Another round starts here, on this path: whatever was assumed of a round must hold.
    fn next_round(&mut self, pos: Pos) -> R<()> {
        let l = match self.loops.last_mut() {
            Some(l) => l,
            None => return Ok(()),
        };
        let (depth, invariants, mut guesses) = (l.depth, l.invariants.clone(), std::mem::take(&mut l.guesses));
        let next = l.index.clone().map(|x| Index { c: format!("({} + 1)", x.c), ..x });
        let next = next.map(|x| Index { v: self.p.plus(&x.v, &Lin::int(1)), ..x });
        if self.trial > 0 {
            for (g, ok) in guesses.iter_mut().filter(|g| g.1) {
                let c = self.guess(g, next.as_ref().map(|x| &x.v));
                *ok = c.map_or(false, |c| self.p.prove(&c));
            }
        }
        self.loops.last_mut().unwrap().guesses = guesses;
        self.invariants(&invariants, next, depth, pos)
    }
    /// Invariants see the variables outside the loop, and its counter.
    fn invariants(&mut self, all: &[E], index: Option<Index>, depth: usize, pos: Pos) -> R<()> {
        if all.is_empty() {
            return Ok(());
        }
        let inner = self.scopes.split_off(depth);
        let vars = index.iter().filter_map(Self::index_local).collect();
        self.scopes.push(Scope { vars, ..Scope::default() });
        let r = all.iter().try_for_each(|e| self.clause(e, pos, "this breaks an `invariant` of the loop"));
        self.scopes.truncate(depth);
        self.scopes.extend(inner);
        r
    }

    // ------------------------------------------------------------ functions and statements

    /// Generates the body of a function, and gives its head.
    fn compile(&mut self, fi: usize, body: &Block, pos: Pos) -> String {
        self.keep_old = true;
        self.needs_old = false;
        let before = (self.uses.len(), self.checks.len(), self.errors.len(), self.passes.len());
        let head = self.function(fi, body, pos);
        if self.needs_old || self.errors.len() != before.2 || self.old.is_empty() {
            return head;
        }
        // Every `old` was proved away, so do not copy the old values at all.
        self.keep_old = false;
        self.uses.truncate(before.0);
        self.checks.truncate(before.1);
        self.passes.truncate(before.3);
        self.function(fi, body, pos)
    }
    fn function(&mut self, fi: usize, body: &Block, pos: Pos) -> String {
        self.arg_types.clear();
        self.body = String::new();
        self.scopes = vec![Scope::default()];
        self.ret = self.fns[fi].ret.clone();
        let mut asks = false;
        body.iter().for_each(|s| walk(&Node::S(s), &mut |n| asks |= matches!(n, Node::S(St { k: Sk::Prove(_), .. }))));
        self.p = Prover::default();
        self.p.off = self.quick && !asks;
        self.current = fi;
        self.trials_left = 20_000;
        self.old.clear();
        self.from.clear();
        let mut head = vec!["const Frame *up".to_string()];
        for (i, (n, is_mut, t)) in self.fns[fi].params.clone().into_iter().enumerate() {
            let c = self.fresh();
            if !is_mut && self.one_cap(&t) {
                self.from.insert(c.clone(), Via { param: Some(i), ..Via::default() });
            }
            let ct = self.ctype(&t);
            head.push(format!("{} {}{}", ct, if is_mut { "*" } else { "" }, c));
            if n != "_" {
                let c = if is_mut { format!("(*{})", c) } else { c };
                let v = self.p.fresh(Self::range(&t));
                self.scopes[0].vars.push(Local { name: n, c, ty: t, mutable: is_mut, v });
            }
        }
        self.shown = self.scopes[0].vars.len();
        if let Err(e) = self.promises(fi, body) {
            self.report(e.pos, e.msg);
        }
        self.lost_changes(body);
        let ended = self.statements(body);
        if !ended && self.ret != Void {
            let msg = format!("`{}` must return `{}` on every path", self.fns[fi].name, self.show(&self.ret));
            self.report(pos, msg);
        }
        if !ended {
            if self.ret == Void {
                if let Err(e) = self.ensure(None, pos) {
                    self.report(e.pos, e.msg);
                }
            }
            self.drops(0, None);
        }
        let ret = self.ret.clone();
        format!("static {} f{}({})", self.ctype(&ret), fi, head.join(", "))
    }

    /// Finds variables that are changed but never read: often a copy that was meant to be written back.
    fn lost_changes(&mut self, body: &Block) {
        let (mut vars, mut reads, mut writes) = (vec![], HashMap::new(), HashMap::new());
        for s in body {
            walk(&Node::S(s), &mut |n| match n {
                Node::S(St { k: Sk::Let { mutable: true, name, .. }, .. }) => vars.push(name),
                Node::S(St { k: Sk::Assign { place, .. }, pos }) => {
                    if let Some(n) = root(place) {
                        writes.insert(n, *pos);
                    }
                }
                Node::E(E { k: Ex::Call(f, _), pos }) => {
                    if let Ex::Field(b, m) = &f.k {
                        if let (Some(n), "push" | "insert" | "reverse" | "sort" | "sort_by", false) = (root(b), &m[..], self.changers.contains(m)) {
                            writes.insert(n, *pos);
                            // Every place is walked as an expression too, which counts one read.
                            *reads.entry(n).or_insert(0) -= 1;
                        }
                    }
                }
                Node::E(E { k: Ex::Var(n), .. }) => *reads.entry(&n[..]).or_insert(0) += 1,
                _ => {}
            });
            walk(&Node::S(s), &mut |n| {
                if let Node::S(St { k: Sk::Assign { place, .. }, .. }) = n {
                    if let Some(n) = root(place) {
                        *reads.entry(n).or_insert(0) -= 1;
                    }
                }
            });
        }
        for name in vars {
            if let (Some(pos), Some(0)) = (writes.get(&name[..]), reads.get(&name[..])) {
                self.report(*pos, format!(
                    "`{0}` is changed but never read, so this has no effect; if `{0}` is a copy of an element, store it back, like `xs[i] = {0}`", name
                ));
            }
        }
    }

    /// Checks the contracts of a function, and assumes what its callers must keep.
    fn promises(&mut self, fi: usize, body: &Block) -> R<()> {
        let (requires, ensures) = (self.fns[fi].requires.clone(), self.fns[fi].ensures.clone());
        if let (Some(e), Some(l)) = (ensures.first(), self.scopes[0].vars.iter().find(|l| l.name == "result")) {
            return fail(e.pos, format!("rename the parameter `{}`: in an `ensures`, `result` is what the function returns", l.name));
        }
        for e in &requires {
            let (c, _) = self.meaning(e)?;
            self.p.assume(c);
        }
        let mut old = ensures.iter().any(|e| mentions(e, "old"));
        body.iter().for_each(|s| walk(&Node::S(s), &mut |n| old |= matches!(n, Node::E(e) if is_var(e, "old"))));
        if old {
            for l in self.scopes[0].vars.clone().into_iter().filter(|l| l.mutable) {
                let c = if self.keep_old {
                    let kept = if self.counted(&l.ty) { self.retain(&l.ty, &l.c) } else { l.c.clone() };
                    self.made(l.ty.clone(), &kept).c
                } else {
                    String::new()
                };
                self.old.push(Local { name: format!("old {}", l.name), c, mutable: false, ..l });
            }
        }
        Ok(())
    }

    /// Runs statements in the current scope. True when the end cannot be reached.
    fn statements(&mut self, b: &Block) -> bool {
        let mut ended = false;
        let (mut slots, mut dead) = (HashMap::new(), false);
        for (i, s) in b.iter().enumerate() {
            self.slot = slots.remove(&i);
            if ended && !dead && !self.warnings.iter().any(|w| w.pos == s.pos) {
                self.warnings.push(Error { pos: s.pos, msg: "this can never run, because of what is above it".into() });
            }
            dead |= ended;
            ended |= self.statement(s);
            if let Some((at, m, k)) = stored_back(b, i, &self.changers) {
                if let Some(slot) = self.lend(s, m, k) {
                    slots.insert(at, slot);
                }
            }
        }
        ended
    }

    /// After `var v = m[k] ?? ...`, makes `v` the only holder of its value, so that changing it copies nothing.
    /// The entry is left dangling until `m[k] = v`; `stored_back` has made sure that nobody looks.
    fn lend(&mut self, s: &St, m: &E, k: &E) -> Option<String> {
        let (kt, vt) = match self.peek_type(m)? {
            Map(kt, vt) => (kt, vt),
            _ => return None,
        };
        let same = matches!(&s.k, Sk::Let { name, .. } if self.local(name).map_or(false, |v| v.ty == *vt));
        if !same || !self.counted(&vt) || !self.local(root(m)?)?.mutable {
            return None;
        }
        let slot = self.fresh();
        let ct = self.ctype(&vt);
        self.put(format!("{} *{} = 0;", ct, slot));
        self.open();
        // The key was already checked and reported in the `var`.
        let checks = self.checks.len();
        let key = self.expect(k, &kt);
        self.checks.truncate(checks);
        let (c, t) = match (key, self.place(m)) {
            (Ok(k), Ok(t)) => (k.c, t),
            _ => unreachable!("the `var` has already read this"),
        };
        let (id, drop) = (self.id(&t.1), self.release(&vt, &format!("*{}", slot)));
        self.put(format!("{0} = {1}_unique({0}); {2} = {1}_get({0}, {3}); if ({2}) {{ {4} }}", t.0, id, slot, c, drop));
        self.close(false);
        Some(slot)
    }

    fn block(&mut self, b: &Block, is_loop: bool) -> (bool, bool) {
        self.open();
        self.scopes.last_mut().unwrap().is_loop = is_loop;
        let ended = self.statements(b);
        let broken = self.close(ended).broken;
        (ended, broken)
    }

    fn statement(&mut self, s: &St) -> bool {
        if self.trial > 0 {
            self.trials_left = self.trials_left.saturating_sub(1);
        }
        let (start, depth) = (self.body.len(), self.scopes.len());
        self.open();
        let ended = match self.statement_inner(s) {
            Ok(ended) => {
                self.close(ended);
                ended
            }
            Err(e) => {
                self.report(e.pos, e.msg);
                self.scopes.truncate(depth);
                if let Sk::Let { mutable, name, ty, .. } = &s.k {
                    // Declare it anyway, so later uses do not produce more errors.
                    let ty = ty.as_ref().and_then(|t| self.ty(t).ok()).unwrap_or(Bad);
                    self.decl = Some(Local { name: name.clone(), c: "bad".into(), ty, mutable: *mutable, v: Lin::default() });
                }
                // Only a statement that could have ended the path hides a missing return.
                !matches!(s.k, Sk::Let { .. } | Sk::Assign { .. } | Sk::Assert(_) | Sk::Prove(_))
            }
        };
        if let Some(l) = self.decl.take() {
            if l.name != "_" {
                let decl = format!("{} {};\n", self.ctype(&l.ty), l.c);
                self.body.insert_str(start, &decl);
                if l.ty != Bad && self.counted(&l.ty) {
                    self.scopes.last_mut().unwrap().owned.push((l.c.clone(), l.ty.clone()));
                }
                let scope = self.scopes.last_mut().unwrap();
                let twice = scope.vars.iter().any(|v| v.name == l.name);
                let msg = format!("`{}` is already declared in this block", l.name);
                self.check_local_name(&l.name, s.pos);
                self.scopes.last_mut().unwrap().vars.push(l);
                if twice {
                    self.report(s.pos, msg);
                }
            }
        }
        ended
    }

    /// Evaluates a condition into a C bool, releasing its temporaries at once.
    fn condition(&mut self, e: &E, what: &str) -> R<(String, Cond)> {
        let c = self.fresh();
        self.put(format!("bool {};", c));
        self.open();
        let op = self.expr(e, None)?;
        match op.ty {
            Bool => {}
            Secret(_) => {
                return fail(e.pos, format!("a secret cannot decide {}; use `select`, or reveal it with `Declassify`", what))
            }
            t => return fail(e.pos, format!("{} needs a `bool`, found `{}`", what, self.show(&t))),
        }
        self.put(format!("{} = {};", c, op.c));
        self.close(false);
        let truth = self.truth(&op);
        Ok((c, truth))
    }

    fn mutating(&mut self, e: &E, want: Option<&Ty>) -> R<Op> {
        self.mut_ok = true;
        let r = self.expr(e, want);
        self.mut_ok = false;
        r
    }

    fn statement_inner(&mut self, s: &St) -> R<bool> {
        match &s.k {
            Sk::Let { mutable, name, ty, e } => {
                let want = match ty {
                    Some(t) => Some(self.ty(t)?),
                    None => None,
                };
                let mut op = self.mutating(e, want.as_ref())?;
                if let Some(w) = &want {
                    op = self.coerce(op, w, e.pos)?;
                }
                if op.ty == Void {
                    return fail(e.pos, "this has no value to store");
                }
                if name == "_" {
                    return Ok(false);
                }
                let c = self.fresh();
                let ty = op.ty.clone();
                let v = self.val(&op);
                let from = self.give(op);
                if !*mutable {
                    self.same_via(&from, &c);
                }
                self.put(format!("{} = {};", c, from));
                self.decl = Some(Local { name: name.clone(), c, ty, mutable: *mutable, v });
            }
            Sk::Assign { place, op, e } => self.assign(place, *op, e)?,
            Sk::Expr(e) => {
                let op = self.mutating(e, None)?;
                // `xs.pop()` and `m.remove(k)` are worth doing for their effect alone.
                let effect = matches!(&e.k, Ex::Call(f, _) if matches!(&f.k, Ex::Field(b, n)
                    if matches!((&n[..], self.peek_type(b)), ("pop", Some(Arr(_))) | ("remove", Some(Map(..))))));
                if op.ty != Void && !effect {
                    let t = self.show(&op.ty);
                    let hint = if matches!(op.ty, Res(_)) { "add `?` to pass the error on, handle it with `match`, or " } else { "" };
                    return fail(e.pos, format!("this `{}` is unused; {}write `let _ = ...` to discard it", t, hint));
                }
                return Ok(matches!(&e.k, Ex::Call(f, _) if matches!(&f.k, Ex::Var(n) if n == "panic")));
            }
            Sk::If(c, a, b) => {
                let (c, truth) = self.condition(c, "`if`")?;
                let (depth, mark) = (self.scopes.len(), self.p.facts.len());
                let before = self.values(depth);
                let mut paths = vec![];
                self.put(format!("if ({})", c));
                self.p.assume(truth.clone());
                let (a, _) = self.block(a, false);
                if !a {
                    paths.push(self.state(depth, mark));
                }
                self.p.facts.truncate(mark);
                self.set_values(depth, &before);
                self.p.assume(truth.not());
                let mut ended = false;
                if let Some(b) = b {
                    self.put("else");
                    ended = self.block(b, false).0;
                }
                if !ended {
                    paths.push(self.state(depth, mark));
                }
                self.p.facts.truncate(mark);
                self.join(depth, paths);
                return Ok(a && ended);
            }
            Sk::While(c, invariants, b) => {
                let mut all = vec![Node::E(c)];
                all.extend(b.iter().map(Node::S));
                all.extend(invariants.iter().map(Node::E));
                let forever = matches!(c.k, Ex::Bool(true));
                return self.looping(&all, None, invariants, &|g, _| {
                    g.put("while (1)");
                    g.open();
                    g.scopes.last_mut().unwrap().is_loop = true;
                    let (c, truth) = g.condition(c, "`while`")?;
                    g.put(format!("if (!{}) break;", c));
                    if !forever {
                        let mark = g.p.facts.len();
                        g.p.assume(truth.not());
                        let depth = g.loops.last().unwrap().depth;
                        let exit = (g.values(depth), g.p.facts[g.loops.last().unwrap().mark..].to_vec());
                        g.loops.last_mut().unwrap().exits.push(exit);
                        g.p.facts.truncate(mark);
                    }
                    g.p.assume(truth);
                    let ended = g.statements(b);
                    if !ended {
                        g.next_round(s.pos)?;
                    }
                    let broken = g.close(ended).broken;
                    Ok(forever && !broken)
                });
            }
            Sk::Range(v, a, b, invariants, body) => {
                let a = self.expect(a, &Int)?;
                let av = self.val(&a);
                let a = self.temp(&Int, &a.c);
                let b = self.expect(b, &Int)?;
                let bv = self.val(&b);
                let b = self.temp(&Int, &b.c);
                let i = self.fresh();
                let mut all: Vec<Node> = body.iter().map(Node::S).collect();
                all.extend(invariants.iter().map(Node::E));
                self.put(format!("i64 {} = {};", i, a));
                let index = Index { name: Some(v.clone()), c: i.clone(), v: av.clone() };
                return self.looping(&all, Some(index), invariants, &|g, x| {
                    g.put(format!("for (; {0} < {1}; {0}++)", i, b));
                    g.count_to(x, &av, &bv);
                    g.loop_body(&[(v, i.clone(), Int, x.cloned())], body, s.pos)?;
                    Ok(false)
                });
            }
            Sk::For(v, v2, e, invariants, body) => {
                let op = self.expr(e, None)?;
                if let (Some(n), Some(Arr(_))) = (root(e), self.peek_type(e)) {
                    let mut grows = None;
                    body.iter().for_each(|s| walk(&Node::S(s), &mut |x| if let Node::E(E { pos, k: Ex::Call(f, _) }) = x {
                        if matches!(&f.k, Ex::Field(b, m) if (m == "push" || m == "insert") && same_place(b, e)) {
                            grows = Some(*pos);
                        }
                    }));
                    if let Some(pos) = grows {
                        return fail(pos, format!(
                            "this loop goes over `{}` as it was at the start, so it would miss what is pushed here; use `while` with an index", n
                        ));
                    }
                }
                let op = if op.stable { op } else { self.own(op) };
                let i = self.fresh();
                let mut all: Vec<Node> = body.iter().map(Node::S).collect();
                all.extend(invariants.iter().map(Node::E));
                self.put(format!("i64 {} = 0;", i));
                match (op.ty.clone(), v2) {
                    (Arr(t), None) => {
                        let (xs, n) = (self.val(&op), self.len(&op));
                        let index = Index { name: None, c: i.clone(), v: Lin::default() };
                        return self.looping(&all, Some(index), invariants, &|g, x| {
                            g.put(format!("for (; {0} < {1}->len; {0}++)", i, op.c));
                            g.count_to(x, &Lin::default(), &n);
                            let item = x.map(|x| g.p.elem(&xs, x, &g.kind(&t)));
                            g.loop_body(&[(v, format!("{}->d[{}]", op.c, i), (*t).clone(), item)], body, s.pos)?;
                            Ok(false)
                        });
                    }
                    (Map(k, t), Some(v2)) => {
                        return self.looping(&all, None, invariants, &|g, _| {
                            g.put(format!("for (; {0} < {1}->used; {0}++) if ({1}->e[{0}].live)", i, op.c));
                            let l = g.loops.last().unwrap();
                            let exit = (g.values(l.depth), vec![]);
                            g.loops.last_mut().unwrap().exits.push(exit);
                            let at = format!("{}->e[{}]", op.c, i);
                            let vars = [(v, at.clone() + ".k", (*k).clone(), None), (v2, at + ".v", (*t).clone(), None)];
                            g.loop_body(&vars, body, s.pos)?;
                            Ok(false)
                        });
                    }
                    (Map(..), None) => return fail(e.pos, "a map needs two names: `for k, v in m`"),
                    (Arr(_), Some(_)) => return fail(e.pos, "an array needs one name; for the index use `for i in 0..xs.len()`"),
                    (t, _) => return fail(e.pos, format!("cannot loop over `{}`", self.show(&t))),
                }
            }
            Sk::Match(e, arms) => {
                let op = self.mutating(e, None)?;
                return self.match_arms(op, e.pos, arms, None, s.pos);
            }
            Sk::Return(None) => {
                if self.ret != Void {
                    return fail(s.pos, format!("expected a `{}` to return", self.show(&self.ret)));
                }
                self.ensure(None, s.pos)?;
                self.drops(0, None);
                self.put("return;");
                self.p.facts.push(prove::NEVER);
                return Ok(true);
            }
            Sk::Return(Some(e)) => {
                let ret = self.ret.clone();
                if ret == Void {
                    return fail(e.pos, "this function returns nothing; add `-> T` to return a value");
                }
                let op = self.mutating(e, Some(&ret))?;
                let op = self.coerce(op, &ret, e.pos)?;
                // Returning a local hands it over instead of copying and releasing it.
                let local = self.scopes.iter().any(|s| s.owned.iter().any(|o| o.0 == op.c));
                let known = self.val(&op);
                let v = if local { op.c } else { self.give(op) };
                let r = self.temp(&ret, &v);
                self.ensure(Some(Op { c: r.clone(), ty: ret, owned: false, stable: true, v: Some(known) }), s.pos)?;
                self.drops(0, Some(&v));
                self.put(format!("return {};", r));
                self.p.facts.push(prove::NEVER);
                return Ok(true);
            }
            Sk::Break | Sk::Continue => {
                let i = match self.scopes.iter().rposition(|s| s.is_loop) {
                    Some(i) => i,
                    None => return fail(s.pos, "`break` and `continue` only work inside a loop"),
                };
                if matches!(s.k, Sk::Break) {
                    self.drops(i, None);
                    self.scopes[i].broken = true;
                    self.put("break;");
                    self.leave();
                } else {
                    self.next_round(s.pos)?;
                    self.drops(i, None);
                    self.put("continue;");
                    self.p.facts.push(prove::NEVER);
                }
                return Ok(true);
            }
            Sk::Assert(E { pos, k: Ex::Bin(op @ ("==" | "!=" | "<" | "<=" | ">" | ">="), a, b) }) => {
                let x = self.expr(a, None)?;
                let y = self.expr(b, Some(&x.ty))?;
                let r = self.binary(op, x.clone(), y.clone(), *pos)?;
                if r.ty != Bool {
                    return fail(*pos, "a secret cannot decide `assert`; reveal it with `Declassify`");
                }
                let goal = self.truth(&r);
                let proved = self.trial == 0 && self.p.prove(&goal);
                self.checks.push(Check { pos: s.pos, what: "assertion failed".into(), proved });
                self.p.assume(goal);
                if proved && !self.doubt {
                    return Ok(false);
                }
                self.put(format!("if (UNLIKELY(!{})) {{", r.c));
                self.scopes.push(Scope::default());
                let at = self.at(s.pos);
                // Say what the two sides were. What can be compared holds no secret.
                let (mut sides, op) = (vec![], self.literal(format!(" {} ", op).as_bytes()));
                for x in [x, y] {
                    let all = self.shown(&x.ty, &x.c);
                    let c = self.fresh();
                    self.put(format!("Str *{}; {{ Str *out = str_alloc(0); {} {0} = say_end(out); }}", c, all));
                    sides.push(c);
                }
                let head = self.literal(if proved { b"the prover was wrong: " } else { b"assertion failed: " });
                self.put(format!("trap_str(me.up, {}, str_join(4, (Str *[]){{ {}, {}, {}, {} }}));", at, head, sides[0], op, sides[1]));
                self.close(true);
            }
            Sk::Assert(e) => {
                let (c, truth) = self.condition(e, "`assert`")?;
                self.check(truth, &format!("!{}", c), s.pos, "assertion failed");
            }
            Sk::Prove(e) => {
                let (truth, proved) = self.meaning(e)?;
                if self.trial == 0 {
                    if !proved {
                        return fail(e.pos, "cannot prove this from the `requires`, conditions and `invariant`s before it; use `assert` to check it at run time");
                    }
                    self.contract += 1;
                    self.checks.push(Check { pos: s.pos, what: "prove".into(), proved });
                    self.contract -= 1;
                    if self.doubt {
                        self.needs_old |= mentions(e, "old");
                        self.contract += 1;
                        let (c, _) = self.condition(e, "`prove`")?;
                        self.contract -= 1;
                        self.trap_if(&format!("!{}", c), s.pos, "the prover was wrong: prove");
                    }
                }
                self.p.assume(truth);
            }
        }
        Ok(false)
    }

    fn bind(&mut self, vars: &[(&String, String, Ty, Option<Lin>)], pos: Pos) {
        for (n, c, t, v) in vars {
            if *n == "_" {
                continue;
            }
            self.check_local_name(n, pos);
            if self.scopes.last().unwrap().vars.iter().any(|v| v.name == **n) {
                self.report(pos, format!("`{}` is already declared in this block", n));
            }
            let from = c;
            let c = self.temp(t, c);
            self.same_via(from, &c);
            let v = v.clone().unwrap_or_else(|| self.p.fresh(Self::range(t)));
            let l = Local { name: n.to_string(), c, ty: t.clone(), mutable: false, v };
            self.scopes.last_mut().unwrap().vars.push(l);
        }
    }

    fn loop_body(&mut self, vars: &[(&String, String, Ty, Option<Lin>)], body: &Block, pos: Pos) -> R<()> {
        self.open();
        self.scopes.last_mut().unwrap().is_loop = true;
        self.bind(vars, pos);
        let ended = self.statements(body);
        if !ended {
            self.next_round(pos)?;
        }
        self.close(ended);
        Ok(())
    }

    /// The start of a round that counts `x` from `a` up to `b`: either the loop is over, or `x < b`.
    fn count_to(&mut self, x: Option<&Lin>, a: &Lin, b: &Lin) {
        let x = x.unwrap();
        let more = self.p.lt(x, b);
        let mark = self.p.facts.len();
        self.p.assume(more.not());
        // It stops as soon as it gets to `b`, or never starts.
        let stops = Cond::Or(vec![self.p.le(x, b), self.p.eq(x, a)]);
        self.p.assume(stops);
        let l = self.loops.last().unwrap();
        let exit = (self.values(l.depth), self.p.facts[l.mark..].to_vec());
        self.loops.last_mut().unwrap().exits.push(exit);
        self.p.facts.truncate(mark);
        self.p.assume(more);
    }

    /// Tells whether every arm leaves. With `value`, each that does not gives one.
    fn match_arms(&mut self, op: Op, at: Pos, arms: &[Arm], mut value: Option<&mut ArmValue>, pos: Pos) -> R<bool> {
        let op = if op.stable { op } else { self.own(op) };
        let v = self.val(&op);
        let full = self.p.has(&v);
        let full = self.p.truth(&full);
        // Each case: name, C test, payload.
        let c = op.c.clone();
        let cases: Vec<(String, String, Vec<(String, Ty)>)> = match &op.ty {
            Opt(t) => vec![
                ("some".into(), format!("{}.has", c), vec![(format!("{}.v", c), (**t).clone())]),
                ("none".into(), format!("!{}.has", c), vec![]),
            ],
            Res(t) => vec![
                (
                    "ok".into(),
                    format!("!{}.err", c),
                    if **t == Void { vec![] } else { vec![(format!("{}.v", c), (**t).clone())] },
                ),
                ("err".into(), format!("{}.err", c), vec![(format!("{}.err", c), Str), (format!("{}.kind", c), Enum(self.error_kind))]),
            ],
            Enum(i) => {
                let tag = if self.simple_enum(*i) { c.clone() } else { format!("{}->tag", c) };
                let all = self.enums[*i].variants.iter().enumerate();
                all.map(|(n, (name, ts))| {
                    let ts = ts.iter().enumerate().map(|(j, t)| (format!("{}->v{}.a{}", c, n, j), t.clone())).collect();
                    (name.clone(), format!("{} == {}", tag, n), ts)
                })
                .collect()
            }
            Int | Str => vec![],
            Secret(_) => return fail(at, "a secret cannot decide `match`; use `select`, or reveal it with `Declassify`"),
            t => {
                return fail(at, format!("`match` works on enums, optionals, results, `int` and `str`, not `{}`; use `if`", self.show(t)))
            }
        };
        let plain = matches!(op.ty, Int | Str);
        let mut left: Vec<&str> = if plain { vec!["`_`, for every other value"] } else { cases.iter().map(|c| &c.0[..]).collect() };
        // For numbers and texts: those matched so far, and for the prover what each number means.
        let (mut seen, mut others) = (HashSet::new(), vec![]);
        let mut all_end = true;
        let (depth, mark, before) = (self.scopes.len(), self.p.facts.len(), self.values(self.scopes.len()));
        let mut paths = vec![];
        for (n, arm) in arms.iter().enumerate() {
            self.p.facts.truncate(mark);
            self.set_values(depth, &before);
            let last = n + 1 == arms.len();
            let (mut vars, mut tests, mut ways) = (vec![], vec![], vec![]);
            for (pos, pat) in &arm.pats {
                let pos = *pos;
                let (name, names) = match pat {
                    Pat::Name(name, names) if name != "_" && !plain => (name, names),
                    Pat::Name(name, None) if name == "_" => {
                        if left.is_empty() || !last || arm.pats.len() > 1 {
                            return fail(pos, "`_` must be the last arm, on its own, and have something left to match");
                        }
                        left.clear();
                        tests.push("1".to_string());
                        ways.push(Cond::And(others.iter().map(Cond::not).collect()));
                        continue;
                    }
                    _ => {
                        let (test, same) = self.literal_case(&op, pat, pos, &mut seen)?;
                        tests.push(test);
                        if op.ty == Int {
                            others.push(same.clone());
                        }
                        ways.push(same);
                        continue;
                    }
                };
                let case = match cases.iter().find(|c| c.0 == *name) {
                    Some(c) => c,
                    None => {
                        let names: Vec<_> = cases.iter().map(|c| &c.0[..]).collect();
                        return fail(pos, format!("no variant `{}` in `{}`; it has {}", name, self.show(&op.ty), names.join(", ")));
                    }
                };
                match left.iter().position(|l| l == name) {
                    Some(i) => left.remove(i),
                    None => return fail(pos, format!("`{}` is already matched above", name)),
                };
                tests.push(case.1.clone());
                ways.push(match &name[..] {
                    "some" | "ok" if matches!(op.ty, Opt(_) | Res(_)) => full.clone(),
                    "none" | "err" if matches!(op.ty, Opt(_) | Res(_)) => full.not(),
                    _ => Cond::And(vec![]),
                });
                let binds = names.as_deref().unwrap_or(&[]);
                let short = name == "err" && matches!(op.ty, Res(_)) && binds.len() == 1;
                if binds.len() != case.2.len() && !short || (names.is_some() && binds.is_empty()) {
                    let count = if name == "err" && matches!(op.ty, Res(_)) { "a message and its `ErrorKind`".into() } else { format!("{} value(s)", case.2.len()) };
                    return fail(pos, format!("`{}` binds {}, found {}", name, count, binds.len()));
                }
                if arm.pats.len() > 1 && binds.iter().any(|b| b != "_") {
                    return fail(pos, "an arm for several cases cannot name what is in them; write `_`, like `Circle(_) | Rect(_, _)`, or an arm for each");
                }
                for (b, (c, t)) in binds.iter().zip(&case.2) {
                    let known = match &name[..] {
                        "some" | "ok" if matches!(op.ty, Opt(_) | Res(_)) => Some(self.p.inside(&v, Self::range(t))),
                        _ => None,
                    };
                    vars.push((b, c.clone(), t.clone(), known));
                }
            }
            let way = if ways.len() == 1 { ways.remove(0) } else { Cond::Or(ways) };
            self.p.assume(way.clone());
            let test = tests.join(" || ");
            // The last arm needs no test once the cases are covered.
            let test = if last && left.is_empty() { "1" } else { &test };
            self.put(format!("{}if ({})", if n > 0 { "else " } else { "" }, test));
            self.open();
            self.bind(&vars, arm.pats[0].0);
            let ended = match &mut value {
                Some(value) => self.arm_value(&arm.body, value, way)?,
                None => self.statements(&arm.body),
            };
            self.close(ended);
            all_end &= ended;
            if !ended {
                paths.push(self.state(depth, mark));
            }
        }
        self.p.facts.truncate(mark);
        self.join(depth, paths);
        if !left.is_empty() {
            return fail(pos, format!("this `match` is not exhaustive; it misses {}", left.join(", ")));
        }
        Ok(all_end)
    }

    /// The C test for a number or text in a pattern, and what it means to the prover.
    fn literal_case(&mut self, op: &Op, pat: &Pat, pos: Pos, seen: &mut HashSet<String>) -> R<(String, Cond)> {
        let found = match pat {
            Pat::Lit(e) => Some(e.clone()),
            Pat::Name(n, None) if self.local(n).is_none() => match self.names[self.module].get(n) {
                Some(Sym::Const(e)) => Some(e.clone()),
                _ => None,
            },
            _ => None,
        };
        let e = match found {
            Some(e) => e,
            None => return fail(pos, format!("a pattern for `{}` is a literal, a `const` of this module or `_`; to compare with anything else use `if`", self.show(&op.ty))),
        };
        let lit = self.expr(&e, None)?;
        if lit.ty != op.ty {
            return fail(pos, format!("expected `{}`, found `{}`", self.show(&op.ty), self.show(&lit.ty)));
        }
        if !seen.insert(lit.c.clone()) {
            return fail(pos, "this value is already matched above");
        }
        let (a, b) = (self.val(op), self.val(&lit));
        Ok(if op.ty == Int {
            (format!("{} == {}", op.c, lit.c), self.p.eq(&a, &b))
        } else {
            (format!("str_eq({}, {})", op.c, lit.c), self.p.same(&a, &b, Some(1 << 56)))
        })
    }

    /// Compiles an arm of a `match` that gives a value, and tells whether it leaves instead.
    fn arm_value(&mut self, body: &Block, value: &mut ArmValue, way: Cond) -> R<bool> {
        let e = if let [St { k: Sk::Expr(e), .. }] = &body[..] { e } else { unreachable!("the parser makes one expression") };
        match &e.k {
            Ex::Diverge(_) if self.contract > 0 => return fail(e.pos, "a contract cannot leave the function"),
            Ex::Diverge(s) => return self.statement_inner(s),
            Ex::Call(f, _) if matches!(&f.k, Ex::Var(n) if n == "panic") => {
                self.expr(e, None)?;
                return Ok(true);
            }
            _ => {}
        }
        let mut op = self.expr(e, value.ty.as_ref())?;
        if let Some(t) = &value.ty {
            op = self.coerce(op, t, e.pos)?;
        }
        self.not_void(&op, e.pos)?;
        value.ty = Some(op.ty.clone());
        value.ways.push((way, self.val(&op)));
        let v = self.give(op);
        self.put(format!("{} = {};", value.out, v));
        Ok(false)
    }

    // ------------------------------------------------------------ places

    fn local(&self, n: &str) -> Option<&Local> {
        self.scopes.iter().rev().find_map(|s| s.vars.iter().rev().find(|v| v.name == n))
    }

    /// The C lvalue of something that is about to change.
    fn place(&mut self, e: &E) -> R<(String, Ty, Vec<Op>)> {
        let mut indexes = vec![];
        self.place_indexes(e, &mut indexes)?;
        let (c, t) = self.place_at(e, &indexes)?;
        Ok((c, t, indexes))
    }

    /// Evaluates the array indexes in a place, outermost first.
    fn place_indexes(&mut self, e: &E, out: &mut Vec<Op>) -> R<()> {
        match &e.k {
            Ex::Field(b, _) => self.place_indexes(b, out),
            Ex::Index(b, i) => {
                self.place_indexes(b, out)?;
                if let Some(Arr(_)) = self.peek_type(b) {
                    let i = self.expect_index(i)?;
                    let (v, c) = (self.val(&i), self.temp(&Int, &i.c));
                    out.push(Op { c, v: Some(v), ..i });
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Shared arrays on the way are copied first.
    fn place_at(&mut self, e: &E, indexes: &[Op]) -> R<(String, Ty)> {
        match &e.k {
            Ex::Var(n) => match self.local(n).cloned() {
                Some(l) if l.ty == Bad => fail(e.pos, ""),
                Some(l) if l.mutable => Ok((l.c, l.ty)),
                Some(_) => fail(e.pos, format!("`{}` cannot be changed; declare it with `var`, or as a `mut` parameter", n)),
                None => fail(e.pos, format!("unknown variable `{}`{}", n, self.suggest(n))),
            },
            Ex::Field(b, n) => {
                let (c, t) = self.place_at(b, indexes)?;
                let (i, t) = self.field(&t, n, e.pos)?;
                Ok((format!("{}.f{}", c, i), t))
            }
            Ex::Index(b, _) => {
                let (i, before) = indexes.split_last().map_or((None, indexes), |(i, b)| (Some(i), b));
                let (c, t) = self.place_at(b, before)?;
                match t {
                    Arr(t) => {
                        let id = self.id(&Arr(t.clone()));
                        if !matches!(&b.k, Ex::Var(n) if self.unique.contains(n)) {
                            self.put(format!("{0} = {1}_unique({0});", c, id));
                        }
                        let i = i.unwrap();
                        let v = self.held_at(b, before);
                        let goal = self.in_range(i, &Op { c: String::new(), ty: Arr(t.clone()), owned: false, stable: true, v });
                        self.check(goal, &format!("(u64){} >= (u64){}->len", i.c, c), e.pos, "index out of range");
                        Ok((format!("{}->d[{}]", c, i.c), *t))
                    }
                    Map(..) => fail(e.pos, "cannot change a value inside a map; read it, change the copy, and store it with `m[k] = v`"),
                    Str => fail(e.pos, "a `str` cannot be changed; build a new one"),
                    t => fail(e.pos, format!("cannot index `{}`", self.show(&t))),
                }
            }
            _ => fail(e.pos, "only a variable, or a field or element of one, can be changed"),
        }
    }

    /// The value a place holds, given the indexes in it.
    fn held_at(&mut self, e: &E, indexes: &[Op]) -> Option<Lin> {
        match &e.k {
            Ex::Var(n) => self.local(n).map(|l| l.v.clone()),
            Ex::Field(b, n) => {
                let t = self.peek_type(b)?;
                let (i, ft) = self.field(&t, n, e.pos).ok()?;
                let v = self.held_at(b, indexes)?;
                Some(self.p.field(&v, i, Self::range(&ft)))
            }
            Ex::Index(b, _) => {
                let (i, before) = indexes.split_last()?;
                let t = self.peek_type(e)?;
                let v = self.held_at(b, before)?;
                let i = self.val(i);
                Some(self.p.elem(&v, &i, &self.kind(&t)))
            }
            _ => None,
        }
    }
    /// Records that a place now holds `v`: the variable it is part of has a new value.
    fn now_holds(&mut self, e: &E, indexes: &[Op], v: Lin) {
        match &e.k {
            Ex::Var(n) => {
                if let Some(l) = self.scopes.iter_mut().rev().find_map(|s| s.vars.iter_mut().rev().find(|v| v.name == *n)) {
                    l.v = v;
                }
            }
            Ex::Field(b, n) => {
                let (s, old) = match (self.peek_type(b).as_ref().map(erase), self.held_at(b, indexes)) {
                    (Some(Struct(s)), Some(old)) => (s, old),
                    _ => unreachable!("only a struct has fields"),
                };
                let all = self.structs[s].fields.clone();
                let mut out = vec![];
                for (i, (name, t)) in all.iter().enumerate() {
                    out.push(if name == n { v.clone() } else { self.p.field(&old, i, Self::range(t)) });
                }
                let v = self.p.structure(out);
                self.now_holds(b, indexes, v);
            }
            Ex::Index(b, _) => {
                let (i, before) = indexes.split_last().unwrap();
                let (i, old) = (self.val(i), self.held_at(b, before).unwrap());
                let max = self.peek_type(b).map_or(0, |t| self.max_len(&t));
                let v = self.p.store(old, i, v, max);
                self.now_holds(b, before, v);
            }
            _ => unreachable!("not a place"),
        }
    }
    /// The place changed in a way that is not followed.
    fn forget(&mut self, e: &E, indexes: &[Op], t: &Ty) -> Lin {
        let v = self.p.fresh(Self::range(t));
        self.now_holds(e, indexes, v.clone());
        v
    }

    fn assign(&mut self, place: &E, op: Option<&'static str>, e: &E) -> R<()> {
        let slot = self.slot.take();
        if let Ex::Index(b, k) = &place.k {
            if let Some(Map(kt, vt)) = self.peek_type(b) {
                if op.is_some() {
                    return fail(place.pos, "`m[k]` is an optional; write `m[k] = (m[k] ?? 0) + 1`");
                }
                let v = self.mutating(e, Some(&vt))?;
                let v = self.coerce(v, &vt, e.pos)?;
                self.stored_in(place, &vt, &v.c, e);
                let v = self.own(v);
                let k = self.expect(k, &kt)?;
                let k = self.own(k);
                let (c, t, at) = self.place(b)?;
                let (k, v) = (self.take(&k), self.take(&v));
                if let Some(slot) = slot {
                    self.put(format!("if ({0}) {{ *{0} = {1}; {2} }} else", slot, v, self.release(&kt, &k)));
                }
                self.put(format!("{0} = {1}_set({0}, {2}, {3});", c, self.id(&t), k, v));
                self.forget(b, &at, &t);
                return Ok(());
            }
        }
        let want = match op {
            Some(_) => None,
            None => self.peek_type(place),
        };
        if want.as_ref().map(bare) == Some(&Str) {
            // `s = s + x` copies nothing either.
            if let Some(more) = added(place, e) {
                return self.assign(place, Some("+"), &more);
            }
        }
        let v = self.mutating(e, want.as_ref())?;
        if let Some(op) = op {
            let v = if v.ty == Str || v.ty == sec(Str) { v } else { let c = self.temp(&v.ty, &v.c); Op { c, ..v } };
            let (c, t, at) = self.place(place)?;
            let old = self.held_at(place, &at);
            if op == "+" && *bare(&t) == Str {
                let v = self.coerce(v, &t, e.pos)?;
                self.put(format!("{0} = str_append({0}, {1});", c, v.c));
                let (a, b) = (self.len(&Op { v: old, ..v.clone() }), self.len(&v));
                let n = self.p.plus(&a, &b);
                let new = self.p.sized(n);
                self.now_holds(place, &at, new);
                if is_secret(&t) {
                    self.put(format!("str_mark({});", c));
                }
                return Ok(());
            }
            let old = Op { c: c.clone(), ty: t.clone(), owned: false, stable: false, v: old };
            let new = self.binary(op, old, v, place.pos)?;
            let new = self.coerce(new, &t, e.pos)?;
            self.put(format!("{} = {};", c, new.c));
            let new = self.val(&new);
            self.now_holds(place, &at, new);
            return Ok(());
        }
        let v = match &want {
            Some(w) => self.coerce(v, w, e.pos)?,
            None => v,
        };
        let v = self.own(v);
        let (c, t, at) = self.place(place)?;
        let v = self.coerce(v, &t, e.pos)?;
        self.stored_in(place, &t, &v.c, e);
        let new = self.val(&v);
        self.now_holds(place, &at, new);
        let v = self.take(&v);
        if self.counted(&t) {
            let old = self.temp(&t, &c);
            let drop = self.release(&t, &old);
            self.put(format!("{} = {}; {}", c, v, drop));
        } else {
            self.put(format!("{} = {};", c, v));
        }
        Ok(())
    }

    /// Type of a place, without generating code or reporting errors.
    fn peek_type(&self, e: &E) -> Option<Ty> {
        match &e.k {
            Ex::Var(n) => self.local(n).map(|l| l.ty.clone()).filter(|t| *t != Bad),
            Ex::Field(b, n) => {
                let t = self.peek_type(b)?;
                self.field(&t, n, e.pos).ok().map(|f| f.1)
            }
            Ex::Index(b, _) => match self.peek_type(b)? {
                Arr(t) => Some(*t),
                _ => None,
            },
            _ => None,
        }
    }

    fn field(&self, t: &Ty, n: &str, pos: Pos) -> R<(usize, Ty)> {
        if let Secret(t) = t {
            return self.field(t, n, pos).map(|(i, t)| (i, sec(t)));
        }
        if let Struct(i) = t {
            let s = &self.structs[*i];
            let hidden = |n: &String| s.module != self.module && s.private.contains(n);
            if let Some(i) = s.fields.iter().position(|f| f.0 == n) {
                if hidden(&s.fields[i].0) {
                    return fail(pos, format!("the field `{}` of `{}` is private to `{}`", n, s.name, self.mods[s.module].file));
                }
                return Ok((i, s.fields[i].1.clone()));
            }
            let hint = closest(n, s.fields.iter().map(|f| &f.0).filter(|n| !hidden(n)).map(|n| &n[..]));
            return fail(pos, format!("`{}` has no field `{}`{}", s.name, n, hint));
        }
        let hint = if n == "len" || n == "length" { "; the length is `x.len()`" } else { "" };
        fail(pos, format!("`{}` has no field `{}`{}", self.show(t), n, hint))
    }

    // ------------------------------------------------------------ expressions

    fn suggest(&self, n: &str) -> String {
        match n {
            "null" | "nil" | "None" | "undefined" => return "; an empty optional is `none`".into(),
            "Some" => return "; write `some(x)`".into(),
            "Ok" => return "; write `ok(x)`".into(),
            "Err" => return "; write `err(message)`".into(),
            "print" | "println" | "printf" | "console" => {
                return "; printing needs a capability: take `io: Console` as a parameter and call `io.print(s)`".into()
            }
            "len" => return "; write `x.len()`".into(),
            _ => {}
        }
        let vars = self.scopes.iter().flat_map(|s| s.vars.iter().map(|v| &v.name[..]));
        let tops = self.names[self.module].keys().map(|s| &s[..]);
        closest(n, vars.chain(tops).chain(BUILTINS.iter().copied()))
    }

    fn coerce(&mut self, op: Op, want: &Ty, pos: Pos) -> R<Op> {
        if op.ty == *want {
            return Ok(op);
        }
        if op.ty == Bad || *want == Bad {
            return fail(pos, "");
        }
        if hides(&op.ty, want) {
            self.need(want);
            if op.ty == Str {
                self.put(format!("str_mark({});", op.c));
            }
            // The temporary keeps its place in the scope: both types release the same way.
            return Ok(Op { ty: want.clone(), ..op });
        }
        let hint = match (&op.ty, want) {
            (t, w) if revealed(t).as_ref() == Some(w) => "; a secret needs `Declassify.reveal` to become public",
            (Opt(t), w) if **t == *w => "; unwrap it with `??`, `?` or `match`",
            (Res(t), w) if **t == *w => "; unwrap it with `?`, `??` or `match`",
            (t, Opt(w)) if *t == **w => "; wrap it with `some(...)`",
            (t, Res(w)) if *t == **w => "; wrap it with `ok(...)`",
            (Int, Float) => "; convert it with `float(...)`",
            (Float, Int) => "; convert it with `int(...)`",
            (Int | Float | Bool, Str) => "; convert it with `str(...)`",
            (Void, _) => "; this call has no value",
            (Func(_, r), w) if **r == *w => "; call it, like `f()`",
            _ => "",
        };
        fail(pos, format!("expected `{}`, found `{}`{}", self.show(want), self.show(&op.ty), hint))
    }

    fn expect(&mut self, e: &E, want: &Ty) -> R<Op> {
        let op = self.expr(e, Some(want))?;
        self.coerce(op, want, e.pos)
    }

    fn expect_index(&mut self, e: &E) -> R<Op> {
        let op = self.expr(e, None)?;
        if is_secret(&op.ty) {
            return fail(e.pos, "a secret cannot be an index or a bound: the address would reveal it");
        }
        self.coerce(op, &Int, e.pos)
    }

    fn expr(&mut self, e: &E, want: Option<&Ty>) -> R<Op> {
        let mut_ok = std::mem::take(&mut self.mut_ok);
        let pos = e.pos;
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true, v: None });
        let known = |c: String, ty: Ty, v: Lin| Ok(Op { c, ty, owned: false, stable: true, v: Some(v) });
        match &e.k {
            Ex::Int(n) => {
                let c = if *n == i64::MIN { "INT64_MIN".into() } else { format!("INT64_C({})", n) };
                known(c, Int, Lin::int(*n as i128))
            }
            Ex::Float(f) => {
                let v = self.p.term("float", vec![Lin::int(f.to_bits() as i128)], None);
                known(format!("{:e}", f), Float, v)
            }
            Ex::Bool(b) => known((*b as u8).to_string(), Bool, Lin::int(*b as i128)),
            Ex::Str(b) => {
                let v = self.p.text(b);
                let m = &self.mods[self.module];
                if !self.in_test && !m.builtin && is_address(b) {
                    self.addresses.insert((m.label(), quote(b)));
                }
                known(self.literal(b), Str, v)
            }
            Ex::Interp(parts) => {
                let mut ops = vec![];
                let mut secret = false;
                for p in parts {
                    let op = self.expr(p, None)?;
                    secret |= is_secret(&op.ty);
                    ops.push(self.text(op, p.pos)?.c);
                }
                let c = format!("str_join({}, (Str *[]){{ {} }})", ops.len(), ops.join(", "));
                Ok(self.string(c, secret))
            }
            Ex::Var(n) => {
                if n == "none" {
                    return match want.map(bare) {
                        Some(t @ Opt(_)) => {
                            let t = t.clone();
                            let c = self.temp(&t, "{0}");
                            let v = self.p.optional(None);
                            known(c, t, v)
                        }
                        _ => fail(pos, "cannot tell which type this `none` is; add a type, like `let x: int? = none`"),
                    };
                }
                if let Some(l) = self.local(n) {
                    if l.ty == Bad {
                        return fail(pos, "");
                    }
                    return Ok(Op { c: l.c.clone(), ty: l.ty.clone(), owned: false, stable: !l.mutable, v: Some(l.v.clone()) });
                }
                match self.names[self.module].get(n) {
                    Some(Sym::Const(e)) => {
                        let e = e.clone();
                        self.expr(&e, want)
                    }
                    Some(&Sym::Fn(i)) => self.function_value(i, pos),
                    None if BUILTINS.contains(&&n[..]) => {
                        fail(pos, format!("`{}` is built in and can only be called by name; for a value, write a function that calls it", n))
                    }
                    Some(_) => fail(pos, format!("`{}` is a type, not a value", n)),
                    None => fail(pos, format!("unknown name `{}`{}", n, self.suggest(n))),
                }
            }
            Ex::Field(b, n) => {
                match self.space(b) {
                    Some(Space::Enum(i)) => return self.variant(i, n, None, pos),
                    Some(Space::Module(m)) => {
                        self.visible(m, n, pos)?;
                        return match self.names[m].get(n) {
                            Some(Sym::Const(e)) => {
                                let e = e.clone();
                                self.expr(&e, want)
                            }
                            Some(&Sym::Fn(i)) => self.function_value(i, pos),
                            _ => fail(pos, format!("module `{}` has no const or function `{}`", self.mods[m].file, n)),
                        }
                    }
                    None => {}
                }
                let b = self.expr(b, None)?;
                let (i, t) = self.field(&b.ty, n, pos)?;
                let v = self.val(&b);
                let v = Some(self.p.field(&v, i, Self::range(&t)));
                Ok(Op { c: format!("{}.f{}", b.c, i), ty: t, owned: false, stable: b.stable, v })
            }
            Ex::Index(b, i) => {
                let b = self.expr(b, None)?;
                match b.ty.clone() {
                    Arr(t) => {
                        let i = self.expect_index(i)?;
                        let goal = self.in_range(&i, &b);
                        self.check(goal, &format!("(u64){} >= (u64){}->len", i.c, b.c), pos, "index out of range");
                        let c = self.temp(&t, &format!("{}->d[{}]", b.c, i.c));
                        let (xs, at) = (self.val(&b), self.val(&i));
                        let v = Some(self.p.elem(&xs, &at, &self.kind(&t)));
                        Ok(Op { c, ty: *t, owned: false, stable: b.stable, v })
                    }
                    Map(k, v) => {
                        let i = self.expr(i, Some(&k))?;
                        if is_secret(&i.ty) {
                            return fail(pos, "a map key cannot be secret");
                        }
                        let i = self.coerce(i, &k, pos)?;
                        let (id, vc) = (self.id(&b.ty), self.ctype(&v));
                        let t = Opt(v);
                        let c = self.temp(&t, "{0}");
                        self.put(format!("{{ {} *p = {}_get({}, {}); if (p) {{ {4}.has = 1; {4}.v = *p; }} }}", vc, id, b.c, i.c, c));
                        let (m, k) = (self.val(&b), self.val(&i));
                        let v = Some(self.p.term("get", vec![m, k], None));
                        Ok(Op { c, ty: t, owned: false, stable: b.stable, v })
                    }
                    t if *bare(&t) == Str => {
                        let i = self.expect_index(i)?;
                        let goal = self.in_range(&i, &b);
                        self.check(goal, &format!("(u64){} >= (u64){}->len", i.c, b.c), pos, "index out of range");
                        let ty = if is_secret(&t) { sec(Int) } else { Int };
                        let c = self.temp(&ty, &format!("(unsigned char){}->d[{}]", b.c, i.c));
                        let (s, at) = (self.val(&b), self.val(&i));
                        let v = self.p.elem(&s, &at, &Kind { range: Some((0, 255)), fields: vec![] });
                        known(c, ty, v)
                    }
                    t => fail(pos, format!("cannot index `{}`", self.show(&t))),
                }
            }
            Ex::Slice(b, from, to) => {
                let b = self.expr(b, None)?;
                if !matches!(bare(&b.ty), Str | Arr(_)) {
                    return fail(pos, format!("cannot slice `{}`", self.show(&b.ty)));
                }
                let n = self.len(&b);
                let (from, fv) = match from {
                    Some(e) => {
                        let op = self.expect_index(e)?;
                        let v = self.val(&op);
                        (op.c, v)
                    }
                    None => ("0".into(), Lin::default()),
                };
                let (to, tv) = match to {
                    Some(e) => {
                        let op = self.expect_index(e)?;
                        let v = self.val(&op);
                        (op.c, v)
                    }
                    None => (format!("{}->len", b.c), n.clone()),
                };
                let goal = Cond::And(vec![self.p.le(&Lin::default(), &fv), self.p.le(&fv, &tv), self.p.le(&tv, &n)]);
                self.check(goal, &format!("{0} < 0 || {1} < {0} || {1} > {2}->len", from, to, b.c), pos, "slice out of range");
                let whole = self.val(&b);
                let v = Some(self.p.part(whole, fv, &tv));
                if *bare(&b.ty) == Str {
                    let c = format!("str_new({}->d + {}, {} - {})", b.c, from, to, from);
                    return Ok(Op { v, ..self.string(c, is_secret(&b.ty)) });
                }
                let c = format!("{}_slice({}, {}, {})", self.id(&b.ty), b.c, from, to);
                Ok(Op { v, ..self.made(b.ty, &c) })
            }
            Ex::Un(op, x) => {
                let x = self.expr(x, None)?;
                match (*op, &x.ty) {
                    ("-", Int) => {
                        let v = self.val(&x);
                        let v = self.p.times(&v, &Lin::int(-1));
                        let goal = self.fits(&v);
                        self.check(goal, &format!("{} == INT64_MIN", x.c), pos, "integer overflow");
                        let c = self.temp(&Int, &format!("(i64)(0 - (u64){})", x.c));
                        known(c, Int, v)
                    }
                    ("-", Float) => plain(format!("(-({}))", x.c), Float),
                    ("-", t) if *t == sec(Int) => plain(format!("((i64)(0 - (u64){}))", x.c), t.clone()),
                    ("!", t) if *bare(t) == Bool => {
                        let c = self.truth(&x).not();
                        known(format!("((bool)({} ^ 1))", x.c), t.clone(), self.p.bool(c))
                    }
                    ("~", t) if *bare(t) == Int => plain(format!("(~{})", x.c), t.clone()),
                    (_, t) => fail(pos, format!("`{}` does not work on `{}`", op, self.show(t))),
                }
            }
            Ex::Bin(op @ ("&&" | "||"), a, b) => {
                let x = self.expr(a, None)?;
                self.want_bool(&x, a.pos, op)?;
                let c = self.temp(&Bool, &x.c);
                if is_secret(&x.ty) {
                    let y = self.expr(b, None)?;
                    self.want_bool(&y, b.pos, op)?;
                    return plain(format!("ct_bool({} {} {})", c, &op[..1], y.c), sec(Bool));
                }
                self.put(format!("if ({}{})", if *op == "&&" { "" } else { "!" }, c));
                self.open();
                let xt = self.truth(&x);
                let mark = self.p.facts.len();
                self.p.assume(if *op == "&&" { xt.clone() } else { xt.not() });
                let y = self.expr(b, None)?;
                self.want_bool(&y, b.pos, op)?;
                let yt = self.truth(&y);
                self.p.facts.truncate(mark);
                self.put(format!("{} = {};", c, y.c));
                self.close(false);
                let both = vec![xt, yt];
                let v = self.p.bool(if *op == "&&" { Cond::And(both) } else { Cond::Or(both) });
                known(c, y.ty, v)
            }
            Ex::Bin(op, a, b) => {
                let x = self.expr(a, None)?;
                // Gives `x == none` and `xs == []` a type.
                let y = self.expr(b, if matches!(*op, "==" | "!=") { Some(&x.ty) } else { None })?;
                self.binary(op, x, y, pos)
            }
            Ex::Arr(all) => {
                let mut t = match want {
                    Some(Arr(t)) => Some((**t).clone()),
                    _ => None,
                };
                if all.is_empty() && t.is_none() {
                    return fail(pos, "cannot tell what this `[]` holds; add a type, like `var xs: [int] = []`");
                }
                let mut ops = vec![];
                for e in all {
                    let op = self.expr(e, t.as_ref())?;
                    let op = match &t {
                        Some(t) => self.coerce(op, t, e.pos)?,
                        None => op,
                    };
                    self.not_void(&op, e.pos)?;
                    t = Some(op.ty.clone());
                    let op = self.own(op);
                    ops.push(op);
                }
                let ty = Arr(Box::new(t.unwrap()));
                self.need(&ty);
                let a = self.made(ty.clone(), &format!("{}_new({})", self.id(&ty), ops.len()));
                for (i, op) in ops.iter().enumerate() {
                    let v = self.take(op);
                    self.put(format!("{}->d[{}] = {};", a.c, i, v));
                }
                self.put(format!("{}->len = {};", a.c, ops.len()));
                let items = ops.iter().map(|op| self.val(op)).collect();
                let v = Some(self.p.items(items));
                Ok(Op { v, ..a })
            }
            Ex::Repeat(v, n) => {
                let t = match want {
                    Some(Arr(t)) => Some((**t).clone()),
                    _ => None,
                };
                let op = self.expr(v, t.as_ref())?;
                let op = match &t {
                    Some(t) => self.coerce(op, t, v.pos)?,
                    None => op,
                };
                self.not_void(&op, v.pos)?;
                let n = self.expect_index(n)?;
                let (x, nv) = (self.val(&op), self.val(&n));
                let goal = self.p.le(&Lin::default(), &nv);
                self.check(goal, &format!("{} < 0", n.c), pos, "negative array length");
                let v = Some(self.p.repeat(x, nv));
                let ty = Arr(Box::new(op.ty));
                self.need(&ty);
                let c = format!("{}_repeat({}, {})", self.id(&ty), op.c, n.c);
                Ok(Op { v, ..self.made(ty, &c) })
            }
            Ex::Map(all) => {
                let hide = |t: &Ty| if want.map_or(false, is_secret) { sec(t.clone()) } else { t.clone() };
                let (mut kt, mut vt) = match want.map(bare) {
                    Some(Map(k, v)) => (Some((**k).clone()), Some(hide(v))),
                    _ => (None, None),
                };
                if all.is_empty() && kt.is_none() {
                    return fail(pos, "cannot tell what this `[:]` holds; add a type, like `var m: [str: int] = [:]`");
                }
                let mut ops = vec![];
                for (k, v) in all {
                    let mut kop = self.expr(k, kt.as_ref())?;
                    if let Some(t) = &kt {
                        kop = self.coerce(kop, t, k.pos)?;
                    }
                    match &kop.ty {
                        Int | Str => {}
                        Secret(_) => return fail(k.pos, "a map key cannot be secret"),
                        _ => return fail(k.pos, "a map key must be `int` or `str`"),
                    }
                    let kop = self.own(kop);
                    let mut vop = self.expr(v, vt.as_ref())?;
                    if let Some(t) = &vt {
                        vop = self.coerce(vop, t, v.pos)?;
                    }
                    self.not_void(&vop, v.pos)?;
                    let vop = self.own(vop);
                    kt = Some(kop.ty.clone());
                    vt = Some(vop.ty.clone());
                    ops.push((kop, vop));
                }
                let ty = Map(Box::new(kt.unwrap()), Box::new(vt.unwrap()));
                self.need(&ty);
                let id = self.id(&ty);
                let m = self.made(ty, &format!("{}_new()", id));
                for (k, v) in &ops {
                    let (k, v) = (self.take(k), self.take(v));
                    self.put(format!("{0} = {1}_set({0}, {2}, {3});", m.c, id, k, v));
                }
                Ok(m)
            }
            Ex::Try(_) | Ex::Diverge(_) if self.contract > 0 => fail(pos, "a contract cannot leave the function"),
            Ex::Try(x) => {
                self.mut_ok = mut_ok;
                let want = want.map(|t| Box::new(t.clone())).map(|t| if let Res(_) = self.ret { Res(t) } else { Opt(t) });
                let op = self.expr(x, want.as_ref())?;
                let ret = self.ret.clone();
                let (test, t, r) = match (&op.ty, &ret) {
                    (Res(t), Res(_)) => (format!("{}.err", op.c), (**t).clone(), true),
                    (Opt(t), Opt(_)) => (format!("!{}.has", op.c), (**t).clone(), false),
                    (Res(_), _) => return fail(pos, "`?` on a result needs a function that returns a result, such as `-> void!`"),
                    (Opt(_), Res(_)) => {
                        return fail(pos, "`?` on an optional cannot make an error; write `x ?? return err(\"why\")`")
                    }
                    (Opt(_), _) => return fail(pos, "`?` on an optional needs a function that returns an optional"),
                    (t, _) => return fail(pos, format!("`?` works on `T?` and `T!`, not `{}`", self.show(t))),
                };
                let owned = op.owned;
                let c = self.take(&op);
                self.put(format!("if (UNLIKELY({})) {{", test));
                let ct = self.ctype(&ret);
                let out = self.fresh();
                self.put(format!("{} {} = {{0}};", ct, out));
                if r {
                    let e = if owned { format!("{}.err", c) } else { format!("ret_s({}.err)", c) };
                    self.put(format!("{0}.err = {1}; {0}.kind = {2}.kind;", out, e, c));
                }
                let whole = self.val(&op);
                let has = self.p.has(&whole);
                let has = self.p.truth(&has);
                let mark = self.p.facts.len();
                self.p.assume(has.not());
                let gone = if r { None } else { Some(self.p.optional(None)) };
                self.ensure(Some(Op { c: out.clone(), ty: ret.clone(), owned: false, stable: true, v: gone }), pos)?;
                self.p.facts.truncate(mark);
                self.p.assume(has);
                self.drops(0, None);
                self.put(format!("return {}; }}", out));
                if t == Void {
                    return plain(String::new(), Void);
                }
                let v = Some(self.p.inside(&whole, Self::range(&t)));
                if owned {
                    let new = self.made(t, &format!("{}.v", c));
                    self.same_via(&c, &new.c);
                    return Ok(Op { v, ..new });
                }
                Ok(Op { c: format!("{}.v", c), ty: t, owned: false, stable: op.stable, v })
            }
            Ex::Else(a, b) => {
                self.mut_ok = mut_ok;
                let a_op = self.expr(a, None)?;
                let (t, r) = match &a_op.ty {
                    Opt(t) => ((**t).clone(), false),
                    Res(t) => ((**t).clone(), true),
                    t => return fail(a.pos, format!("`??` needs an optional or result on the left, found `{}`", self.show(t))),
                };
                let whole = self.val(&a_op);
                let has = self.p.has(&whole);
                let has = self.p.truth(&has);
                let inside = self.p.inside(&whole, Self::range(&t));
                let a_op = self.own(a_op);
                let a_c = self.take(&a_op);
                let out = if t == Void {
                    String::new()
                } else {
                    let out = self.fresh();
                    let ct = self.ctype(&t);
                    self.put(format!("{} {};", ct, out));
                    out
                };
                self.put(if r { format!("if ({}.err)", a_c) } else { format!("if (!{}.has)", a_c) });
                self.open();
                if r {
                    self.put(format!("rel_s({}.err);", a_c));
                }
                let mut ended = false;
                let mut other = None;
                let (depth, mark) = (self.scopes.len(), self.p.facts.len());
                let before = self.values(depth);
                self.p.assume(has.not());
                match &b.k {
                    Ex::Diverge(_) if self.contract > 0 => return fail(b.pos, "a contract cannot leave the function"),
                    Ex::Diverge(s) => ended = self.statement_inner(s)?,
                    Ex::Call(f, _) if matches!(&f.k, Ex::Var(n) if n == "panic") => {
                        self.expr(b, None)?;
                        ended = true;
                    }
                    _ if t == Void => {
                        return fail(b.pos, "a `void!` has no value to replace; use `?? return`, `?? panic(...)` or `match`")
                    }
                    _ => {
                        let op = self.expect(b, &t)?;
                        other = Some(self.val(&op));
                        let v = self.give(op);
                        self.put(format!("{} = {};", out, v));
                    }
                }
                self.p.facts.truncate(mark);
                // `?? return xs.pop()` changes `xs`, but only when it leaves.
                self.set_values(depth, &before);
                self.close(ended);
                if t == Void {
                    self.p.assume(has);
                    return plain(String::new(), Void);
                }
                self.put(format!("else {} = {}.v;", out, a_c));
                let v = match other {
                    // The left side was there, or this point is not reached.
                    None => {
                        self.same_via(&a_c, &out);
                        self.p.assume(has);
                        inside
                    }
                    Some(b) if t == Int => {
                        let v = self.p.fresh(INT);
                        let left = Cond::And(vec![has.clone(), self.p.eq(&v, &inside)]);
                        let right = Cond::And(vec![has.not(), self.p.eq(&v, &b)]);
                        self.p.assume(Cond::Or(vec![left, right]));
                        v
                    }
                    Some(_) => self.p.fresh(Self::range(&t)),
                };
                Ok(Op { v: Some(v), ..self.held(t, out) })
            }
            Ex::If(c, a, b) => {
                let (c, truth) = self.condition(c, "`if`")?;
                let (out, start) = (self.fresh(), self.body.len());
                let (depth, mark) = (self.scopes.len(), self.p.facts.len());
                let before = self.values(depth);
                let mut t = want.cloned();
                let mut ways = vec![];
                for (e, way) in [(a, truth.clone()), (b, truth.not())] {
                    self.put(if ways.is_empty() { format!("if ({})", c) } else { "else".into() });
                    self.open();
                    self.p.assume(way.clone());
                    let mut op = self.expr(e, t.as_ref())?;
                    if let Some(t) = &t {
                        op = self.coerce(op, t, e.pos)?;
                    }
                    if op.ty == Void {
                        return fail(e.pos, "this has no value");
                    }
                    t = Some(op.ty.clone());
                    ways.push((way, self.val(&op)));
                    let v = self.give(op);
                    self.put(format!("{} = {};", out, v));
                    self.p.facts.truncate(mark);
                    self.set_values(depth, &before);
                    self.close(false);
                }
                Ok(self.one_of(out, t.unwrap(), ways, start))
            }
            Ex::Match(e, arms) => {
                self.mut_ok = mut_ok;
                let op = self.expr(e, None)?;
                let start = self.body.len();
                let mut value = ArmValue { out: self.fresh(), ty: want.cloned(), ways: vec![] };
                if self.match_arms(op, e.pos, arms, Some(&mut value), pos)? {
                    return fail(pos, "no arm of this `match` gives a value; write it as a statement of its own");
                }
                Ok(self.one_of(value.out, value.ty.unwrap(), value.ways, start))
            }
            Ex::All(name, a, b, body) => {
                let mut leaves = None;
                walk(&Node::E(body), &mut |n| if let Node::E(E { pos, k: Ex::Try(_) | Ex::Diverge(_) }) = n {
                    leaves = Some(*pos);
                });
                if let Some(pos) = leaves {
                    return fail(pos, "`all` cannot be left early");
                }
                let (a, b) = (self.expect(a, &Int)?, self.expect(b, &Int)?);
                let (lo, hi) = (self.val(&a), self.val(&b));
                let (a, b) = (self.temp(&Int, &a.c), self.temp(&Int, &b.c));
                let (out, i) = (self.temp(&Bool, "1"), self.fresh());
                let mark = self.p.facts.len();
                let x = self.p.any_index(&lo, &hi);
                self.put(format!("for (i64 {0} = {1}; {0} < {2} && {3}; {0}++)", i, a, b, out));
                self.open();
                self.bind(&[(name, i, Int, Some(x.clone()))], pos);
                let (c, truth) = self.condition(body, "`all`")?;
                self.put(format!("{} = {};", out, c));
                self.close(false);
                self.p.facts.truncate(mark);
                let all = self.p.all(&x, lo, hi, truth);
                known(out, Bool, self.p.bool(all))
            }
            Ex::Diverge(_) => unreachable!("only parsed after ??"),
            Ex::Call(f, args) => {
                self.mut_ok = mut_ok;
                let r = self.call(f, args, want, pos);
                self.mut_ok = false;
                r
            }
        }
    }

    /// The value of an `if` or `match`: `out`, which each branch has set. `start` is where to declare it, as only now its type is known.
    fn one_of(&mut self, out: String, t: Ty, ways: Vec<(Cond, Lin)>, start: usize) -> Op {
        let declare = format!("{} {};\n", self.ctype(&t), out);
        self.body.insert_str(start, &declare);
        let v = self.p.fresh(Self::range(&t));
        if t == Int {
            let ways = ways.into_iter().map(|(way, x)| Cond::And(vec![way, self.p.eq(&v, &x)])).collect();
            self.p.assume(Cond::Or(ways));
        }
        Op { v: Some(v), ..self.held(t, out) }
    }

    fn not_void(&self, op: &Op, pos: Pos) -> R<()> {
        if op.ty == Void {
            return fail(pos, "this has no value");
        }
        Ok(())
    }

    fn want_bool(&self, op: &Op, pos: Pos, what: &str) -> R<()> {
        if *bare(&op.ty) == Bool {
            return Ok(());
        }
        if op.ty == Bad {
            return fail(pos, "");
        }
        fail(pos, format!("`{}` needs a `bool`, found `{}`", what, self.show(&op.ty)))
    }

    fn literal(&mut self, b: &[u8]) -> String {
        let next = self.strings.len();
        let n = *self.strings.entry(b.to_vec()).or_insert(next);
        if n == next {
            writeln!(
                self.string_defs,
                "static struct {{ i64 rc, len, cap, secret; char d[{}]; }} s{} = {{IMMORTAL, {}, {}, 0, {}}};",
                b.len() + 1,
                n,
                b.len(),
                b.len(),
                c_string(b)
            )
            .unwrap();
        }
        format!("((Str *)&s{})", n)
    }

    fn string(&mut self, c: String, secret: bool) -> Op {
        let op = self.made(if secret { sec(Str) } else { Str }, &c);
        if secret {
            self.put(format!("str_mark({});", op.c));
        }
        op
    }

    /// Text of a value, for `str(x)` and interpolation.
    fn text(&mut self, op: Op, pos: Pos) -> R<Op> {
        let f = match &op.ty {
            Str => return Ok(op),
            Secret(t) if **t == Str => return Ok(op),
            Int => "str_int",
            Float => "str_float",
            Bool => "str_bool",
            Secret(t) => return fail(pos, format!("a secret `{}` cannot become text; reveal it with `Declassify`", self.show(t))),
            Bad => return fail(pos, ""),
            t => return fail(pos, format!("`{}` has no text form; format its parts instead", self.show(t))),
        };
        Ok(self.made(Str, &format!("{}({})", f, op.c)))
    }

    fn binary(&mut self, op: &str, a: Op, b: Op, pos: Pos) -> R<Op> {
        let secret = is_secret(&a.ty) || is_secret(&b.ty);
        let (x, y) = (&a.c, &b.c);
        let mark = |t: Ty| if secret { sec(t) } else { t };
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true, v: None });
        let (at, bt) = (bare(&a.ty).clone(), bare(&b.ty).clone());
        let cmp = matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=");
        let eq = matches!(op, "==" | "!=");
        if at == bt {
            let (xv, yv) = (self.val(&a), self.val(&b));
            let known = |c: String, ty: Ty, v: Lin| Ok(Op { c, ty, owned: false, stable: true, v: Some(v) });
            match &at {
                Int if matches!(op, "+" | "-" | "*") && !secret => {
                    let f = match op {
                        "+" => "add",
                        "-" => "sub",
                        _ => "mul",
                    };
                    let v = match op {
                        "+" => self.p.plus(&xv, &yv),
                        "-" => {
                            let minus = self.p.times(&yv, &Lin::int(-1));
                            self.p.plus(&xv, &minus)
                        }
                        _ => self.p.times(&xv, &yv),
                    };
                    let goal = self.fits(&v);
                    // Wraps, so that the result is defined even if the prover were wrong.
                    let c = self.temp(&Int, &format!("(i64)((u64){} {} (u64){})", x, op, y));
                    self.check(goal, &format!("__builtin_{}_overflow({}, {}, &{})", f, x, y, c), pos, "integer overflow");
                    return known(c, Int, v);
                }
                Int if matches!(op, "+" | "-" | "*" | "+%" | "-%" | "*%") => {
                    let c = self.temp(&Int, &format!("(i64)((u64){} {} (u64){})", x, &op[..1], y));
                    return plain(c, mark(Int));
                }
                Int if matches!(op, "/" | "%") => {
                    if secret {
                        return fail(pos, format!("`{}` on a secret is not allowed: its timing would reveal the value", op));
                    }
                    let goal = Cond::Or(vec![self.p.lt(&yv, &Lin::default()), self.p.lt(&Lin::default(), &yv)]);
                    self.check(goal, &format!("{} == 0", y), pos, "division by zero");
                    let low = Lin::int(i64::MIN as i128);
                    let goal = Cond::Or(vec![self.p.le(&yv, &Lin::int(-2)), self.p.le(&Lin::default(), &yv), self.p.lt(&low, &xv)]);
                    self.check(goal, &format!("{} == -1 && {} == INT64_MIN", y, x), pos, "integer overflow");
                    let c = self.temp(&Int, &format!("{} {} {}", x, op, y));
                    let (q, rest) = self.p.divide(&xv, &yv);
                    return known(c, Int, if op == "/" { q } else { rest });
                }
                Int if op == "&" && !secret => return known(format!("({} & {})", x, y), Int, self.p.mask(&xv, &yv)),
                Int if matches!(op, "&" | "|" | "^") => return plain(format!("({} {} {})", x, op, y), mark(Int)),
                Int if matches!(op, "<<" | ">>") => {
                    if is_secret(&b.ty) {
                        return fail(pos, "a shift amount cannot be secret");
                    }
                    let goal = Cond::And(vec![self.p.le(&Lin::default(), &yv), self.p.le(&yv, &Lin::int(63))]);
                    self.check(goal, &format!("(u64){} > 63", y), pos, "shift amount out of range");
                    let c = if op == "<<" { format!("(i64)((u64){} << {})", x, y) } else { format!("{} >> {}", x, y) };
                    let c = self.temp(&Int, &c);
                    if op == ">>" && !secret {
                        return known(c, Int, self.p.shift(&xv, &yv));
                    }
                    return plain(c, mark(Int));
                }
                Int if cmp && !secret => {
                    let t = match op {
                        "==" => self.p.eq(&xv, &yv),
                        "!=" => self.p.eq(&xv, &yv).not(),
                        "<" => self.p.lt(&xv, &yv),
                        "<=" => self.p.le(&xv, &yv),
                        ">" => self.p.lt(&yv, &xv),
                        _ => self.p.le(&yv, &xv),
                    };
                    return known(format!("({} {} {})", x, op, y), Bool, self.p.bool(t));
                }
                Float if cmp && !secret => {
                    let f = match op {
                        "==" => "f==",
                        "!=" => "f!=",
                        "<" => "f<",
                        "<=" => "f<=",
                        ">" => "f>",
                        _ => "f>=",
                    };
                    let v = self.p.term(f, vec![xv, yv], prove::BIT);
                    return known(format!("({} {} {})", x, op, y), Bool, v);
                }
                Int if cmp => {
                    let c = format!("{} {} {}", x, op, y);
                    return plain(if secret { format!("ct_bool({})", c) } else { format!("({})", c) }, mark(Bool));
                }
                Bool if eq => {
                    let c = format!("{} {} {}", x, op, y);
                    if !secret {
                        let same = self.equal_values(&xv, &yv, &Bool);
                        return known(format!("({})", c), Bool, self.p.bool(if op == "==" { same } else { same.not() }));
                    }
                    return plain(if secret { format!("ct_bool({})", c) } else { format!("({})", c) }, mark(Bool));
                }
                Float if matches!(op, "+" | "-" | "*" | "/") && !secret => return plain(format!("({} {} {})", x, op, y), Float),
                Str if op == "+" => {
                    let c = format!("str_join(2, (Str *[]){{ {}, {} }})", x, y);
                    let n = self.p.len(&xv, 1 << 56);
                    let m = self.p.len(&yv, 1 << 56);
                    let n = self.p.plus(&n, &m);
                    return Ok(Op { v: Some(self.p.sized(n)), ..self.string(c, secret) });
                }
                Str if eq => {
                    let f = if secret { "str_ct_eq" } else { "str_eq" };
                    let c = self.temp(&Bool, &format!("{}({}, {}) {} 1", f, x, y, op));
                    let t = self.p.same(&xv, &yv, Some(1 << 56));
                    return known(c, mark(Bool), self.p.bool(if op == "==" { t } else { t.not() }));
                }
                Str if cmp && !secret => {
                    let c = self.temp(&Bool, &format!("str_cmp({}, {}) {} 0", x, y, op));
                    return plain(c, Bool);
                }
                _ if eq && !secret && a.ty == b.ty && self.comparable(&at, &mut vec![]) => {
                    let same = self.equals(&at, x, y);
                    let c = self.temp(&Bool, &format!("{} {} 1", same, op));
                    let t = self.equal_values(&xv, &yv, &at);
                    return known(c, Bool, self.p.bool(if op == "==" { t } else { t.not() }));
                }
                _ => {}
            }
        }
        if a.ty == Bad || b.ty == Bad {
            return fail(pos, "");
        }
        let hint = match (&at, &bt) {
            (Int, Float) | (Float, Int) => "; convert one side with `float(...)` or `int(...)`",
            (Str, _) | (_, Str) if op == "+" && at != bt => "; convert it with `str(...)` or use \"{x}\"",
            (Opt(_), _) | (_, Opt(_)) => "; unwrap the optional with `??`, `?` or `match`",
            (Res(_), _) | (_, Res(_)) => "; unwrap the result with `?`, `??` or `match`",
            _ if eq && at == bt => "; it holds a secret, a result, a function or a capability",
            (Struct(i), _) if cmp && at == bt && self.opaque.contains(i) => "; with an interface, as in `<T: Ordered>`, write `a.before(b)`",
            _ => "",
        };
        fail(pos, format!("`{}` does not work on `{}` and `{}`{}", op, self.show(&a.ty), self.show(&b.ty), hint))
    }

    // ------------------------------------------------------------ calls

    /// Whether an expression names a module or an enum rather than a value.
    fn space(&self, e: &E) -> Option<Space> {
        match &e.k {
            Ex::Var(n) if self.local(n).is_none() => {
                if let Some(Sym::Enum(i)) = self.names[self.module].get(n) {
                    return Some(Space::Enum(*i));
                }
                self.mods[self.module].uses.get(n).map(|m| Space::Module(*m))
            }
            Ex::Field(b, n) => match self.space(b)? {
                Space::Module(m) => match self.names[m].get(n) {
                    Some(Sym::Enum(i)) => Some(Space::Enum(*i)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    fn no_names(&self, args: &[Arg]) -> R<()> {
        for a in args {
            if a.name.is_some() || a.is_mut {
                return fail(a.e.pos, "arguments here are plain values, with no name or `mut`");
            }
        }
        Ok(())
    }

    fn arity(&self, name: &str, args: &[Arg], n: usize, pos: Pos) -> R<()> {
        if args.len() != n {
            return fail(pos, format!("`{}` takes {} argument(s), found {}", name, n, args.len()));
        }
        Ok(())
    }

    fn variant(&mut self, i: usize, n: &str, args: Option<&[Arg]>, pos: Pos) -> R<Op> {
        let d = &self.enums[i];
        self.visible(d.module, &d.name, pos)?;
        let v = match d.variants.iter().position(|v| v.0 == n) {
            Some(v) => v,
            None => {
                let hint = closest(n, d.variants.iter().map(|v| &v.0[..]));
                return fail(pos, format!("`{}` has no variant `{}`{}", d.name, n, hint));
            }
        };
        let types = d.variants[v].1.clone();
        let (module, name) = (d.module, d.name.clone());
        let ty = Enum(i);
        self.need(&ty);
        if types.is_empty() {
            if args.is_some() {
                return fail(pos, format!("`{}` holds no values; write it without parentheses", n));
            }
            let c = if self.simple_enum(i) { format!("INT64_C({})", v) } else { format!("((struct {0} *)&{0}_unit[{1}])", self.id(&ty), v) };
            return Ok(Op { c, ty, owned: false, stable: true, v: None });
        }
        let args = args.unwrap_or(&[]);
        self.arity(n, args, types.len(), pos)?;
        self.no_names(args)?;
        let mut ops = vec![];
        for (a, t) in args.iter().zip(&types) {
            let op = self.expect(&a.e, t)?;
            self.put_in(module, &name, t, &op.c, &a.e);
            let op = self.own(op);
            ops.push(op);
        }
        let e = self.made(ty.clone(), &format!("{}_new({})", self.id(&ty), v));
        for (j, op) in ops.iter().enumerate() {
            let c = self.take(op);
            self.put(format!("{}->v{}.a{} = {};", e.c, v, j, c));
        }
        Ok(e)
    }

    fn call(&mut self, f: &E, args: &[Arg], want: Option<&Ty>, pos: Pos) -> R<Op> {
        let mut_ok = std::mem::take(&mut self.mut_ok);
        let sym = match &f.k {
            Ex::Var(n) => {
                if self.local(n).is_some() {
                    return self.call_value(f, n, args, pos);
                }
                if let ("old", true, [Arg { e: E { k: Ex::Var(x), .. }, .. }]) = (&n[..], self.contract > 0, args) {
                    let name = format!("old {}", x);
                    return match self.local(&name).or_else(|| self.old.iter().find(|l| l.name == name)) {
                        Some(l) => Ok(Op { c: l.c.clone(), ty: l.ty.clone(), owned: false, stable: true, v: Some(l.v.clone()) }),
                        None => fail(pos, "`old(x)` is the value of a `mut` parameter before the call; it only works in an `ensures`, `invariant` or `prove`"),
                    };
                }
                // For the standard library alone, where a public text gives a public hash or base64.
                if n == "public" && self.mods[self.module].builtin {
                    self.arity(n, args, 1, pos)?;
                    let op = self.expr(&args[0].e, None)?;
                    return Ok(Op { ty: bare(&op.ty).clone(), ..op });
                }
                if BUILTINS.contains(&&n[..]) {
                    self.no_names(args)?;
                    return self.builtin(n, args, want, pos);
                }
                let known = self.everywhere(n);
                match self.names[self.module].get(n).or_else(|| known.and_then(|m| self.names[m].get(n))) {
                    Some(s) => s.clone(),
                    None => return fail(pos, format!("unknown function `{}`{}", n, self.suggest(n))),
                }
            }
            Ex::Field(b, n) => match self.space(b) {
                Some(Space::Enum(i)) => return self.variant(i, n, Some(args), pos),
                Some(Space::Module(m)) => match self.visible(m, n, pos).map(|_| self.names[m].get(n))? {
                    Some(s) => s.clone(),
                    None => {
                        let hint = closest(n, self.public(m));
                        return fail(pos, format!("module `{}` has no function `{}`{}", self.mods[m].file, n, hint));
                    }
                },
                // A field that holds a function.
                None if matches!(self.peek_type(f).map(|t| bare(&t).clone()), Some(Func(..))) => return self.call_value(f, n, args, pos),
                None => {
                    self.mut_ok = mut_ok;
                    return self.method(b, n, args, want, f.pos);
                }
            },
            _ => return self.call_value(f, "this", args, pos),
        };
        match sym {
            Sym::Fn(i) => {
                let i = self.version(i, None, args, want, pos)?;
                self.invoke(i, First::None, args, mut_ok, pos)
            }
            Sym::Struct(i) => {
                let (name, fields) = (self.structs[i].name.clone(), self.structs[i].fields.clone());
                let s = &self.structs[i];
                if s.module != self.module && !s.private.is_empty() {
                    return fail(pos, format!("`{}` has private fields, so only `{}` can make one", name, self.mods[s.module].file));
                }
                if let Some(a) = args.iter().find(|a| a.name.is_none() || a.is_mut) {
                    return fail(a.e.pos, format!("name every field, like `{}({}: ...)`", name, fields.get(0).map_or("x", |f| &f.0)));
                }
                let (i, fields) = if s.args.is_empty() { (i, fields) } else {
                    let own = Struct(i);
                    let pairs = args.iter().map(|a| Ok((&a.e, self.field(&own, a.name.as_ref().unwrap(), a.e.pos)?.1))).collect::<R<Vec<_>>>()?;
                    if let Some(f) = fields.iter().find(|f| !args.iter().any(|a| a.name.as_ref() == Some(&f.0))) {
                        return fail(pos, format!("field `{}` of `{}` is missing", f.0, name));
                    }
                    let types = self.type_args(i);
                    let unclear = format!("cannot tell what `{{T}}` of `{}` is here; say it, like `let x: {} = ...`", name, self.show(&own));
                    let args = self.infer(&name, &types, None, &pairs, want.map(|w| (&own, w)), &unclear, pos)?;
                    let i = self.kind_for(i, args);
                    self.settle();
                    (i, self.structs[i].fields.clone())
                };
                let mut given: Vec<Option<Op>> = fields.iter().map(|_| None).collect();
                for a in args {
                    let n = a.name.as_ref().unwrap();
                    let (j, t) = self.field(&Struct(i), n, a.e.pos)?;
                    if given[j].is_some() {
                        return fail(a.e.pos, format!("field `{}` is given twice", n));
                    }
                    let op = self.expect(&a.e, &t)?;
                    self.put_in(self.structs[i].module, &name, &t, &op.c, &a.e);
                    given[j] = Some(self.own(op));
                }
                let mut c = vec![];
                for (g, f) in given.iter().zip(&fields) {
                    match g {
                        Some(op) => c.push(self.take(op)),
                        None => return fail(pos, format!("field `{}` of `{}` is missing", f.0, name)),
                    }
                }
                let text = if c.is_empty() { "{0}".to_string() } else { format!("{{ {} }}", c.join(", ")) };
                let all = given.iter().flatten().map(|op| self.val(op)).collect();
                let v = Some(self.p.structure(all));
                Ok(Op { v, ..self.made(Struct(i), &text) })
            }
            Sym::Enum(i) => fail(pos, format!("name a variant, like `{}.{}`", self.enums[i].name, self.enums[i].variants[0].0)),
            Sym::Interface(i) => fail(pos, format!("`{}` is an interface, so there is nothing to call or make", self.interfaces[i].name)),
            Sym::Const(_) => fail(pos, "a const cannot be called"),
        }
    }

    /// A function as a value. It holds nothing else, so it cannot hide a capability from the audit.
    fn function_value(&mut self, i: usize, pos: Pos) -> R<Op> {
        let d = &self.fns[i];
        let why = if self.generics.contains_key(&i) {
            "is generic"
        } else if !d.requires.is_empty() {
            "has a `requires`, which a call through a value could not keep"
        } else if d.params.iter().any(|p| p.1) {
            "has a `mut` parameter"
        } else if d.params.iter().any(|p| self.has_cap(&p.2)) {
            "takes a capability"
        } else {
            let ty = Func(d.params.iter().map(|p| p.2.clone()).collect(), Box::new(d.ret.clone()));
            self.calls.insert((self.fns[self.current].of, i));
            self.need(&ty);
            return Ok(Op { c: format!("f{}", i), ty, owned: false, stable: true, v: Some(Lin::int(i as i128)) });
        };
        fail(pos, format!("`{}` {}, so it can only be called by name", d.name, why))
    }
    /// Calls what a variable, a field or another expression holds.
    fn call_value(&mut self, f: &E, name: &str, args: &[Arg], pos: Pos) -> R<Op> {
        self.no_names(args)?;
        let op = self.expr(f, None)?;
        let (params, ret) = match &op.ty {
            Func(params, ret) => (params.clone(), (**ret).clone()),
            Bad => return fail(pos, ""),
            Secret(_) => return fail(pos, "which function this is, is secret, so it cannot be called: what it does would tell"),
            t => return fail(pos, format!("`{}` is a value of type `{}`, not a function", name, self.show(t))),
        };
        if self.contract > 0 {
            return fail(pos, "a contract cannot call a function value; it can pass one to a function");
        }
        self.arity(name, args, params.len(), pos)?;
        let mut cs = vec![];
        // Like any function without capabilities or `mut`, it always gives the same result for the same arguments.
        let mut key = vec![self.val(&op)];
        for (a, t) in args.iter().zip(&params) {
            let a = self.expect(&a.e, t)?;
            key.push(self.val(&a));
            cs.push(a.c);
        }
        cs.insert(0, self.frame(name, pos));
        let c = format!("{}({})", op.c, cs.join(", "));
        if ret == Void {
            self.put(c + ";");
            return Ok(Op { c: String::new(), ty: Void, owned: false, stable: true, v: None });
        }
        let v = Some(self.p.term("call", key, Self::range(&ret)));
        Ok(Op { v, ..self.made(ret, &c) })
    }
    /// The type parameters of a struct by name, and what they are in this version of it.
    fn type_args(&self, i: usize) -> Vec<(String, Ty)> {
        let s = &self.structs[i];
        self.structs[s.of].args.iter().map(|t| self.show(t)).zip(s.args.iter().cloned()).collect()
    }
    /// The version of a generic struct for these types. It has no fields until `settle`.
    fn kind_for(&mut self, i: usize, args: Vec<Ty>) -> usize {
        if let Some(n) = self.kinds.get(&(i, args.clone())) {
            return *n;
        }
        let s = &self.structs[i];
        if self.kinds.keys().filter(|k| k.0 == i).count() >= MAX_KINDS {
            self.late.push((s.pos, format!("`{}` would be needed for more than {} types; does it hold itself with a larger type each time?", s.name, MAX_KINDS)));
            return i;
        }
        let n = self.structs.len();
        let generic = args.iter().any(|t| self.generic(t));
        let s = StructDef { name: s.name.clone(), label: self.label(&s.name, &args), module: s.module, private: s.private.clone(), pos: s.pos, fields: vec![], args: args.clone(), of: i, generic };
        self.structs.push(s);
        self.kinds.insert((i, args), n);
        n
    }
    fn label(&self, name: &str, args: &[Ty]) -> String {
        let args = args.iter().map(|t| self.show(t)).collect::<Vec<_>>().join(", ");
        // Types that hold one another could make this as long as memory allows.
        format!("{}<{}>", name, if args.len() > 200 { "..." } else { &args })
    }
    fn fill_fields(&mut self) {
        // Their fields can need further versions, which join at the end.
        while self.filled < self.structs.len() {
            let s = &self.structs[self.filled];
            if s.of != self.filled {
                let found = self.structs[s.of].args.iter().cloned().zip(s.args.iter().cloned()).collect();
                let fields = self.structs[s.of].fields.clone();
                let fields = fields.into_iter().map(|(n, t)| (n, self.fill(&t, &found))).collect();
                self.structs[self.filled].fields = fields;
            }
            self.filled += 1;
        }
    }
    /// Completes new structs. Whether a value needs counting is not known before this, so it comes before any code for one.
    fn settle(&mut self) {
        self.fill_fields();
        let new = self.facts.len()..self.structs.len();
        self.facts.resize(self.structs.len(), None);
        for i in new {
            if self.fact(i).size > MAX_STRUCT && self.late.is_empty() {
                self.late.push((self.structs[i].pos, format!("`{}` is over 64 KB; hold large parts in an array", self.show(&Struct(i)))));
            }
        }
    }
    /// Checks that `t` can stand for the type parameter `n` of `of`.
    fn plain_type(&self, of: &str, n: &str, t: &Ty, pos: Pos) -> R<()> {
        if self.holds(t, &Bad) {
            return fail(pos, "");
        }
        if !self.comparable(t, &mut vec![]) {
            return fail(pos, format!("`{}` of `{}` would be `{}`; it can be any type that `==` compares, so nothing with a secret, a result, a function or a capability",
                n, of, self.show(t)));
        }
        Ok(())
    }
    /// What the type parameters of `of` are: told by the value before the dot, then by the arguments from left to right, then by
    /// the type that is wanted. Each comes with the type that `of` gives it.
    fn infer(&mut self, of: &str, types: &[(String, Ty)], first: Option<(&Ty, &Ty)>, args: &[(&E, Ty)], want: Option<(&Ty, &Ty)>, unclear: &str, pos: Pos) -> R<Vec<Ty>> {
        let mut found = HashMap::new();
        if let Some((p, t)) = first {
            self.fit(p, bare(t), &mut found);
        }
        let mut silent = None;
        for (e, p) in args {
            if types.iter().any(|t| self.holds(p, &t.1) && !found.contains_key(&t.1)) {
                match self.type_of(e) {
                    Some(t) => self.fit(p, &t, &mut found),
                    None => silent = silent.or(Some(*e)),
                }
            }
        }
        if let Some((p, t)) = want {
            self.fit(p, bare(t), &mut found);
        }
        let mut given = vec![];
        for (n, t) in types {
            let t = match found.remove(t) {
                Some(t) => t,
                None => {
                    // Its own error says more.
                    if let Some(e) = silent {
                        self.expr(e, None)?;
                    }
                    return fail(pos, unclear.replace("{T}", n));
                }
            };
            self.plain_type(of, n, &t, pos)?;
            given.push(t);
        }
        for ((n, own), t) in types.iter().zip(&given) {
            if let Some(i) = self.limit_of(own) {
                if let Err(why) = self.fits_interface(t, i) {
                    return fail(pos, format!("`{}` of `{}` would be `{}`, which does not fit `{}`: {}", n, of, self.show(t), self.interfaces[i].name, why));
                }
            }
        }
        Ok(given)
    }
    /// The version of a function for these arguments, and for the type of the value before the dot if it is called as a method.
    fn version(&mut self, i: usize, first: Option<&Ty>, args: &[Arg], want: Option<&Ty>, pos: Pos) -> R<usize> {
        let types = match self.generics.get(&i) {
            Some(g) => g.types.clone(),
            None => return Ok(i),
        };
        let d = self.fns[i].clone();
        let skip = first.is_some() as usize;
        self.arity(&d.name, args, d.params.len() - skip, pos)?;
        let pairs: Vec<_> = args.iter().map(|a| &a.e).zip(d.params[skip..].iter().map(|p| p.2.clone())).collect();
        let params = d.params.iter().map(|p| format!("`{}: {}`", p.0, self.show(&p.2))).collect::<Vec<_>>().join(", ");
        let unclear = if types.iter().all(|t| d.params.iter().any(|p| self.holds(&p.2, &t.1))) {
            format!("cannot tell what `{{T}}` of `{}` is here; its parameters are {}", d.name, params)
        } else {
            format!("cannot tell what `{{T}}` of `{}` is here; say what it gives, like `let x: {} = ...`", d.name, self.show(&d.ret))
        };
        let given = self.infer(&d.name, &types, first.map(|t| (&d.params[0].2, t)), &pairs, want.map(|t| (&d.ret, t)), &unclear, pos)?;
        self.version_for(i, types, given, pos)
    }
    fn version_for(&mut self, i: usize, types: Vec<(String, Ty)>, given: Vec<Ty>, pos: Pos) -> R<usize> {
        let d = self.fns[i].clone();
        if let Some(n) = self.versions.get(&(i, given.clone())) {
            return Ok(*n);
        }
        if self.versions.keys().filter(|k| k.0 == i).count() > MAX_VERSIONS {
            return fail(pos, format!("`{}` would be needed for more than {} types; does it call itself with a larger type each time?", d.name, MAX_VERSIONS));
        }
        let found = types.into_iter().map(|t| t.1).zip(given.iter().cloned()).collect();
        let params = d.params.iter().map(|p| (p.0.clone(), p.1, self.fill(&p.2, &found))).collect();
        let ret = self.fill(&d.ret, &found);
        self.settle();
        let n = self.fns.len();
        self.fns.push(FnDef { params, ret, ..d });
        self.versions.insert((i, given.clone()), n);
        // A generic function that calls another with its own `T` needs no code for that.
        if !given.iter().any(|t| self.generic(t)) {
            self.queue.push((n, given));
        }
        Ok(n)
    }
    /// The type of an argument, if it has one of its own: `[]` does not.
    fn type_of(&mut self, e: &E) -> Option<Ty> {
        let key = (e as *const E, e.pos.line, e.pos.col);
        // A contract is a copy, so the address of a part of it can come back with another meaning.
        if self.contract == 0 {
            if let Some(t) = self.arg_types.get(&key) {
                return t.clone();
            }
        }
        self.trial += 1;
        let t = self.dry(|g| g.expr(e, None).ok().map(|op| op.ty));
        self.trial -= 1;
        if self.contract == 0 {
            self.arg_types.insert(key, t.clone());
        }
        t
    }
    /// Whether a type parameter is in it.
    fn generic(&self, t: &Ty) -> bool {
        match t {
            Struct(i) => self.structs[*i].generic,
            Secret(t) | Arr(t) | Opt(t) | Res(t) => self.generic(t),
            Map(_, t) => self.generic(t),
            Func(params, ret) => params.iter().any(|t| self.generic(t)) || self.generic(ret),
            _ => false,
        }
    }
    /// Whether `part`, a type parameter or `Bad`, is `t` or in it, not counting the fields of structs and enums.
    fn holds(&self, t: &Ty, part: &Ty) -> bool {
        t == part
            || match t {
                Secret(t) | Arr(t) | Opt(t) | Res(t) => self.holds(t, part),
                Map(k, v) => self.holds(k, part) || self.holds(v, part),
                Func(params, ret) => params.iter().any(|p| self.holds(p, part)) || self.holds(ret, part),
                Struct(i) => self.structs[*i].generic && self.structs[*i].args.iter().any(|t| self.holds(t, part)),
                _ => false,
            }
    }
    /// Puts real types where the type parameters are. New structs in it need `settle`.
    fn fill(&mut self, t: &Ty, found: &HashMap<Ty, Ty>) -> Ty {
        match t {
            Arr(t) => Arr(Box::new(self.fill(t, found))),
            Opt(t) => Opt(Box::new(self.fill(t, found))),
            Res(t) => Res(Box::new(self.fill(t, found))),
            Map(k, v) => Map(k.clone(), Box::new(self.fill(v, found))),
            Func(params, ret) => Func(params.iter().map(|p| self.fill(p, found)).collect(), Box::new(self.fill(ret, found))),
            Struct(i) if !self.structs[*i].args.is_empty() => {
                let (of, args) = (self.structs[*i].of, self.structs[*i].args.clone());
                let args = args.iter().map(|t| self.fill(t, found)).collect();
                Struct(self.kind_for(of, args))
            }
            t => found.get(t).unwrap_or(t).clone(),
        }
    }
    /// Finds what the type parameters in `p` stand for, given the type of the argument. The first find counts.
    fn fit(&self, p: &Ty, t: &Ty, found: &mut HashMap<Ty, Ty>) {
        match (p, t) {
            (Struct(i), t) if self.opaque.contains(i) => {
                found.entry(p.clone()).or_insert_with(|| t.clone());
            }
            (Arr(p), Arr(t)) | (Opt(p), Opt(t)) | (Res(p), Res(t)) => self.fit(p, t, found),
            (Map(_, p), Map(_, t)) => self.fit(p, t, found),
            (Struct(p), Struct(t)) if self.structs[*p].of == self.structs[*t].of => {
                self.structs[*p].args.iter().zip(&self.structs[*t].args).for_each(|(p, t)| self.fit(p, t, found));
            }
            (Func(ps, p), Func(ts, t)) => {
                ps.iter().zip(ts).for_each(|(p, t)| self.fit(p, t, found));
                self.fit(p, t, found)
            }
            _ => {}
        }
    }
    /// A struct that nothing is known of.
    fn unknown_type(&mut self, name: &str, module: usize, pos: Pos) -> Ty {
        let i = self.structs.len();
        self.opaque.insert(i);
        // One field that nothing can name, as an empty struct would be equal to every other.
        let fields = vec![(String::new(), Str)];
        self.structs.push(StructDef { name: name.into(), label: name.into(), module, private: vec![], pos, fields, args: vec![], of: i, generic: true });
        Struct(i)
    }
    /// Reads the interface in `<T: Ordered>`. While the body is checked, its functions are methods of `T`.
    fn limit(&mut self, name: &str, limit: &TyEx, pos: Pos) -> R<()> {
        let (m, n, pos) = match limit {
            TyEx::Name(None, n, pos) => (self.module, n, *pos),
            TyEx::Name(Some(a), n, pos) => match self.mods[self.module].uses.get(a) {
                Some(m) => (*m, n, *pos),
                None => return fail(*pos, format!("unknown module `{}`", a)),
            },
            _ => return fail(pos, format!("what `{}` has to fit must be the name of an interface, like `Ordered`", name)),
        };
        self.visible(m, n, pos)?;
        let i = match self.names[m].get(n) {
            Some(Sym::Interface(i)) => *i,
            _ => {
                let all = self.names[m].iter().filter(|n| matches!(n.1, Sym::Interface(_))).map(|n| &n.0[..]);
                return fail(pos, format!("`{}` is not an interface{}", n, closest(n, all)));
            }
        };
        let own = match self.given.iter().find(|g| g.0 == name) {
            Some((_, Struct(own))) => *own,
            _ => return Ok(()),
        };
        let mut fns = HashMap::new();
        for s in self.wanted(i, &Struct(own)) {
            let of = self.fns.len();
            fns.insert(s.name.clone(), of);
            self.fns.push(FnDef { name: s.name, of, params: s.params, ret: s.ret, pos: s.pos, module: self.module, requires: vec![], ensures: vec![] });
        }
        self.limits.insert(own, (i, fns));
        Ok(())
    }
    /// The functions that an interface asks of the type `t`.
    fn wanted(&mut self, interface: usize, t: &Ty) -> Vec<Signature> {
        let found = [(self.interfaces[interface].own.clone(), t.clone())].iter().cloned().collect();
        let mut all = self.interfaces[interface].fns.clone();
        for s in &mut all {
            s.params.iter_mut().for_each(|p| p.2 = self.fill(&p.2, &found));
            s.ret = self.fill(&s.ret, &found);
        }
        all
    }
    fn limit_of(&self, t: &Ty) -> Option<usize> {
        if let Struct(i) = t { self.limits.get(i).map(|l| l.0) } else { None }
    }
    /// Whether the module of a type has all functions that an interface asks for. If not, says why.
    fn fits_interface(&mut self, t: &Ty, interface: usize) -> Result<(), String> {
        // Types that hold one another would otherwise be looked at exponentially often.
        if self.fitting.contains(&(t.clone(), interface)) {
            return Ok(());
        }
        for s in self.wanted(interface, t) {
            if matches!(t, Int | Float | Str) && s.name == "before" && s.ret == Bool && s.params.len() == 2 && s.params[1].2 == *t {
                continue;
            }
            let text = self.signature(&s.name, &s.params, &s.ret);
            let (i, module) = match self.own_method(t, &s.name) {
                Some(m) => m,
                None => {
                    return Err(match t {
                        Struct(i) if self.opaque.contains(i) => format!("it needs `{}`, so give `{}` an interface that has it", text, self.show(t)),
                        Struct(_) | Enum(_) if *t != Enum(self.error_kind) => {
                            let module = if let Struct(i) = t { self.structs[*i].module } else if let Enum(i) = t { self.enums[*i].module } else { 0 };
                            format!("`{}`, which defines it, has no `{}`", self.mods[module].file, text)
                        }
                        _ => format!("it needs `{}`, and only structs and enums have functions of their own; `int`, `float` and `str` have `before`", text),
                    })
                }
            };
            if let Struct(i) = t {
                if self.structs[*i].fields.iter().any(|f| f.0 == s.name && matches!(f.1, Func(..))) {
                    return Err(format!("its field `{}` goes before a function of that name", s.name));
                }
            }
            if self.private.contains(&(module, s.name.clone())) {
                return Err(format!("`{}` is private", s.name));
            }
            if !self.fns[i].requires.is_empty() {
                return Err(format!("`{}` has a `requires`, which the interface does not tell of", s.name));
            }
            let d = self.fns[i].clone();
            let same = match self.told_by(i, t) {
                Some((types, given)) => {
                    for ((_, own), t) in types.iter().zip(&given) {
                        if let Some(i) = self.limit_of(own) {
                            self.fits_interface(t, i).map_err(|why| format!("its `{}` needs `{}` to fit `{}`: {}", s.name, self.show(t), self.interfaces[i].name, why))?;
                        }
                    }
                    let found = types.into_iter().map(|t| t.1).zip(given).collect();
                    let params: Vec<_> = d.params.iter().map(|p| (p.1, self.fill(&p.2, &found))).collect();
                    self.fill(&d.ret, &found) == s.ret && params.len() == s.params.len() && params.iter().zip(&s.params).all(|(p, q)| !p.0 && p.1 == q.2)
                }
                None => false,
            };
            if !same {
                return Err(format!("it needs `{}`, not `{}`", text, self.signature(&d.name, &d.params, &d.ret)));
            }
        }
        self.settle();
        self.fitting.insert((t.clone(), interface));
        Ok(())
    }
    /// The type parameters of a function and what they are for a first argument of this type, if that tells all of them.
    fn told_by(&self, i: usize, t: &Ty) -> Option<(Vec<(String, Ty)>, Vec<Ty>)> {
        let types = self.generics.get(&i).map_or(vec![], |g| g.types.clone());
        let mut found = HashMap::new();
        self.fit(&self.fns[i].params[0].2, t, &mut found);
        let given = types.iter().map(|t| found.get(&t.1).cloned()).collect::<Option<Vec<_>>>()?;
        Some((types, given))
    }
    fn signature(&self, name: &str, params: &[(String, bool, Ty)], ret: &Ty) -> String {
        let params: Vec<_> = params.iter().map(|p| format!("{}: {}{}", p.0, if p.1 { "mut " } else { "" }, self.show(&p.2))).collect();
        let ret = if *ret == Void { String::new() } else { format!(" -> {}", self.show(ret)) };
        format!("fn {}({}){}", name, params.join(", "), ret)
    }
    /// Declares the names in `fn f<T, U>`.
    fn type_params<'n>(&mut self, names: impl Iterator<Item = &'n String>, module: usize, pos: Pos) {
        for n in names {
            if n == "_" || TYPE_NAMES.contains(&&n[..]) || self.names[module].contains_key(n) || self.mods[module].uses.contains_key(n)
                || self.given.iter().any(|g| g.0 == *n)
            {
                self.report(pos, format!("`{}` already means something else, so it cannot name a type parameter", n));
                continue;
            }
            let t = self.unknown_type(n, module, pos);
            self.given.push((n.clone(), t));
        }
    }

    /// The function that `x.n(...)` calls when `x` is a struct or an enum: the one named `n` in the module that defines
    /// the type, if it takes such a value first.
    fn own_method(&self, t: &Ty, n: &str) -> Option<(usize, usize)> {
        let module = match bare(t) {
            // Those of its interface belong to no module, so none are private.
            Struct(i) if self.opaque.contains(i) => return self.limits.get(i).and_then(|l| l.1.get(n)).map(|f| (*f, usize::MAX)),
            Struct(i) => self.structs[*i].module,
            Enum(i) if *i != self.error_kind => self.enums[*i].module,
            _ => return None,
        };
        match self.names[module].get(n) {
            Some(Sym::Fn(i)) if matches!(self.fns[*i].params.first(), Some(p) if self.same_def(&p.2, t)) => Some((*i, module)),
            _ => None,
        }
    }
    /// Whether two types come from one definition, like `Queue<int>` and `Queue<T>`.
    fn same_def(&self, a: &Ty, b: &Ty) -> bool {
        match (bare(a), bare(b)) {
            (Struct(a), Struct(b)) => self.structs[*a].of == self.structs[*b].of,
            (a, b) => a == b,
        }
    }
    fn no_method(&self, t: &Ty, n: &str) -> String {
        if let Struct(i) = t {
            if let Some((_, fns)) = self.limits.get(i) {
                let mut all: Vec<_> = fns.keys().map(|n| &n[..]).collect();
                all.sort();
                return format!("; its interface has {}", all.join(", "));
            }
            if self.opaque.contains(i) {
                return format!("; it can be any type, unless it has an interface with `{}`, as in `<{}: Ordered>`", n, self.show(t));
            }
        }
        if let Some(Sym::Fn(i)) = self.names[self.module].get(n) {
            if matches!(self.fns[*i].params.first(), Some(p) if self.same_def(&p.2, t)) {
                return format!("; only functions of the module that defines the type are its methods, so write `{}({}...)`", n, if self.fns[*i].params[0].1 { "mut " } else { "" });
            }
        }
        let module = match bare(t) {
            Struct(i) => self.structs[*i].module,
            Enum(i) => self.enums[*i].module,
            _ => return String::new(),
        };
        let mut all: Vec<&str> = self.names[module].keys().map(|n| &n[..]).filter(|n| self.own_method(t, n).is_some() && self.visible(module, n, Pos::default()).is_ok()).collect();
        all.sort();
        if all.is_empty() { String::new() } else { format!("; it has {}", all.join(", ")) }
    }

    /// Calls a function. `first` is what stands before the dot, when it is called as a method.
    fn invoke(&mut self, i: usize, first: First, args: &[Arg], mut_ok: bool, pos: Pos) -> R<Op> {
        let d = &self.fns[i];
        let of = d.of;
        // From a version it can be a function that only the real type tells, for one of an interface.
        self.calls.insert((self.fns[self.current].of, of));
        let (name, params, ret) = (d.name.clone(), d.params.clone(), d.ret.clone());
        if !self.in_test && self.mods[d.module].builtin && matches!(&name[..], "reply" | "sent" | "started") {
            return fail(pos, format!("`{}` only works directly inside a `test`", name));
        }
        let skip = !matches!(first, First::None) as usize;
        self.arity(&name, args, params.len() - skip, pos)?;
        if self.contract > 0 {
            if !d.requires.is_empty() {
                return fail(pos, format!("a contract cannot call `{}`, which has a `requires` of its own", name));
            }
            if params.iter().any(|p| self.has_cap(&p.2)) {
                return fail(pos, "a contract cannot use a capability");
            }
        }
        let mut cs = vec![String::new(); params.len()];
        let mut vs = vec![Lin::default(); params.len()];
        let mut places = vec![];
        let mut before = None;
        match first {
            First::None => {}
            First::Value(op, e) => {
                let op = self.coerce(op, &params[0].2, e.pos)?;
                vs[0] = self.val(&op);
                cs[0] = op.c;
                before = Some(e);
            }
            First::Place(e) => {
                if !mut_ok {
                    return self.misplaced(pos);
                }
                let root = root(e).unwrap_or("");
                if args.iter().any(|a| mentions(&a.e, root)) {
                    return fail(pos, format!("`{}` changes `{}`, so its arguments cannot use it; put what they need in a `let` first", name, root));
                }
                let mut indexes = vec![];
                self.place_indexes(e, &mut indexes)?;
                places.push((0, e, &params[0].2, indexes));
            }
        }
        for (n, (a, (pname, is_mut, t))) in (skip..).zip(args.iter().zip(&params[skip..])) {
            if a.name.is_some() {
                return fail(a.e.pos, "only struct fields are named; pass arguments in order");
            }
            if a.is_mut != *is_mut {
                let s = if *is_mut { "needs `mut` at the call, because the function may change it" } else { "is not a `mut` parameter" };
                return fail(a.e.pos, format!("`{}` {}", pname, s));
            }
            if *is_mut {
                if !mut_ok {
                    return self.misplaced(pos);
                }
                let root = match root(&a.e) {
                    Some(r) => r,
                    None => return fail(a.e.pos, "only a variable, or a field or element of one, can be passed as `mut`"),
                };
                if (skip..).zip(args).any(|(m, b)| m != n && mentions(&b.e, root)) || before.map_or(false, |e| mentions(e, root)) {
                    return fail(a.e.pos, format!("`{}` is passed as `mut`, so no other argument may use it", root));
                }
                let mut indexes = vec![];
                self.place_indexes(&a.e, &mut indexes)?;
                places.push((n, &a.e, t, indexes));
            } else {
                let op = self.expect(&a.e, t)?;
                vs[n] = self.val(&op);
                cs[n] = op.c;
            }
        }
        for (n, e, t, indexes) in &places {
            let (n, t) = (*n, *t);
            let (c, pt) = self.place_at(e, &indexes)?;
            if pt != *t {
                return fail(e.pos, format!("expected exactly `{}` for a `mut` parameter, found `{}`", self.show(t), self.show(&pt)));
            }
            let ct = self.ctype(t);
            let p = self.fresh();
            self.put(format!("{} *{} = &{};", ct, p, c));
            cs[n] = p;
            vs[n] = self.held_at(e, indexes).unwrap_or_default();
        }
        let mut vars = vec![];
        for (n, (name, is_mut, ty)) in params.iter().enumerate().filter(|p| p.1 .0 != "_") {
            let c = if *is_mut { format!("(*{})", cs[n]) } else { cs[n].clone() };
            vars.push(Local { name: name.clone(), c, ty: ty.clone(), mutable: false, v: vs[n].clone() });
        }
        for e in self.fns[i].requires.clone() {
            self.beside(i, vars.clone(), |g| g.clause(&e, pos, &format!("this call breaks a `requires` of `{}`", name)))?;
        }
        if !self.in_test {
            for (n, (_, _, t)) in params.iter().enumerate() {
                // `net.get` is listed as a use, not as something given to std/http.
                if !self.has_cap(t) || n < skip && matches!(t, Ty::Cap(_)) || n >= skip && holds_nothing(&args[n - skip].e) {
                    continue;
                }
                let via = if self.one_cap(t) { self.via(&cs[n]) } else { None };
                self.passes.push(Pass { pos, from: self.current, to: Some((of, n)), name: name.clone(), ty: t.clone(), via: via.unwrap_or_default() });
            }
        }
        cs.insert(0, self.frame(&name, pos));
        let c = format!("f{}({})", i, cs.join(", "));
        // Without capabilities or `mut`, the same arguments always give the same result.
        let pure = places.is_empty() && !params.iter().any(|p| self.has_cap(&p.2)) && !self.has_cap(&ret);
        let result = if pure {
            let mut key = vec![Lin::int(i as i128)];
            key.extend(vs.iter().cloned());
            self.p.term("call", key, Self::range(&ret))
        } else {
            self.p.fresh(Self::range(&ret))
        };
        for (n, e, t, indexes) in &places {
            let new = self.forget(e, indexes, t);
            let (name, _, _) = &params[*n];
            if let Some(l) = vars.iter().position(|l| l.name == *name) {
                let old = Local { name: format!("old {}", name), ..vars[l].clone() };
                vars[l].v = new;
                vars.push(old);
            }
        }
        if self.contract == 0 && !self.fns[i].ensures.is_empty() {
            if ret != Void {
                vars.push(Local { name: "result".into(), c: String::new(), ty: ret.clone(), mutable: false, v: result.clone() });
            }
            for e in self.fns[i].ensures.clone() {
                if let Ok((c, _)) = self.beside(i, vars.clone(), |g| g.meaning(&e)) {
                    self.p.assume(c);
                }
            }
        }
        if ret == Void {
            self.put(c + ";");
            return Ok(Op { c: String::new(), ty: Void, owned: false, stable: true, v: None });
        }
        Ok(Op { v: Some(result), ..self.made(ret, &c) })
    }

    /// A capability, or an optional or result of one.
    fn one_cap(&self, t: &Ty) -> bool {
        match t {
            Ty::Cap(_) => true,
            Opt(t) | Res(t) => self.one_cap(t),
            _ => false,
        }
    }
    /// Whether a value of this type could hold a capability.
    fn has_cap(&self, t: &Ty) -> bool {
        !self.caps_in(t).is_empty()
    }
    fn caps_in(&self, t: &Ty) -> BTreeSet<Cap> {
        self.caps_outside(t, |_, _| false)
    }
    /// The same without what is inside types of modules for which `skip` holds.
    fn caps_outside(&self, t: &Ty, skip: impl Fn(&Self, usize) -> bool) -> BTreeSet<Cap> {
        let (mut left, mut seen, mut out) = (vec![t.clone()], HashSet::new(), BTreeSet::new());
        while let Some(t) = left.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            match t {
                Ty::Cap(c) => {
                    out.insert(c);
                }
                Arr(t) | Opt(t) | Res(t) | Secret(t) => left.push(*t),
                Map(k, v) => left.extend([*k, *v]),
                Struct(i) if skip(self, self.structs[i].module) => {}
                Enum(i) if skip(self, self.enums[i].module) => {}
                Struct(i) => left.extend(self.structs[i].fields.iter().map(|f| f.1.clone())),
                Enum(i) => left.extend(self.enums[i].variants.iter().flat_map(|v| v.1.iter().cloned())),
                _ => {}
            }
        }
        out
    }

    fn misplaced<X>(&self, pos: Pos) -> R<X> {
        fail(pos, "a call that changes a variable must stand alone: move it to its own `let` or statement")
    }

    fn builtin(&mut self, n: &str, args: &[Arg], want: Option<&Ty>, pos: Pos) -> R<Op> {
        let count = match n {
            "ok" if want == Some(&Res(Box::new(Void))) => 0,
            "none" => return fail(pos, "`none` takes no parentheses"),
            "min" | "max" | "pow" | "fixed" => 2,
            "select" => 3,
            "err" => args.len().clamp(1, 2),
            _ => 1,
        };
        self.arity(n, args, count, pos)?;
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true, v: None });
        let inner = match (n, want.map(bare)) {
            ("some", Some(Opt(t))) | ("ok", Some(Res(t))) => Some(if want.map_or(false, is_secret) { sec((**t).clone()) } else { (**t).clone() }),
            _ => None,
        };
        if count == 0 {
            return Ok(self.made(Res(Box::new(Void)), "{0}"));
        }
        let first = &args[0].e;
        if let Some(t) = inner {
            let op = self.expect(first, &t)?;
            return Ok(self.wrap(n, op));
        }
        if n == "err" {
            let t = match want {
                Some(t @ Res(_)) => t.clone(),
                _ => return fail(pos, "cannot tell which type this `err` is; add a type, like `let r: int! = err(\"why\")`"),
            };
            let op = self.expect(first, &Str)?;
            let kind = match args.get(1) {
                Some(a) => {
                    let kind = self.expect(&a.e, &Enum(self.error_kind))?;
                    self.temp(&Int, &kind.c)
                }
                None => (ERROR_KINDS.len() - 1).to_string(),
            };
            let c = self.give(op);
            let v = Some(self.p.optional(None));
            return Ok(Op { v, ..self.made(t, &format!("{{ {}, {} }}", c, kind)) });
        }
        if n == "select" {
            let c = self.expect(first, &sec(Bool))?;
            let a = self.expr(&args[1].e, None)?;
            let b = self.expr(&args[2].e, None)?;
            let t = bare(&a.ty).clone();
            if t != *bare(&b.ty) || !matches!(t, Int | Bool) {
                return fail(pos, format!("`select` needs two `int` or two `bool` values, found `{}` and `{}`", self.show(&a.ty), self.show(&b.ty)));
            }
            let c = self.temp(&t, &format!("ct_select({}, {}, {})", c.c, a.c, b.c));
            return plain(c, sec(t));
        }
        let op = self.expr(first, None)?;
        self.not_void(&op, first.pos)?;
        let bad = |g: &Self, op: &Op| {
            let hint = if is_secret(&op.ty) { "; reveal it with `Declassify` first" } else { "" };
            fail(pos, format!("`{}` does not work on `{}`{}", n, g.show(&op.ty), hint))
        };
        match (n, &op.ty) {
            ("some", _) | ("ok", _) => {
                Ok(self.wrap(n, op))
            }
            ("str", _) => self.text(op, pos),
            ("int", Float) => {
                // Both limits are exact floats; the comparison is false for NaN.
                self.trap_if(&format!("!({0} >= -0x1p63 && {0} < 0x1p63)", op.c), pos, "float does not fit in an int");
                plain(format!("((i64){})", op.c), Int)
            }
            ("int", Str) | ("float", Str) => fail(pos, format!("`{}` does not parse text; use `parse_{}(s)`, which returns an optional", n, n)),
            ("int", Int) | ("float", Float) => Ok(op),
            ("float", Int) => plain(format!("((double){})", op.c), Float),
            ("parse_int" | "parse_float", Str) => {
                let t = if n == "parse_int" { Int } else { Float };
                self.out_opt(n, t, &[op.c])
            }
            ("byte", Int) => {
                let v = self.val(&op);
                let goal = Cond::And(vec![self.p.le(&Lin::default(), &v), self.p.le(&v, &Lin::int(255))]);
                self.check(goal, &format!("(u64){} > 255", op.c), pos, "byte must be 0 to 255");
                let v = Some(self.p.sized(Lin::int(1)));
                Ok(Op { v, ..self.string(format!("str_byte({})", op.c), false) })
            }
            ("byte", t) if *t == sec(Int) => Ok(self.string(format!("str_byte({})", op.c), true)),
            ("abs", Int) => {
                let v = self.val(&op);
                let minus = self.p.times(&v, &Lin::int(-1));
                let goal = self.fits(&minus);
                self.check(goal, &format!("{} == INT64_MIN", op.c), pos, "integer overflow");
                let v = Some(self.p.most(&v, &minus));
                Ok(Op { c: format!("({0} < 0 ? (i64)(0 - (u64){0}) : {0})", op.c), ty: Int, owned: false, stable: true, v })
            }
            ("abs", Float) => plain(format!("fabs({})", op.c), Float),
            ("min" | "max", Int | Float) => {
                let t = op.ty.clone();
                let b = self.expect(&args[1].e, &t)?;
                if t == Float {
                    return plain(format!("f{}({}, {})", n, op.c, b.c), t);
                }
                let (x, y) = (self.val(&op), self.val(&b));
                let v = Some(if n == "min" { self.p.least(&x, &y) } else { self.p.most(&x, &y) });
                let c = format!("({0} {2} {1} ? {0} : {1})", op.c, b.c, if n == "min" { "<" } else { ">" });
                Ok(Op { c, ty: t, owned: false, stable: true, v })
            }
            ("sqrt" | "floor" | "ceil" | "sin" | "cos" | "exp", Float) => plain(format!("{}({})", n, op.c), Float),
            ("ln", Float) => plain(format!("log({})", op.c), Float),
            ("pow", Float) => {
                let b = self.expect(&args[1].e, &Float)?;
                plain(format!("pow({}, {})", op.c, b.c), Float)
            }
            ("fixed", Float) => {
                let b = self.expect(&args[1].e, &Int)?;
                let v = self.val(&b);
                let goal = Cond::And(vec![self.p.le(&Lin::default(), &v), self.p.le(&v, &Lin::int(100))]);
                self.check(goal, &format!("(u64){} > 100", b.c), pos, "digits must be 0 to 100");
                Ok(self.made(Str, &format!("str_fixed({}, {})", op.c, b.c)))
            }
            ("panic", Str) => {
                let at = self.at(pos);
                self.put(format!("trap_str(me.up, {}, {});", at, op.c));
                self.p.facts.push(prove::NEVER);
                plain(String::new(), Void)
            }
            _ => bad(self, &op),
        }
    }

    /// `some(x)` or `ok(x)`.
    fn wrap(&mut self, n: &str, op: Op) -> Op {
        let t = Box::new(op.ty.clone());
        let v = self.val(&op);
        let v = Some(self.p.optional(Some(v)));
        let c = self.give(op);
        let made = if n == "some" { self.made(Opt(t), &format!("{{ 1, {} }}", c)) } else { self.made(Res(t), &format!("{{ 0, 0, {} }}", c)) };
        self.same_via(&c, &made.c);
        Op { v, ..made }
    }

    /// Calls a runtime function that returns whether it filled in a value.
    fn out_opt(&mut self, f: &str, t: Ty, args: &[String]) -> R<Op> {
        let secret = is_secret(&t);
        let op = self.temp(&Opt(Box::new(t.clone())), "{0}");
        self.put(format!("{0}.has = {1}({2}, &{0}.v);", op, f, args.join(", ")));
        if secret {
            self.put(format!("if ({0}.has) str_mark({0}.v);", op));
        }
        Ok(self.held(Opt(Box::new(t)), op))
    }
    /// Calls a runtime function that returns an error message or null.
    fn out_res(&mut self, f: &str, t: Ty, args: &[String]) -> R<Op> {
        let (secret, void) = (is_secret(&t), t == Void);
        let op = self.temp(&Res(Box::new(t.clone())), "{0}");
        let last = if void { String::new() } else { format!(", &{}.v", op) };
        self.put(format!("err_kind = K_OTHER; {0}.err = {1}({2}{3}); {0}.kind = err_kind;", op, f, args.join(", "), last));
        if secret {
            self.put(format!("if (!{0}.err) str_mark({0}.v);", op));
        }
        Ok(self.held(Res(Box::new(t)), op))
    }

    fn method(&mut self, b: &E, n: &str, args: &[Arg], want: Option<&Ty>, pos: Pos) -> R<Op> {
        let mut_ok = std::mem::take(&mut self.mut_ok);
        if let Some((t, (i, module))) = self.peek_type(b).and_then(|t| self.own_method(&t, n).map(|m| (t, m))) {
            if self.fns[i].params[0].1 {
                self.visible(module, n, pos)?;
                let i = self.version(i, Some(&t), args, want, pos)?;
                return self.invoke(i, First::Place(b), args, mut_ok, pos);
            }
        }
        // Methods that change their receiver.
        if matches!(n, "push" | "pop" | "insert" | "reverse" | "sort" | "sort_by" | "remove") {
            let t = self.peek_type(b);
            if matches!((&t, n), (Some(Arr(_)), "push" | "pop" | "insert" | "reverse" | "sort" | "sort_by") | (Some(Map(..)), "remove")) {
                if !mut_ok {
                    return self.misplaced(pos);
                }
                return self.mutator(b, t.unwrap(), n, args, pos);
            }
        }
        let recv = self.expr(b, None)?;
        if let Some((i, module)) = self.own_method(&recv.ty, n) {
            self.visible(module, n, pos)?;
            if self.fns[i].params[0].1 {
                return fail(pos, format!("`{}` changes its target, so it must be a `var` or part of one", n));
            }
            let i = self.version(i, Some(&recv.ty), args, want, pos)?;
            return self.invoke(i, First::Value(recv, b), args, mut_ok, pos);
        }
        self.no_names(args)?;
        // What makes these fit `Ordered`.
        if n == "before" && matches!(recv.ty, Int | Float | Str) {
            self.arity(n, args, 1, pos)?;
            let other = self.expect(&args[0].e, &recv.ty)?;
            return self.binary("<", recv, other, pos);
        }
        let r = recv.c.clone();
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true, v: None });
        let strs = Arr(Box::new(Str));
        let list = match &recv.ty {
            Ty::Cap(c) => cap_methods(*c),
            Str => "len find contains starts_with ends_with split replace trim lower upper pad_left pad_right before",
            Int | Float => "before",
            Secret(t) if **t == Str => "len",
            Arr(t) if **t == Str => "len contains push pop insert reverse sort sort_by join",
            Arr(_) => "len contains push pop insert reverse sort sort_by",
            Map(..) => "len has keys remove",
            Bad => return fail(pos, ""),
            _ => "",
        };
        // `raw` is for std/http and std/run alone.
        let raw = n.starts_with("raw") && matches!(recv.ty, Ty::Cap(Cap::Net | Cap::Run)) && self.mods[self.module].builtin;
        let for_tests = matches!((&recv.ty, n), (Ty::Cap(Cap::Net), "reply" | "sent") | (Ty::Cap(Cap::Run), "reply" | "started") | (Ty::Cap(Cap::Console), "printed") | (Ty::Cap(Cap::Env), "set" | "set_args"));
        if for_tests && !self.in_test {
            return fail(pos, format!("`{}` only works directly inside a `test`", n));
        }
        if !raw && !for_tests && !list.split(' ').any(|m| m == n) {
            let hint = match n {
                "length" | "size" | "count" => "; use `len()`".to_string(),
                "append" | "add" if matches!(recv.ty, Arr(_)) => "; use `push(v)`".to_string(),
                "get" if matches!(recv.ty, Map(..)) => "; use `m[k]`, which gives an optional".to_string(),
                "contains" | "contains_key" if matches!(recv.ty, Map(..)) => "; use `has(k)`".to_string(),
                "println" => "; `print` already adds a newline".to_string(),
                "unwrap" | "expect" => "; use `x ?? panic(\"why\")`".to_string(),
                _ if matches!(bare(&recv.ty), Struct(_) | Enum(_)) => self.no_method(&recv.ty, n),
                _ if is_secret(&recv.ty) => "; reveal the secret with `Declassify` first".to_string(),
                _ if list.is_empty() => String::new(),
                _ => format!("; it has {}", list.replace(' ', ", ")),
            };
            return fail(pos, format!("`{}` has no method `{}`{}", self.show(&recv.ty), n, hint));
        }
        if let Ty::Cap(c) = recv.ty {
            let module = match (c, n) {
                (Cap::Net, "get" | "send" | "get_all" | "send_all" | "reply" | "sent") => Some(HTTP),
                (Cap::Run, "start" | "reply" | "started") => Some(RUN),
                _ => None,
            };
            if let Some(module) = module {
                // Written in Sotto.
                if self.contract > 0 {
                    return fail(pos, "a contract cannot use a capability");
                }
                self.no_names(args)?;
                if !self.in_test {
                    self.uses.push(Use { pos, call: format!("{:?}.{}", c, n), value: None });
                }
                return match self.builtin_module(module).and_then(|m| self.names[m].get(n).cloned()) {
                    Some(Sym::Fn(i)) => self.invoke(i, First::Value(recv, b), args, false, pos),
                    _ => unreachable!("{} is added to every program with `{:?}`", module, c),
                };
            }
            return self.capability(c, r, n, args, pos);
        }
        let types: Vec<Ty> = match (&recv.ty, n) {
            (_, "len" | "trim" | "lower" | "upper" | "keys") => vec![],
            (Str, "replace") => vec![Str, Str],
            (Str, "pad_left" | "pad_right") => vec![Int],
            (Str, _) | (_, "join") => vec![Str],
            (Map(k, _), "has") => vec![(**k).clone()],
            (Arr(t), "contains") => {
                if !self.comparable(t, &mut vec![]) {
                    return fail(pos, format!("`contains` does not work on `{}`, because its elements cannot be compared", self.show(&recv.ty)));
                }
                vec![(**t).clone()]
            }
            // A method that changes its target, on something that is not a variable.
            _ => return fail(pos, format!("`{}` changes its target, so it must be a `var` or part of one", n)),
        };
        let a = self.args(n, args, &types, pos)?;
        match (recv.ty.clone(), n) {
            (Map(..), "len") => plain(format!("{}->len", r), Int),
            (_, "len") => {
                let v = Some(self.len(&recv));
                Ok(Op { c: format!("{}->len", r), ty: Int, owned: false, stable: true, v })
            }
            (Str, "find") => {
                let n = self.len(&recv);
                let op = self.out_opt("str_find", Int, &[r, a[0].clone()])?;
                let v = self.p.fresh(None);
                let at = self.p.inside(&v, INT);
                self.p.within(&at, &Lin::default(), &n);
                Ok(Op { v: Some(v), ..op })
            }
            (Str, "contains") => {
                let c = self.temp(&Bool, &format!("str_find({}, {}, 0)", r, a[0]));
                plain(c, Bool)
            }
            (Str, "starts_with" | "ends_with") => plain(format!("str_{}({}, {})", n, r, a[0]), Bool),
            (Str, "split") => {
                self.trap_if(&format!("{}->len == 0", a[0]), pos, "empty separator");
                Ok(self.made(strs, &format!("str_split({}, {})", r, a[0])))
            }
            (Str, "replace") => {
                self.trap_if(&format!("{}->len == 0", a[0]), pos, "empty pattern");
                Ok(self.made(Str, &format!("str_replace({}, {}, {})", r, a[0], a[1])))
            }
            (Str, "pad_left" | "pad_right") => Ok(self.made(Str, &format!("str_pad({}, {}, {})", r, a[0], (n == "pad_left") as u8))),
            (Str, _) => Ok(self.made(Str, &format!("str_{}({})", n, r))),
            (Arr(t), "contains") => {
                let c = self.temp(&Bool, "0");
                let same = self.equals(&t, &format!("{}->d[i]", r), &a[0]);
                self.put(format!("for (i64 i = 0; i < {0}->len && !{1}; i++) {1} = {2};", r, c, same));
                plain(c, Bool)
            }
            (Arr(_), "join") => Ok(self.made(Str, &format!("str_concat({}, {})", r, a[0]))),
            (Map(k, v), "has") => {
                let id = self.id(&Map(k, v));
                plain(format!("({}_get({}, {}) != 0)", id, r, a[0]), Bool)
            }
            (Map(k, v), "keys") => {
                let t = Arr(k.clone());
                self.need(&t);
                let (id, m) = (self.id(&t), self.id(&Map(k.clone(), v)));
                let out = self.made(t, &format!("{}_new({}->len)", id, r));
                let key = self.retain(&k, &format!("{}->e[i].k", r));
                self.put(format!("for (i64 i = 0; i < {0}->used; i++) if ({0}->e[i].live) {1}->d[{1}->len++] = {2}; /* {3} */", r, out.c, key, m));
                Ok(out)
            }
            _ => unreachable!("method list and dispatch disagree on {}", n),
        }
    }

    fn args(&mut self, n: &str, args: &[Arg], types: &[Ty], pos: Pos) -> R<Vec<String>> {
        self.arity(n, args, types.len(), pos)?;
        let mut out = vec![];
        for (a, t) in args.iter().zip(types) {
            out.push(self.expect(&a.e, t)?.c);
        }
        Ok(out)
    }

    fn mutator(&mut self, b: &E, t: Ty, n: &str, args: &[Arg], pos: Pos) -> R<Op> {
        let nothing = Op { c: String::new(), ty: Void, owned: false, stable: true, v: None };
        let id = self.id(&t);
        self.arity(n, args, if n == "insert" { 2 } else { matches!(n, "push" | "remove" | "sort_by") as usize }, pos)?;
        match t {
            Arr(t) if n == "push" => {
                let v = self.expect(&args[0].e, &t)?;
                let v = self.own(v);
                let x = self.val(&v);
                let (c, t, at) = self.place(b)?;
                let v = self.take(&v);
                self.put(format!("{0} = {1}_push({0}, {2});", c, id, v));
                let (old, max) = (self.held_at(b, &at).unwrap_or_default(), self.max_len(&t));
                let new = self.p.push(old, x, max);
                self.now_holds(b, &at, new);
                Ok(nothing)
            }
            Arr(t) if n == "insert" => {
                let i = self.expect_index(&args[0].e)?;
                let v = self.expect(&args[1].e, &t)?;
                let v = self.own(v);
                let (c, t, at) = self.place(b)?;
                let (old, max) = (self.held_at(b, &at).unwrap_or_default(), self.max_len(&t));
                let (x, len) = (self.val(&i), self.p.len(&old, max));
                let goal = Cond::And(vec![self.p.le(&Lin::default(), &x), self.p.le(&x, &len)]);
                self.check(goal, &format!("(u64){} > (u64){}->len", i.c, c), pos, "index out of range");
                let v = self.take(&v);
                self.put(format!("{0} = {1}_insert({0}, {2}, {3});", c, id, i.c, v));
                let more = self.p.plus(&len, &Lin::int(1));
                let new = self.p.sized(more);
                self.now_holds(b, &at, new);
                Ok(nothing)
            }
            Arr(t) if n == "pop" => {
                let (c, at_ty, at) = self.place(b)?;
                let (old, max) = (self.held_at(b, &at).unwrap_or_default(), self.max_len(&at_ty));
                let (new, some) = self.p.popped(old.clone(), max);
                let n = self.p.len(&new, max);
                let x = self.p.elem(&old, &n, &self.kind(&t));
                let v = Some(self.p.maybe(some, x));
                self.now_holds(b, &at, new);
                let ty = Opt(t);
                let out = self.temp(&ty, "{0}");
                self.put(format!("if ({0}->len) {{ {0} = {1}_unique({0}); {2}.has = 1; {2}.v = {0}->d[--{0}->len]; }}", c, id, out));
                Ok(Op { v, ..self.held(ty, out) })
            }
            Arr(t) => {
                let call = if n == "sort_by" {
                    let (before, name) = self.order(&t, &args[0].e)?;
                    format!("{}_sort_by({{}}, {}, {})", id, self.frame(&name, pos), before)
                } else if n == "reverse" {
                    format!("{}_reverse({{}})", id)
                } else if let Struct(_) | Enum(_) = *t {
                    if let Err(why) = self.fits_interface(&t, self.ordered) {
                        return fail(pos, format!("`sort` works on `int`, `float`, `str` and types that fit `Ordered`, not `{}`: {}; or use `sort_by`", self.show(&t), why));
                    }
                    let (i, _) = self.own_method(&t, "before").unwrap();
                    let (types, given) = self.told_by(i, &t).unwrap();
                    self.calls.insert((self.fns[self.current].of, i));
                    let i = if types.is_empty() { i } else { self.version_for(i, types, given, pos)? };
                    format!("{}_sort_by({{}}, {}, f{})", id, self.frame("before", pos), i)
                } else {
                    format!("qsort({{}}->d, {{}}->len, sizeof {{}}->d[0], {})", self.natural_order(&t, pos)?)
                };
                let (c, t, at) = self.place(b)?;
                let old = self.held_at(b, &at).unwrap_or_default();
                let max = self.max_len(&t);
                let n = self.p.len(&old, max);
                let new = self.p.sized(n);
                self.now_holds(b, &at, new);
                self.put(format!("{0} = {1}_unique({0}); {2};", c, id, call.replace("{}", &c)));
                Ok(nothing)
            }
            Map(k, v) => {
                let k = self.expect(&args[0].e, &k)?;
                let k = self.own(k);
                let (c, t, at) = self.place(b)?;
                self.forget(b, &at, &t);
                let ty = Opt(v);
                let out = self.temp(&ty, "{0}");
                self.put(format!("{0} = {1}_unique({0}); {2}.has = {1}_remove({0}, {3}, &{2}.v);", c, id, out, k.c));
                Ok(self.held(ty, out))
            }
            _ => unreachable!(),
        }
    }

    fn natural_order(&self, t: &Ty, pos: Pos) -> R<&'static str> {
        match t {
            Int => Ok("cmp_int"),
            Float => Ok("cmp_float"),
            Str => Ok("cmp_str"),
            Secret(_) => fail(pos, "sorting secrets would reveal their order"),
            t => fail(pos, format!("`sort` works on arrays of `int`, `float` or `str`, not `{}`; use `sort_by`", self.show(t))),
        }
    }
    /// The function for `xs.sort_by(f)`, in C and for people. It gets no capability, so it can only answer.
    fn order(&mut self, t: &Ty, f: &E) -> R<(String, String)> {
        if self.peek_type(f) == Some(Func(vec![t.clone(), t.clone()], Box::new(Bool))) {
            let name = if let Ex::Var(n) | Ex::Field(_, n) = &f.k { n } else { "this" };
            return Ok((self.expr(f, None)?.c, name.to_string()));
        }
        let sym = match &f.k {
            Ex::Var(n) if self.local(n).is_none() => self.names[self.module].get(n),
            Ex::Field(b, n) => match self.space(b) {
                Some(Space::Module(m)) => self.visible(m, n, f.pos).map(|_| self.names[m].get(n))?,
                _ => None,
            },
            _ => None,
        };
        let shown = self.show(t);
        if self.has_cap(t) {
            return fail(f.pos, format!("`sort_by` does not work on `{}`, which holds a capability", shown));
        }
        if let Some(&Sym::Fn(i)) = sym {
            let d = &self.fns[i];
            if !d.requires.is_empty() {
                return fail(f.pos, format!("`{}` has a `requires`, which `sort_by` cannot keep", d.name));
            }
            if !self.generics.contains_key(&i) && d.ret == Bool && d.params.len() == 2 && d.params.iter().all(|p| !p.1 && p.2 == *t) {
                self.calls.insert((self.fns[self.current].of, i));
                return Ok((format!("f{}", i), self.fns[i].name.clone()));
            }
        }
        fail(f.pos, format!("`sort_by` needs a function like `fn before(a: {0}, b: {0}) -> bool`", shown))
    }

    fn capability(&mut self, cap: Cap, r: String, n: &str, args: &[Arg], pos: Pos) -> R<Op> {
        if self.contract > 0 {
            return fail(pos, "a contract cannot use a capability");
        }
        let used = self.uses.len();
        if !self.in_test && !n.starts_with("raw") {
            self.uses.push(Use { pos, call: format!("{:?}.{}", cap, n), value: None });
        }
        let nothing = Op { c: String::new(), ty: Void, owned: false, stable: true, v: None };
        if cap == Cap::Declassify {
            self.arity(n, args, 1, pos)?;
            let op = self.expr(&args[0].e, None)?;
            return match revealed(&op.ty) {
                Some(ty) => Ok(Op { ty, ..op }),
                None => fail(pos, format!("`reveal` needs a secret, found `{}`", self.show(&op.ty))),
            };
        }
        let types = match n {
            "only" if cap == Cap::Env => vec![Arr(Box::new(Str))],
            "print" | "error" | "read" | "read_secret" | "remove" | "make_dir" | "remove_dir" | "exists" | "is_file" | "is_dir" | "is_link"
            | "size" | "modified" | "list" | "only" | "get" | "secret"
                if cap != Cap::Console || n != "read_secret" =>
            {
                vec![Str]
            }
            "write" if cap == Cap::Console => vec![Str],
            "write" | "append" | "rename" => vec![Str, Str],
            "read_at" => vec![Str, Int, Int],
            "int" => vec![Int, Int],
            "with_header" => vec![Str, sec(Str), Ty::Cap(Cap::Declassify)],
            "raw" => vec![Str, Str, Arr(Box::new(Str)), Str, Bool],
            "with_env" => vec![Str, Str],
            "raw_start" => vec![Arr(Box::new(Str)), Str],
            "raw_all" => vec![Arr(Box::new(Str)), Bool],
            "raw_reply" => vec![Arr(Box::new(Str))],
            "bytes" | "sleep" | "timeout" => vec![Int],
            "set" => vec![Str, Str],
            "set_args" => vec![Arr(Box::new(Str))],
            _ => vec![],
        };
        let a = self.args(n, args, &types, pos)?;
        if matches!(n, "only" | "readonly" | "with_header" | "with_env" | "none") {
            let value = if cap == Cap::Env { Some(self.quoted_list(&args[0].e)) } else { a.first().map(|c| self.quoted(c)) };
            let mut via = self.via(&r).unwrap_or_default();
            via.limited |= matches!(n, "only" | "none");
            via.steps.push(value.iter().fold(n.to_string(), |n, v| n + " " + v));
            if let Some(u) = self.uses.get_mut(used) {
                u.value = value;
            }
            let op = self.narrowed(cap, &r, n, &a)?;
            self.from.insert(op.c.clone(), via);
            return Ok(op);
        }
        if n == "in_full" {
            let t = Ty::Cap(cap);
            let op = self.made(t.clone(), &self.retain(&t, &r));
            self.from.insert(op.c.clone(), Via { limited: true, ..self.via(&r).unwrap_or_default() });
            return Ok(op);
        }
        let mut all = vec![r.clone()];
        all.extend(a.iter().cloned());
        let strs = Arr(Box::new(Str));
        match (cap, n) {
            (Cap::Console, "printed") => return Ok(self.made(Str, "io_seen ? str_new(io_seen->d, io_seen->len) : str_alloc(0)")),
            (Cap::Console, "print") => self.put(format!("io_out({}, 1);", a[0])),
            (Cap::Console, "write") => self.put(format!("io_out({}, 0);", a[0])),
            (Cap::Console, "error") => self.put(format!("io_err({});", a[0])),
            (Cap::Console, "read_line") => return self.out_opt("io_line", Str, &["0".into()]),
            (Cap::Console, "read_secret") => return self.out_opt("io_line", sec(Str), &["1".into()]),
            (Cap::Files, "read") => return self.out_res("fs_read", Str, &[all, vec!["0".into(), "INT64_MAX".into()]].concat()),
            (Cap::Files, "read_at") => return self.out_res("fs_read", Str, &all),
            (Cap::Files, "read_secret") => return self.out_res("fs_read", sec(Str), &[all, vec!["0".into(), "INT64_MAX".into()]].concat()),
            (Cap::Files, "write") => return self.out_res("fs_write", Void, &[all, vec!["0".into()]].concat()),
            (Cap::Files, "append") => return self.out_res("fs_write", Void, &[all, vec!["1".into()]].concat()),
            (Cap::Files, "remove") => return self.out_res("fs_remove", Void, &all),
            (Cap::Files, "make_dir") => return self.out_res("fs_make_dir", Void, &all),
            (Cap::Files, "remove_dir") => return self.out_res("fs_remove_dir", Void, &all),
            (Cap::Files, "rename") => return self.out_res("fs_rename", Void, &all),
            (Cap::Files, "size") => return self.out_res("fs_size", Int, &all),
            (Cap::Files, "modified") => return self.out_res("fs_modified", Int, &all),
            (Cap::Files, "exists" | "is_file" | "is_dir" | "is_link") => {
                let c = match n {
                    "exists" => format!("fs_exists({}, {})", r, a[0]),
                    "is_file" => format!("fs_is({}, {}, S_IFREG)", r, a[0]),
                    "is_dir" => format!("fs_is({}, {}, S_IFDIR)", r, a[0]),
                    _ => format!("fs_is({}, {}, S_IFLNK)", r, a[0]),
                };
                let c = self.temp(&Bool, &c);
                return Ok(Op { c, ty: Bool, owned: false, stable: true, v: None });
            }
            (Cap::Files, "list") => return self.out_res("fs_list", strs, &all),
            (Cap::Net, "raw_reply") => self.put(format!("net_reply({}, {});", r, a[0])),
            (Cap::Net, "raw_sent") => return Ok(self.made(strs, &format!("net_sent({})", r))),
            (Cap::Run, "raw_reply") => self.put(format!("run_reply({}, {});", r, a[0])),
            (Cap::Run, "raw_started") => return Ok(self.made(strs, &format!("run_started({})", r))),
            (Cap::Run, "raw_start") => {
                self.put("here = me.up;");
                let op = self.out_res("run_start", strs, &all)?;
                self.put("here = 0;");
                return Ok(op);
            }
            (Cap::Net | Cap::Run, "timeout") => {
                self.trap_if(&format!("{} <= 0", a[0]), pos, "a time limit must be above 0");
                let op = self.made(Ty::Cap(cap), &format!("{}_timeout({}, {})", if cap == Cap::Net { "net" } else { "run" }, r, a[0]));
                self.same_via(&r, &op.c);
                return Ok(op);
            }
            (Cap::Net, "raw_all") => {
                self.put("here = me.up;");
                let op = self.made(strs, &format!("net_all({}, {}, {})", r, a[0], a[1]));
                self.put("here = 0;");
                return Ok(op);
            }
            (Cap::Net, _) => {
                self.put("here = me.up;");
                let op = self.out_res("net_raw", strs, &all)?;
                self.put("here = 0;");
                return Ok(op);
            }
            (Cap::Env, "args") => return Ok(self.made(strs, &format!("env_args({})", r))),
            (Cap::Env, "set") => self.put(format!("env_set({}, {});", a[0], a[1])),
            (Cap::Env, "set_args") => self.put(format!("env_set_args({});", a[0])),
            (Cap::Env, _) => {
                let secret = n == "secret";
                // One that is not a literal is judged when the program runs.
                if let Some(name) = self.literal_of(&a[0]).map(|b| String::from_utf8_lossy(b).into_owned()) {
                    if secret { self.secret_env.insert(name); } else { self.plain_env.push((pos, name)); }
                }
                let value = Some(self.quoted(&a[0]));
                if let Some(u) = self.uses.get_mut(used) {
                    u.value = value;
                }
                let t = if secret { sec(Str) } else { Str };
                self.put(format!("here = {};", self.frame("Env.get", pos)));
                let op = self.out_opt("env_get", t, &[all, vec![(secret as u8).to_string()]].concat())?;
                self.put("here = 0;");
                return Ok(op);
            }
            (Cap::Clock, "sleep") => self.put(format!("clock_sleep({});", a[0])),
            (Cap::Clock, _) => {
                let c = self.temp(&Int, &format!("clock_{}()", n));
                return Ok(Op { c, ty: Int, owned: false, stable: true, v: None });
            }
            (Cap::Random, "int") => {
                self.trap_if(&format!("{} > {}", a[0], a[1]), pos, "empty range");
                let c = self.temp(&Int, &format!("random_int({}, {})", a[0], a[1]));
                return Ok(Op { c, ty: Int, owned: false, stable: true, v: None });
            }
            (Cap::Random, _) => {
                self.trap_if(&format!("{} < 0", a[0]), pos, "negative length");
                return Ok(self.string(format!("random_bytes({})", a[0]), true));
            }
            _ => unreachable!("capability list and dispatch disagree on {}", n),
        }
        Ok(nothing)
    }
}

impl<'a> Gen<'a> {
    /// A capability made from another that can do less.
    fn narrowed(&mut self, cap: Cap, r: &str, n: &str, a: &[String]) -> R<Op> {
        let t = Ty::Cap(cap);
        let mut all = vec![r.to_string()];
        all.extend(a.iter().take(2).cloned());
        match (cap, n) {
            (Cap::Files, "only") => self.out_res("fs_only", t, &all),
            (Cap::Files, _) => Ok(self.made(t, &format!("fs_readonly({})", r))),
            (Cap::Env, _) => Ok(self.made(t, &format!("env_only({}, {})", r, a[0]))),
            (Cap::Run, _) => self.out_res(&format!("run_{}", n), t, &all),
            (_, "none") => Ok(self.made(t, &format!("net_none({})", r))),
            (_, "only") => self.out_res("net_only", t, &all),
            _ => self.out_res("net_with_header", t, &all),
        }
    }
}

pub fn cap_methods(c: Cap) -> &'static str {
    match c {
        Cap::Console => "print write error read_line read_secret",
        Cap::Files => "read read_at read_secret write append rename remove make_dir remove_dir exists is_file is_dir is_link size modified list only readonly in_full",
        Cap::Net => "get send get_all send_all only none in_full timeout with_header",
        Cap::Run => "start only in_full timeout with_env",
        Cap::Env => "args get secret only in_full",
        Cap::Clock => "now ticks sleep",
        Cap::Random => "int bytes",
        Cap::Declassify => "reveal",
    }
}

fn root(e: &E) -> Option<&str> {
    match &e.k {
        Ex::Var(n) => Some(n),
        Ex::Field(b, _) | Ex::Index(b, _) => root(b),
        _ => None,
    }
}

/// Whether an expression reads the variable `n` anywhere.
fn mentions(e: &E, n: &str) -> bool {
    let mut found = false;
    walk(&Node::E(e), &mut |x| found |= matches!(x, Node::E(E { k: Ex::Var(v), .. }) if v == n));
    found
}

/// `none`, `[]` and `[:]`.
fn holds_nothing(e: &E) -> bool {
    match &e.k {
        Ex::Arr(v) => v.is_empty(),
        Ex::Map(v) => v.is_empty(),
        _ => is_var(e, "none"),
    }
}

fn is_var(e: &E, n: &str) -> bool {
    matches!(&e.k, Ex::Var(v) if v == n)
}

/// Whether two expressions name the same variable or field.
fn same_place(a: &E, b: &E) -> bool {
    match (&a.k, &b.k) {
        (Ex::Var(a), Ex::Var(b)) => a == b,
        (Ex::Field(a, n), Ex::Field(b, m)) => n == m && same_place(a, b),
        _ => false,
    }
}

/// Whether two expressions are the same key, made without a call, which could give something else the second time.
/// What `e` puts after the text in `place`, if it starts with that text.
fn added(place: &E, e: &E) -> Option<E> {
    let k = match &e.k {
        Ex::Bin("+", a, b) if same_key(place, a) => return Some((**b).clone()),
        Ex::Bin("+", a, b) => Ex::Bin("+", Box::new(added(place, a)?), b.clone()),
        Ex::Interp(parts) if parts.len() > 1 && same_key(place, &parts[0]) => Ex::Interp(parts[1..].to_vec()),
        _ => return None,
    };
    Some(E { pos: e.pos, k })
}
fn same_key(a: &E, b: &E) -> bool {
    match (&a.k, &b.k) {
        (Ex::Var(a), Ex::Var(b)) => a == b,
        (Ex::Int(a), Ex::Int(b)) => a == b,
        (Ex::Str(a), Ex::Str(b)) => a == b,
        (Ex::Field(a, n), Ex::Field(b, m)) => n == m && same_key(a, b),
        (Ex::Index(a, i), Ex::Index(b, j)) => same_key(a, b) && same_key(i, j),
        (Ex::Bin(o, a, x), Ex::Bin(p, b, y)) => o == p && same_key(a, b) && same_key(x, y),
        (Ex::Interp(a), Ex::Interp(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_key(a, b)),
        _ => false,
    }
}

/// For `var v = m[k] ?? ...` at `i`: the later `m[k] = v` in the same block, with `m` and `k`, if every path
/// gets there and nothing on the way reads `m`, changes `k` or gives either name a new meaning.
fn stored_back<'e>(b: &'e Block, i: usize, changers: &HashSet<String>) -> Option<(usize, &'e E, &'e E)> {
    let (v, m, k) = match &b[i].k {
        Sk::Let { mutable: true, name, e: E { k: Ex::Else(a, _), .. }, .. } => match &a.k {
            Ex::Index(m, k) => (name, m, k),
            _ => return None,
        },
        _ => return None,
    };
    let at = i + 1 + b[i + 1..].iter().position(|s| matches!(&s.k, Sk::Assign { place: E { k: Ex::Index(n, l), .. }, op: None, e }
        if is_var(e, v) && same_place(m, n) && same_key(k, l)))?;
    let map = root(m)?;
    if map == v || mentions(k, v) || mentions(k, map) {
        return None;
    }
    let mut ok = true;
    for s in &b[i + 1..at] {
        // `break` and `continue` in the body of a loop stay inside it.
        let body = match &s.k {
            Sk::While(.., b) | Sk::Range(.., b) | Sk::For(.., b) => &b[..],
            _ => &[],
        };
        let mut inside = 0;
        body.iter().for_each(|s| walk(&Node::S(s), &mut |n| inside += leaves_loop(n) as usize));
        let mut all = 0;
        walk(&Node::S(s), &mut |n| {
            all += leaves_loop(n) as usize;
            ok &= !matches!(n, Node::S(St { k: Sk::Return(_), .. }) | Node::E(E { k: Ex::Try(_), .. }));
            ok &= !matches!(n, Node::E(E { k: Ex::Var(x), .. }) if x == map);
            ok &= !changes(n, changers).iter().any(|x| mentions(k, x));
        });
        ok &= all == inside;
        ok &= !matches!(&s.k, Sk::Let { name, .. } if name == map || mentions(k, name));
    }
    if ok { Some((at, &**m, &**k)) } else { None }
}
fn leaves_loop(n: &Node) -> bool {
    matches!(n, Node::S(St { k: Sk::Break | Sk::Continue, .. }))
}

#[derive(Clone, Copy)]
enum Node<'a> {
    E(&'a E),
    S(&'a St),
}

/// Calls `f` for everything in a piece of the tree, parents first.
fn walk<'a>(n: &Node<'a>, f: &mut dyn FnMut(&Node<'a>)) {
    f(n);
    let mut parts: Vec<Node<'a>> = vec![];
    match n {
        Node::E(e) => match &e.k {
            Ex::Var(_) | Ex::Int(_) | Ex::Float(_) | Ex::Bool(_) | Ex::Str(_) => {}
            Ex::Interp(a) | Ex::Arr(a) => parts.extend(a.iter().map(Node::E)),
            Ex::Field(a, _) | Ex::Un(_, a) | Ex::Try(a) => parts.push(Node::E(a)),
            Ex::Index(a, b) | Ex::Bin(_, a, b) | Ex::Repeat(a, b) | Ex::Else(a, b) => parts.extend([Node::E(a), Node::E(b)]),
            Ex::Slice(a, b, c) => {
                parts.push(Node::E(a));
                parts.extend(b.iter().chain(c).map(|e| Node::E(e)));
            }
            Ex::Call(g, args) => {
                parts.push(Node::E(g));
                parts.extend(args.iter().map(|a| Node::E(&a.e)));
            }
            Ex::Map(a) => a.iter().for_each(|(k, v)| parts.extend([Node::E(k), Node::E(v)])),
            Ex::Diverge(s) => parts.push(Node::S(s)),
            Ex::If(a, b, c) => parts.extend([Node::E(a), Node::E(b), Node::E(c)]),
            Ex::All(_, a, b, c) => parts.extend([Node::E(a), Node::E(b), Node::E(c)]),
            Ex::Match(e, arms) => {
                parts.push(Node::E(e));
                parts.extend(arms.iter().flat_map(|a| &a.body).map(Node::S));
            }
        },
        Node::S(s) => match &s.k {
            Sk::Let { e, .. } | Sk::Expr(e) | Sk::Assert(e) | Sk::Prove(e) | Sk::Return(Some(e)) => parts.push(Node::E(e)),
            Sk::Assign { place, e, .. } => parts.extend([Node::E(place), Node::E(e)]),
            Sk::If(c, a, b) => {
                parts.push(Node::E(c));
                parts.extend(a.iter().chain(b.iter().flatten()).map(Node::S));
            }
            Sk::While(c, inv, b) | Sk::For(_, _, c, inv, b) => {
                parts.push(Node::E(c));
                parts.extend(inv.iter().map(Node::E));
                parts.extend(b.iter().map(Node::S));
            }
            Sk::Range(_, x, y, inv, b) => {
                parts.extend([Node::E(x), Node::E(y)]);
                parts.extend(inv.iter().map(Node::E));
                parts.extend(b.iter().map(Node::S));
            }
            Sk::Match(e, arms) => {
                parts.push(Node::E(e));
                parts.extend(arms.iter().flat_map(|a| &a.body).map(Node::S));
            }
            Sk::Return(None) | Sk::Break | Sk::Continue => {}
        },
    }
    for p in &parts {
        walk(p, f);
    }
}

/// The variables that this node itself changes.
fn changes(n: &Node, changers: &HashSet<String>) -> Vec<String> {
    let places: Vec<&E> = match n {
        Node::S(St { k: Sk::Assign { place, .. }, .. }) => vec![place],
        Node::E(E { k: Ex::Call(f, args), .. }) => {
            let mut all: Vec<&E> = args.iter().filter(|a| a.is_mut).map(|a| &a.e).collect();
            if let Ex::Field(b, m) = &f.k {
                if matches!(&m[..], "push" | "pop" | "insert" | "reverse" | "sort" | "sort_by" | "remove") || changers.contains(m) {
                    all.push(b);
                }
            }
            all
        }
        _ => vec![],
    };
    places.into_iter().filter_map(root).map(String::from).collect()
}

fn declares(s: &St, name: &str) -> bool {
    match &s.k {
        Sk::Let { name: n, .. } | Sk::Range(n, ..) => n == name,
        Sk::For(a, b, ..) => a == name || b.as_deref() == Some(name),
        Sk::Match(_, arms) => binds(arms, name),
        _ => false,
    }
}
fn binds(arms: &[Arm], name: &str) -> bool {
    arms.iter().flat_map(|a| &a.pats).any(|p| matches!(&p.1, Pat::Name(_, Some(all)) if all.iter().any(|b| b == name)))
}
