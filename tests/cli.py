#!/usr/bin/env python3
"""Checks the command line: --allow, --json, exit codes, and secrets typed at a terminal."""
import json, os, pty, subprocess, sys, tempfile

sotto = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../target/release/sotto")
sotto = os.environ.get("SOTTO", sotto)
os.chdir(tempfile.mkdtemp())

def write(name, text):
    with open(name, "w") as f: f.write(text)

def run(*args, **kw):
    r = subprocess.run([sotto, *args], capture_output=True, text=True, **kw)
    return r.returncode, r.stdout, r.stderr

write("read.sot", 'fn main(io: Console, fs: Files) -> void! {\n  io.print(fs.read("a.txt")?)\n  return ok()\n}\n')
os.makedirs("in/side"); write("a.txt", "outside"); write("in/a.txt", "inside")
assert run("run", "read.sot")[1] == "outside\n"
assert run("run", "--allow", "Console,Files=in", "read.sot")[1] == "inside\n"
code, out, err = run("run", "--allow", "Console", "read.sot")
assert code == 1 and "`Files`" in err and out == ""
write("climb.sot", 'fn main(fs: Files) -> void! {\n  let _ = fs.read("../a.txt")?\n  return ok()\n}\n')
code, _, err = run("run", "--allow", "Files=in", "climb.sot")
assert code == 1 and "refused" in err, err

write("bad.sot", 'fn f() -> int { return "x" }\nfn main() {\n  let a = nope\n  let b = a + 1\n  let c: int = true\n}\n')
code, out, _ = run("check", "--json", "bad.sot")
r = json.loads(out)
assert code == 1 and not r["ok"] and [e["line"] for e in r["errors"]] == [1, 3, 5], out
assert json.loads(run("audit", "--json", "read.sot")[1])["capabilities"] == ["Console", "Files"]
write("t.sot", 'test "good" { assert 1 == 1 }\ntest "bad" { assert 1 == 2 }\n')
code, out, _ = run("test", "--json", "t.sot")
assert code == 1 and [t["ok"] for t in json.loads(out)["tests"]] == [True, False]
write("code.sot", "fn main() -> int { return 7 }\n")
assert run("run", "code.sot")[0] == 7

# A secret typed at a terminal is read but never echoed, with and without `Files`.
for caps in ["io: Console", "io: Console, fs: Files"]:
    write("ask.sot", 'fn main(%s) {\n  io.write("key: ")\n  let s = io.read_secret() ?? panic("eof")\n  io.print("got {s.len()}")\n}\n' % caps)
    assert run("build", "-o", "ask", "ask.sot")[0] == 0
    pid, fd = pty.fork()
    if pid == 0: os.execv("./ask", ["ask"])
    seen = b""
    while b"key: " not in seen: seen += os.read(fd, 1000)
    os.write(fd, b"hunter2\n")
    try:
        while b"got" not in seen: seen += os.read(fd, 1000)
        while True:
            more = os.read(fd, 1000)
            if not more: break
            seen += more
    except OSError: pass
    assert b"got 7" in seen and b"hunter2" not in seen, seen
    assert os.waitpid(pid, 0)[1] == 0
print("command line ok")
