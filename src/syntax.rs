//! Lexer, syntax tree and parser.

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Pos {
    pub file: usize,
    pub line: u32,
    pub col: u32,
}
/// Prints nothing, so that the debug text of a definition is the same wherever it stands. `sotto diff` compares that.
impl std::fmt::Debug for Pos {
    fn fmt(&self, _: &mut std::fmt::Formatter) -> std::fmt::Result {
        Ok(())
    }
}

#[derive(Debug)]
pub struct Error {
    pub pos: Pos,
    pub msg: String,
}
pub type R<T> = Result<T, Error>;

pub fn fail<T>(pos: Pos, msg: impl Into<String>) -> R<T> {
    Err(Error { pos, msg: msg.into() })
}

#[derive(Clone, Debug, PartialEq)]
enum T {
    Int(u64),
    Float(f64),
    Str(Vec<Part>),
    Id(String),
    /// Punctuation and keywords.
    P(&'static str),
    Newline,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(Vec<u8>),
    Code(Vec<(T, Pos)>),
}

const KEYWORDS: &[&str] = &[
    "fn", "struct", "enum", "const", "use", "as", "test", "let", "var", "mut", "if", "else", "while", "for", "in",
    "match", "return", "break", "continue", "assert", "true", "false", "secret", "requires", "ensures", "invariant", "prove",
];
// Longest first, so that a prefix never wins.
const PUNCT: &[&str] = &[
    "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "??", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "+%", "-%", "*%",
    "..", "+", "-", "*", "/", "%", "=", "<", ">", "!", "~", "&", "|", "^", "?", ".", ",", ":", ";", "(", ")", "[", "]",
    "{", "}",
];
const MAX_DEPTH: usize = 200;
const NOT_CLOSED: &str = "this string is never closed";
const NO_BRACE: &str = "unterminated interpolation in string";
const BRACES: &str = "`{` in a string starts a value; for literal braces write `{{` and `}}`, or use a raw string, r#\"...\"#";
const NEWLINE: &str = "a string cannot contain a newline; use \\n";
const MAX_CHAIN: usize = 2000;

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    pos: Pos,
    depth: usize,
}

impl<'a> Lexer<'a> {
    fn peek(&self, n: usize) -> u8 {
        self.s.get(self.i + n).copied().unwrap_or(0)
    }

    fn bump(&mut self) -> u8 {
        let c = self.peek(0);
        self.i += 1;
        if c == b'\n' {
            self.pos.line += 1;
            self.pos.col = 1;
        } else if c & 0xC0 != 0x80 {
            self.pos.col += 1;
        }
        c
    }

    /// Lexes to the end of the file, or to the `}` that closes an interpolation.
    fn run(&mut self, in_string: bool) -> R<Vec<(T, Pos)>> {
        let mut out: Vec<(T, Pos)> = vec![];
        let mut open: Vec<(&'static str, Pos)> = vec![];
        loop {
            let pos = self.pos;
            if self.i >= self.s.len() {
                if in_string {
                    return fail(pos, NO_BRACE);
                }
                if let Some((b, p)) = open.pop() {
                    return fail(p, format!("this `{}` is never closed", b));
                }
                out.push((T::Newline, pos));
                out.push((T::Eof, pos));
                return Ok(out);
            }
            let c = self.peek(0);
            if c == b'\n' {
                if in_string {
                    return fail(pos, NEWLINE);
                }
                self.bump();
                let ignored = matches!(open.last(), Some(("(", _)) | Some(("[", _)));
                let ends = match out.last() {
                    Some((T::P(">" | ">>"), _)) => !ignored && closes_type(&out),
                    Some((T::P(p), _)) => {
                        matches!(*p, ")" | "]" | "}" | "?" | "!" | "return" | "break" | "continue" | "true" | "false")
                    }
                    Some((T::Newline, _)) | None => false,
                    _ => true,
                };
                if ends && !ignored {
                    out.push((T::Newline, pos));
                }
                continue;
            }
            if matches!(c, b' ' | b'\t' | b'\r') {
                self.bump();
                continue;
            }
            if c == b'/' && self.peek(1) == b'/' {
                while self.i < self.s.len() && self.peek(0) != b'\n' {
                    self.bump();
                }
                continue;
            }
            if c == b'}' && in_string && open.is_empty() {
                self.bump();
                out.push((T::Newline, pos));
                out.push((T::Eof, pos));
                return Ok(out);
            }
            if c.is_ascii_digit() {
                let t = self.number(pos)?;
                out.push((t, pos));
                continue;
            }
            if c.is_ascii_alphabetic() || c == b'_' {
                let start = self.i;
                while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
                    self.bump();
                }
                let w = std::str::from_utf8(&self.s[start..self.i]).unwrap();
                let marks = self.s[self.i..].iter().take_while(|c| **c == b'#').count();
                if w == "r" && self.peek(marks) == b'"' {
                    let t = self.raw_string(pos, marks)?;
                    out.push((t, pos));
                    continue;
                }
                out.push((KEYWORDS.iter().find(|k| **k == w).map_or_else(|| T::Id(w.to_string()), |k| T::P(k)), pos));
                continue;
            }
            // Inside `{...}` a string may also be written `\"...\"`, as in languages that need that.
            let escaped = in_string && c == b'\\' && self.peek(1) == b'"';
            if c == b'"' || escaped {
                let t = self.string(pos, escaped)?;
                out.push((t, pos));
                continue;
            }
            if c == b'\'' {
                self.bump();
                let b = match self.peek(0) {
                    b'\\' => self.escape()?,
                    b'\'' | b'\n' | 0 => return fail(pos, "a byte literal holds one character, like 'a'"),
                    b if b < 128 => self.bump(),
                    _ => return fail(pos, "a byte literal must be ASCII"),
                };
                if self.bump() != b'\'' {
                    return fail(pos, "a byte literal holds one character, like 'a'");
                }
                out.push((T::Int(b as u64), pos));
                continue;
            }
            let p = match PUNCT.iter().find(|p| self.s[self.i..].starts_with(p.as_bytes())) {
                Some(p) => *p,
                None => return fail(pos, format!("unexpected character `{}`", (c as char).escape_default())),
            };
            for _ in 0..p.len() {
                self.bump();
            }
            match p {
                "(" | "[" | "{" => {
                    if open.len() >= MAX_DEPTH {
                        return fail(pos, "nested too deeply");
                    }
                    open.push((p, pos))
                }
                ")" | "]" | "}" => {
                    let want = if p == ")" { "(" } else if p == "]" { "[" } else { "{" };
                    match open.pop() {
                        Some((o, _)) if o == want => {}
                        _ => return fail(pos, format!("unexpected `{}`", p)),
                    }
                }
                _ => {}
            }
            out.push((T::P(p), pos));
        }
    }

    fn number(&mut self, pos: Pos) -> R<T> {
        let start = self.i;
        let digits = |l: &mut Self| {
            while l.peek(0).is_ascii_alphanumeric() || l.peek(0) == b'_' {
                // The sign of an exponent belongs to the number.
                if matches!(l.bump(), b'e' | b'E') && matches!(l.peek(0), b'+' | b'-') && !l.s[start..].starts_with(b"0x") {
                    l.bump();
                }
            }
        };
        digits(self);
        let mut float = false;
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            float = true;
            self.bump();
            digits(self);
        }
        let text: String = String::from_utf8_lossy(&self.s[start..self.i]).replace('_', "");
        if float {
            return match text.parse::<f64>() {
                Ok(f) if f.is_finite() => Ok(T::Float(f)),
                _ => fail(pos, format!("bad float `{}`", text)),
            };
        }
        let n = match text.strip_prefix("0x") {
            Some(h) if !h.starts_with('+') => u64::from_str_radix(h, 16),
            _ => text.parse::<u64>(),
        };
        match n {
            Ok(n) if n <= 1 << 63 => Ok(T::Int(n)),
            Ok(_) => fail(pos, "integer does not fit in 64 bits"),
            Err(_) if text.bytes().all(|b| b.is_ascii_digit()) => fail(pos, "integer does not fit in 64 bits"),
            Err(_) => fail(pos, format!("bad number `{}`", text)),
        }
    }

    fn escape(&mut self) -> R<u8> {
        let pos = self.pos;
        self.bump();
        Ok(match self.bump() {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'0' => 0,
            b'\\' => b'\\',
            b'"' => b'"',
            b'\'' => b'\'',
            b'x' => {
                let (a, b) = (self.bump() as char, self.bump() as char);
                match (a.to_digit(16), b.to_digit(16)) {
                    (Some(a), Some(b)) => (a * 16 + b) as u8,
                    _ => return fail(pos, "\\x needs two hex digits"),
                }
            }
            _ => return fail(pos, "unknown escape; use \\n \\t \\r \\0 \\\\ \\\" \\' or \\xHH, or a raw string, r\"...\", where `\\` stands for itself"),
        })
    }

    /// `r"..."` or, with quotes inside, `r#"..."#` and so on. Every character stands for itself.
    fn raw_string(&mut self, pos: Pos, marks: usize) -> R<T> {
        for _ in 0..marks + 1 {
            self.bump();
        }
        let end = [&b"\""[..], &vec![b'#'; marks]].concat();
        let start = self.i;
        while !self.s[self.i.min(self.s.len())..].starts_with(&end) {
            if self.i >= self.s.len() || self.peek(0) == b'\n' {
                return fail(pos, NOT_CLOSED);
            }
            self.bump();
        }
        let text = self.s[start..self.i].to_vec();
        for _ in 0..end.len() {
            self.bump();
        }
        Ok(T::Str(vec![Part::Text(text)]))
    }

    fn string(&mut self, pos: Pos, escaped: bool) -> R<T> {
        self.bump();
        if escaped {
            self.bump();
        }
        let mut parts = vec![];
        let mut text = vec![];
        loop {
            if self.i >= self.s.len() || self.peek(0) == b'\n' {
                return fail(pos, NOT_CLOSED);
            }
            match self.peek(0) {
                b'"' if escaped => return fail(self.pos, "this string began with `\\\"`, so end it with `\\\"`"),
                b'\\' if escaped && self.peek(1) == b'"' => {
                    self.bump();
                    self.bump();
                    parts.push(Part::Text(text));
                    return Ok(T::Str(parts));
                }
                b'"' => {
                    self.bump();
                    parts.push(Part::Text(text));
                    return Ok(T::Str(parts));
                }
                b'\\' => text.push(self.escape()?),
                b'{' if self.peek(1) == b'{' => {
                    self.bump();
                    text.push(self.bump());
                }
                b'}' if self.peek(1) == b'}' => {
                    self.bump();
                    text.push(self.bump());
                }
                b'}' => return fail(self.pos, "write `}}` for a literal brace"),
                b'{' => {
                    self.depth += 1;
                    if self.depth > 20 {
                        return fail(self.pos, "nested too deeply");
                    }
                    let brace = self.pos;
                    self.bump();
                    // `"{\n"`, as at the start of JSON.
                    if self.peek(0) == b'\\' && self.peek(1) != b'"' {
                        return fail(brace, BRACES);
                    }
                    parts.push(Part::Text(std::mem::take(&mut text)));
                    match self.run(true) {
                        Ok(code) if code[0].0 == T::Newline => return fail(brace, format!("no value in `{{}}`: {}", BRACES)),
                        Ok(code) => parts.push(Part::Code(code)),
                        // Most likely it was not meant as code.
                        Err(e) if e.pos.line == brace.line && [NOT_CLOSED, NEWLINE, NO_BRACE].contains(&&e.msg[..]) => {
                            return fail(brace, "this `{` starts code that has no `}` in this string; write `{{` for a literal brace")
                        }
                        Err(e) => return Err(e),
                    }
                    self.depth -= 1;
                }
                _ => {
                    text.push(self.peek(0));
                    self.bump();
                }
            }
        }
    }
}

// ---------------------------------------------------------------- tree

#[derive(Clone, Debug)]
pub enum TyEx {
    /// Module alias, if any, then the name.
    Name(Option<String>, String, Pos),
    Secret(Box<TyEx>, Pos),
    Arr(Box<TyEx>),
    Map(Box<TyEx>, Box<TyEx>, Pos),
    Opt(Box<TyEx>),
    Res(Box<TyEx>),
    /// `fn(A, B) -> C`, or without the last for no result.
    Func(Vec<TyEx>, Option<Box<TyEx>>, Pos),
    /// `Queue<int>`: a name, then what its type parameters are.
    Of(Box<TyEx>, Vec<TyEx>),
}

#[derive(Clone, Debug)]
pub struct E {
    pub pos: Pos,
    pub k: Ex,
}

#[derive(Clone, Debug)]
pub enum Ex {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(Vec<u8>),
    Interp(Vec<E>),
    Var(String),
    Field(Box<E>, String),
    Index(Box<E>, Box<E>),
    Slice(Box<E>, Option<Box<E>>, Option<Box<E>>),
    Call(Box<E>, Vec<Arg>),
    Un(&'static str, Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
    Arr(Vec<E>),
    Repeat(Box<E>, Box<E>),
    Map(Vec<(E, E)>),
    Try(Box<E>),
    Else(Box<E>, Box<E>),
    /// `if c { a } else { b }` as a value.
    If(Box<E>, Box<E>, Box<E>),
    /// As a value. The body of each arm is one `Sk::Expr`.
    Match(Box<E>, Vec<Arm>),
    /// `all i in a..b: cond`
    All(String, Box<E>, Box<E>, Box<E>),
    /// `return`, `break` or `continue` on the right of `??` or as an arm of a `match` that gives a value.
    Diverge(Box<St>),
}

#[derive(Clone, Debug)]
pub struct Arg {
    pub name: Option<String>,
    pub is_mut: bool,
    pub e: E,
}

#[derive(Clone, Debug)]
pub struct St {
    pub pos: Pos,
    pub k: Sk,
}
pub type Block = Vec<St>;

#[derive(Clone, Debug)]
pub enum Sk {
    Let { mutable: bool, name: String, ty: Option<TyEx>, e: E },
    Assign { place: E, op: Option<&'static str>, e: E },
    Expr(E),
    If(E, Block, Option<Block>),
    /// The second part of each loop is its invariants.
    While(E, Vec<E>, Block),
    Range(String, E, E, Vec<E>, Block),
    For(String, Option<String>, E, Vec<E>, Block),
    Match(E, Vec<Arm>),
    Return(Option<E>),
    Break,
    Continue,
    Assert(E),
    Prove(E),
}

#[derive(Clone, Debug)]
pub struct Arm {
    /// At least one.
    pub pats: Vec<(Pos, Pat)>,
    pub body: Block,
}

#[derive(Clone, Debug)]
pub enum Pat {
    /// A case with the names for what is in it, a `const`, or `_`.
    Name(String, Option<Vec<String>>),
    /// An `Ex::Int` or `Ex::Str`.
    Lit(E),
}

#[derive(Clone, Debug)]
pub struct Param {
    pub pos: Pos,
    pub name: String,
    pub is_mut: bool,
    pub ty: TyEx,
}

#[derive(Clone, Debug)]
pub enum Item {
    Use { path: String, alias: String },
    Const { name: String, e: E, private: bool },
    /// The last part of a field tells whether it is private.
    Struct { name: String, types: Vec<String>, fields: Vec<(String, TyEx, bool)>, private: bool },
    Enum { name: String, variants: Vec<(String, Vec<TyEx>)>, private: bool },
    Interface { name: String, fns: Vec<(Pos, String, Vec<Param>, Option<TyEx>)>, private: bool },
    /// `types` are the names in `fn f<T, U: Ordered>(...)`, each with its interface if it has one.
    Fn { name: String, private: bool, types: Vec<(String, Option<TyEx>)>, params: Vec<Param>, ret: Option<TyEx>, requires: Vec<E>, ensures: Vec<E>, body: Block, is_test: bool },
}

// ---------------------------------------------------------------- parser

struct Parser {
    t: Vec<(T, Pos)>,
    i: usize,
    depth: usize,
}

/// The characters that change the direction of text: the length of what comes before the first one, and its code.
pub fn find_bidi(s: &[u8]) -> Option<(usize, u32)> {
    s.windows(3).enumerate().find_map(|(i, w)| match w {
        [0xE2, 0x80, c @ 0xAA..=0xAE] => Some((i, 0x202A + (c - 0xAA) as u32)),
        [0xE2, 0x81, c @ 0xA6..=0xA9] => Some((i, 0x2066 + (c - 0xA6) as u32)),
        _ => None,
    })
}

/// Whether a name would garble the messages that show it.
pub fn garbles(s: &str) -> bool {
    s.chars().any(char::is_control) || find_bidi(s.as_bytes()).is_some()
}

pub type Items = Vec<(Pos, Item)>;

/// Reports one error for each definition that has any. Those of the lexer, such as a string that is never closed, come alone.
pub fn parse(src: &[u8], file: usize) -> Result<Items, Vec<Error>> {
    let mut p = Parser { t: tokens(src, file).map_err(|e| vec![e])?, i: 0, depth: 0 };
    let (mut items, mut errors) = (vec![], vec![]);
    loop {
        p.newlines();
        if *p.peek() == T::Eof {
            return if errors.is_empty() { Ok(items) } else { Err(errors) };
        }
        let (start, pos) = (p.i, p.pos());
        match p.item().and_then(|item| p.end_statement().map(|_| item)) {
            Ok(item) => items.push((pos, item)),
            Err(e) => {
                errors.push(e);
                p.skip_item(start);
            }
        }
    }
}

/// The line of every token, and its text if it is punctuation or a keyword. For `sotto fmt`.
pub fn outline(src: &[u8]) -> R<Vec<(u32, &'static str)>> {
    let all = tokens(src, 0)?;
    let mut out = vec![];
    for (n, (t, pos)) in all.iter().enumerate() {
        match t {
            T::Newline | T::Eof => {}
            // The end of a type, as in `items: Queue<int>`.
            T::P(">" | ">>") if all[n + 1].0 == T::Newline => out.push((pos.line, "")),
            T::P(p) => out.push((pos.line, *p)),
            _ => out.push((pos.line, "")),
        }
    }
    Ok(out)
}

/// Whether the `>` at the end is that of a type like `Queue<int>`. A comparison cannot look like one, as they do not chain.
fn closes_type(t: &[(T, Pos)]) -> bool {
    let mut open = 0;
    for n in (0..t.len()).rev() {
        match &t[n].0 {
            T::P(">") => open += 1,
            T::P(">>") => open += 2,
            T::P("<") => {
                open -= 1;
                if open <= 0 {
                    return open == 0 && n > 0 && matches!(t[n - 1].0, T::Id(_));
                }
            }
            T::Id(_) | T::P("." | "," | "[" | "]" | ":" | "?" | "??" | "!" | "fn" | "(" | ")" | "->" | "secret") => {}
            _ => return false,
        }
    }
    false
}

fn tokens(src: &[u8], file: usize) -> R<Vec<(T, Pos)>> {
    if let Some((at, code)) = find_bidi(src) {
        let line = src[..at].iter().filter(|c| **c == b'\n').count() as u32 + 1;
        let col = src[..at].iter().rev().take_while(|c| **c != b'\n').filter(|c| **c & 0xC0 != 0x80).count() as u32 + 1;
        let msg = format!(
            "the character U+{:04X} changes the direction of text, so code can look different from what it does; remove it, or write `\\x{:02X}\\x{:02X}\\x{:02X}` in a string",
            code, src[at], src[at + 1], src[at + 2]
        );
        return fail(Pos { file, line, col }, msg);
    }
    Lexer { s: src, i: 0, pos: Pos { file, line: 1, col: 1 }, depth: 0 }.run(false)
}

fn describe(t: &T) -> String {
    match t {
        T::Int(_) | T::Float(_) => "a number".into(),
        T::Str(_) => "a string".into(),
        T::Id(s) => format!("`{}`", s),
        T::P(s) => format!("`{}`", s),
        T::Newline => "end of line".into(),
        T::Eof => "end of file".into(),
    }
}

impl Parser {
    /// Goes to the next definition after the one that began at `start`: a line outside of all brackets that begins with its keyword.
    fn skip_item(&mut self, start: usize) {
        let mut open = 0;
        self.depth = 0;
        self.i = start;
        while *self.peek() != T::Eof {
            let ended = *self.peek() == T::Newline;
            match self.next() {
                T::P("(" | "[" | "{") => open += 1,
                T::P(")" | "]" | "}") => open -= 1,
                _ => {}
            }
            if ended && open == 0 && (self.private_ahead() || self.interface_ahead() || ["fn", "struct", "enum", "const", "use", "test"].iter().any(|w| self.is(w))) {
                return;
            }
        }
    }
    fn peek(&self) -> &T {
        &self.t[self.i].0
    }
    fn pos(&self) -> Pos {
        self.t[self.i].1
    }
    fn next(&mut self) -> T {
        let t = self.t[self.i].0.clone();
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
        t
    }
    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), T::P(q) if *q == p)
    }
    fn eat(&mut self, p: &str) -> bool {
        let yes = self.is(p);
        if yes {
            self.next();
        }
        yes
    }
    fn want(&mut self, p: &str) -> R<()> {
        if self.eat(p) {
            return Ok(());
        }
        fail(self.pos(), format!("expected `{}`, found {}", p, describe(self.peek())))
    }
    fn name(&mut self) -> R<String> {
        match self.peek().clone() {
            T::Id(s) => {
                self.next();
                Ok(s)
            }
            t => fail(self.pos(), format!("expected a name, found {}", describe(&t))),
        }
    }
    fn newlines(&mut self) {
        while *self.peek() == T::Newline || self.is(";") {
            self.next();
        }
    }
    fn end_statement(&mut self) -> R<()> {
        if *self.peek() == T::Newline || self.is(";") {
            self.newlines();
            return Ok(());
        }
        if self.is("}") || *self.peek() == T::Eof {
            return Ok(());
        }
        fail(self.pos(), format!("expected end of line, found {}", describe(self.peek())))
    }
    fn deeper<X>(&mut self, f: impl FnOnce(&mut Self) -> R<X>) -> R<X> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return fail(self.pos(), "nested too deeply");
        }
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// A comma-separated list up to `close`, which is consumed.
    fn list<X>(&mut self, close: &str, mut f: impl FnMut(&mut Self) -> R<X>) -> R<Vec<X>> {
        let mut out = vec![];
        while !self.eat(close) {
            out.push(f(self)?);
            if !self.is(close) {
                self.want(",")?;
            }
        }
        Ok(out)
    }

    /// Struct fields and enum variants: separated by commas or newlines.
    fn members<X>(&mut self, mut f: impl FnMut(&mut Self) -> R<X>) -> R<Vec<X>> {
        self.want("{")?;
        let mut out = vec![];
        self.newlines();
        while !self.eat("}") {
            out.push(f(self)?);
            if !self.is("}") && *self.peek() != T::Newline {
                self.want(",")?;
            }
            self.newlines();
        }
        Ok(out)
    }

    /// `private` is not a keyword, so it can still be a name. It counts where a name or a definition follows it.
    fn private_ahead(&self) -> bool {
        *self.peek() == T::Id("private".into())
            && matches!(self.t.get(self.i + 1), Some((T::Id(_) | T::P("fn" | "struct" | "enum" | "const" | "use" | "test"), _)))
    }
    fn private(&mut self) -> bool {
        let private = self.private_ahead();
        self.i += private as usize;
        private
    }
    /// `interface` is not a keyword either.
    fn interface_ahead(&self) -> bool {
        *self.peek() == T::Id("interface".into()) && matches!(self.t.get(self.i + 1), Some((T::Id(_), _)))
    }
    fn item(&mut self) -> R<Item> {
        let pos = self.pos();
        let private = self.private();
        if private && (self.is("use") || self.is("test")) {
            return fail(pos, "`private` is for `fn`, `struct`, `enum`, `const` and fields; other modules never see a `use` or a `test`");
        }
        if self.eat("use") {
            let path = self.plain_string()?;
            self.want("as")?;
            return Ok(Item::Use { path, alias: self.name()? });
        }
        if self.eat("const") {
            let name = self.name()?;
            self.want("=")?;
            return Ok(Item::Const { name, e: self.expr()?, private });
        }
        if self.eat("struct") {
            let name = self.name()?;
            let pos = self.pos();
            let types = self.type_names("struct Queue<T> { items: [T] }")?;
            if types.iter().any(|t| t.1.is_some()) {
                return fail(pos, "a struct cannot ask for an interface; its functions can, like `fn add<T: Ordered>(q: mut Queue<T>, x: T)`");
            }
            let types = types.into_iter().map(|t| t.0).collect();
            let fields = self.members(|p| {
                let private = p.private();
                let n = p.name()?;
                p.want(":")?;
                Ok((n, p.ty()?, private))
            })?;
            return Ok(Item::Struct { name, types, fields, private });
        }
        if self.eat("enum") {
            let name = self.name()?;
            if self.is("<") {
                return fail(self.pos(), "an enum cannot be generic; only structs and functions can");
            }
            let variants = self.members(|p| {
                let n = p.name()?;
                let payload = if p.eat("(") { p.list(")", |p| p.ty())? } else { vec![] };
                Ok((n, payload))
            })?;
            return Ok(Item::Enum { name, variants, private });
        }
        if self.interface_ahead() {
            self.next();
            let name = self.name()?;
            let fns = self.members(|p| {
                let pos = p.pos();
                p.want("fn")?;
                let name = p.name()?;
                p.want("(")?;
                let params = p.list(")", |p| p.param())?;
                if let Some(p) = params.iter().find(|p| p.is_mut) {
                    return fail(p.pos, "a function in an interface cannot have a `mut` parameter; it can return the new value");
                }
                let ret = if p.eat("->") { Some(p.ty()?) } else { None };
                if p.is("{") || p.clause_ahead("requires") || p.clause_ahead("ensures") {
                    return fail(p.pos(), "an interface only says what a function takes and gives; what it does stands in the module of each type");
                }
                Ok((pos, name, params, ret))
            })?;
            return Ok(Item::Interface { name, fns, private });
        }
        if self.eat("fn") {
            let name = self.name()?;
            let types = self.type_names("fn first<T>(xs: [T]) -> T?")?;
            if *self.peek() == T::Newline {
                self.next();
            }
            self.want("(")?;
            let params = self.list(")", |p| p.param())?;
            let ret = if self.eat("->") { Some(self.ty()?) } else { None };
            let (mut requires, mut ensures) = (vec![], vec![]);
            loop {
                requires.extend(self.clauses("requires")?);
                if !self.clause_ahead("ensures") {
                    break;
                }
                ensures.extend(self.clauses("ensures")?);
            }
            return Ok(Item::Fn { name, private, types, params, ret, requires, ensures, body: self.block()?, is_test: false });
        }
        if self.eat("test") {
            let pos = self.pos();
            let name = self.plain_string()?;
            if garbles(&name) {
                return fail(pos, "the name of a test cannot have control characters");
            }
            let params = if self.eat("(") { self.list(")", |p| p.param())? } else { vec![] };
            let (requires, ensures) = (vec![], vec![]);
            return Ok(Item::Fn { name, private, types: vec![], params, ret: None, requires, ensures, body: self.block()?, is_test: true });
        }
        fail(
            self.pos(),
            format!("expected `fn`, `struct`, `enum`, `interface`, `const`, `use` or `test`, found {}", describe(self.peek())),
        )
    }

    /// The `<T, U>` after the name of a definition, if there is one.
    fn type_names(&mut self, example: &str) -> R<Vec<(String, Option<TyEx>)>> {
        let pos = self.pos();
        if !self.eat("<") {
            return Ok(vec![]);
        }
        let types = self.list(">", |p| {
            let name = p.name()?;
            let limit = if p.eat(":") { Some(p.ty()?) } else { None };
            if p.is("+") {
                return fail(p.pos(), "a type parameter can have one interface; write one that has the functions of both");
            }
            Ok((name, limit))
        })?;
        if types.is_empty() {
            return fail(pos, format!("name a type between `<` and `>`, like `{}`", example));
        }
        Ok(types)
    }

    /// Whether `word` comes next, on this line or a later one.
    fn clause_ahead(&self, word: &str) -> bool {
        let next = self.t[self.i..].iter().find(|t| t.0 != T::Newline);
        matches!(next, Some((T::P(p), _)) if *p == word)
    }
    /// Any number of contracts, then the `{` of the body, which may be on a line of its own.
    fn clauses(&mut self, word: &str) -> R<Vec<E>> {
        let mut out = vec![];
        while self.clause_ahead(word) {
            self.newlines();
            self.next();
            out.push(self.expr()?);
        }
        if !out.is_empty() && self.clause_ahead("{") {
            self.newlines();
        }
        Ok(out)
    }

    fn plain_string(&mut self) -> R<String> {
        let pos = self.pos();
        if let T::Str(parts) = self.next() {
            if let [Part::Text(b)] = &parts[..] {
                if let Ok(s) = String::from_utf8(b.clone()) {
                    return Ok(s);
                }
            }
        }
        fail(pos, "expected a plain string")
    }

    fn param(&mut self) -> R<Param> {
        let pos = self.pos();
        let name = self.name()?;
        self.want(":")?;
        let is_mut = self.eat("mut");
        Ok(Param { pos, name, is_mut, ty: self.ty()? })
    }

    fn ty(&mut self) -> R<TyEx> {
        self.deeper(|p| {
            let pos = p.pos();
            let secret = p.eat("secret");
            let mut t = if p.eat("[") {
                let a = p.ty()?;
                let t = if p.eat(":") { TyEx::Map(Box::new(a), Box::new(p.ty()?), pos) } else { TyEx::Arr(Box::new(a)) };
                p.want("]")?;
                t
            } else if p.eat("fn") {
                p.want("(")?;
                let params = p.list(")", |p| match p.is("mut") {
                    true => fail(p.pos(), "a function value cannot have a `mut` parameter; return the new value"),
                    false => p.ty(),
                })?;
                let ret = if p.eat("->") { Some(Box::new(p.ty()?)) } else { None };
                TyEx::Func(params, ret, pos)
            } else if p.eat("(") {
                let t = p.ty()?;
                p.want(")")?;
                if !matches!(t, TyEx::Func(..)) {
                    return fail(pos, "in a type, parentheses only go around a function, like `(fn(int) -> int)?`");
                }
                t
            } else {
                let n = p.name()?;
                let t = if p.eat(".") { TyEx::Name(Some(n), p.name()?, pos) } else { TyEx::Name(None, n, pos) };
                if p.eat("<") {
                    let mut args = vec![p.ty()?];
                    while p.eat(",") {
                        args.push(p.ty()?);
                    }
                    // `>>` closes two types, and in `let q: Queue<int>= x` the `=` is not a part of it.
                    match p.peek() {
                        T::P(">>") => p.t[p.i].0 = T::P(">"),
                        T::P(">=") => p.t[p.i].0 = T::P("="),
                        _ => p.want(">")?,
                    }
                    TyEx::Of(Box::new(t), args)
                } else {
                    t
                }
            };
            if secret {
                t = TyEx::Secret(Box::new(t), pos);
            }
            loop {
                if p.depth > MAX_DEPTH {
                    return fail(pos, "nested too deeply");
                }
                if p.eat("?") {
                    t = TyEx::Opt(Box::new(t));
                } else if p.eat("??") {
                    t = TyEx::Opt(Box::new(TyEx::Opt(Box::new(t))));
                } else if p.eat("!") {
                    t = TyEx::Res(Box::new(t));
                } else {
                    return Ok(t);
                }
            }
        })
    }

    fn block(&mut self) -> R<Block> {
        self.want("{")?;
        self.deeper(|p| {
            let mut out = vec![];
            p.newlines();
            while !p.eat("}") {
                out.push(p.statement()?);
                p.end_statement()?;
            }
            Ok(out)
        })
    }

    fn statement(&mut self) -> R<St> {
        let pos = self.pos();
        let k = if self.is("let") || self.is("var") {
            let mutable = self.next() == T::P("var");
            if self.is("mut") {
                return fail(pos, "write `var x`, not `let mut x`");
            }
            let name = self.name()?;
            let ty = if self.eat(":") { Some(self.ty()?) } else { None };
            self.want("=")?;
            Sk::Let { mutable, name, ty, e: self.expr()? }
        } else if self.is("if") {
            return self.if_statement();
        } else if self.eat("while") {
            let c = self.expr()?;
            Sk::While(c, self.clauses("invariant")?, self.block()?)
        } else if self.eat("for") {
            let a = self.name()?;
            let b = if self.eat(",") { Some(self.name()?) } else { None };
            self.want("in")?;
            let e = self.expr()?;
            if b.is_none() && self.eat("..") {
                let end = self.expr()?;
                Sk::Range(a, e, end, self.clauses("invariant")?, self.block()?)
            } else {
                Sk::For(a, b, e, self.clauses("invariant")?, self.block()?)
            }
        } else if self.eat("match") {
            let (e, arms) = self.match_rest(false)?;
            Sk::Match(e, arms)
        } else if self.eat("assert") {
            Sk::Assert(self.expr()?)
        } else if self.eat("prove") {
            Sk::Prove(self.expr()?)
        } else if let Some(k) = self.jump()? {
            k
        } else {
            let e = self.expr()?;
            let op = match self.peek() {
                T::P("=") => Some(None),
                T::P("+=") => Some(Some("+")),
                T::P("-=") => Some(Some("-")),
                T::P("*=") => Some(Some("*")),
                T::P("/=") => Some(Some("/")),
                T::P("%=") => Some(Some("%")),
                _ => None,
            };
            match op {
                Some(op) => {
                    self.next();
                    Sk::Assign { place: e, op, e: self.expr()? }
                }
                None => Sk::Expr(e),
            }
        };
        Ok(St { pos, k })
    }

    /// What follows `match`. If it gives a value, each body is one expression, which can be a `Diverge`.
    fn match_rest(&mut self, value: bool) -> R<(E, Vec<Arm>)> {
        let e = self.expr()?;
        self.want("{")?;
        self.newlines();
        let mut arms = vec![];
        while !self.eat("}") {
            let mut pats = vec![self.pattern()?];
            while self.eat("|") {
                pats.push(self.pattern()?);
            }
            if self.is(",") {
                return fail(self.pos(), "several patterns for one arm have `|` between them, like `1 | 2 => ...`");
            }
            self.want("=>")?;
            let body = if value {
                let e = self.arm_value()?;
                vec![St { pos: e.pos, k: Sk::Expr(e) }]
            } else if self.is("{") {
                self.block()?
            } else {
                vec![self.deeper(|p| p.statement())?]
            };
            // The next arm may follow on the same line, with or without a comma.
            if !self.eat(",") && !matches!(self.peek(), T::Id(_) | T::Int(_) | T::Str(_)) {
                self.end_statement()?;
            }
            self.newlines();
            arms.push(Arm { pats, body });
        }
        Ok((e, arms))
    }

    fn pattern(&mut self) -> R<(Pos, Pat)> {
        let pos = self.pos();
        if let T::Id(name) = self.peek().clone() {
            self.next();
            if self.is(".") {
                return fail(pos, "a pattern is only the name of the case, like `Circle(r)`, without its enum");
            }
            let binds = if self.eat("(") { Some(self.list(")", |p| p.name())?) } else { None };
            return Ok((pos, Pat::Name(name, binds)));
        }
        if !matches!(self.peek(), T::Int(_) | T::Float(_) | T::Str(_) | T::P("-" | "true" | "false")) {
            return fail(pos, format!("expected a pattern, found {}", describe(self.peek())));
        }
        let e = self.unary()?;
        if self.is("..") || !matches!(e.k, Ex::Int(_) | Ex::Str(_)) {
            return fail(pos, "a pattern can be a whole number or a text without values in it, like `3`, `'a'` or `\"yes\"`; for anything else use `if`");
        }
        Ok((pos, Pat::Lit(e)))
    }

    /// Braces around it are allowed, as they are needed in an `if` and in the arms of other `match`es.
    fn arm_value(&mut self) -> R<E> {
        let one = "each arm of a `match` that gives a value is one expression, or `return`, `break`, `continue` or `panic(...)`";
        let braces = self.eat("{");
        if braces {
            self.newlines();
        }
        let pos = self.pos();
        if ["let", "var", "for", "while", "assert", "prove", "}"].iter().any(|w| self.is(w)) {
            return fail(pos, one);
        }
        let e = if let Some(k) = self.jump()? { E { pos, k: Ex::Diverge(Box::new(St { pos, k })) } } else { self.expr()? };
        if braces {
            self.newlines();
            if !self.eat("}") {
                return fail(self.pos(), one);
            }
        }
        Ok(e)
    }

    /// `return`, `break` and `continue`: allowed as statements, after `??` and in a `match` that gives a value.
    fn jump(&mut self) -> R<Option<Sk>> {
        if self.eat("return") {
            let bare = self.is("}") || self.is(";") || self.is(",") || matches!(self.peek(), T::Newline | T::Eof);
            return Ok(Some(Sk::Return(if bare { None } else { Some(self.expr()?) })));
        }
        if self.eat("break") {
            return Ok(Some(Sk::Break));
        }
        Ok(if self.eat("continue") { Some(Sk::Continue) } else { None })
    }

    fn if_statement(&mut self) -> R<St> {
        self.deeper(|p| {
            let pos = p.pos();
            p.want("if")?;
            let c = p.expr()?;
            let then = p.block()?;
            let other = if p.eat_else() {
                Some(if p.is("if") { vec![p.if_statement()?] } else { p.block()? })
            } else {
                None
            };
            Ok(St { pos, k: Sk::If(c, then, other) })
        })
    }

    /// `else` may also stand on a line of its own.
    fn eat_else(&mut self) -> bool {
        let start = self.i;
        while *self.peek() == T::Newline {
            self.next();
        }
        let found = self.eat("else");
        if !found {
            self.i = start;
        }
        found
    }

    fn if_value(&mut self, pos: Pos) -> R<Ex> {
        self.deeper(|p| {
            let c = p.expr()?;
            let a = p.value_block()?;
            if !p.eat_else() {
                return fail(pos, "an `if` that gives a value needs an `else`");
            }
            let epos = p.pos();
            let b = if p.eat("if") { E { pos: epos, k: p.if_value(epos)? } } else { p.value_block()? };
            Ok(Ex::If(Box::new(c), Box::new(a), Box::new(b)))
        })
    }

    fn value_block(&mut self) -> R<E> {
        self.want("{")?;
        self.newlines();
        let e = self.expr()?;
        self.newlines();
        if !self.eat("}") {
            return fail(self.pos(), "each branch of an `if` that gives a value is one expression");
        }
        Ok(e)
    }

    fn expr(&mut self) -> R<E> {
        self.deeper(|p| p.binary(1))
    }

    fn binary(&mut self, min: u8) -> R<E> {
        let mut left = self.unary()?;
        let mut chain = 0;
        loop {
            let pos = self.pos();
            let op = match self.peek() {
                T::P(p) => *p,
                _ => return Ok(left),
            };
            let level = match op {
                "??" => 1,
                "||" => 2,
                "&&" => 3,
                "==" | "!=" | "<" | "<=" | ">" | ">=" => 4,
                "|" | "^" => 5,
                "&" => 6,
                "<<" | ">>" => 7,
                "+" | "-" | "+%" | "-%" => 8,
                "*" | "/" | "%" | "*%" => 9,
                _ => return Ok(left),
            };
            if level < min {
                return Ok(left);
            }
            chain += 1;
            if chain > MAX_CHAIN {
                return fail(pos, "expression is too long; split it up");
            }
            self.next();
            if level == 1 {
                let rpos = self.pos();
                let right = if let Some(k) = self.jump()? {
                    E { pos: rpos, k: Ex::Diverge(Box::new(St { pos: rpos, k })) }
                } else {
                    self.deeper(|p| p.binary(1))?
                };
                left = E { pos, k: Ex::Else(Box::new(left), Box::new(right)) };
                continue;
            }
            let named = matches!(left.k, Ex::Var(_) | Ex::Field(..));
            let right = self.deeper(|p| p.binary(level + 1))?;
            if op == "<" && named && matches!(right.k, Ex::Var(_) | Ex::Field(..)) && self.is(">") {
                return fail(pos, "comparisons cannot be chained; if this is a type, leave out the `<...>`: a call finds it from its arguments, or from a type given to the result");
            }
            left = E { pos, k: Ex::Bin(op, Box::new(left), Box::new(right)) };
            if level == 4 && matches!(self.peek(), T::P("==" | "!=" | "<" | "<=" | ">" | ">=")) {
                return fail(self.pos(), "comparisons cannot be chained; join them with `&&`");
            }
        }
    }

    fn unary(&mut self) -> R<E> {
        let pos = self.pos();
        for op in ["-", "!", "~"] {
            if self.eat(op) {
                match *self.peek() {
                    T::Int(n) if op == "-" => {
                        self.next();
                        return Ok(E { pos, k: Ex::Int((n as i64).wrapping_neg()) });
                    }
                    T::Float(f) if op == "-" => {
                        self.next();
                        return Ok(E { pos, k: Ex::Float(-f) });
                    }
                    _ => {}
                }
                let e = self.deeper(|p| p.unary())?;
                return Ok(E { pos, k: Ex::Un(op, Box::new(e)) });
            }
        }
        self.postfix()
    }

    fn postfix(&mut self) -> R<E> {
        let mut e = self.primary()?;
        let mut chain = 0;
        loop {
            let pos = self.pos();
            chain += 1;
            if chain > MAX_CHAIN {
                return fail(pos, "expression is too long; split it up");
            }
            if self.eat("(") {
                let args = self.list(")", |p| {
                    let is_mut = p.eat("mut");
                    let mut e = p.expr()?;
                    let mut name = None;
                    if let (Ex::Var(n), true) = (&e.k, p.is(":")) {
                        name = Some(n.clone());
                        p.next();
                        e = p.expr()?;
                    }
                    Ok(Arg { name, is_mut, e })
                })?;
                e = E { pos: e.pos, k: Ex::Call(Box::new(e), args) };
            } else if self.eat(".") {
                let n = match *self.peek() {
                    // `env.secret(...)` is a method, though `secret` is a keyword elsewhere.
                    T::P("secret") => {
                        self.next();
                        "secret".to_string()
                    }
                    _ => self.name()?,
                };
                e = E { pos, k: Ex::Field(Box::new(e), n) };
            } else if self.eat("[") {
                let from = if self.is("..") { None } else { Some(Box::new(self.expr()?)) };
                if self.eat("..") {
                    let to = if self.is("]") { None } else { Some(Box::new(self.expr()?)) };
                    self.want("]")?;
                    e = E { pos, k: Ex::Slice(Box::new(e), from, to) };
                } else {
                    self.want("]")?;
                    e = E { pos, k: Ex::Index(Box::new(e), from.unwrap()) };
                }
            } else if self.eat("?") {
                e = E { pos, k: Ex::Try(Box::new(e)) };
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> R<E> {
        let pos = self.pos();
        let k = match self.next() {
            T::Int(n) if n >= 1 << 63 => return fail(pos, "integer does not fit in 64 bits"),
            T::Int(n) => Ex::Int(n as i64),
            T::Float(f) => Ex::Float(f),
            T::P("true") => Ex::Bool(true),
            T::P("false") => Ex::Bool(false),
            // `all` is an ordinary name anywhere else.
            T::Id(s) if s == "all" && matches!((self.peek(), self.t.get(self.i + 1)), (T::Id(_), Some((T::P("in"), _)))) => {
                let name = self.name()?;
                self.next();
                let a = self.expr()?;
                self.want("..")?;
                let b = self.expr()?;
                self.want(":")?;
                Ex::All(name, Box::new(a), Box::new(b), Box::new(self.expr()?))
            }
            T::Id(s) => Ex::Var(s),
            T::P("(") => {
                let e = self.expr()?;
                self.want(")")?;
                return Ok(e);
            }
            T::P("[") => {
                if self.eat(":") {
                    self.want("]")?;
                    return Ok(E { pos, k: Ex::Map(vec![]) });
                }
                if self.eat("]") {
                    return Ok(E { pos, k: Ex::Arr(vec![]) });
                }
                let first = self.expr()?;
                if self.eat(";") {
                    let n = self.expr()?;
                    self.want("]")?;
                    Ex::Repeat(Box::new(first), Box::new(n))
                } else if self.eat(":") {
                    let mut all = vec![(first, self.expr()?)];
                    if !self.is("]") {
                        self.want(",")?;
                    }
                    all.extend(self.list("]", |p| {
                        let k = p.expr()?;
                        p.want(":")?;
                        Ok((k, p.expr()?))
                    })?);
                    Ex::Map(all)
                } else {
                    let mut all = vec![first];
                    if !self.is("]") {
                        self.want(",")?;
                    }
                    all.extend(self.list("]", |p| p.expr())?);
                    Ex::Arr(all)
                }
            }
            T::Str(mut parts) => {
                if parts.len() == 1 {
                    if let Some(Part::Text(b)) = parts.pop() {
                        return Ok(E { pos, k: Ex::Str(b) });
                    }
                }
                let mut out = vec![];
                for part in parts {
                    match part {
                        Part::Text(b) if b.is_empty() => {}
                        Part::Text(b) => out.push(E { pos, k: Ex::Str(b) }),
                        Part::Code(t) => {
                            let mut p = Parser { t, i: 0, depth: self.depth };
                            let e = p.expr()?;
                            p.newlines();
                            if *p.peek() != T::Eof {
                                return fail(p.pos(), format!("expected `}}`, found {}; {}", describe(p.peek()), BRACES));
                            }
                            out.push(e);
                        }
                    }
                }
                Ex::Interp(out)
            }
            T::P("if") => self.if_value(pos)?,
            T::P("match") => {
                let (e, arms) = self.deeper(|p| p.match_rest(true))?;
                Ex::Match(Box::new(e), arms)
            }
            t => return fail(pos, format!("expected an expression, found {}", describe(&t))),
        };
        Ok(E { pos, k })
    }
}
