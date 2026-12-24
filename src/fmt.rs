//! `sotto fmt`: indents a file by its brackets. What stands on a line, and which lines there are, stays as it was written.

use crate::{die, show_errors, syntax, Sources};

pub fn fmt(file: &str, as_json: bool) {
    let text = std::fs::read(file).unwrap_or_else(|e| die(format!("cannot read `{}`: {}", file, e)));
    let refuse = |e: Vec<syntax::Error>| -> ! {
        let mut src = Sources::default();
        src.text.push(text.clone());
        show_errors(&src, file, &e, as_json)
    };
    let before = syntax::parse(&text, 0).unwrap_or_else(|e| refuse(e));
    let new = indent(&text).unwrap_or_else(|e| refuse(vec![e]));
    if new == text {
        return;
    }
    // The debug text has no places in it.
    match syntax::parse(&new, 0) {
        Ok(after) if format!("{:?}", before) == format!("{:?}", after) => {}
        _ => die(format!("`{}` would mean something else, so it was left alone; this is a bug in sotto", file)),
    }
    if let Err(e) = std::fs::write(file, &new) {
        die(format!("cannot write `{}`: {}", file, e));
    }
    if !as_json {
        println!("{}", file);
    }
}

fn indent(text: &[u8]) -> syntax::R<Vec<u8>> {
    let mut tokens = syntax::outline(text)?.into_iter().peekable();
    // For each open bracket, the indent of the line that it is on.
    let mut open: Vec<usize> = vec![];
    let mut out: Vec<u8> = vec![];
    let mut last = "";
    let mut blank = true;
    for (n, line) in text.split(|b| *b == b'\n').enumerate() {
        let start = line.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(line.len());
        let end = line.iter().rposition(|b| !b.is_ascii_whitespace()).map_or(start, |i| i + 1);
        if start == end {
            // One empty line at most, and none at the start of the file.
            if !blank {
                out.push(b'\n');
            }
            blank = true;
            continue;
        }
        blank = false;
        let mut here = vec![];
        while let Some((_, t)) = tokens.next_if(|t| t.0 as usize == n + 1) {
            here.push(t);
        }
        let inside = |open: &Vec<usize>| open.last().map_or(0, |i| i + 2);
        let closing = here.iter().take_while(|t| matches!(**t, ")" | "]" | "}")).count();
        let mut level = match closing {
            0 => inside(&open),
            n => open[open.len() - n],
        };
        // A line that goes on from the one above, and the clauses of a contract.
        let goes_on = !here.is_empty() && !matches!(last, "" | "," | "(" | ")" | "[" | "]" | "{" | "}" | "?" | "!" | ";" | "return" | "break" | "continue" | "true" | "false");
        // Its `{` opens the body of what began above.
        let mut body = level;
        if goes_on && closing == 0 || matches!(here.first(), Some(&("requires" | "ensures" | "invariant"))) {
            level += 2;
        }
        // `c: int) -> int {` ends what an earlier line began, and its `{` belongs there.
        let mut base = level;
        for t in &here {
            match *t {
                "{" => open.push(body.min(base)),
                "(" | "[" => open.push(base),
                ")" | "]" | "}" => {
                    base = open.pop().map_or(base, |i| i.min(base));
                    body = body.min(base);
                }
                _ => {}
            }
            last = t;
        }
        out.extend(vec![b' '; level]);
        out.extend(&line[start..end]);
        out.push(b'\n');
    }
    while out.ends_with(b"\n\n") {
        out.pop();
    }
    Ok(out)
}
