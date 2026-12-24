//! Type checker and C generator, in one pass over the tree.
//!
//! Ownership: every expression becomes an `Op`. An owned op is a C temporary that is
//! listed in a scope and released when that scope ends, unless `take` moves it out.
//! A borrowed op points into something that outlives the statement.

use crate::syntax::*;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cap {
    Console,
    Files,
    Env,
    Clock,
    Random,
    Declassify,
}
pub const CAPS: [Cap; 6] = [Cap::Console, Cap::Files, Cap::Env, Cap::Clock, Cap::Random, Cap::Declassify];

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
    /// Stands for a variable whose declaration already failed.
    Bad,
}
use Ty::*;

#[derive(Clone)]
enum Sym {
    Const(E),
    Struct(usize),
    Enum(usize),
    Fn(usize),
}

pub struct Module {
    pub file: String,
    pub items: Vec<(Pos, Item)>,
    /// Alias to module index.
    pub uses: HashMap<String, usize>,
}

struct StructDef {
    name: String,
    pos: Pos,
    fields: Vec<(String, Ty)>,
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
    variants: Vec<(String, Vec<Ty>)>,
}
struct FnDef {
    name: String,
    params: Vec<(String, bool, Ty)>,
    ret: Ty,
    pos: Pos,
}

#[derive(Clone)]
struct Local {
    name: String,
    c: String,
    ty: Ty,
    mutable: bool,
}

#[derive(Default)]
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
}

enum Space {
    Module(usize),
    Enum(usize),
}

/// What the compiler learned about a program, for the command line to use.
pub struct Output {
    pub c: String,
    pub caps: Vec<Cap>,
    pub tests: Vec<String>,
    pub uses: Vec<(Pos, String)>,
}

pub struct Gen<'a> {
    mods: &'a [Module],
    names: Vec<HashMap<String, Sym>>,
    structs: Vec<StructDef>,
    facts: Vec<Option<Facts>>,
    enums: Vec<EnumDef>,
    fns: Vec<FnDef>,
    types: Vec<Ty>,
    seen: HashSet<Ty>,
    /// Types that need a generated `==`.
    equal: Vec<Ty>,
    strings: HashMap<Vec<u8>, usize>,
    string_defs: String,
    errors: Vec<Error>,
    uses: Vec<(Pos, String)>,
    has_secrets: bool,
    // Per function.
    module: usize,
    body: String,
    scopes: Vec<Scope>,
    ret: Ty,
    count: usize,
    in_test: bool,
    mut_ok: bool,
    decl: Option<Local>,
}

const MAX_STRUCT: u64 = 64 * 1024;
const BUILTINS: &[&str] = &[
    "str", "int", "float", "parse_int", "parse_float", "byte", "abs", "min", "max", "sqrt", "floor", "ceil", "sin",
    "cos", "ln", "exp", "pow", "fixed", "select", "panic", "some", "none", "ok", "err",
];
const TYPE_NAMES: &[&str] =
    &["int", "float", "bool", "str", "void", "Console", "Files", "Env", "Clock", "Random", "Declassify"];

fn sec(t: Ty) -> Ty {
    match t {
        Secret(_) => t,
        t => Secret(Box::new(t)),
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

/// `files_dir` confines the `Files` given to `main`.
pub fn generate(mods: &[Module], testing: bool, files_dir: Option<&str>) -> Result<Output, Vec<Error>> {
    let mut g = Gen {
        mods,
        names: vec![],
        structs: vec![],
        facts: vec![],
        enums: vec![],
        fns: vec![],
        types: vec![],
        seen: HashSet::new(),
        equal: vec![],
        strings: HashMap::new(),
        string_defs: String::new(),
        errors: vec![],
        uses: vec![],
        has_secrets: false,
        module: 0,
        body: String::new(),
        scopes: vec![],
        ret: Void,
        count: 0,
        in_test: false,
        mut_ok: false,
        decl: None,
    };
    g.program(testing, files_dir).map_err(|e| {
        g.errors.extend(e);
        std::mem::take(&mut g.errors)
    })
}

impl<'a> Gen<'a> {
    // ------------------------------------------------------------ declarations

    fn program(&mut self, testing: bool, files_dir: Option<&str>) -> Result<Output, Option<Error>> {
        let mods = self.mods;
        for m in mods {
            let mut names = HashMap::new();
            for (pos, item) in &m.items {
                let (name, sym) = match item {
                    Item::Use { alias, .. } => {
                        if TYPE_NAMES.contains(&&alias[..]) || BUILTINS.contains(&&alias[..]) {
                            self.report(*pos, format!("`{}` is a built-in name", alias));
                        }
                        continue;
                    }
                    Item::Const { name, e } => {
                        if !matches!(e.k, Ex::Int(_) | Ex::Float(_) | Ex::Bool(_) | Ex::Str(_)) {
                            self.report(e.pos, "a const must be a literal");
                        }
                        (name, Sym::Const(e.clone()))
                    }
                    Item::Struct { name, .. } => {
                        self.structs.push(StructDef { name: name.clone(), pos: *pos, fields: vec![] });
                        (name, Sym::Struct(self.structs.len() - 1))
                    }
                    Item::Enum { name, .. } => {
                        self.enums.push(EnumDef { name: name.clone(), variants: vec![] });
                        (name, Sym::Enum(self.enums.len() - 1))
                    }
                    Item::Fn { name, is_test, .. } => {
                        self.fns.push(FnDef { name: name.clone(), params: vec![], ret: Void, pos: *pos });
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
        let (mut si, mut ei, mut fi) = (0, 0, 0);
        for (mi, m) in mods.iter().enumerate() {
            self.module = mi;
            for (pos, item) in &m.items {
                match item {
                    Item::Struct { fields, .. } => {
                        let mut out: Vec<(String, Ty)> = vec![];
                        for (n, t) in fields {
                            if out.iter().any(|f| f.0 == *n) || n == "_" {
                                self.report(*pos, format!("field `{}` cannot be declared twice", n));
                            }
                            out.push((n.clone(), self.ty_or_bad(t)));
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
                    Item::Fn { params, ret, is_test, .. } => {
                        let mut out: Vec<(String, bool, Ty)> = vec![];
                        for p in params {
                            if p.name != "_" && out.iter().any(|q| q.0 == p.name) {
                                self.report(p.pos, format!("parameter `{}` is declared twice", p.name));
                            }
                            self.check_local_name(&p.name, p.pos);
                            let t = self.ty_or_bad(&p.ty);
                            if *is_test && (t != Ty::Cap(Cap::Declassify) || p.is_mut) {
                                self.report(p.pos, "a test can only take `Declassify`");
                            }
                            out.push((p.name.clone(), p.is_mut, t));
                        }
                        self.fns[fi].params = out;
                        self.fns[fi].ret = match ret {
                            None => Void,
                            Some(TyEx::Name(None, n, _)) if n == "void" => Void,
                            Some(t) => self.ty_or_bad(t),
                        };
                        fi += 1;
                    }
                    _ => {}
                }
            }
        }
        for i in 0..self.structs.len() {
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
        if !self.errors.is_empty() {
            return Err(None);
        }
        self.facts = vec![None; self.structs.len()];
        for i in 0..self.structs.len() {
            if self.fact(i).size > MAX_STRUCT {
                let pos = self.structs[i].pos;
                self.report(pos, "this struct is over 64 KB; hold large parts in an array");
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
        for (mi, m) in mods.iter().enumerate() {
            self.module = mi;
            for (pos, item) in &m.items {
                if let Item::Fn { name, body, is_test, .. } = item {
                    self.in_test = *is_test;
                    let head = self.function(fi, body, *pos);
                    if *is_test && mi == 0 {
                        tests.push((name.clone(), fi));
                    }
                    writeln!(protos, "{};", head).unwrap();
                    writeln!(code, "{} {{\n{}}}\n", head, self.body).unwrap();
                    fi += 1;
                }
            }
        }

        // Entry point.
        let mut caps = vec![];
        let mut start = String::new();
        if testing {
            for (i, (_, f)) in tests.iter().enumerate() {
                let args = vec!["0"; self.fns[*f].params.len()].join(", ");
                writeln!(start, "  if (which == {}) f{}({});", i, f, args).unwrap();
            }
        } else if let Some(Sym::Fn(f)) = self.names[0].get("main").cloned() {
            let pos = self.fns[f].pos;
            let mut args = vec![];
            let files = files_dir.map_or("files_root()".to_string(), |d| format!("files_in({})", c_string(d.as_bytes())));
            for (_, is_mut, t) in self.fns[f].params.clone() {
                match t {
                    Ty::Cap(c) if !is_mut && !caps.contains(&c) => {
                        caps.push(c);
                        args.push(if c == Cap::Files { "files".into() } else { "0".to_string() });
                    }
                    _ => self.report(pos, "each parameter of `main` must be a different capability, such as `io: Console`"),
                }
            }
            if caps.contains(&Cap::Files) {
                writeln!(start, "  Files *files = {};", files).unwrap();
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
        } else if self.errors.is_empty() {
            self.report(Pos { file: 0, line: 1, col: 1 }, "no `fn main` in this file");
        }
        if !self.errors.is_empty() {
            return Err(None);
        }
        caps.sort();
        let strs = include_str!("array.c")
            .replace("$RELEASE", "rel_s(a->d[i]);")
            .replace("$RETAIN_V", "ret_s(v)")
            .replace("$RETAIN", "ret_s(a->d[i])")
            .replace("$FIN", "$N_fin")
            .replace("$WIPE", "0")
            .replace("$N", "As")
            .replace("$T", "Str *");
        let mut c = include_str!("runtime.c").replace("//ARRAY_OF_STR", &strs);
        c += &self.string_defs;
        c += &self.type_defs();
        c += &protos;
        c += &code;
        // What the kernel lets the program do on macOS. Reading a secret needs an ioctl on the terminal.
        let mut profile = String::from("(version 1)(deny default)(allow sysctl-read)(allow file-ioctl)");
        match files_dir {
            _ if !caps.contains(&Cap::Files) => {}
            Some(d) => write!(profile, "(allow file* (subpath \"{}\"))", d.replace('\\', "\\\\").replace('"', "\\\"")).unwrap(),
            None => profile += "(allow file*)",
        }
        let which = if testing { "  int which = argc > 1 ? atoi(argv[1]) : -1;\n" } else { "" };
        write!(
            c,
            "int main(int argc, char **argv) {{\n  int code = 0;\n  rt_start(argc, argv, {}, {});\n{}{}  rt_flush();\n  return code;\n}}\n",
            c_string(profile.as_bytes()), self.has_secrets as u8, which, start
        )
        .unwrap();
        self.uses.sort_by_key(|u| (u.0.file, u.0.line, u.0.col));
        Ok(Output { c, caps, tests: tests.into_iter().map(|t| t.0).collect(), uses: std::mem::take(&mut self.uses) })
    }

    fn report(&mut self, pos: Pos, msg: impl Into<String>) {
        let msg = msg.into();
        // An empty message marks fallout from an error that was already reported.
        if !msg.is_empty() {
            self.errors.push(Error { pos, msg });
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
            while let Opt(t) | Res(t) = inner {
                inner = t;
                all.size += 8;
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
            Opt(t) | Res(t) => self.contains_itself(t, path),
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

    fn ty(&mut self, t: &TyEx) -> R<Ty> {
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
                    return self.named(self.module, n, *pos, hint);
                }
            },
            TyEx::Name(Some(a), n, pos) => match self.mods[self.module].uses.get(a) {
                Some(m) => return self.named(*m, n, *pos, String::new()),
                None => return fail(*pos, format!("unknown module `{}`", a)),
            },
            TyEx::Secret(t, pos) => match self.ty(t)? {
                t @ (Int | Bool | Str) => Secret(Box::new(t)),
                _ => return fail(*pos, "only `int`, `bool` and `str` can be secret"),
            },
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

    fn named(&self, m: usize, n: &str, pos: Pos, hint: String) -> R<Ty> {
        match self.names[m].get(n) {
            Some(Sym::Struct(i)) => Ok(Struct(*i)),
            Some(Sym::Enum(i)) => Ok(Enum(*i)),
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
            Secret(t) => format!("secret {}", self.show(t)),
            Arr(t) => format!("[{}]", self.show(t)),
            Map(k, v) => format!("[{}: {}]", self.show(k), self.show(v)),
            Opt(t) => self.show(t) + "?",
            Res(t) => self.show(t) + "!",
            Struct(i) => self.structs[*i].name.clone(),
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
            Secret(t) => "S".to_string() + &self.id(t),
            Arr(t) => "A".to_string() + &self.id(t),
            Map(k, v) => format!("M{}{}", self.id(k), self.id(v)),
            Opt(t) => "O".to_string() + &self.id(t),
            Res(t) => "R".to_string() + &self.id(t),
            Struct(i) => format!("T{}_", i),
            Enum(i) => format!("E{}_", i),
            Ty::Cap(Cap::Files) => "F".into(),
            Ty::Cap(c) => format!("c{}", *c as u8),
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
            Ty::Cap(_) => "char".into(),
            Bad => "int".into(),
        }
    }

    /// Records a type, after every type it holds by value.
    fn need(&mut self, t: &Ty) {
        if self.seen.contains(t) {
            return;
        }
        self.has_secrets |= is_secret(t);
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

    fn counted(&self, t: &Ty) -> bool {
        match t {
            Str | Arr(_) | Map(..) | Res(_) | Ty::Cap(Cap::Files) => true,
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
        // Structs held by value come first; `need` has already put them in order.
        for t in &types {
            let id = self.id(t);
            match t {
                Opt(x) => writeln!(out, "struct {} {{ bool has; {} v; }};", id, self.ctype(x)).unwrap(),
                Res(x) if **x == Void => writeln!(out, "struct {} {{ Str *err; }};", id).unwrap(),
                Res(x) => writeln!(out, "struct {} {{ Str *err; {} v; }};", id, self.ctype(x)).unwrap(),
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
            if self.counted(t) && !matches!(t, Str | Ty::Cap(_)) && *t != Secret(Box::new(Str)) && *t != Arr(Box::new(Str)) {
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
            match t {
                Arr(x) if **x != Str => {
                    let s = include_str!("array.c")
                        .replace("$RELEASE", &self.release(x, "a->d[i]"))
                        .replace("$RETAIN_V", &self.retain(x, "v"))
                        .replace("$RETAIN", &self.retain(x, "a->d[i]"))
                        .replace("$FIN", if self.counted(x) || self.wipes(x) { "$N_fin" } else { "0" })
                        .replace("$WIPE", if self.wipes(x) { "1" } else { "0" })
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
                        .replace("$WIPE", if self.wipes(v) { "1" } else { "0" })
                        .replace("$N", &id)
                        .replace("$K", &self.ctype(k))
                        .replace("$V", &self.ctype(v));
                    out += &s;
                }
                Enum(i) if !self.simple_enum(*i) => {
                    let variants = self.enums[*i].variants.clone();
                    let (mut u, mut fin, mut units) = (String::new(), String::new(), String::new());
                    let mut wipe = false;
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
        out + &fns + &self.equal_defs()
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
        Op { c, ty, owned, stable: true }
    }
    fn own(&mut self, op: Op) -> Op {
        if op.owned || !self.counted(&op.ty) {
            return op;
        }
        let r = self.retain(&op.ty, &op.c);
        self.made(op.ty, &r)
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
    fn trap_if(&mut self, cond: &str, pos: Pos, why: &str) {
        let at = self.at(pos);
        self.put(format!("if (UNLIKELY({})) trap({}, {});", cond, at, c_string(why.as_bytes())));
    }

    // ------------------------------------------------------------ functions and statements

    fn function(&mut self, fi: usize, body: &Block, pos: Pos) -> String {
        self.body = String::new();
        self.scopes = vec![Scope::default()];
        self.ret = self.fns[fi].ret.clone();
        let mut head = vec![];
        for (n, is_mut, t) in self.fns[fi].params.clone() {
            let c = self.fresh();
            let ct = self.ctype(&t);
            head.push(format!("{} {}{}", ct, if is_mut { "*" } else { "" }, c));
            if n != "_" {
                let c = if is_mut { format!("(*{})", c) } else { c };
                self.scopes[0].vars.push(Local { name: n, c, ty: t, mutable: is_mut });
            }
        }
        let ended = self.statements(body);
        if !ended && self.ret != Void {
            let msg = format!("`{}` must return `{}` on every path", self.fns[fi].name, self.show(&self.ret));
            self.report(pos, msg);
        }
        if !ended {
            self.drops(0, None);
        }
        let ret = self.ret.clone();
        let head = if head.is_empty() { "void".to_string() } else { head.join(", ") };
        format!("static {} f{}({})", self.ctype(&ret), fi, head)
    }

    /// Runs statements in the current scope. True when the end cannot be reached.
    fn statements(&mut self, b: &Block) -> bool {
        let mut ended = false;
        for s in b {
            ended |= self.statement(s);
        }
        ended
    }

    fn block(&mut self, b: &Block, is_loop: bool) -> (bool, bool) {
        self.open();
        self.scopes.last_mut().unwrap().is_loop = is_loop;
        let ended = self.statements(b);
        let broken = self.close(ended).broken;
        (ended, broken)
    }

    fn statement(&mut self, s: &St) -> bool {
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
                    self.decl = Some(Local { name: name.clone(), c: "bad".into(), ty, mutable: *mutable });
                }
                // Only a statement that could have ended the path hides a missing return.
                !matches!(s.k, Sk::Let { .. } | Sk::Assign { .. } | Sk::Assert(_))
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
    fn condition(&mut self, e: &E, what: &str) -> R<String> {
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
        Ok(c)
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
                let v = self.give(op);
                self.put(format!("{} = {};", c, v));
                self.decl = Some(Local { name: name.clone(), c, ty, mutable: *mutable });
            }
            Sk::Assign { place, op, e } => self.assign(place, *op, e)?,
            Sk::Expr(e) => {
                let op = self.mutating(e, None)?;
                // `xs.pop()` and `m.remove(k)` are worth doing for their effect alone.
                let effect = matches!(&e.k, Ex::Call(f, _) if matches!(&f.k, Ex::Field(b, n)
                    if n == "pop" || n == "remove" && matches!(self.peek_type(b), Some(Map(..)))));
                if op.ty != Void && !effect {
                    let t = self.show(&op.ty);
                    let hint = if matches!(op.ty, Res(_)) { "add `?` to pass the error on, handle it with `match`, or " } else { "" };
                    return fail(e.pos, format!("this `{}` is unused; {}write `let _ = ...` to discard it", t, hint));
                }
                return Ok(matches!(&e.k, Ex::Call(f, _) if matches!(&f.k, Ex::Var(n) if n == "panic")));
            }
            Sk::If(c, a, b) => {
                let c = self.condition(c, "`if`")?;
                self.put(format!("if ({})", c));
                let (a, _) = self.block(a, false);
                if let Some(b) = b {
                    self.put("else");
                    let (b, _) = self.block(b, false);
                    return Ok(a && b);
                }
            }
            Sk::While(c, b) => {
                self.put("while (1)");
                self.open();
                self.scopes.last_mut().unwrap().is_loop = true;
                let forever = matches!(c.k, Ex::Bool(true));
                let c = self.condition(c, "`while`")?;
                self.put(format!("if (!{}) break;", c));
                let ended = self.statements(b);
                let broken = self.close(ended).broken;
                return Ok(forever && !broken);
            }
            Sk::Range(v, a, b, body) => {
                let a = self.expect(a, &Int)?;
                let a = self.temp(&Int, &a.c);
                let b = self.expect(b, &Int)?;
                let b = self.temp(&Int, &b.c);
                let i = self.fresh();
                self.put(format!("for (i64 {0} = {1}; {0} < {2}; {0}++)", i, a, b));
                self.loop_body(&[(v, i, Int)], body, s.pos);
            }
            Sk::For(v, v2, e, body) => {
                let op = self.expr(e, None)?;
                let op = if op.stable { op } else { self.own(op) };
                let i = self.fresh();
                match (op.ty.clone(), v2) {
                    (Arr(t), None) => {
                        self.put(format!("for (i64 {0} = 0; {0} < {1}->len; {0}++)", i, op.c));
                        self.loop_body(&[(v, format!("{}->d[{}]", op.c, i), *t)], body, s.pos);
                    }
                    (Map(k, t), Some(v2)) => {
                        self.put(format!("for (i64 {0} = 0; {0} < {1}->used; {0}++) if ({1}->e[{0}].live)", i, op.c));
                        let at = format!("{}->e[{}]", op.c, i);
                        self.loop_body(&[(v, at.clone() + ".k", *k), (v2, at + ".v", *t)], body, s.pos);
                    }
                    (Map(..), None) => return fail(e.pos, "a map needs two names: `for k, v in m`"),
                    (Arr(_), Some(_)) => return fail(e.pos, "an array needs one name; for the index use `for i in 0..xs.len()`"),
                    (t, _) => return fail(e.pos, format!("cannot loop over `{}`", self.show(&t))),
                }
            }
            Sk::Match(e, arms) => return self.match_statement(e, arms, s.pos),
            Sk::Return(None) => {
                if self.ret != Void {
                    return fail(s.pos, format!("expected a `{}` to return", self.show(&self.ret)));
                }
                self.drops(0, None);
                self.put("return;");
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
                let v = if local { op.c } else { self.give(op) };
                let r = self.temp(&ret, &v);
                self.drops(0, Some(&v));
                self.put(format!("return {};", r));
                return Ok(true);
            }
            Sk::Break | Sk::Continue => {
                let i = match self.scopes.iter().rposition(|s| s.is_loop) {
                    Some(i) => i,
                    None => return fail(s.pos, "`break` and `continue` only work inside a loop"),
                };
                self.drops(i, None);
                if matches!(s.k, Sk::Break) {
                    self.scopes[i].broken = true;
                    self.put("break;");
                } else {
                    self.put("continue;");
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
                self.put(format!("if (UNLIKELY(!{})) {{", r.c));
                self.scopes.push(Scope::default());
                let at = self.at(s.pos);
                // Say what the two sides were, when they have a text form.
                if [&x.ty, &y.ty].iter().all(|t| matches!(t, Int | Float | Bool | Str)) {
                    let (x, y) = (self.text(x, a.pos)?, self.text(y, b.pos)?);
                    let (head, op) = (self.literal(b"assertion failed: "), self.literal(format!(" {} ", op).as_bytes()));
                    self.put(format!("trap_str({}, str_join(4, (Str *[]){{ {}, {}, {}, {} }}));", at, head, x.c, op, y.c));
                } else {
                    self.put(format!("trap({}, \"assertion failed\");", at));
                }
                self.close(true);
            }
            Sk::Assert(e) => {
                let c = self.condition(e, "`assert`")?;
                self.trap_if(&format!("!{}", c), s.pos, "assertion failed");
            }
        }
        Ok(false)
    }

    fn bind(&mut self, vars: &[(&String, String, Ty)], pos: Pos) {
        for (n, c, t) in vars {
            if *n == "_" {
                continue;
            }
            self.check_local_name(n, pos);
            if self.scopes.last().unwrap().vars.iter().any(|v| v.name == **n) {
                self.report(pos, format!("`{}` is already declared in this block", n));
            }
            let c = self.temp(t, c);
            let l = Local { name: n.to_string(), c, ty: t.clone(), mutable: false };
            self.scopes.last_mut().unwrap().vars.push(l);
        }
    }

    fn loop_body(&mut self, vars: &[(&String, String, Ty)], body: &Block, pos: Pos) {
        self.open();
        self.scopes.last_mut().unwrap().is_loop = true;
        self.bind(vars, pos);
        let ended = self.statements(body);
        self.close(ended);
    }

    fn match_statement(&mut self, e: &E, arms: &[Arm], pos: Pos) -> R<bool> {
        let op = self.mutating(e, None)?;
        let op = if op.stable { op } else { self.own(op) };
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
                ("err".into(), format!("{}.err", c), vec![(format!("{}.err", c), Str)]),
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
            Secret(_) => return fail(e.pos, "a secret cannot decide `match`; use `select`"),
            t => {
                return fail(e.pos, format!("`match` works on enums, optionals and results, not `{}`; use `if`", self.show(t)))
            }
        };
        let mut left: Vec<&str> = cases.iter().map(|c| &c.0[..]).collect();
        let mut all_end = true;
        for (n, arm) in arms.iter().enumerate() {
            let last = n + 1 == arms.len();
            let mut vars = vec![];
            let mut test = "1";
            if arm.name == "_" && arm.binds.is_none() {
                if left.is_empty() || !last {
                    return fail(arm.pos, "`_` must be the last arm and have something left to match");
                }
                left.clear();
            } else {
                let case = match cases.iter().find(|c| c.0 == arm.name) {
                    Some(c) => c,
                    None => {
                        let names: Vec<_> = cases.iter().map(|c| &c.0[..]).collect();
                        return fail(arm.pos, format!("no variant `{}` in `{}`; it has {}", arm.name, self.show(&op.ty), names.join(", ")));
                    }
                };
                match left.iter().position(|l| *l == arm.name) {
                    Some(i) => left.remove(i),
                    None => return fail(arm.pos, format!("`{}` is already matched above", arm.name)),
                };
                test = &case.1;
                let binds = arm.binds.as_deref().unwrap_or(&[]);
                if binds.len() != case.2.len() || (arm.binds.is_some() && binds.is_empty()) {
                    return fail(arm.pos, format!("`{}` binds {} value(s), found {}", arm.name, case.2.len(), binds.len()));
                }
                for (b, (c, t)) in binds.iter().zip(&case.2) {
                    vars.push((b, c.clone(), t.clone()));
                }
            }
            // The last arm needs no test once the cases are covered.
            let test = if last && left.is_empty() { "1" } else { test };
            self.put(format!("{}if ({})", if n > 0 { "else " } else { "" }, test));
            self.open();
            self.bind(&vars, arm.pos);
            let ended = self.statements(&arm.body);
            self.close(ended);
            all_end &= ended;
        }
        if !left.is_empty() {
            return fail(pos, format!("this `match` is not exhaustive; it misses {}", left.join(", ")));
        }
        Ok(all_end)
    }

    // ------------------------------------------------------------ places

    fn local(&self, n: &str) -> Option<&Local> {
        self.scopes.iter().rev().find_map(|s| s.vars.iter().rev().find(|v| v.name == n))
    }

    /// The C lvalue of something that is about to change.
    fn place(&mut self, e: &E) -> R<(String, Ty)> {
        let mut indexes = vec![];
        self.place_indexes(e, &mut indexes)?;
        self.place_at(e, &indexes)
    }

    /// Evaluates the array indexes in a place, outermost first.
    fn place_indexes(&mut self, e: &E, out: &mut Vec<String>) -> R<()> {
        match &e.k {
            Ex::Field(b, _) => self.place_indexes(b, out),
            Ex::Index(b, i) => {
                self.place_indexes(b, out)?;
                if let Some(Arr(_)) = self.peek_type(b) {
                    let i = self.expect_index(i)?;
                    out.push(self.temp(&Int, &i.c));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Shared arrays on the way are copied first.
    fn place_at(&mut self, e: &E, indexes: &[String]) -> R<(String, Ty)> {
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
                let (i, before) = indexes.split_last().map_or(("", indexes), |(i, b)| (&i[..], b));
                let (c, t) = self.place_at(b, before)?;
                match t {
                    Arr(t) => {
                        let id = self.id(&Arr(t.clone()));
                        self.put(format!("{0} = {1}_unique({0});", c, id));
                        self.trap_if(&format!("(u64){} >= (u64){}->len", i, c), e.pos, "index out of range");
                        Ok((format!("{}->d[{}]", c, i), *t))
                    }
                    Map(..) => fail(e.pos, "cannot change a value inside a map; read it, change the copy, and store it with `m[k] = v`"),
                    Str => fail(e.pos, "a `str` cannot be changed; build a new one"),
                    t => fail(e.pos, format!("cannot index `{}`", self.show(&t))),
                }
            }
            _ => fail(e.pos, "only a variable, or a field or element of one, can be changed"),
        }
    }

    fn assign(&mut self, place: &E, op: Option<&'static str>, e: &E) -> R<()> {
        if let Ex::Index(b, k) = &place.k {
            if let Some(Map(kt, vt)) = self.peek_type(b) {
                if op.is_some() {
                    return fail(place.pos, "`m[k]` is an optional; write `m[k] = (m[k] ?? 0) + 1`");
                }
                let v = self.mutating(e, Some(&vt))?;
                let v = self.coerce(v, &vt, e.pos)?;
                let v = self.own(v);
                let k = self.expect(k, &kt)?;
                let k = self.own(k);
                let (c, t) = self.place(b)?;
                let (k, v) = (self.take(&k), self.take(&v));
                self.put(format!("{0} = {1}_set({0}, {2}, {3});", c, self.id(&t), k, v));
                return Ok(());
            }
        }
        let want = match op {
            Some(_) => None,
            None => self.peek_type(place),
        };
        let v = self.mutating(e, want.as_ref())?;
        if let Some(op) = op {
            let v = if v.ty == Str || v.ty == sec(Str) { v } else { let c = self.temp(&v.ty, &v.c); Op { c, ..v } };
            let (c, t) = self.place(place)?;
            if op == "+" && *bare(&t) == Str {
                let v = self.coerce(v, &t, e.pos)?;
                self.put(format!("{0} = str_append({0}, {1});", c, v.c));
                if is_secret(&t) {
                    self.put(format!("str_mark({});", c));
                }
                return Ok(());
            }
            let old = Op { c: c.clone(), ty: t.clone(), owned: false, stable: false };
            let new = self.binary(op, old, v, place.pos)?;
            let new = self.coerce(new, &t, e.pos)?;
            self.put(format!("{} = {};", c, new.c));
            return Ok(());
        }
        let v = match &want {
            Some(w) => self.coerce(v, w, e.pos)?,
            None => v,
        };
        let v = self.own(v);
        let (c, t) = self.place(place)?;
        let v = self.coerce(v, &t, e.pos)?;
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
        if let Struct(i) = t {
            let s = &self.structs[*i];
            if let Some(i) = s.fields.iter().position(|f| f.0 == n) {
                return Ok((i, s.fields[i].1.clone()));
            }
            let hint = closest(n, s.fields.iter().map(|f| &f.0[..]));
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
        if let Secret(t) = want {
            if **t == op.ty {
                if op.ty == Str {
                    self.put(format!("str_mark({});", op.c));
                }
                // The temporary keeps its place in the scope: both types release the same way.
                return Ok(Op { ty: want.clone(), ..op });
            }
        }
        let hint = match (&op.ty, want) {
            (Secret(t), w) if **t == *w => "; a secret needs `Declassify.reveal` to become public",
            (Opt(t), w) if **t == *w => "; unwrap it with `??`, `?` or `match`",
            (Res(t), w) if **t == *w => "; unwrap it with `?`, `??` or `match`",
            (t, Opt(w)) if *t == **w => "; wrap it with `some(...)`",
            (t, Res(w)) if *t == **w => "; wrap it with `ok(...)`",
            (Int, Float) => "; convert it with `float(...)`",
            (Float, Int) => "; convert it with `int(...)`",
            (Int | Float | Bool, Str) => "; convert it with `str(...)`",
            (Void, _) => "; this call has no value",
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
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true });
        match &e.k {
            Ex::Int(i64::MIN) => plain("INT64_MIN".into(), Int),
            Ex::Int(n) => plain(format!("INT64_C({})", n), Int),
            Ex::Float(f) => plain(format!("{:e}", f), Float),
            Ex::Bool(b) => plain((*b as u8).to_string(), Bool),
            Ex::Str(b) => plain(self.literal(b), Str),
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
                    return match want {
                        Some(t @ Opt(_)) => {
                            let t = t.clone();
                            let c = self.temp(&t, "{0}");
                            plain(c, t)
                        }
                        _ => fail(pos, "cannot tell which type this `none` is; add a type, like `let x: int? = none`"),
                    };
                }
                if let Some(l) = self.local(n) {
                    if l.ty == Bad {
                        return fail(pos, "");
                    }
                    return Ok(Op { c: l.c.clone(), ty: l.ty.clone(), owned: false, stable: !l.mutable });
                }
                match self.names[self.module].get(n) {
                    Some(Sym::Const(e)) => {
                        let e = e.clone();
                        self.expr(&e, want)
                    }
                    Some(Sym::Fn(_)) => fail(pos, format!("`{}` is a function; call it with `{}(...)`", n, n)),
                    Some(_) => fail(pos, format!("`{}` is a type, not a value", n)),
                    None => fail(pos, format!("unknown name `{}`{}", n, self.suggest(n))),
                }
            }
            Ex::Field(b, n) => {
                match self.space(b) {
                    Some(Space::Enum(i)) => return self.variant(i, n, None, pos),
                    Some(Space::Module(m)) => {
                        return match self.names[m].get(n) {
                            Some(Sym::Const(e)) => {
                                let e = e.clone();
                                self.expr(&e, want)
                            }
                            _ => fail(pos, format!("module `{}` has no const `{}`", self.mods[m].file, n)),
                        }
                    }
                    None => {}
                }
                let b = self.expr(b, None)?;
                let (i, t) = self.field(&b.ty, n, pos)?;
                Ok(Op { c: format!("{}.f{}", b.c, i), ty: t, owned: false, stable: b.stable })
            }
            Ex::Index(b, i) => {
                let b = self.expr(b, None)?;
                match b.ty.clone() {
                    Arr(t) => {
                        let i = self.expect_index(i)?;
                        self.trap_if(&format!("(u64){} >= (u64){}->len", i.c, b.c), pos, "index out of range");
                        let c = self.temp(&t, &format!("{}->d[{}]", b.c, i.c));
                        Ok(Op { c, ty: *t, owned: false, stable: b.stable })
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
                        Ok(Op { c, ty: t, owned: false, stable: b.stable })
                    }
                    t if *bare(&t) == Str => {
                        let i = self.expect_index(i)?;
                        self.trap_if(&format!("(u64){} >= (u64){}->len", i.c, b.c), pos, "index out of range");
                        let ty = if is_secret(&t) { sec(Int) } else { Int };
                        let c = self.temp(&ty, &format!("(unsigned char){}->d[{}]", b.c, i.c));
                        plain(c, ty)
                    }
                    t => fail(pos, format!("cannot index `{}`", self.show(&t))),
                }
            }
            Ex::Slice(b, from, to) => {
                let b = self.expr(b, None)?;
                if !matches!(bare(&b.ty), Str | Arr(_)) {
                    return fail(pos, format!("cannot slice `{}`", self.show(&b.ty)));
                }
                let from = match from {
                    Some(e) => self.expect_index(e)?.c,
                    None => "0".into(),
                };
                let to = match to {
                    Some(e) => self.expect_index(e)?.c,
                    None => format!("{}->len", b.c),
                };
                self.trap_if(&format!("{0} < 0 || {1} < {0} || {1} > {2}->len", from, to, b.c), pos, "slice out of range");
                if *bare(&b.ty) == Str {
                    let c = format!("str_new({}->d + {}, {} - {})", b.c, from, to, from);
                    return Ok(self.string(c, is_secret(&b.ty)));
                }
                let c = format!("{}_slice({}, {}, {})", self.id(&b.ty), b.c, from, to);
                Ok(self.made(b.ty, &c))
            }
            Ex::Un(op, x) => {
                let x = self.expr(x, None)?;
                match (*op, &x.ty) {
                    ("-", Int) => {
                        self.trap_if(&format!("{} == INT64_MIN", x.c), pos, "integer overflow");
                        let c = self.temp(&Int, &format!("-{}", x.c));
                        plain(c, Int)
                    }
                    ("-", Float) => plain(format!("(-({}))", x.c), Float),
                    ("-", t) if *t == sec(Int) => plain(format!("((i64)(0 - (u64){}))", x.c), t.clone()),
                    ("!", t) if *bare(t) == Bool => plain(format!("((bool)({} ^ 1))", x.c), t.clone()),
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
                let y = self.expr(b, None)?;
                self.want_bool(&y, b.pos, op)?;
                self.put(format!("{} = {};", c, y.c));
                self.close(false);
                plain(c, y.ty)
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
                Ok(a)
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
                self.trap_if(&format!("{} < 0", n.c), pos, "negative array length");
                let ty = Arr(Box::new(op.ty));
                self.need(&ty);
                let c = format!("{}_repeat({}, {})", self.id(&ty), op.c, n.c);
                Ok(self.made(ty, &c))
            }
            Ex::Map(all) => {
                let (mut kt, mut vt) = match want {
                    Some(Map(k, v)) => (Some((**k).clone()), Some((**v).clone())),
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
            Ex::Try(x) => {
                self.mut_ok = mut_ok;
                let op = self.expr(x, None)?;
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
                    self.put(format!("{}.err = {};", out, e));
                }
                self.drops(0, None);
                self.put(format!("return {}; }}", out));
                if t == Void {
                    return plain(String::new(), Void);
                }
                if owned {
                    return Ok(self.made(t, &format!("{}.v", c)));
                }
                Ok(Op { c: format!("{}.v", c), ty: t, owned: false, stable: op.stable })
            }
            Ex::Else(a, b) => {
                self.mut_ok = mut_ok;
                let a_op = self.expr(a, None)?;
                let (t, r) = match &a_op.ty {
                    Opt(t) => ((**t).clone(), false),
                    Res(t) => ((**t).clone(), true),
                    t => return fail(a.pos, format!("`??` needs an optional or result on the left, found `{}`", self.show(t))),
                };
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
                match &b.k {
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
                        let v = self.give(op);
                        self.put(format!("{} = {};", out, v));
                    }
                }
                self.close(ended);
                if t == Void {
                    return plain(String::new(), Void);
                }
                self.put(format!("else {} = {}.v;", out, a_c));
                Ok(self.held(t, out))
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
            Secret(_) => return fail(pos, "a secret `int` or `bool` cannot become text; reveal it with `Declassify`"),
            Bad => return fail(pos, ""),
            t => return fail(pos, format!("`{}` has no text form; format its parts instead", self.show(t))),
        };
        Ok(self.made(Str, &format!("{}({})", f, op.c)))
    }

    fn binary(&mut self, op: &str, a: Op, b: Op, pos: Pos) -> R<Op> {
        let secret = is_secret(&a.ty) || is_secret(&b.ty);
        let (x, y) = (&a.c, &b.c);
        let mark = |t: Ty| if secret { sec(t) } else { t };
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true });
        let (at, bt) = (bare(&a.ty).clone(), bare(&b.ty).clone());
        let cmp = matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=");
        let eq = matches!(op, "==" | "!=");
        if at == bt {
            match &at {
                Int if matches!(op, "+" | "-" | "*") && !secret => {
                    let f = match op {
                        "+" => "add",
                        "-" => "sub",
                        _ => "mul",
                    };
                    let c = self.fresh();
                    self.put(format!("i64 {};", c));
                    self.trap_if(&format!("__builtin_{}_overflow({}, {}, &{})", f, x, y, c), pos, "integer overflow");
                    return plain(c, Int);
                }
                Int if matches!(op, "+" | "-" | "*" | "+%" | "-%" | "*%") => {
                    let c = self.temp(&Int, &format!("(i64)((u64){} {} (u64){})", x, &op[..1], y));
                    return plain(c, mark(Int));
                }
                Int if matches!(op, "/" | "%") => {
                    if secret {
                        return fail(pos, format!("`{}` on a secret is not allowed: its timing would reveal the value", op));
                    }
                    self.trap_if(&format!("{} == 0", y), pos, "division by zero");
                    self.trap_if(&format!("{} == -1 && {} == INT64_MIN", y, x), pos, "integer overflow");
                    let c = self.temp(&Int, &format!("{} {} {}", x, op, y));
                    return plain(c, Int);
                }
                Int if matches!(op, "&" | "|" | "^") => return plain(format!("({} {} {})", x, op, y), mark(Int)),
                Int if matches!(op, "<<" | ">>") => {
                    if is_secret(&b.ty) {
                        return fail(pos, "a shift amount cannot be secret");
                    }
                    self.trap_if(&format!("(u64){} > 63", y), pos, "shift amount out of range");
                    let c = if op == "<<" { format!("(i64)((u64){} << {})", x, y) } else { format!("{} >> {}", x, y) };
                    let c = self.temp(&Int, &c);
                    return plain(c, mark(Int));
                }
                Int | Float if cmp => {
                    let c = format!("{} {} {}", x, op, y);
                    return plain(if secret { format!("ct_bool({})", c) } else { format!("({})", c) }, mark(Bool));
                }
                Bool if eq => {
                    let c = format!("{} {} {}", x, op, y);
                    return plain(if secret { format!("ct_bool({})", c) } else { format!("({})", c) }, mark(Bool));
                }
                Float if matches!(op, "+" | "-" | "*" | "/") => return plain(format!("({} {} {})", x, op, y), Float),
                Str if op == "+" => {
                    let c = format!("str_join(2, (Str *[]){{ {}, {} }})", x, y);
                    return Ok(self.string(c, secret));
                }
                Str if eq => {
                    let f = if secret { "str_ct_eq" } else { "str_eq" };
                    let c = self.temp(&Bool, &format!("{}({}, {}) {} 1", f, x, y, op));
                    return plain(c, mark(Bool));
                }
                Str if cmp && !secret => {
                    let c = self.temp(&Bool, &format!("str_cmp({}, {}) {} 0", x, y, op));
                    return plain(c, Bool);
                }
                _ if eq && a.ty == b.ty && self.comparable(&at, &mut vec![]) => {
                    let same = self.equals(&at, x, y);
                    let c = self.temp(&Bool, &format!("{} {} 1", same, op));
                    return plain(c, Bool);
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
            _ if eq && at == bt => "; it holds a secret, a result or a capability",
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
        let v = match d.variants.iter().position(|v| v.0 == n) {
            Some(v) => v,
            None => {
                let hint = closest(n, d.variants.iter().map(|v| &v.0[..]));
                return fail(pos, format!("`{}` has no variant `{}`{}", d.name, n, hint));
            }
        };
        let types = d.variants[v].1.clone();
        let ty = Enum(i);
        self.need(&ty);
        if types.is_empty() {
            if args.is_some() {
                return fail(pos, format!("`{}` holds no values; write it without parentheses", n));
            }
            let c = if self.simple_enum(i) { format!("INT64_C({})", v) } else { format!("((struct {0} *)&{0}_unit[{1}])", self.id(&ty), v) };
            return Ok(Op { c, ty, owned: false, stable: true });
        }
        let args = args.unwrap_or(&[]);
        self.arity(n, args, types.len(), pos)?;
        self.no_names(args)?;
        let mut ops = vec![];
        for (a, t) in args.iter().zip(&types) {
            let op = self.expect(&a.e, t)?;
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
                    return fail(pos, format!("`{}` is a variable, not a function", n));
                }
                if BUILTINS.contains(&&n[..]) {
                    self.no_names(args)?;
                    return self.builtin(n, args, want, pos);
                }
                match self.names[self.module].get(n) {
                    Some(s) => s.clone(),
                    None => return fail(pos, format!("unknown function `{}`{}", n, self.suggest(n))),
                }
            }
            Ex::Field(b, n) => match self.space(b) {
                Some(Space::Enum(i)) => return self.variant(i, n, Some(args), pos),
                Some(Space::Module(m)) => match self.names[m].get(n) {
                    Some(s) => s.clone(),
                    None => {
                        let hint = closest(n, self.names[m].keys().map(|s| &s[..]));
                        return fail(pos, format!("module `{}` has no function `{}`{}", self.mods[m].file, n, hint));
                    }
                },
                None => {
                    self.no_names(args)?;
                    self.mut_ok = mut_ok;
                    return self.method(b, n, args, f.pos);
                }
            },
            _ => return fail(pos, "only a named function can be called"),
        };
        match sym {
            Sym::Fn(i) => {
                let d = &self.fns[i];
                let (name, params, ret) = (d.name.clone(), d.params.clone(), d.ret.clone());
                self.arity(&name, args, params.len(), pos)?;
                let mut cs = vec![String::new(); args.len()];
                let mut places = vec![];
                for (n, (a, (pname, is_mut, t))) in args.iter().zip(&params).enumerate() {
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
                        if args.iter().enumerate().any(|(m, b)| m != n && mentions(&b.e, root)) {
                            return fail(a.e.pos, format!("`{}` is passed as `mut`, so no other argument may use it", root));
                        }
                        let mut indexes = vec![];
                        self.place_indexes(&a.e, &mut indexes)?;
                        places.push((n, a, t, indexes));
                    } else {
                        cs[n] = self.expect(&a.e, t)?.c;
                    }
                }
                for (n, a, t, indexes) in places {
                    let (c, pt) = self.place_at(&a.e, &indexes)?;
                    if pt != *t {
                        return fail(a.e.pos, format!("expected exactly `{}` for a `mut` parameter, found `{}`", self.show(t), self.show(&pt)));
                    }
                    let ct = self.ctype(t);
                    let p = self.fresh();
                    self.put(format!("{} *{} = &{};", ct, p, c));
                    cs[n] = p;
                }
                let c = format!("f{}({})", i, cs.join(", "));
                if ret == Void {
                    self.put(c + ";");
                    return Ok(Op { c: String::new(), ty: Void, owned: false, stable: true });
                }
                Ok(self.made(ret, &c))
            }
            Sym::Struct(i) => {
                let (name, fields) = (self.structs[i].name.clone(), self.structs[i].fields.clone());
                let mut given: Vec<Option<Op>> = fields.iter().map(|_| None).collect();
                for a in args {
                    let n = match &a.name {
                        Some(n) if !a.is_mut => n,
                        _ => return fail(a.e.pos, format!("name every field, like `{}({}: ...)`", name, fields.get(0).map_or("x", |f| &f.0))),
                    };
                    let (j, t) = self.field(&Struct(i), n, a.e.pos)?;
                    if given[j].is_some() {
                        return fail(a.e.pos, format!("field `{}` is given twice", n));
                    }
                    let op = self.expect(&a.e, &t)?;
                    given[j] = Some(self.own(op));
                }
                let mut c = vec![];
                for (g, f) in given.iter().zip(&fields) {
                    match g {
                        Some(op) => c.push(self.take(op)),
                        None => return fail(pos, format!("field `{}` of `{}` is missing", f.0, name)),
                    }
                }
                let v = if c.is_empty() { "{0}".to_string() } else { format!("{{ {} }}", c.join(", ")) };
                Ok(self.made(Struct(i), &v))
            }
            Sym::Enum(i) => fail(pos, format!("name a variant, like `{}.{}`", self.enums[i].name, self.enums[i].variants[0].0)),
            Sym::Const(_) => fail(pos, "a const cannot be called"),
        }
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
            _ => 1,
        };
        self.arity(n, args, count, pos)?;
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true });
        let inner = match (n, want) {
            ("some", Some(Opt(t))) | ("ok", Some(Res(t))) => Some((**t).clone()),
            _ => None,
        };
        if count == 0 {
            return Ok(self.made(Res(Box::new(Void)), "{0}"));
        }
        let first = &args[0].e;
        if let Some(t) = inner {
            let op = self.expect(first, &t)?;
            let v = self.give(op);
            return Ok(if n == "some" {
                self.made(Opt(Box::new(t)), &format!("{{ 1, {} }}", v))
            } else {
                self.made(Res(Box::new(t)), &format!("{{ 0, {} }}", v))
            });
        }
        if n == "err" {
            let t = match want {
                Some(t @ Res(_)) => t.clone(),
                _ => return fail(pos, "cannot tell which type this `err` is; add a type, like `let r: int! = err(\"why\")`"),
            };
            let op = self.expect(first, &Str)?;
            let v = self.give(op);
            return Ok(self.made(t, &format!("{{ {} }}", v)));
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
                let t = op.ty.clone();
                let v = self.give(op);
                Ok(if n == "some" { self.made(Opt(Box::new(t)), &format!("{{ 1, {} }}", v)) } else { self.made(Res(Box::new(t)), &format!("{{ 0, {} }}", v)) })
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
                self.trap_if(&format!("(u64){} > 255", op.c), pos, "byte must be 0 to 255");
                Ok(self.string(format!("str_byte({})", op.c), false))
            }
            ("byte", t) if *t == sec(Int) => Ok(self.string(format!("str_byte({})", op.c), true)),
            ("abs", Int) => {
                self.trap_if(&format!("{} == INT64_MIN", op.c), pos, "integer overflow");
                plain(format!("({0} < 0 ? -{0} : {0})", op.c), Int)
            }
            ("abs", Float) => plain(format!("fabs({})", op.c), Float),
            ("min" | "max", Int | Float) => {
                let t = op.ty.clone();
                let b = self.expect(&args[1].e, &t)?;
                if t == Float {
                    return plain(format!("f{}({}, {})", n, op.c, b.c), t);
                }
                plain(format!("({0} {2} {1} ? {0} : {1})", op.c, b.c, if n == "min" { "<" } else { ">" }), t)
            }
            ("sqrt" | "floor" | "ceil" | "sin" | "cos" | "exp", Float) => plain(format!("{}({})", n, op.c), Float),
            ("ln", Float) => plain(format!("log({})", op.c), Float),
            ("pow", Float) => {
                let b = self.expect(&args[1].e, &Float)?;
                plain(format!("pow({}, {})", op.c, b.c), Float)
            }
            ("fixed", Float) => {
                let b = self.expect(&args[1].e, &Int)?;
                self.trap_if(&format!("(u64){} > 100", b.c), pos, "digits must be 0 to 100");
                Ok(self.made(Str, &format!("str_fixed({}, {})", op.c, b.c)))
            }
            ("panic", Str) => {
                let at = self.at(pos);
                self.put(format!("trap_str({}, {});", at, op.c));
                plain(String::new(), Void)
            }
            _ => bad(self, &op),
        }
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
        self.put(format!("{0}.err = {1}({2}{3});", op, f, args.join(", "), last));
        if secret {
            self.put(format!("if (!{0}.err) str_mark({0}.v);", op));
        }
        Ok(self.held(Res(Box::new(t)), op))
    }

    fn method(&mut self, b: &E, n: &str, args: &[Arg], pos: Pos) -> R<Op> {
        let mut_ok = std::mem::take(&mut self.mut_ok);
        // Methods that change their receiver.
        if matches!(n, "push" | "pop" | "sort" | "remove") {
            let t = self.peek_type(b);
            if matches!((&t, n), (Some(Arr(_)), "push" | "pop" | "sort") | (Some(Map(..)), "remove")) {
                if !mut_ok {
                    return self.misplaced(pos);
                }
                return self.mutator(b, t.unwrap(), n, args, pos);
            }
        }
        let recv = self.expr(b, None)?;
        let r = recv.c.clone();
        let plain = |c: String, ty: Ty| Ok(Op { c, ty, owned: false, stable: true });
        let strs = Arr(Box::new(Str));
        let list = match &recv.ty {
            Ty::Cap(c) => cap_methods(*c),
            Str => "len find contains starts_with ends_with split replace trim lower upper pad_left pad_right",
            Secret(t) if **t == Str => "len",
            Arr(t) if **t == Str => "len push pop sort join",
            Arr(_) => "len push pop sort",
            Map(..) => "len has keys remove",
            Bad => return fail(pos, ""),
            _ => "",
        };
        if !list.split(' ').any(|m| m == n) {
            let hint = match n {
                "length" | "size" | "count" => "; use `len()`".to_string(),
                "append" | "add" if matches!(recv.ty, Arr(_)) => "; use `push(v)`".to_string(),
                "get" if matches!(recv.ty, Map(..)) => "; use `m[k]`, which gives an optional".to_string(),
                "contains" | "contains_key" if matches!(recv.ty, Map(..)) => "; use `has(k)`".to_string(),
                "println" => "; `print` already adds a newline".to_string(),
                "unwrap" | "expect" => "; use `x ?? panic(\"why\")`".to_string(),
                _ if is_secret(&recv.ty) => "; reveal the secret with `Declassify` first".to_string(),
                _ if list.is_empty() => String::new(),
                _ => format!("; it has {}", list.replace(' ', ", ")),
            };
            return fail(pos, format!("`{}` has no method `{}`{}", self.show(&recv.ty), n, hint));
        }
        if let Ty::Cap(c) = recv.ty {
            return self.capability(c, r, n, args, pos);
        }
        let types: Vec<Ty> = match (&recv.ty, n) {
            (_, "len" | "trim" | "lower" | "upper" | "keys") => vec![],
            (Str, "replace") => vec![Str, Str],
            (Str, "pad_left" | "pad_right") => vec![Int],
            (Str, _) | (_, "join") => vec![Str],
            (Map(k, _), "has") => vec![(**k).clone()],
            // `push`, `pop`, `sort` or `remove` on something that is not a variable.
            _ => return fail(pos, format!("`{}` changes its target, so it must be a `var` or part of one", n)),
        };
        let a = self.args(n, args, &types, pos)?;
        match (recv.ty.clone(), n) {
            (_, "len") => plain(format!("{}->len", r), Int),
            (Str, "find") => self.out_opt("str_find", Int, &[r, a[0].clone()]),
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
        let nothing = Op { c: String::new(), ty: Void, owned: false, stable: true };
        let id = self.id(&t);
        self.arity(n, args, matches!(n, "push" | "remove") as usize, pos)?;
        match t {
            Arr(t) if n == "push" => {
                let v = self.expect(&args[0].e, &t)?;
                let v = self.own(v);
                let (c, _) = self.place(b)?;
                let v = self.take(&v);
                self.put(format!("{0} = {1}_push({0}, {2});", c, id, v));
                Ok(nothing)
            }
            Arr(t) if n == "pop" => {
                let (c, _) = self.place(b)?;
                let ty = Opt(t);
                let out = self.temp(&ty, "{0}");
                self.put(format!("if ({0}->len) {{ {0} = {1}_unique({0}); {2}.has = 1; {2}.v = {0}->d[--{0}->len]; }}", c, id, out));
                Ok(self.held(ty, out))
            }
            Arr(t) => {
                let f = match *t {
                    Int => "cmp_int",
                    Float => "cmp_float",
                    Str => "cmp_str",
                    Secret(_) => return fail(pos, "sorting secrets would reveal their order"),
                    t => return fail(pos, format!("`sort` works on arrays of `int`, `float` or `str`, not `{}`", self.show(&t))),
                };
                let (c, _) = self.place(b)?;
                self.put(format!("{0} = {1}_unique({0}); qsort({0}->d, {0}->len, sizeof {0}->d[0], {2});", c, id, f));
                Ok(nothing)
            }
            Map(k, v) => {
                let k = self.expect(&args[0].e, &k)?;
                let k = self.own(k);
                let (c, _) = self.place(b)?;
                let ty = Opt(v);
                let out = self.temp(&ty, "{0}");
                self.put(format!("{0} = {1}_unique({0}); {2}.has = {1}_remove({0}, {3}, &{2}.v);", c, id, out, k.c));
                Ok(self.held(ty, out))
            }
            _ => unreachable!(),
        }
    }

    fn capability(&mut self, cap: Cap, r: String, n: &str, args: &[Arg], pos: Pos) -> R<Op> {
        if !self.in_test {
            self.uses.push((pos, format!("{:?}.{}", cap, n)));
        }
        let nothing = Op { c: String::new(), ty: Void, owned: false, stable: true };
        if cap == Cap::Declassify {
            self.arity(n, args, 1, pos)?;
            let op = self.expr(&args[0].e, None)?;
            return match op.ty.clone() {
                Secret(t) => Ok(Op { ty: *t, ..op }),
                t => fail(pos, format!("`reveal` needs a secret, found `{}`", self.show(&t))),
            };
        }
        let types = match n {
            "print" | "error" | "read" | "read_secret" | "remove" | "make_dir" | "exists" | "list" | "only" | "get" | "secret"
                if cap != Cap::Console || n != "read_secret" =>
            {
                vec![Str]
            }
            "write" if cap == Cap::Console => vec![Str],
            "write" | "append" => vec![Str, Str],
            "int" => vec![Int, Int],
            "bytes" => vec![Int],
            _ => vec![],
        };
        let a = self.args(n, args, &types, pos)?;
        let mut all = vec![r.clone()];
        all.extend(a.iter().cloned());
        let files = Ty::Cap(Cap::Files);
        let strs = Arr(Box::new(Str));
        match (cap, n) {
            (Cap::Console, "print") => self.put(format!("io_out({}, 1);", a[0])),
            (Cap::Console, "write") => self.put(format!("io_out({}, 0);", a[0])),
            (Cap::Console, "error") => self.put(format!("io_err({});", a[0])),
            (Cap::Console, "read_line") => return self.out_opt("io_line", Str, &["0".into()]),
            (Cap::Console, "read_secret") => return self.out_opt("io_line", sec(Str), &["1".into()]),
            (Cap::Files, "read") => return self.out_res("fs_read", Str, &all),
            (Cap::Files, "read_secret") => return self.out_res("fs_read", sec(Str), &all),
            (Cap::Files, "write") => return self.out_res("fs_write", Void, &[all, vec!["0".into()]].concat()),
            (Cap::Files, "append") => return self.out_res("fs_write", Void, &[all, vec!["1".into()]].concat()),
            (Cap::Files, "remove") => return self.out_res("fs_remove", Void, &all),
            (Cap::Files, "make_dir") => return self.out_res("fs_make_dir", Void, &all),
            (Cap::Files, "exists") => {
                let c = self.temp(&Bool, &format!("fs_exists({}, {})", r, a[0]));
                return Ok(Op { c, ty: Bool, owned: false, stable: true });
            }
            (Cap::Files, "list") => return self.out_res("fs_list", strs, &all),
            (Cap::Files, "only") => return self.out_res("fs_only", files, &all),
            (Cap::Files, "readonly") => return Ok(self.made(files, &format!("fs_readonly({})", r))),
            (Cap::Env, "args") => return Ok(self.made(strs, "env_args()")),
            (Cap::Env, "get") => return self.out_opt("env_get", Str, &a),
            (Cap::Env, "secret") => return self.out_opt("env_get", sec(Str), &a),
            (Cap::Clock, _) => {
                let c = self.temp(&Int, &format!("clock_{}()", n));
                return Ok(Op { c, ty: Int, owned: false, stable: true });
            }
            (Cap::Random, "int") => {
                self.trap_if(&format!("{} > {}", a[0], a[1]), pos, "empty range");
                let c = self.temp(&Int, &format!("random_int({}, {})", a[0], a[1]));
                return Ok(Op { c, ty: Int, owned: false, stable: true });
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

pub fn cap_methods(c: Cap) -> &'static str {
    match c {
        Cap::Console => "print write error read_line read_secret",
        Cap::Files => "read read_secret write append remove make_dir exists list only readonly",
        Cap::Env => "args get secret",
        Cap::Clock => "now ticks",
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
    let m = |e: &E| mentions(e, n);
    match &e.k {
        Ex::Var(v) => v == n,
        Ex::Int(_) | Ex::Float(_) | Ex::Bool(_) | Ex::Str(_) => false,
        Ex::Interp(a) | Ex::Arr(a) => a.iter().any(m),
        Ex::Field(a, _) | Ex::Un(_, a) | Ex::Try(a) => m(a),
        Ex::Index(a, b) | Ex::Bin(_, a, b) | Ex::Repeat(a, b) | Ex::Else(a, b) => m(a) || m(b),
        Ex::Slice(a, b, c) => m(a) || b.as_ref().map_or(false, |e| m(e)) || c.as_ref().map_or(false, |e| m(e)),
        Ex::Call(f, args) => m(f) || args.iter().any(|a| m(&a.e)),
        Ex::Map(a) => a.iter().any(|(k, v)| m(k) || m(v)),
        Ex::Diverge(s) => matches!(&s.k, Sk::Return(Some(e)) if m(e)),
    }
}
