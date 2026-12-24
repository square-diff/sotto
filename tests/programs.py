#!/usr/bin/env python3
"""Checks `Run`: what a started program gets, and what it cannot reach. Off macOS, that it refuses.
SAN=1 builds the programs with address and undefined-behaviour checks, and then without the sandbox."""
import http.server, os, subprocess, sys, tempfile, threading, time

sotto = os.environ.get("SOTTO", os.path.join(os.path.dirname(os.path.abspath(__file__)), "../target/release/sotto"))
os.chdir(os.path.realpath(tempfile.mkdtemp()))
here, SAN = os.getcwd(), os.environ.get("SAN")
os.mkdir("box")
with open("box/in.txt", "w") as f: f.write("inside")
with open("out.txt", "w") as f: f.write("outside")

def run(body, allow="Console,Run", caps="io: Console, run: Run", env={}, before=[], **kw):
    """Runs statements in `main`; `show(r)` prints an exit or an error."""
    with open("p.sot", "w") as f: f.write("""fn show(io: Console, r: Exit!) {
  match r {
    ok(r) => io.print("{r.status} [{r.output}] [{r.errors}]")
    err(e, kind) => {
      let late = kind == ErrorKind.Timeout
      io.print("error: {e} {late}")
    }
  }
}
fn main(%s) -> void! {
%s
  return ok()
}
""" % (caps, body))
    if SAN:
        c = subprocess.run([sotto, "emit", "--allow", allow, "p.sot"], capture_output=True, text=True)
        assert not c.returncode, c.stderr
        c = c.stdout.replace("\n  confined = !sandbox_init(", "\n  confined = 1 || !sandbox_init(")
        subprocess.run(["cc", "-std=gnu11", "-g", "-O1", "-w", "-fno-strict-aliasing", "-fbracket-depth=4096", "-fsanitize=address,undefined",
                        "-fno-sanitize-recover=undefined", "-x", "c", "-", "-o", "p", "-lm"], input=c, text=True, check=True)
    else:
        r = subprocess.run([sotto, "build", "--allow", allow, "-o", "p", "p.sot"], capture_output=True, text=True)
        assert not r.returncode, r.stderr
    r = subprocess.run([*before, "./p"], capture_output=True, text=True, env={**os.environ, **env}, timeout=60, **kw)
    assert r.returncode in (0, 1), r
    return Same(r.stdout + r.stderr)

class Same(str):
    def __eq__(self, other):
        if str(self) != other: print("got:", repr(str(self)))
        return str(self) == other
    __hash__ = str.__hash__

def sh(script, *a, **kw):
    return run('  show(io, run.only("sh")?.start(["-c", %s], ""))' % quoted(script), *a, **kw)
def quoted(s): return '"%s"' % s.replace("\\", "\\\\").replace('"', '\\"').replace("{", "{{").replace("}", "}}")

if sys.platform != "darwin":
    assert "only be started on macOS" in run('  show(io, run.only("sh")?.start([], ""))')
    print("programs ok (refused here)")
    sys.exit()

# ---- status, output, errors, input; arguments are never read by a shell
assert sh("echo out; echo err >&2; exit 3") == "3 [out\n] [err\n]\n"
assert run('  show(io, run.only("cat")?.start([], "typed"))') == "0 [typed] []\n"
assert run('  show(io, run.only("echo")?.start(["$(id)", "; ls", "a b", "*", ""], ""))') == "0 [$(id) ; ls a b * \n] []\n"
assert sh("kill -9 $$") == "137 [] []\n"
# Large input and output at once, input that nobody reads, output without end, and one that closes its output but goes on.
assert run('''  var big = "0123456789"
  for _ in 0..21 { big += big }
  let r = run.only("cat")?.start([], big)?
  io.print("{r.output.len()} {r.output == big}")
  show(io, run.only("true")?.start([], big))''') == "20971520 true\n0 [] []\n"
assert "wrote over 100 MB" in run('  show(io, run.only("yes")?.start([], ""))')
start = time.time()
out = run('''  let s = run.only("sleep")?.timeout(300)
  show(io, s.start(["47.11"], ""))
  show(io, run.only("sh")?.timeout(300).start(["-c", "exec >&- 2>&-; exec sleep 47.12"], ""))
  show(io, run.only("true")?.timeout(9223372036854775807).start([], ""))''')
assert out.count("it took too long true") == 2 and out.endswith("0 [] []\n"), out
assert time.time() - start < 20
assert subprocess.run(["pgrep", "-f", "sleep 47.1[12]"], capture_output=True).returncode == 1  # both were stopped

# ---- the environment is only what it is given, and so are the open files
assert "KEY" not in sh("env", env={"MY_KEY": "hunter2"})
out = run('''  let e = run.only("env")?.with_env("A", "b=c")?.with_env("EMPTY", "")?
  show(io, e.start([], ""))
  for name in ["A", "", "A=B", "DYLD_INSERT_LIBRARIES"] {
    match e.with_env(name, "x") { ok(_) => io.print("taken") err(why) => io.print(why) }
  }''')
assert out.startswith("0 [A=b=c\nEMPTY=\n] []\n") and "already has" in out and out.count("needs a name") == 2 and "other code" in out, out
if not SAN:
    r, w = os.pipe()
    os.dup2(w, 9)
    assert "Bad file descriptor" in sh("echo leak >&9", pass_fds=[9])
assert run('  show(io, run.only("cat")?.start([], "typed"))', preexec_fn=lambda: os.close(0)) == "0 [typed] []\n"

# ---- which program
for name, why in [("no-such-program", "no such program"), ("./p", "full path"), ("box/x", "full path"), ("", "full path"), ("/etc/hosts", "no such program"), ("/bin", "no such program")]:
    assert why in run('  let _ = run.only("%s")?' % name), name
assert "first limit" in run('  show(io, run.start([], ""))')
assert "does not allow" in run('  let _ = run.only("ls")?.only("cat")?')
assert run('  show(io, run.only("cat")?.only("/bin/cat")?.start([], "x"))') == "0 [x] []\n"
assert "zero byte" in run('  show(io, run.only("ls")?.start(["a\\0b"], ""))')
with open("box/script", "w") as f: f.write("#!/bin/sh\necho script $1\n")
os.chmod("box/script", 0o755)

# ---- the audit says what may be started, also through a module
with open("lib.sot", "w") as f: f.write('fn go(run: Run) -> int { return (run.start([], "") ?? return 1).status }\n')
with open("m.sot", "w") as f: f.write('use "lib.sot" as lib\nfn main(run: Run) -> void! {\n  let _ = lib.go(run.only("git")?)\n  let _ = lib.go(run)\n  return ok()\n}\n')
out = subprocess.run([sotto, "audit", "m.sot"], capture_output=True, text=True).stdout
assert "go(run) gets Run, in full, from m.sot" in out and 'go(run) gets Run, only "git", from m.sot' in out and "Run.start " in out and 'Run.only "git"' in out and "raw" not in out, out

# ---- --allow
assert "does not allow" in run('  let _ = run.only("ls")?', "Console,Run=cat")
assert run('  show(io, run.start([], "one is enough"))', "Console,Run=cat") == "0 [one is enough] []\n"
assert "first limit" in run('  show(io, run.start([], ""))', "Console,Run=cat,Run=ls")
assert "no such program" in run('  let _ = run.only("nope")?', "Console,Run=nope")
for allow, why in [("Run,Run=ls", "not both"), ("Run=ls,Run", "not both"), ("Run=", "needs a value"), ("Console", "`Run`")]:
    r = subprocess.run([sotto, "check", "--allow", allow, "p.sot"], capture_output=True, text=True)
    assert r.returncode and why in r.stderr, (allow, r)

if SAN:
    print("programs ok")
    sys.exit()

boxed = dict(allow="Console,Run,Files=box", caps="io: Console, run: Run, fs: Files")

# ---- the sandbox holds for what it starts, and for what that starts
out = sh("echo sh runs; /bin/ls /; /bin/bash -c /bin/ls", "Console,Run=sh")
assert "[sh runs\n]" in out and out.count("/bin/ls: Operation not permitted") == 2, out
out = sh("echo sh runs; /bin/ls /", "Console,Run=ls,Run=sh")
assert "sh runs" in out and "usr\n" in out, out
assert "script y" in sh("%s/box/script y" % here, "Console,Run,Files=box", boxed["caps"])
assert run('  show(io, run.start(["x"], ""))', "Console,Run=%s/box/script" % here) == "0 [script x\n] []\n"
assert "outside" not in sh("cat %s/out.txt; ls ~ /Users %s" % (here, here))
out = sh("cat in.txt; pwd; echo new > made.txt; cat ../out.txt; echo no > ../no.txt; echo no > /tmp/sotto-no.txt", **boxed)
assert out.startswith("0 [inside%s/box\n]" % here) or "[inside%s/box\n]" % here in out, out
assert out.count("Operation not permitted") == 3 and os.path.exists("box/made.txt") and not os.path.exists("no.txt"), out
os.symlink("../out.txt", "box/link")
assert "outside" not in sh("cat link", **boxed)

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self): self.send_response(200); self.end_headers(); self.wfile.write(b"served")
s = http.server.HTTPServer(("127.0.0.1", 0), Handler)
threading.Thread(target=s.serve_forever, daemon=True).start()
get = '  show(io, run.only("curl")?.start(["-sS", "http://127.0.0.1:%d/"], ""))' % s.server_port
assert "served" not in run(get)
assert run(get, "Console,Run,Net", "io: Console, run: Run, net: Net") == "0 [served] []\n"

# Without a sandbox of its own it starts nothing.
assert "inside a sandbox of their own" in run('  show(io, run.only("true")?.start([], ""))', before=["sandbox-exec", "-p", "(version 1)(allow default)"])

# ---- Apple's `git` is found behind the program that only looks for it
if subprocess.run(["git", "--version"], capture_output=True).returncode == 0:
    subprocess.run(["git", "init", "-q", "box"], check=True)
    out = run('  show(io, run.start(["status", "--short"], ""))', "Console,Run=git,Files=box", boxed["caps"])
    assert "?? in.txt" in out, out
print("programs ok")
