mod diff;
mod fmt;
mod gen;
mod merge;
mod prove;
mod syntax;

use gen::{Cap, Grant, Limits, Module, Output, CAPS};
use std::collections::HashMap;
use std::io::Write;
use std::os::unix::{fs::DirBuilderExt, process::CommandExt, process::ExitStatusExt};
use std::path::{Component, Path, PathBuf};
use std::process::{exit, Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use syntax::{Error, Item, Pos};

extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn kill(pid: i32, sig: i32) -> i32;
    fn alarm(seconds: u32) -> u32;
}
const SIGHUP: i32 = 1;
const SIGKILL: i32 = 9;
const SIGALRM: i32 = 14;
const SIGTERM: i32 = 15;
/// shortcut: one limit for every test, an option when someone has slower ones.
const TEST_SECONDS: u32 = 10;
const SIGINT: i32 = 2;
const SIG_IGN: usize = 1;

/// The test that runs now, and the signal that asked to stop.
static CHILD: AtomicI32 = AtomicI32::new(0);
static STOP: AtomicI32 = AtomicI32::new(0);
extern "C" fn stop(sig: i32) {
    STOP.store(sig, SeqCst);
    let child = CHILD.load(SeqCst);
    if child > 0 {
        unsafe { kill(child, SIGKILL) };
    }
}

const USAGE: &str = "\
Sotto 0.9.1

  sotto run file.sot [args]       compile and run
  sotto build file.sot [-o out]   compile to a program
  sotto check file.sot            report errors only
  sotto test file.sot [text]      run the `test` blocks in a file and its modules,
                                  or only those with this text in their name
  sotto prove file.sot            list the checks that are left to run time
  sotto audit file.sot            show what a program and its modules can touch
  sotto diff old.sot new.sot      show what changed between two versions of a program
  sotto merge base.sot ours.sot theirs.sot [-o out.sot]
                                  combine two changes to one file; `git merge` can use it
  sotto fmt file.sot ...          indent files the usual way, two spaces a level
  sotto emit file.sot             print the generated C
  sotto guide                     print the whole language on one page

Options, before the file:
  --allow Console,Files=dir       refuse a program that asks for anything else;
                                  `Files=dir` confines it to that directory, and
                                  `Net=host` to that host, and `Run=git` lets it
                                  start only that program; give more with commas
  --doubt                         keep the checks that were proved, in case the
                                  prover is wrong
  --json                          errors, tests, proofs, audits and differences as JSON
";

const STD: &[(&str, &str)] = &[
    ("std/base64", include_str!("../std/base64.sot")),
    ("std/csv", include_str!("../std/csv.sot")),
    (gen::HTTP, include_str!("../std/http.sot")),
    (gen::RUN, include_str!("../std/run.sot")),
    ("std/json", include_str!("../std/json.sot")),
    ("std/lines", include_str!("../std/lines.sot")),
    ("std/regex", include_str!("../std/regex.sot")),
    ("std/sha256", include_str!("../std/sha256.sot")),
    ("std/time", include_str!("../std/time.sot")),
];

#[derive(Default)]
struct Sources {
    mods: Vec<Module>,
    text: Vec<Vec<u8>>,
    seen: HashMap<PathBuf, usize>,
    /// Directory of the first file; every other module must live inside it.
    root: PathBuf,
}

fn only<T>(pos: Pos, msg: impl Into<String>) -> Result<T, Vec<Error>> {
    Err(vec![Error { pos, msg: msg.into() }])
}

const OUTSIDE: &str = "a module must live in or below the directory of the file being compiled";

impl Sources {
    /// Judges a path by its text alone, so that not even the existence of an outside file shows.
    fn escapes(&self, path: &Path) -> bool {
        let base = Path::new(&self.mods[0].file).parent().unwrap();
        let mut depth = 0;
        for c in path.strip_prefix(base).unwrap_or(path).components() {
            match c {
                Component::ParentDir => depth -= 1,
                Component::Normal(_) => depth += 1,
                _ => {}
            }
            if depth < 0 {
                return true;
            }
        }
        false
    }

    /// Whether the path as written leads through a directory `vendor`, which can be a link.
    fn vendored(&self, path: &Path) -> bool {
        let base = self.mods.first().and_then(|m| Path::new(&m.file).parent());
        let mut at = PathBuf::new();
        for c in base.map_or(path, |b| path.strip_prefix(b).unwrap_or(path)).components() {
            match c {
                Component::ParentDir => drop(at.pop()),
                c => at.push(c),
            }
        }
        base.is_some() && below_vendor(&at)
    }

    fn load(&mut self, shown: &Path, builtin: Option<&str>, from: Pos) -> Result<usize, Vec<Error>> {
        let err = |e: std::io::Error| vec![Error { pos: from, msg: format!("cannot read `{}`: {}", shown.display(), e) }];
        let key = if builtin.is_some() { shown.to_path_buf() } else { shown.canonicalize().map_err(err)? };
        if self.mods.is_empty() {
            self.root = key.parent().unwrap().to_path_buf();
        }
        if builtin.is_none() && !key.starts_with(&self.root) {
            return only(from, OUTSIDE);
        }
        if let Some(i) = self.seen.get(&key) {
            return Ok(*i);
        }
        let text = match builtin {
            Some(t) => t.as_bytes().to_vec(),
            None => std::fs::read(&key).map_err(err)?,
        };
        let i = self.mods.len();
        self.seen.insert(key.clone(), i);
        // A copy of a module of the standard library is one too, so its own tests can run.
        let known = STD.iter().any(|s| s.1.as_bytes() == &text[..]);
        let package = !known && (self.vendored(shown) || key.strip_prefix(&self.root).map_or(false, below_vendor));
        self.mods.push(Module { file: shown.display().to_string(), builtin: known, package, items: vec![], uses: HashMap::new() });
        self.text.push(text);
        let items = syntax::parse(&self.text[i], i)?;
        for (pos, item) in &items {
            if let Item::Use { path, alias } = item {
                if syntax::garbles(path) {
                    // It would garble every message and audit that names the file.
                    return only(*pos, "a module path cannot have control characters");
                }
                let m = if path.starts_with("std/") {
                    match STD.iter().find(|s| s.0 == path) {
                        Some(s) => self.load(Path::new(path), Some(s.1), *pos)?,
                        None => {
                            let all: Vec<_> = STD.iter().map(|s| s.0).collect();
                            return only(*pos, format!("no module `{}`; there is {}", path, all.join(", ")));
                        }
                    }
                } else if builtin.is_some() || Path::new(path).is_absolute() {
                    return only(*pos, "a module path must be relative to this file");
                } else if self.escapes(&shown.parent().unwrap().join(path)) {
                    return only(*pos, OUTSIDE);
                } else {
                    self.load(&shown.parent().unwrap().join(path), None, *pos)?
                };
                if self.mods[i].uses.insert(alias.clone(), m).is_some() {
                    return only(*pos, format!("`{}` is already defined in this module", alias));
                }
            }
        }
        self.mods[i].items = items;
        Ok(i)
    }
}

fn below_vendor(path: &Path) -> bool {
    // A Mac finds `vendor` as `Vendor` too.
    path.parent().map_or(false, |p| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("vendor")))
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 32 || c as u32 == 127 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {}", msg);
    exit(1)
}

fn show_errors(src: &Sources, file: &str, errors: &[Error], as_json: bool) -> ! {
    let rows = show(src, file, errors, "error", as_json);
    if as_json {
        println!("{{\"ok\":false,\"errors\":[{}]}}", rows);
    }
    exit(1)
}

/// Prints errors or warnings, or gives them as JSON.
fn show(src: &Sources, file: &str, errors: &[Error], kind: &str, as_json: bool) -> String {
    let mut rows = vec![];
    for e in errors {
        let name = src.mods.get(e.pos.file).map_or(file, |m| &m.file);
        if as_json {
            rows.push(format!(
                "{{\"file\":{},\"line\":{},\"col\":{},\"message\":{}}}",
                json(name), e.pos.line, e.pos.col, json(&e.msg)
            ));
            continue;
        }
        eprintln!("{}:{}:{}: {}: {}", name, e.pos.line, e.pos.col, kind, e.msg);
        let line = src.text.get(e.pos.file).and_then(|t| t.split(|b| *b == b'\n').nth(e.pos.line as usize - 1));
        if let Some(line) = line.filter(|l| !l.iter().all(u8::is_ascii_whitespace)) {
            let mut line = String::from_utf8_lossy(line).replace('\t', " ");
            while let Some((at, _)) = syntax::find_bidi(line.as_bytes()) {
                line.replace_range(at..at + 3, "\u{fffd}");
            }
            eprintln!("  {}\n  {:>w$}", line, "^", w = e.pos.col as usize);
        }
    }
    rows.join(",")
}

fn cc(c: &str, out: &Path) {
    let mut cmd = Command::new("cc");
    cmd.args(["-std=gnu11", "-O2", "-w", "-fno-strict-aliasing", "-ffp-contract=off", "-fstack-protector-strong"]);
    if cfg!(target_os = "macos") {
        cmd.arg("-fbracket-depth=4096");
    } else {
        // Large frames must touch every page, so they cannot jump over the guard page. On by default on macOS.
        cmd.arg("-fstack-clash-protection");
    }
    cmd.args(["-x", "c", "-", "-o"]).arg(out).args(["-lm", "-ldl"]).stdin(Stdio::piped());
    let mut child = cmd.spawn().unwrap_or_else(|e| die(format!("cannot run the C compiler `cc`: {}", e)));
    // A failed write means cc stopped early; its exit status tells the rest.
    let _ = child.stdin.take().unwrap().write_all(c.as_bytes());
    match child.wait() {
        Ok(s) if s.success() => {}
        _ => die("the C compiler failed; this is a bug in sotto"),
    }
}

/// A name for a private directory. Its real path, because the kernel compares those.
fn temp_name() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let base = std::env::temp_dir();
    base.canonicalize().unwrap_or(base).join(format!("sotto-{}-{}", std::process::id(), nanos))
}
fn make_dir(dir: &Path) {
    if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(dir) {
        die(format!("cannot create {}: {}", dir.display(), e));
    }
}

struct Options {
    json: bool,
    allow: Option<Vec<Cap>>,
    limits: Limits,
    /// Keep the checks that were proved, and report a proved one that fails.
    doubt: bool,
    /// Nothing will run or be listed, so prove only what a `prove` asks for.
    quick: bool,
}

fn parse_allow(list: &str) -> (Vec<Cap>, Limits) {
    let (mut caps, mut limits) = (vec![], Limits::default());
    for part in list.split(',').filter(|p| !p.is_empty()) {
        let (name, d) = match part.split_once('=') {
            Some((n, d)) => (n, Some(d)),
            None => (part, None),
        };
        let cap = match CAPS.iter().find(|c| format!("{:?}", c) == name) {
            Some(c) => *c,
            None => die(format!("--allow: no capability `{}`; there is {:?}", name, CAPS)),
        };
        match d {
            // `Net,Net=host` would read as a limit, but be none.
            _ if cap == Cap::Net && caps.contains(&cap) && d.is_some() == limits.hosts.is_empty() => {
                die("--allow: give either `Net` or `Net=host`, not both")
            }
            _ if cap == Cap::Run && caps.contains(&cap) && d.is_some() == limits.programs.is_empty() => {
                die("--allow: give either `Run` or `Run=program`, not both")
            }
            Some("") => die(format!("--allow: `{}=` needs a value", name)),
            None => {}
            Some(d) if cap == Cap::Net => limits.hosts.push(d.to_string()),
            Some(d) if cap == Cap::Run => limits.programs.push(d.to_string()),
            Some(d) if cap == Cap::Files => match std::fs::canonicalize(d) {
                Ok(p) if p.is_dir() => limits.files = Some(p.into_os_string().into_string().unwrap_or_else(|_| die("--allow: directory name is not UTF-8"))),
                _ => die(format!("--allow: `{}` is not a directory", d)),
            },
            _ => die("--allow: only `Files` takes a directory, `Net` a host and `Run` a program"),
        }
        caps.push(cap);
    }
    (caps, limits)
}

fn compile(file: &str, testing: bool, opt: &Options) -> (Sources, Output) {
    let mut src = Sources::default();
    if let Err(e) = src.load(Path::new(file), None, Pos { file: usize::MAX, line: 1, col: 1 }) {
        show_errors(&src, file, &e, opt.json);
    }
    for (module, cap) in [(gen::HTTP, "Net"), (gen::RUN, "Run")] {
        let known = || gen::EVERYWHERE.iter().filter(|e| e.1 == module).map(|e| e.0).chain([cap]);
        let mut words = src.text.iter().flat_map(|t| t.split(|c| !c.is_ascii_alphanumeric() && *c != b'_'));
        if words.any(|w| known().any(|k| k.as_bytes() == w)) {
            let (_, text) = STD.iter().find(|s| s.0 == module).unwrap();
            if let Err(e) = src.load(Path::new(module), Some(text), Pos { file: 0, line: 1, col: 1 }) {
                show_errors(&src, file, &e, opt.json);
            }
        }
    }
    match gen::generate(&src.mods, testing, opt.doubt, opt.quick, &opt.limits) {
        Ok(out) => {
            if let Some(allowed) = &opt.allow {
                let over: Vec<_> = out.caps.iter().filter(|c| !allowed.contains(c)).map(|c| format!("`{:?}`", c)).collect();
                if !over.is_empty() {
                    let msg = format!("`main` asks for {}, which --allow does not include", over.join(", "));
                    show_errors(&src, file, &[Error { pos: Pos { file: 0, line: 1, col: 1 }, msg }], opt.json);
                }
            }
            (src, out)
        }
        Err(errors) => show_errors(&src, file, &errors, opt.json),
    }
}

fn run(file: &str, args: &[String], opt: &Options) {
    let (_, out) = compile(file, false, opt);
    let dir = temp_name();
    make_dir(&dir);
    let exe = dir.join("program");
    cc(&out.c, &exe);
    let child = Command::new(&exe).args(args).spawn();
    // Ctrl-C is for the program; this process stays to clean up after it.
    unsafe { signal(SIGINT, SIG_IGN) };
    let status = child.and_then(|mut c| c.wait());
    let _ = std::fs::remove_dir_all(&dir);
    match status {
        Ok(s) => exit(s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0))),
        Err(e) => die(e),
    }
}

fn test(file: &str, only: Option<&String>, mut opt: Options) {
    let dir = temp_name();
    // Outside of it, the program that runs the tests cannot touch any file.
    let files = dir.join("files");
    opt.limits.files = Some(files.to_str().unwrap_or_else(|| die("the directory for temporary files is not UTF-8")).to_string());
    let (src, out) = compile(file, true, &opt);
    let chosen: Vec<_> = out.tests.iter().enumerate().filter(|t| only.map_or(true, |o| t.1 .1.contains(&o[..]))).collect();
    if let (Some(o), true) = (only, chosen.is_empty()) {
        die(format!("no test has `{}` in its name", o));
    }
    make_dir(&dir);
    make_dir(&files);
    let exe = dir.join("program");
    cc(&out.c, &exe);
    // Whatever ends this process also ends the test, and then it still cleans up.
    for sig in [SIGHUP, SIGINT, SIGTERM] {
        unsafe { signal(sig, stop as extern "C" fn(i32) as usize) };
    }
    let clean = || {
        // `rm` also manages a tree that is deeper than the limits on open files and on the length of a path.
        if !Command::new("rm").arg("-rf").arg(&dir).status().map_or(false, |s| s.success()) {
            eprintln!("error: cannot remove {}", dir.display());
        }
    };
    let (mut rows, mut failed) = (vec![], 0);
    for (i, (module, name)) in chosen.iter().copied() {
        make_dir(&files.join(i.to_string()));
        // One process each, so a trap ends only its own test.
        let mut run = Command::new(&exe);
        run.arg(i.to_string()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // The alarm outlives the start of the program and ends it.
        let limited = || unsafe {
            alarm(TEST_SECONDS);
            Ok(())
        };
        let child = unsafe { run.pre_exec(limited) }.spawn();
        if let Ok(c) = &child {
            CHILD.store(c.id() as i32, SeqCst);
            if STOP.load(SeqCst) > 0 {
                stop(STOP.load(SeqCst));
            }
        }
        let r = child.and_then(|c| c.wait_with_output());
        CHILD.store(0, SeqCst);
        if STOP.load(SeqCst) > 0 {
            clean();
            exit(128 + STOP.load(SeqCst));
        }
        let r = r.unwrap_or_else(|e| {
            clean();
            die(e)
        });
        let file = &src.mods[*module].file;
        let (ok, mut why) = (r.status.success(), String::from_utf8_lossy(&r.stderr).trim().to_string());
        if r.status.signal() == Some(SIGALRM) {
            why = format!("{}\nstopped: it ran for over {} seconds", why, TEST_SECONDS).trim().to_string();
        }
        failed += !ok as u32;
        if opt.json {
            rows.push(format!("{{\"file\":{},\"name\":{},\"ok\":{},\"output\":{}}}", json(file), json(name), ok, json(&why)));
        } else {
            let place = if *module > 0 { format!("{}: ", file) } else { String::new() };
            println!("{} {}{}{}", if ok { "ok  " } else { "FAIL" }, place, name, if ok { String::new() } else { format!("\n     {}", why.replace('\n', "\n     ")) });
        }
    }
    clean();
    if opt.json {
        println!("{{\"ok\":{},\"tests\":[{}]}}", failed == 0, rows.join(","));
    } else {
        println!("{} passed, {} failed", chosen.len() as u32 - failed, failed);
    }
    exit((failed > 0) as i32)
}

/// Quotes a file name that could be taken for other parts of the line.
fn in_line(name: &str) -> String {
    let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b));
    if plain { name.to_string() } else { format!("{:?}", name) }
}

/// One line on a capability that a module gets from another.
fn given(g: &Grant, to: &str, from: &str) -> String {
    let holds = if g.holds.is_empty() { String::new() } else { format!(" with {} inside", g.holds.join(", ")) };
    let limits = if g.limits.is_empty() { String::new() } else { format!(", {}", g.limits.join("; or ")) };
    format!("{} {}({}) gets {}{}{}, from {}", to, g.function, g.param, g.ty, holds, limits, from)
}

fn audit(file: &str, opt: &Options) {
    let (src, mut out) = compile(file, false, opt);
    if !out.caps.contains(&Cap::Net) {
        out.addresses.clear();
    }
    let caps: Vec<_> = out.caps.iter().map(|c| format!("{:?}", c)).collect();
    if opt.json {
        let caps: Vec<_> = caps.iter().map(|c| json(c)).collect();
        let uses: Vec<_> = out.uses.iter().map(|u| {
            let value = u.value.as_ref().map_or("null".into(), |v| json(v));
            format!(
                "{{\"file\":{},\"line\":{},\"col\":{},\"call\":{},\"value\":{}}}",
                json(&src.mods[u.pos.file].label()), u.pos.line, u.pos.col, json(&u.call), value
            )
        }).collect();
        let list = |all: &[String]| all.iter().map(|s| json(s)).collect::<Vec<_>>().join(",");
        let grants: Vec<_> = out.grants.iter().map(|g| {
            format!(
                "{{\"package\":{},\"to\":{},\"function\":{},\"parameter\":{},\"type\":{},\"holds\":[{}],\"limits\":[{}],\"from\":{},\"line\":{},\"col\":{}}}",
                g.package, json(&g.to), json(&g.function), json(&g.param), json(&g.ty), list(&g.holds), list(&g.limits), json(&g.from), g.line, g.col
            )
        }).collect();
        let addresses: Vec<_> = out.addresses.iter().map(|(m, a)| format!("{{\"file\":{},\"address\":{}}}", json(m), json(a))).collect();
        println!(
            "{{\"ok\":true,\"capabilities\":[{}],\"given\":[{}],\"addresses\":[{}],\"uses\":[{}]}}",
            caps.join(","), grants.join(","), addresses.join(","), uses.join(",")
        );
        return;
    }
    println!("capabilities: {}", if caps.is_empty() { "none".into() } else { caps.join(", ") });
    // Without line numbers, so that comparing two versions shows only what changed.
    let list = |title: &str, package: bool| {
        let mut grants: Vec<_> = out.grants.iter().filter(|g| g.package == package).map(|g| given(g, &in_line(&g.to), &in_line(&g.from))).collect();
        grants.dedup();
        println!("{}:{}", title, if grants.is_empty() { " none" } else { "" });
        grants.iter().for_each(|g| println!("  {}", g));
    };
    if src.mods.iter().any(|m| m.package) {
        list("given to packages", true);
    }
    list("given to other modules", false);
    if out.caps.contains(&Cap::Net) {
        println!("addresses in the text:{}", if out.addresses.is_empty() { " none" } else { "" });
        out.addresses.iter().for_each(|(m, a)| println!("  {} {}", in_line(m), a));
    }
    println!("used:{}", if out.uses.is_empty() { " none" } else { "" });
    for u in &out.uses {
        let what = u.value.iter().fold(u.call.clone(), |c, v| c + " " + v);
        println!("  {:<34} {}:{}:{}", what, in_line(&src.mods[u.pos.file].label()), u.pos.line, u.pos.col);
    }
}

/// A module without `main` is checked the way its tests would be.
fn has_main(file: &str) -> bool {
    std::fs::read(file).ok().and_then(|t| syntax::parse(&t, 0).ok()).map_or(true, |items| {
        items.iter().any(|(_, i)| matches!(i, Item::Fn { name, is_test: false, .. } if name == "main"))
    })
}

/// Lists the checks that are left to run time.
fn prove(file: &str, opt: &Options) {
    let (src, out) = compile(file, !has_main(file), opt);
    let own: Vec<_> = out.checks.iter().filter(|c| c.pos.file == 0 || !src.mods[c.pos.file].builtin).collect();
    let left: Vec<_> = own.iter().filter(|c| !c.proved).collect();
    if opt.json {
        let rows: Vec<_> = left.iter().map(|c| {
            format!("{{\"file\":{},\"line\":{},\"col\":{},\"check\":{}}}", json(&src.mods[c.pos.file].file), c.pos.line, c.pos.col, json(&c.what))
        }).collect();
        println!("{{\"ok\":true,\"proved\":{},\"checks\":{},\"left\":[{}]}}", own.len() - left.len(), own.len(), rows.join(","));
        return;
    }
    for c in &left {
        println!("{}:{}:{}: checked at run time: {}", src.mods[c.pos.file].file, c.pos.line, c.pos.col, c.what);
    }
    println!("{} of {} checks proved", own.len() - left.len(), own.len());
}

fn cli() {
    let mut args: Vec<String> = vec![];
    for a in std::env::args_os().skip(1) {
        args.push(a.into_string().unwrap_or_else(|_| die("arguments must be UTF-8")));
    }
    let cmd = if args.is_empty() { String::new() } else { args.remove(0) };
    let mut opt = Options { json: false, allow: None, limits: Limits::default(), doubt: false, quick: matches!(&cmd[..], "check" | "audit" | "diff") };
    let mut out = None;
    while args.first().map_or(false, |a| a.starts_with('-')) {
        let flag = args.remove(0);
        let mut value = || if args.is_empty() { die(format!("{} needs a value", flag)) } else { args.remove(0) };
        match &flag[..] {
            "--json" => opt.json = true,
            "--doubt" => opt.doubt = true,
            "--allow" => {
                let (caps, limits) = parse_allow(&value());
                opt.allow = Some(caps);
                opt.limits = limits;
            }
            "-o" if cmd == "build" || cmd == "merge" => out = Some(value()),
            _ => die(format!("unknown option `{}`; options go before the file\n\n{}", flag, USAGE)),
        }
    }
    match &cmd[..] {
        "guide" => return print!("{}", include_str!("../docs/guide.md")),
        "" | "help" | "--help" | "-h" => return print!("{}", USAGE),
        "version" | "--version" | "-V" => return println!("sotto {}", env!("CARGO_PKG_VERSION")),
        "run" | "build" | "check" | "test" | "audit" | "prove" | "diff" | "merge" | "fmt" | "emit" => {}
        _ => die(format!("unknown command `{}`\n\n{}", cmd, USAGE)),
    }
    if args.is_empty() {
        die(format!("`sotto {}` needs a file", cmd));
    }
    if cmd == "fmt" {
        return args.iter().for_each(|f| fmt::fmt(f, opt.json));
    }
    let file = args.remove(0);
    let files = if cmd == "merge" { 2 } else { 0 };
    if (cmd == "build" || cmd == "merge") && args.get(files).map_or(false, |a| a == "-o") && args.len() == files + 2 {
        out = args.pop();
        args.pop();
    }
    if cmd == "merge" {
        match &args[..] {
            [ours, theirs] => return merge::merge(&file, ours, theirs, out),
            _ => die("`sotto merge` needs three files: the version that both started from, ours and theirs"),
        }
    }
    if cmd == "diff" {
        match &args[..] {
            [new] => return diff::diff(&file, new, &opt),
            _ => die("`sotto diff` needs two files: the old version of a program and the new one"),
        }
    }
    if cmd != "run" && args.len() > (cmd == "test") as usize {
        die(format!("unexpected argument `{}`", args[0]));
    }
    match &cmd[..] {
        "run" => run(&file, &args, &opt),
        "test" => test(&file, args.first(), opt),
        "audit" => audit(&file, &opt),
        "emit" => print!("{}", compile(&file, false, &opt).1.c),
        "prove" => prove(&file, &opt),
        "check" => {
            let (src, out) = compile(&file, !has_main(&file), &opt);
            let rows = show(&src, &file, &out.warnings, "warning", opt.json);
            if opt.json {
                println!("{{\"ok\":true,\"errors\":[],\"warnings\":[{}]}}", rows);
            }
        }
        _ => {
            let out = PathBuf::from(out.unwrap_or_else(|| match Path::new(&file).file_stem() {
                Some(s) => s.to_string_lossy().into_owned(),
                None => die("cannot tell what to call the program; use -o"),
            }));
            if out.extension().map_or(false, |e| e == "sot") || out == Path::new(&file) {
                die(format!("refusing to write a program over `{}`", out.display()));
            }
            cc(&compile(&file, false, &opt).1.c, &out);
        }
    }
}

fn main() {
    // The compiler recurses over the syntax tree, so give it a deep stack.
    let t = std::thread::Builder::new().stack_size(1 << 30).spawn(cli).unwrap();
    if t.join().is_err() {
        exit(70);
    }
}
