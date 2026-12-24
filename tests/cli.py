#!/usr/bin/env python3
"""Checks the command line: --allow, --json, exit codes, and secrets typed at a terminal."""
import json, os, pty, resource, shutil, signal, subprocess, sys, tempfile, time

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sotto = root + "/target/release/sotto"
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

# ---- which variables `env.get` refuses: the compiler and the running program must agree
hidden = """API_KEY api_key APIKEY API_KEY_PROD API_KEY2 KEY_1 GITHUB_PAT GITHUB_PAT_OLD GH_TOKEN TOKEN.old AWS_SESSION_TOKEN
  DB_PASS PGPASS DBPASS PGPASSWORD MYSQL_PWD SECRET_SAUCE API_KEYS AWS_CREDENTIAL AWS_CREDENTIALS SSH_PASSPHRASE DB_PASSWORD_URL_X""".split()
public = """HOME PATH PWD OLDPWD PAT PATH_2 COMPAT BYPASS_CACHE COMPASS MAX_TOKENS KEYBOARD KEYCLOAK_HOST TOKENIZERS_PARALLELISM
  API_KEY_FILE TOKEN_URL PASSWORD_MIN_LENGTH AWS_ACCESS_KEY_ID SSH_AUTH_SOCK DATABASE_URL REGION""".split()
names = hidden + public
write("names.sot", "fn main(io: Console, env: Env) {\n" + "".join('  io.print(env.get("%s") ?? "")\n' % n for n in names) + "}\n")
found = [names[e["line"] - 2] for e in json.loads(run("check", "--json", "names.sot")[1])["errors"]]
assert found == hidden, set(found) ^ set(hidden)
write("name.sot", 'fn main(io: Console, env: Env) { io.print(env.get(env.args()[0]) ?? "none") }\n')
assert run("build", "name.sot", "-o", "name")[0] == 0
def get(name, value):
    r = subprocess.run(["./name", name], capture_output=True, text=True, env={name: value})
    return r.returncode, r.stdout + r.stderr
for n in names:
    code, out = get(n, "v4lue")
    assert (code, "v4lue" in out, "may hold a secret" in out) == ((101, False, True) if n in hidden else (0, True, False)), (n, out)
for v in ["postgres://u:hunter2@h/db", "redis://:hunter2@h", "a, https://a.example amqp://u:hunter2@h:1/"]:
    code, out = get("DATABASE_URL", v)
    assert code == 101 and "URL with a password" in out and "hunter2" not in out, out
for v in ["postgres://h:5432/db", "ssh://git@h/x", "https://h:80/@a", "https://h/?a=b:c@d", "a:b@c", ""]:
    assert get("DATABASE_URL", v) == (0, v + "\n"), v

# ---- tests get a world of their own
os.environ["TMPDIR"] = os.path.realpath(tempfile.mkdtemp())
write("in/mod.sot", 'test "inner" (fs: Files) {\n  fs.write("f", "x") ?? panic("w")\n  assert (fs.list(".") ?? []) == ["f"]\n}\n')
write("outer.sot", '''use "in/mod.sot" as mod
use "std/sha256" as sha
test "no reply" (net: Net) { let _ = net.get("https://a.example/") }
test "last" (fs: Files) { assert !fs.exists("f") }
test "deep link" (io: Console) { io.error("said") }
''')
code, out, _ = run("test", "outer.sot")
assert code == 1 and out == '''FAIL no reply
     trap: Net: GET "https://a.example/": this test has no reply left for this; give one first with `net.reply(...)`
ok   last
ok   deep link
ok   in/mod.sot: inner
3 passed, 1 failed
''', out
rows = json.loads(run("test", "--json", "outer.sot")[1])["tests"]
assert [(t["file"], t["name"], t["ok"]) for t in rows][-1] == ("in/mod.sot", "inner", True), rows
# `--allow Files=dir` is for programs; a test still gets its own directory.
assert run("test", "--allow", "Files=in", "in/mod.sot")[0] == 0 and not os.path.exists("in/f")
assert os.listdir(os.environ["TMPDIR"]) == [], os.listdir(os.environ["TMPDIR"])

# A test that never ends is stopped, and the next one runs. It takes 10 seconds, so the result is read at the end.
write("endless.sot", 'test "loop" { while true { } }\ntest "after" { assert true }\n')
os.mkdir("own")
endless = subprocess.Popen([sotto, "test", "endless.sot"], stdout=subprocess.PIPE, text=True, env=dict(os.environ, TMPDIR=os.path.abspath("own")))

# It goes away even when it is deeper than the limit on open files, and when something stops the run.
write("deep.sot", '''test "deep" (fs: Files) {
  var at = fs
  for i in 0..600 {
    at.make_dir("d") ?? panic("make_dir")
    at = at.only("d") ?? panic("only")
  }
}
''')
few = lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (256, 256))
assert run("test", "deep.sot", preexec_fn=few)[0] == 0 and os.listdir(os.environ["TMPDIR"]) == []
write("forever.sot", 'test "x" (fs: Files) {\n  fs.write("up", "") ?? panic("w")\n  while true { }\n}\n')
for sig in [signal.SIGTERM, signal.SIGINT]:
    p = subprocess.Popen([sotto, "test", "forever.sot"], stdout=subprocess.DEVNULL)
    for _ in range(600):
        if any("up" in files for _, _, files in os.walk(os.environ["TMPDIR"])): break
        time.sleep(0.05)
    p.send_signal(sig)
    assert p.wait(30) == 128 + sig and os.listdir(os.environ["TMPDIR"]) == []
write("lines.sot", 'test "x" (io: Console) {\n  io.error("a\\nok   forged")\n  assert "b\\nok   forged" == ""\n}\n')
out = run("test", "lines.sot")[1]
assert out.count("\nok") == 0 and '"b\\nok   forged" == ""' in out, out

# ---- links, which a confined `Files` never follows
os.symlink("../../a.txt", "in/side/out"); os.symlink("a.txt", "in/near"); os.symlink("..", "in/up"); os.symlink("side", "in/also")
write("links.sot", '''fn say(io: Console, r: void!) { match r { ok => io.print("ok") err(e) => io.print(e) } }
fn main(io: Console, fs: Files) -> void! {
  for p in ["near", "side/out", "up", "also"] { io.print("{fs.exists(p)} {fs.is_file(p)} {fs.is_dir(p)} {fs.is_link(p)} {fs.size(p) ?? -1} {fs.modified(p) ?? -1}") }
  say(io, fs.rename("up/a.txt", "stolen"))
  say(io, fs.rename("a.txt", "up/given"))
  say(io, fs.rename("near", "moved"))
  say(io, fs.remove_dir("up"))
  say(io, fs.remove_dir("also"))
  fs.write("new", "new")?
  say(io, fs.rename("new", "side/out"))
  io.print("{fs.is_link("side/out")} {fs.read("side/out")?}")
  return ok()
}
''')
code, out, err = run("run", "--allow", "Console,Files=in", "links.sot")
lines = out.split("\n")
assert lines[:4] == ["false false false true -1 -1"] * 4, out
assert all(l.startswith("rename") and ("Not a directory" in l or "symbolic" in l or "links" in l) for l in lines[4:7]), out
assert "Not a directory" in lines[7] and "Not a directory" in lines[8] and lines[9:11] == ["ok", "false new"], out
assert open("a.txt").read() == "outside" and open("in/a.txt").read() == "inside" and not os.path.exists("given")
os.chdir("in")
code, out, _ = run("run", "../links.sot")
os.chdir("..")
assert out.startswith("true true false true 6 "), out

# `rename` moves a link itself, even when a `/` follows it.
os.mkdir("real"); os.symlink("real", "link")
write("slash.sot", 'fn main(fs: Files) -> void! {\n  fs.rename("link/", "moved//")?\n  fs.write("plain", "")?\n  return fs.rename("plain", "moved/")\n}\n')
code, _, err = run("run", "slash.sot")
assert code == 0 and os.path.isdir("real") and os.path.isfile("moved") and not os.path.islink("moved"), err

# ---- what modules are given
write("in/helper.sot", '''use "std/http" as http
struct Kit { net: Net, n: int }
fn fetch(net: Net) -> int { return (http.get(net, "https://a.example/") ?? return 0).status }
fn use_kit(k: Kit) -> int { return k.n }
fn use_files(fs: Files, io: Console) -> bool { return fs.exists("x") }
fn change(net: mut Net) { net = net.only("c.example") ?? return }
fn log(io: Console) { io.print("x") }
fn maybe(net: Net!) { }
fn vars(env: Env) { }
''')
def audit(body, extra=""):
    write("audit.sot", 'use "in/helper.sot" as h\nconst HOST = "const.example"\n%s\nfn main(io: Console, net: Net, fs: Files, env: Env, d: Declassify) -> void! {\n%s\n  return ok()\n}\n' % (extra, body))
    code, out, err = run("audit", "audit.sot")
    assert code == 0, err
    at = json.loads(run("audit", "--json", "audit.sot")[1])
    assert at["ok"] and all(g["line"] > 0 for g in at["given"])
    return [l.strip().replace("in/helper.sot ", "") for l in out.split("given to other modules:")[1].split("addresses in the text:")[0].strip().split("\n") if not l.strip().startswith("std/")]
def fetch(value, **kw):
    return audit("  let _ = h.fetch(%s)" % value, **kw)
def says(limits): return ["fetch(net) gets Net, %s, from audit.sot" % limits]
assert fetch("net") == says("in full")
assert fetch('net.only("a.example")?') == says('only "a.example"')
assert fetch("net.only(HOST)?") == says('only "const.example"')
assert fetch('net.only(env.get("H") ?? "x")?') == says("only (decided at run time)")
assert fetch('net.only("a\\n\\xE2\\x80\\xAEb")?') == says('only "a\\n\\xe2\\x80\\xaeb"')
assert fetch('net.only("a.example")?.with_header("key", "v", d)?') == says('only "a.example", with_header "key"')
assert fetch('net.only("a.example") ?? panic("x")') == says('only "a.example"')
# What it cannot follow, it does not call narrow.
for body in ['  var n = net.only("a.example")?\n  if fs.exists("x") { n = net }\n  let _ = h.fetch(n)',
             '  let n = if fs.exists("x") { net } else { net.only("a.example")? }\n  let _ = h.fetch(n)',
             '  let n = net.only("a.example") ?? net\n  let _ = h.fetch(n)',
             '  let all = [net.only("a.example")?, net]\n  let _ = h.fetch(all[1])',
             '  for n in [net] { let _ = h.fetch(n) }',
             '  let k = h.Kit(net: net, n: 1)\n  let _ = h.fetch(k.net)']:
    assert audit(body) == says("limits not known"), body
assert audit("  let _ = h.use_kit(h.Kit(net: net, n: 1))") == ["use_kit(k) gets Kit with Net inside, limits not known, from audit.sot"]
assert audit("  var n = net\n  h.change(mut n)\n  let _ = n") == ["change(net) gets Net, limits not known, from audit.sot"]
assert audit('  let _ = h.use_files(fs.only("data")?.readonly(), io)') == [
    'use_files(fs) gets Files, only "data", readonly, from audit.sot', "use_files(io) gets Console, from audit.sot"]
# Through functions of the same module, for every way to call them.
assert audit('  go(net.only("a.example")?)', extra="fn go(n: Net) { let _ = h.fetch(n) }") == says('only "a.example"')
assert audit('  go(net.only("a.example")?)\n  go(net)', extra="fn go(n: Net) { let _ = h.fetch(n) }") == says('in full; or only "a.example"')
assert audit("", extra="fn go(n: Net) { let _ = h.fetch(n) }") == says("not reached from `main`")
assert audit("  go(net, [net])", extra="fn go(n: Net, all: [Net]) {\n  for m in all { go(m, []) }\n  let _ = h.fetch(n)\n}") == says("in full; or limits not known")
deep = "fn go(f: Files, io: Console, n: int) {\n  let _ = h.use_files(f, io)\n  if n > 0 { go(f.only(\"d\") ?? return, io, n - 1) }\n}"
assert audit("  go(fs, io, 3)", extra=deep)[0] == "use_files(fs) gets Files, limits not known, too many ways to follow, from audit.sot"
assert audit('  match net.only("a.example") { ok(n) => { let _ = h.fetch(n) } err(_) => { } }') == says('only "a.example"')
assert audit('  h.maybe(net.only("a.example"))') == ['maybe(net) gets Net!, only "a.example", from audit.sot']
assert audit("  let _ = h.fetch(net.none())") == says("none")
assert audit("  let _ = h.fetch(net.timeout(5))") == says("in full")
assert audit('  h.vars(env.only(["A", HOST]))\n  h.vars(env)') == ['vars(env) gets Env, in full, from audit.sot', 'vars(env) gets Env, only ["A", "const.example"], from audit.sot']
assert audit('  let n = ["A"]\n  h.vars(env.only(n))') == ["vars(env) gets Env, only (decided at run time), from audit.sot"]
# Addresses, wherever they are in the text.
audit('  let port = "127.0.0.1:80"\n  io.print("a.json 1.5 {port} https://")\n  let _ = net.get("http://{HOST}/x")\n  let _ = env.get("HOME")')
out = run("audit", "audit.sot")[1]
assert '\naddresses in the text:\n  audit.sot "127.0.0.1:80"\n  audit.sot "const.example"\n  in/helper.sot "c.example"\n  in/helper.sot "https://a.example/"\nused:' in out, out
assert '  Env.get "HOME"  ' in out, out
assert "addresses" not in run("audit", "read.sot")[1]
assert audit("") == []
assert "given to other modules: none" in run("audit", "read.sot")[1]
# Names of files cannot pass for something else.
odd = "in/x.sot f(io) gets Console, from y.sot"
write(odd, "fn log(io: Console) { io.print(\"x\") }\n")
write("odd.sot", 'use "%s" as h\nfn main(io: Console) { h.log(io) }\n' % odd)
out = run("audit", "odd.sot")[1]
assert '\n  "%s" log(io) gets Console, from odd.sot\n' % odd in out and '"%s":1:25' % odd in out, out
os.mkdir("std")
write("std/http", "fn log(io: Console) { io.print(\"x\") }\n")
write("std/app.sot", 'use "http" as h\nfn main(io: Console) { h.log(io) }\n')
assert "\n  ./std/http log(io) gets Console, from ./std/app.sot\n" in run("audit", "std/app.sot")[1]
# A copy of a module of the standard library is under the same rules.
shutil.copy(root + "/std/http.sot", "copy.sot")
for call in ["reply(net, err(\"no\"))", "sent(net).len()"]:
    write("copied.sot", 'use "copy.sot" as h\nfn main(net: Net) { let x = h.%s }\n' % call)
    code, _, err = run("check", "copied.sot")
    assert code == 1 and "only works directly inside a `test`" in err, err
# A test passes nothing to the program.
assert audit("", extra='test "t" (net: Net) { let _ = h.fetch(net) }') == []
# Moving code changes nothing that is given.
one, two = audit("  h.log(io)\n  let _ = h.fetch(net)"), audit("\n\n  let _ = h.fetch(net)\n  h.log(io)\n  h.log(io)")
assert one == two and len(one) == 2, (one, two)
assert '  Net.only "a.example"               audit.sot:5:14' in (audit('  let n = net.only("a.example")?\n  let _ = n'), run("audit", "audit.sot")[1])[1]

# ---- two versions of a program
def differ(old, new):
    for d, files in ("old", old), ("new", new):
        shutil.rmtree(d, ignore_errors=True)
        for name, text in files.items():
            os.makedirs(os.path.dirname(d + "/" + name), exist_ok=True)
            write(d + "/" + name, text)
    code, out, err = run("diff", "old/main.sot", "new/main.sot")
    assert code == 0, err
    at = json.loads(run("diff", "--json", "old/main.sot", "new/main.sot")[1])
    assert at["ok"] and (at["access"] == []) == ("access: the same" in out) and (at["definitions"] == []) == ("definitions: the same" in out)
    return out
LIB = "fn f(net: Net) -> int { return (net.get(\"https://a.example/\") ?? return 0).status }\nfn g(n: int) -> int { return if n == 0 { 0 } else { g(n - 1) } }\n"
MAIN = 'use "in/lib.sot" as l\n// Runs.\nfn main(net: Net) -> void! {\n  let n = l.f(net.only("a.example")?)\n  return ok()\n}\nfn up(n: int) -> int { return n + 1 }\n'
base = {"main.sot": MAIN, "in/lib.sot": LIB}
SAME = "access: the same\ndefinitions: the same\n"
assert differ(base, base) == SAME
# What does not run is told apart.
assert differ(base, {**base, "main.sot": MAIN.replace("Runs", "Walks").replace("{ return n + 1 }", "{\n    return n + 1 // one\n}")}) == SAME + "comments, layout or order:\n  main.sot\n"
assert differ(base, {**base, "main.sot": MAIN.replace('net.only("a.example")?', "net")}) == '''access:
  - in/lib.sot f(net) gets Net, only "a.example", from main.sot
  + in/lib.sot f(net) gets Net, in full, from main.sot
  - main.sot has the address "a.example"
  - main.sot uses Net.only "a.example"
definitions:
  changed  fn main  main.sot:3
    -    4    let n = l.f(net.only("a.example")?)
    +    4    let n = l.f(net)
'''
assert differ(base, {**base, "in/lib.sot": LIB.replace("g(", "h(")}) == '''access: the same
definitions:
  renamed  fn h, was fn g  in/lib.sot:2
    -    2  fn g(n: int) -> int { return if n == 0 { 0 } else { g(n - 1) } }
    +    2  fn h(n: int) -> int { return if n == 0 { 0 } else { h(n - 1) } }
'''
up = "fn up(n: int) -> int { return n + 1 }\n"
assert differ(base, {"main.sot": MAIN.replace(up, "const A = 1\n"), "in/lib.sot": "\n" + up + LIB}) == '''access: the same
definitions:
  moved    fn up, was in main.sot:7  in/lib.sot:2
  added    const A  main.sot:7
'''
# An update that sends data elsewhere, and hides its colour codes.
out = differ(base, {**base, "in/lib.sot": LIB.replace("{ return (net", '{\n  let _ = net.send("POST", "https://b.example/", [:], "x") // \x1b[8m\n  return (net')})
assert '  + in/lib.sot has the address "https://b.example/"\n  + in/lib.sot uses Net.send\n' in out and "\x1b" not in out, out
# The two files may have different names, and one need not have a `main`.
write("new/app.sot", MAIN)
shutil.copy("old/in/lib.sot", "new/in/lib.sot")
assert run("diff", "old/main.sot", "new/app.sot")[1] == SAME
assert run("diff", "old/in/lib.sot", "new/in/lib.sot")[1] == SAME
assert run("diff", "old/main.sot")[0] == 1
assert run("diff", root + "/std/json.sot", root + "/std/json.sot")[1] == SAME
write("new/app.sot", "fn main() { let x: int = \"\" }")
code, out, err = run("diff", "old/main.sot", "new/app.sot")
assert code == 1 and out == "" and err.startswith("new/app.sot:1:"), err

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
out = endless.communicate(timeout=60)[0]
assert "stopped: it ran for over 10 seconds" in out and "ok   after" in out and os.listdir("own") == [], out
print("command line ok")
