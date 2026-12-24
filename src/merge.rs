//! `sotto merge`: combines two changes to a file definition by definition, and line by line inside one.

use crate::diff::{defs, lines, pairs, plain, Def};
use crate::{die, syntax};
use std::io::Write;

type Line<'a> = &'a [u8];

/// A definition with the comments above it, or the comment that starts or ends the file.
struct Unit<'a> {
    def: Def,
    /// Empty lines above it.
    gap: usize,
    lines: Vec<Line<'a>>,
}
const TOP: &str = "the comment at the top";
const END: &str = "the comment at the end";

fn blank(l: Line) -> bool {
    l.iter().all(u8::is_ascii_whitespace)
}

fn unit<'a>(def: Def, all: &[Line<'a>]) -> Option<Unit<'a>> {
    let gap = all.iter().take_while(|l| blank(l)).count();
    let end = all.len() - all[gap..].iter().rev().take_while(|l| blank(l)).count();
    if gap == end { None } else { Some(Unit { def, gap, lines: all[gap..end].to_vec() }) }
}

/// The parts of a file. One that does not parse, or has two definitions on a line, is a single part.
fn units<'a>(text: &'a [u8], whole: bool) -> Option<Vec<Unit<'a>>> {
    let all: Vec<Line> = text.split(|b| *b == b'\n').collect();
    let comment = |label: &str| Def { module: String::new(), label: label.into(), code: String::new(), nameless: None, from: 0, to: 0 };
    if whole {
        return Some(unit(comment("the file"), &all).into_iter().collect());
    }
    let shown: Vec<String> = all.iter().map(|l| plain(l)).collect();
    let defs = defs("", &syntax::parse(text, 0).ok()?, &shown);
    if defs.windows(2).any(|w| w[1].from < w[0].to) {
        return None;
    }
    let (mut out, mut at) = (vec![], 0);
    for (n, d) in defs.into_iter().enumerate() {
        if n == 0 {
            // What an empty line parts from the first definition is about the file.
            at = all[..d.from].iter().rposition(|l| blank(l)).unwrap_or(0);
            out.extend(unit(comment(TOP), &all[..at]));
        }
        let to = d.to;
        out.extend(unit(d, &all[at..to]));
        at = to;
    }
    out.extend(unit(comment(END), &all[at..]));
    Some(out)
}

/// Combines two changes to the same lines. Returns whether there was a conflict, which is marked in the result.
fn by_line<'a>(base: &[Line<'a>], ours: &[Line<'a>], theirs: &[Line<'a>]) -> (Vec<Line<'a>>, bool) {
    // Where each line of the base is in the other version.
    let places = |new: &[Line]| -> Vec<Option<usize>> {
        let changes = lines(base, new);
        let mut kept = (0..new.len()).filter(|n| !changes.contains(&(true, *n)));
        (0..base.len()).map(|n| if changes.contains(&(false, n)) { None } else { kept.next() }).collect()
    };
    let (in_ours, in_theirs) = (places(ours), places(theirs));
    let (mut out, mut conflict) = (vec![], false);
    let (mut b, mut o, mut t) = (0, 0, 0);
    loop {
        // Up to the next line that all three share.
        let next = (b..base.len()).find(|n| in_ours[*n].is_some() && in_theirs[*n].is_some());
        let (b2, o2, t2) = next.map_or((base.len(), ours.len(), theirs.len()), |n| (n, in_ours[n].unwrap(), in_theirs[n].unwrap()));
        let (was, x, y) = (&base[b..b2], &ours[o..o2], &theirs[t..t2]);
        if x == y || y == was {
            out.extend(x);
        } else if x == was {
            out.extend(y);
        } else {
            conflict = true;
            out.push(&b"<<<<<<< ours"[..]);
            out.extend(x);
            out.push(&b"======="[..]);
            out.extend(y);
            out.push(&b">>>>>>> theirs"[..]);
        }
        match next {
            Some(n) => out.push(base[n]),
            None => return (out, conflict),
        }
        b = b2 + 1;
        o = o2 + 1;
        t = t2 + 1;
    }
}

/// The same part in the version that both started from, in ours and in theirs.
type Row = [Option<usize>; 3];

/// Puts the parts of all versions in one order. Order means nothing to Sotto, so this can never be a conflict.
fn rows(all: &[Vec<Unit>; 3]) -> Vec<Row> {
    let defs = |v: usize| all[v].iter().map(|u| &u.def).collect::<Vec<_>>();
    let was = [vec![], pairs(&defs(0), &defs(1)), pairs(&defs(0), &defs(2))];
    // The order of ours, unless only theirs has moved something.
    let moved = |v: usize| {
        let known: Vec<_> = was[v].iter().flatten().collect();
        known.windows(2).any(|w| w[0] > w[1])
    };
    let (first, second) = if moved(2) && !moved(1) { (2, 1) } else { (1, 2) };
    let mut rows: Vec<Row> = vec![];
    for (i, b) in was[first].iter().enumerate() {
        let mut row = [*b, None, None];
        row[first] = Some(i);
        rows.push(row);
    }
    let mut last = None;
    for (j, b) in was[second].iter().enumerate() {
        let label = &all[second][j].def.label;
        let same = rows.iter().position(|r| match b {
            Some(_) => r[0] == *b,
            None => r[0].is_none() && r[second].is_none() && r[first].map_or(false, |i| all[first][i].def.label == *label),
        });
        let at = same.unwrap_or_else(|| {
            // After what it follows in its own version, and after what the other version added there.
            let is = |r: &Row, l: &str| r[first].map_or(false, |i| all[first][i].def.label == l);
            let mut at = last.map_or(rows.first().map_or(0, |r| is(r, TOP) as usize), |n: usize| n + 1);
            while rows.get(at).map_or(false, |r| r[0].is_none() && !is(r, END)) {
                at += 1;
            }
            rows.insert(at, [*b, None, None]);
            at
        });
        rows[at][second] = Some(j);
        last = Some(at);
    }
    rows
}

/// The merged text, and the names of the parts with a conflict.
fn combine(base: &[u8], ours: &[u8], theirs: &[u8], whole: bool) -> Option<(Vec<u8>, Vec<String>)> {
    let all = [units(base, whole)?, units(ours, whole)?, units(theirs, whole)?];
    let (mut out, mut conflicts) = (vec![], vec![]);
    for row in rows(&all) {
        let part = |v: usize| row[v].map(|i| &all[v][i]);
        let text = |v: usize| part(v).map_or(&[][..], |u| &u.lines[..]);
        let (lines, conflict) = match (part(0), part(1), part(2)) {
            // Taken out by one, and left alone by the other.
            (Some(b), None, Some(u)) | (Some(b), Some(u), None) if b.lines == u.lines => continue,
            (_, Some(_), Some(_)) => by_line(text(0), text(1), text(2)),
            (None, Some(u), None) | (None, None, Some(u)) => (u.lines.clone(), false),
            _ => {
                // Taken out by one, and changed by the other: nothing of it is agreed.
                let mut l = vec![&b"<<<<<<< ours"[..]];
                l.extend(text(1));
                l.push(&b"======="[..]);
                l.extend(text(2));
                l.push(&b">>>>>>> theirs"[..]);
                (l, true)
            }
        };
        if conflict {
            conflicts.push(part(1).or(part(2)).unwrap().def.label.clone());
        }
        let gap = |v: usize| part(v).map(|u| u.gap);
        let gap = if gap(1).is_some() && (gap(1) != gap(0) || gap(2).is_none()) { gap(1) } else { gap(2) }.unwrap_or(0);
        out.extend(std::iter::repeat(b'\n').take(if out.is_empty() { 0 } else { gap }));
        for l in lines {
            out.extend(l);
            out.push(b'\n');
        }
    }
    Some((out, conflicts))
}

pub fn merge(base: &str, ours: &str, theirs: &str, out: Option<String>) {
    let read = |f: &str| std::fs::read(f).unwrap_or_else(|e| die(format!("cannot read `{}`: {}", f, e)));
    let (b, o, t) = (read(base), read(ours), read(theirs));
    let mut problems = vec![];
    let text = if o == t || t == b {
        o
    } else if o == b {
        t
    } else {
        let (text, conflicts) = combine(&b, &o, &t, false).unwrap_or_else(|| {
            eprintln!("note: a version does not parse, or has two definitions on one line, so this was merged by lines alone");
            combine(&b, &o, &t, true).unwrap()
        });
        problems.extend(conflicts.into_iter().map(|c| format!("conflict in {}", c)));
        if problems.is_empty() {
            for e in syntax::parse(&text, 0).err().into_iter().flatten() {
                problems.push(format!("the result does not parse: {}:{}: {}", e.pos.line, e.pos.col, e.msg));
            }
        }
        text
    };
    let done = match &out {
        Some(f) => std::fs::write(f, &text),
        None => std::io::stdout().write_all(&text),
    };
    if let Err(e) = done {
        die(format!("cannot write `{}`: {}", out.as_deref().unwrap_or("the result"), e));
    }
    problems.iter().for_each(|p| eprintln!("error: {}", p));
    if !problems.is_empty() {
        std::process::exit(1);
    }
}
