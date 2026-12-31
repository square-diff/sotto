//! `sotto diff`: what changed between two versions of a program, by access and by definition.

use crate::gen::{Cap, Output};
use crate::syntax::{Item, Pos};
use crate::{compile, given, has_main, in_line, json, Options, Sources};
use std::collections::{BTreeSet, HashMap};

/// One version of a program.
struct Version {
    access: BTreeSet<String>,
    defs: Vec<Def>,
    /// The lines of each module of its own, by name.
    text: Vec<(String, Vec<String>)>,
}
pub struct Def {
    pub module: String,
    pub label: String,
    /// The definition without places, comments and layout, and the same without its name.
    pub code: String,
    pub nameless: Option<String>,
    /// Its first line, counted from 0, and the line after its last.
    pub from: usize,
    pub to: usize,
}

/// A line as a terminal can show it without being told what to do.
pub fn plain(line: &[u8]) -> String {
    let s = String::from_utf8_lossy(line);
    s.trim_end().chars().map(|c| if c.is_control() && c != '\t' { '\u{fffd}' } else { c }).collect()
}

fn def(module: &str, pos: Pos, item: &Item, to: usize) -> Def {
    let code = format!("{:?}", item);
    let (word, name) = match item {
        Item::Use { path, alias } => ("use", format!("{:?} as {}", path, alias)),
        Item::Const { name, .. } => ("const", name.clone()),
        Item::Struct { name, .. } => ("struct", name.clone()),
        Item::Enum { name, .. } => ("enum", name.clone()),
        Item::Interface { name, .. } => ("interface", name.clone()),
        Item::Fn { name, is_test: true, .. } => ("test", format!("{:?}", name)),
        Item::Fn { name, .. } => ("fn", name.clone()),
    };
    // Two constants with the same value are not one that was renamed.
    let nameless = match item {
        Item::Struct { name, .. } | Item::Enum { name, .. } | Item::Interface { name, .. } | Item::Fn { name, .. } => {
            let own = format!("{:?}", name);
            let mut s = code.replacen(&format!("name: {}", own), "name: ", 1);
            for before in ["Var(", "Name(None, "] {
                s = s.replace(&format!("{}{}", before, own), before);
            }
            Some(s)
        }
        _ => None,
    };
    Def { module: module.to_string(), label: format!("{} {}", word, name), code, nameless, from: pos.line as usize - 1, to }
}

/// The definitions of a module, given its lines.
pub fn defs(module: &str, items: &[(Pos, Item)], lines: &[String]) -> Vec<Def> {
    items.iter().enumerate().map(|(n, (pos, item))| {
        // Comments above the next definition are not a part of this one.
        let mut to = items.get(n + 1).map_or(lines.len(), |next| next.0.line as usize - 1).max(pos.line as usize);
        while to > pos.line as usize && (lines[to - 1].trim().is_empty() || lines[to - 1].trim().starts_with("//")) {
            to -= 1;
        }
        def(module, *pos, item, to)
    }).collect()
}

/// For each definition in `b` the one in `a` that it was: the same one, then one with a new name, then one in another module.
pub fn pairs(a: &[&Def], b: &[&Def]) -> Vec<Option<usize>> {
    let mut pair: Vec<Option<usize>> = vec![None; b.len()];
    let mut left = vec![true; a.len()];
    let ways: [&dyn Fn(&Def, &Def) -> bool; 4] = [
        &|x, y| x.module == y.module && x.label == y.label && x.code == y.code,
        &|x, y| x.module == y.module && x.label == y.label,
        &|x, y| x.module == y.module && x.nameless.is_some() && x.nameless == y.nameless,
        &|x, y| x.module != y.module && !x.label.starts_with("use ") && x.code == y.code,
    ];
    for same in ways {
        for (j, y) in b.iter().enumerate() {
            if pair[j].is_none() {
                pair[j] = (0..a.len()).find(|i| left[*i] && same(a[*i], y));
                if let Some(i) = pair[j] {
                    left[i] = false;
                }
            }
        }
    }
    pair
}

fn version(file: &str, opt: &Options) -> Version {
    let main = has_main(file);
    let (src, out) = compile(file, !main, opt);
    let names = names(&src);
    let mut v = Version { access: access(&src, &out, &names, main), defs: vec![], text: vec![] };
    for (i, m) in src.mods.iter().enumerate().filter(|(i, m)| *i == 0 || !m.builtin) {
        let lines: Vec<String> = src.text[i].split(|b| *b == b'\n').map(plain).collect();
        v.defs.extend(defs(&names[i], &m.items, &lines));
        v.text.push((names[i].clone(), lines));
    }
    v
}

/// What each module is called from the directory of the program, whichever way it was imported.
fn names(src: &Sources) -> Vec<String> {
    let mut names: Vec<_> = src.mods.iter().map(|m| m.label()).collect();
    for (path, i) in &src.seen {
        if let Ok(p) = path.strip_prefix(&src.root) {
            let p = p.display().to_string();
            names[*i] = if p.starts_with("std/") { format!("./{}", p) } else { p };
        }
    }
    names
}

fn access(src: &Sources, out: &Output, names: &[String], main: bool) -> BTreeSet<String> {
    let labels: HashMap<_, _> = src.mods.iter().map(|m| m.label()).zip(names).collect();
    let name = |label: &str| in_line(labels[label]);
    let mut all = BTreeSet::new();
    if main {
        all.extend(out.caps.iter().map(|c| format!("main takes {:?}", c)));
    }
    all.extend(out.grants.iter().map(|g| given(g, &name(&g.to), &name(&g.from))));
    if !main || out.caps.contains(&Cap::Net) {
        all.extend(out.addresses.iter().map(|(m, a)| format!("{} has the address {}", name(m), a)));
    }
    for u in out.uses.iter().filter(|u| u.pos.file == 0 || !src.mods[u.pos.file].builtin) {
        let value = u.value.iter().map(|v| format!(" {}", v)).collect::<String>();
        all.insert(format!("{} uses {}{}", in_line(&names[u.pos.file]), u.call, value));
    }
    all
}

/// The lines that differ: whether each is new, and its place in `a` or `b`.
pub fn lines<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(bool, usize)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (n, m) = (a.len() - end - start, b.len() - end - start);
    let (x, y) = (&a[start..start + n], &b[start..start + m]);
    // shortcut: over 25 million pairs all lines count as different, a linear-space method when functions get that long.
    let fits = n * m <= 25_000_000;
    // The longest common part of what is left from each pair of lines.
    let mut best = vec![0u32; if fits { (n + 1) * (m + 1) } else { 0 }];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    if fits {
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                best[at(i, j)] = if x[i] == y[j] { best[at(i + 1, j + 1)] + 1 } else { best[at(i + 1, j)].max(best[at(i, j + 1)]) };
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < n || j < m {
        if fits && i < n && j < m && x[i] == y[j] {
            i += 1;
            j += 1;
        } else if i < n && (j == m || !fits || best[at(i + 1, j)] >= best[at(i, j + 1)]) {
            out.push((false, start + i));
            i += 1;
        } else {
            out.push((true, start + j));
            j += 1;
        }
    }
    out
}

pub(crate) fn diff(old: &str, new: &str, opt: &Options) {
    let (mut a, b) = (version(old, opt), version(new, opt));
    // The files that were named belong together, whatever they are called.
    let (first, name) = (a.text[0].0.clone(), b.text[0].0.clone());
    if first != name && !a.text.iter().any(|t| t.0 == name) {
        a.text[0].0 = name.clone();
        a.defs.iter_mut().filter(|d| d.module == first).for_each(|d| d.module = name.clone());
        let (from, to) = (in_line(&first), in_line(&name));
        // The name stands first in a line of the access list, or last after `from`.
        a.access = a.access.iter().map(|l| {
            let l = l.strip_prefix(&format!("{} ", from)).map_or(l.clone(), |rest| format!("{} {}", to, rest));
            l.strip_suffix(&format!(", from {}", from)).map_or(l.clone(), |rest| format!("{}, from {}", rest, to))
        }).collect();
    }

    let mut access: Vec<(&String, char)> = a.access.difference(&b.access).map(|l| (l, '-')).collect();
    access.extend(b.access.difference(&a.access).map(|l| (l, '+')));
    // Two lines about the same thing stand together, the old one first.
    access.sort_by_key(|(l, sign)| (l.split(" gets ").next().unwrap().to_string(), *sign == '+', l.to_string()));

    let pair = pairs(&a.defs.iter().collect::<Vec<_>>(), &b.defs.iter().collect::<Vec<_>>());
    let text = |v: &Version, d: &Def| v.text.iter().find(|t| t.0 == d.module).map_or(vec![], |t| t.1[d.from..d.to].to_vec());
    struct Row<'a> {
        what: &'a str,
        old: Option<&'a Def>,
        new: Option<&'a Def>,
        lines: Vec<(bool, usize, String)>,
    }
    let mut rows: Vec<Row> = vec![];
    for (_, x) in a.defs.iter().enumerate().filter(|(i, _)| !pair.contains(&Some(*i))) {
        rows.push(Row { what: "removed", old: Some(x), new: None, lines: vec![] });
    }
    for (j, y) in b.defs.iter().enumerate() {
        let x = match pair[j] {
            Some(i) => &a.defs[i],
            None => {
                rows.push(Row { what: "added", old: None, new: Some(y), lines: vec![] });
                continue;
            }
        };
        let what = match () {
            _ if x.module != y.module => "moved",
            _ if x.label != y.label => "renamed",
            _ if x.code != y.code => "changed",
            _ => continue,
        };
        let (s, t) = (text(&a, x), text(&b, y));
        let lines = lines(&s, &t).into_iter().map(|(new, n)| if new { (new, y.from + n + 1, t[n].clone()) } else { (new, x.from + n + 1, s[n].clone()) });
        rows.push(Row { what, old: Some(x), new: Some(y), lines: lines.collect() });
    }
    rows.sort_by_key(|r| {
        let d = r.new.or(r.old).unwrap();
        (d.module.clone(), d.from, r.new.is_some())
    });

    // What is left of a module without the definitions listed above. A difference is one that does not run.
    let rest = |v: &Version, module: &str, new: bool| -> Option<Vec<String>> {
        let mut lines = v.text.iter().find(|t| t.0 == module)?.1.clone();
        for d in rows.iter().filter_map(|r| if new { r.new } else { r.old }).filter(|d| d.module == module) {
            lines[d.from..d.to].iter_mut().for_each(String::clear);
        }
        Some(lines.iter().filter(|l| !l.is_empty()).cloned().collect())
    };
    let quiet: Vec<&String> = b.text.iter().map(|t| &t.0).filter(|m| rest(&a, m, false).map_or(false, |r| Some(r) != rest(&b, m, true))).collect();

    if opt.json {
        let access: Vec<_> = access.iter().map(|(l, sign)| format!("{{\"new\":{},\"access\":{}}}", *sign == '+', json(l))).collect();
        let place = |d: Option<&Def>| d.map_or("null".into(), |d| format!("{{\"file\":{},\"line\":{},\"name\":{}}}", json(&d.module), d.from + 1, json(&d.label)));
        let rows: Vec<_> = rows.iter().map(|r| {
            let lines: Vec<_> = r.lines.iter().map(|(new, n, l)| format!("{{\"new\":{},\"line\":{},\"text\":{}}}", new, n, json(l))).collect();
            format!("{{\"change\":{},\"old\":{},\"new\":{},\"lines\":[{}]}}", json(r.what), place(r.old), place(r.new), lines.join(","))
        }).collect();
        let quiet: Vec<_> = quiet.iter().map(|m| json(m)).collect();
        println!("{{\"ok\":true,\"access\":[{}],\"definitions\":[{}],\"other\":[{}]}}", access.join(","), rows.join(","), quiet.join(","));
        return;
    }
    println!("access:{}", if access.is_empty() { " the same" } else { "" });
    access.iter().for_each(|(l, sign)| println!("  {} {}", sign, l));
    println!("definitions:{}", if rows.is_empty() { " the same" } else { "" });
    for r in &rows {
        let d = r.new.or(r.old).unwrap();
        let at = |d: &Def| format!("{}:{}", in_line(&d.module), d.from + 1);
        let was = match (r.what, r.old) {
            ("renamed", Some(x)) => format!(", was {}", x.label),
            ("moved", Some(x)) => format!(", was in {}", at(x)),
            _ => String::new(),
        };
        println!("  {:<8} {}{}  {}", r.what, d.label, was, at(d));
        r.lines.iter().for_each(|(new, n, l)| println!("    {} {:>4}  {}", if *new { '+' } else { '-' }, n, l));
    }
    if !quiet.is_empty() {
        println!("comments, layout or order:");
        quiet.iter().for_each(|m| println!("  {}", in_line(m)));
    }
}

#[test]
fn lines_lead_from_old_to_new() {
    let mut seed = 7u32;
    let mut some = |most: u32| -> Vec<String> {
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            (seed >> 16) % n
        };
        (0..next(most)).map(|_| next(3).to_string()).collect()
    };
    for _ in 0..2000 {
        let (a, b) = (some(9), some(9));
        let out = lines(&a, &b);
        let keep = |all: &[String], new: bool| -> Vec<String> {
            all.iter().enumerate().filter(|(i, _)| !out.contains(&(new, *i))).map(|(_, l)| l.clone()).collect()
        };
        assert_eq!(keep(&a, false), keep(&b, true));
        assert_eq!(a == b, out.is_empty());
    }
}
