#!/usr/bin/env python3
"""Checks `Net` against servers on this machine, some of them hostile. Needs no internet.
SAN=1 builds the programs with address and undefined-behaviour checks (macOS)."""
import gzip, http.server, os, ssl, subprocess, sys, tempfile, threading, time

sotto = os.environ.get("SOTTO", os.path.join(os.path.dirname(os.path.abspath(__file__)), "../target/release/sotto"))
os.chdir(tempfile.mkdtemp())
busy, lock = [0], threading.Lock()  # how many requests to /wait/ run, after each start and end
seen = []  # (port, method, path, headers, body)

class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def reply(self, status=200, body=b"", headers=()):
        self.send_response(status)
        for k, v in headers: self.send_header(k, v)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD": self.wfile.write(body)
    def do(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        seen.append((self.server.server_port, self.command, self.path, self.headers, body))
        path = self.path.split("?")[0]
        if path.startswith("/to/"): self.reply(302, b"moved", [("Location", self.path[4:])])
        elif path == "/304": self.reply(304, headers=[("Location", "/x")])
        elif path == "/loop": self.reply(302, headers=[("Location", "/loop")])
        elif path == "/twice": self.reply(200, b"x", [("X-A", "1"), ("x-a", "2"), ("X-Empty", "")])
        elif path == "/gzip": self.reply(200, gzip.compress(b"unpacked"), [("Content-Encoding", "gzip")])
        elif path == "/bomb": self.reply(200, bomb, [("Content-Encoding", "gzip")])
        elif path == "/zero": self.reply(200, b"a\0b\xff")
        elif path == "/slow": time.sleep(3)
        elif path.startswith("/wait/"):
            with lock: busy.append(busy[-1] + 1)
            time.sleep(0.2 if path != "/wait/0" else 0.5)
            with lock: busy.append(busy[-1] - 1)
            self.reply(200, path.encode())
        elif path == "/missing": self.reply(404, b"no such page")
        elif path == "/short":
            self.send_response(200); self.send_header("Content-Length", "100"); self.end_headers()
            self.wfile.write(b"only this"); self.close_connection = True
        else: self.reply(200, b"%s %s %s" % (self.command.encode(), self.path.encode(), body))
    do_GET = do_HEAD = do_POST = do_PUT = do_PATCH = do_DELETE = do_OPTIONS = do

bomb = gzip.compress(bytes(150 << 20), 1)
class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 64  # with the usual 5, ten connections at once are more than it takes
def serve(tls=None):
    s = Server(("127.0.0.1", 0), Handler)
    s.handle_error = lambda *a: None  # clients that hang up are part of the test
    if tls: s.socket = tls.wrap_socket(s.socket, server_side=True)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s.server_port
A, B = serve(), serve()
a, b = "http://127.0.0.1:%d" % A, "http://127.0.0.1:%d" % B

built = {}
def build(src, allow):
    exe = "./p%d" % len(built)
    with open("p.sot", "w") as f: f.write(src)
    if os.environ.get("SAN"):
        c = subprocess.run([sotto, "emit", *allow, "p.sot"], capture_output=True, text=True)
        assert not c.returncode, c.stderr
        c = c.stdout.replace("\n  confined = !sandbox_init(", "\n  confined = 1 || !sandbox_init(")
        subprocess.run(["cc", "-std=gnu11", "-g", "-O1", "-w", "-fno-strict-aliasing", "-fbracket-depth=4096", "-fsanitize=address,undefined",
                        "-fno-sanitize-recover=undefined", "-x", "c", "-", "-o", exe, "-lm"], input=c, text=True, check=True)
    else:
        r = subprocess.run([sotto, "build", *allow, "-o", exe, "p.sot"], capture_output=True, text=True)
        assert not r.returncode, r.stderr
    return exe

def run(body, *allow, caps="io: Console, net: Net, d: Declassify", env={}, args=[]):
    """Runs statements in `main`; each `show(r)` prints a response or an error."""
    seen.clear()
    src = """use "std/http" as http
fn show(io: Console, r: Response!) {
  match r {
    ok(r) => io.print("{r.status} {r.body}")
    err(e) => io.print("error: {e}")
  }
}
fn go(%s) -> void! {
%s
  return ok()
}
fn main(%s) {
  match go(%s) {
    ok => { }
    err(e) => io.print("error: {e}")
  }
}
""" % (caps, body, caps, ", ".join(c.split(":")[0] for c in caps.split(", ")))
    if (src, allow) not in built: built[src, allow] = build(src, allow)
    r = subprocess.run([built[src, allow], *args], capture_output=True, env={**os.environ, **env}, timeout=60)
    assert r.returncode in (0, 101), r
    return (r.stdout + r.stderr).decode("latin1")

def gets(url, *allow, **kw):
    allow = [x.replace("Console", "Console,Env") for x in allow]
    return run("  show(io, net.get(env.args()[0]))", *allow, caps="io: Console, net: Net, d: Declassify, env: Env", args=[url], **kw)

def refused(out, why):
    assert out.startswith("error: ") and why in out and not seen, (out, why, seen)

# ---- it works
assert gets(a + "/x?q=1") == "200 GET /x?q=1 \n"
h = seen[0][3]
assert h["User-Agent"] == "sotto" and not h["Content-Type"] and not h["Cookie"], h
out = run("""  show(io, net.send("POST", "%s/p", ["Content-Type": "application/json", "X-Empty": ""], "[1]"))
  for m in ["PUT", "PATCH", "DELETE", "OPTIONS"] { show(io, net.send(m, "%s/", [:], "b")) }
  show(io, net.send("HEAD", "%s/h", [:], ""))
  show(io, net.get("%s/?q={http.encode("a b&c")}"))""" % (a, a, a, a))
assert out == "200 POST /p [1]\n200 PUT / b\n200 PATCH / b\n200 DELETE / b\n200 OPTIONS / b\n200 \n200 GET /?q=a%20b%26c \n", out
assert seen[0][3]["Content-Type"] == "application/json" and seen[0][3]["X-Empty"] == "" and not seen[1][3]["Content-Type"]
assert gets(a + "/missing") == "404 no such page\n"
assert gets(a + "/gzip") == "200 unpacked\n"
assert gets(a + "/zero") == "200 a\0b\xff\n"
out = run('  let r = net.get("%s/twice")?\n  io.print("{r.headers["x-a"] ?? "?"}|{r.headers["x-empty"] ?? "?"}|{r.headers["X-A"] ?? "?"}")' % a)
assert out == "1, 2||?\n", out
out = run('  for i in 0..200 { let r = net.get("%s/n")?\n if r.status != 200 { io.print("bad") } }\n  io.print("done")' % a)
assert out == "done\n" and len(seen) == 200
# Proxy settings do not send local requests elsewhere.
assert gets(a + "/", env={"http_proxy": b, "ALL_PROXY": b}) == "200 GET / \n" and seen[0][0] == A

# ---- failures are errors
assert "error: GET" in gets("http://127.0.0.1:1/")
assert "error: GET" in gets(a + "/short")
# A shorter time limit holds, and a longer one after it does not undo it.
start = time.time()
out = run('  show(io, net.timeout(300).timeout(60000).get("%s/slow"))\n  show(io, net.timeout(60000).get("%s/x"))' % (a, a))
assert "error: GET" in out and out.endswith("200 GET /x \n") and time.time() - start < 60, out
# What each failure is.
kinds = run("""  for url in ["http://127.0.0.1:1/", "%s/slow", "%s/loop", "http://example.com/", "x"] {
    match net.timeout(300).get(url) {
      ok(_) => io.print("ok")
      err(_, kind) => {
        match kind {
          Unreachable => io.write("unreachable ")
          Timeout => io.write("timeout ")
          Denied => io.write("denied ")
          Invalid => io.write("invalid ")
          _ => io.write("other ")
        }
      }
    }
  }""" % (a, a))
assert kinds == "unreachable timeout other denied invalid ", kinds
# ---- several at once
many = """  var urls: [str] = []
  for i in 0..35 { urls.push("%s/wait/{i}") }
  for r in net.get_all(urls) { io.write((r?).body + " ") }"""
start = time.time()
out = run(many % a)
assert out == "".join("/wait/%d " % i for i in range(35)), out
assert max(busy) == 10 and time.time() - start < 6, (max(busy), time.time() - start)
# Each has its own answer, error, kind, redirects and limits, and none disturbs another.
out = run("""  let small = net.timeout(1500)
  for r in small.get_all(["%s/a", "%s/slow", "%s/to/%s/b", "http://127.0.0.1:1/", "%s/loop", "x", "http://example.com/", "%s/short", "%s/gzip", "%s/bomb", "%s/missing", "%s/to/http://example.com/"]) {
    match r {
      ok(r) => io.print("{r.status} {r.body}")
      err(why, kind) => {
        match kind {
          Timeout => io.print("timeout")
          Unreachable => io.print("unreachable")
          Denied => io.print("denied")
          Invalid => io.print("invalid")
          _ => io.print("other")
        }
      }
    }
  }
  io.print(str(net.get_all([]).len()))
  show(io, net.get("%s/after"))""" % (a, a, a, b, a, a, a, a, a, a, a))
assert out.split("\n")[:3] == ["200 GET /a ", "timeout", "200 GET /b "], out
assert out.split("\n")[3:] == ["unreachable", "other", "invalid", "denied", "other", "200 unpacked", "other", "404 no such page", "denied", "0", "200 GET /after ", ""], out
out = run("""  let api = net.only("%s")?.with_header("x-key", "k", d)?
  let sent = api.send_all([
    Request(method: "POST", url: "%s/1", headers: ["Content-Type": "text/plain", "X-Empty": ""], body: "one"),
    Request(method: "POST", url: "%s/2", headers: [:], body: "two"),
    Request(method: "GET", url: "%s/to/%s/x", headers: [:], body: ""),
    Request(method: "GET", url: "%s/3", headers: ["x-key": "mine"], body: ""),
    Request(method: "GET", url: "%s/4", headers: ["a": "b\\nc"], body: ""),
    Request(method: "LIST", url: "%s/5", headers: [:], body: ""),
    Request(method: "DELETE", url: "%s/6", headers: [:], body: "")
  ])
  for r in sent { show(io, r) }""" % (a, a, b, a, a, a, a, a, a))
lines = out.split("\n")
assert lines[0] == "200 POST /1 one" and "does not allow" in lines[1] and lines[2] == "302 moved" and "itself" in lines[3], out
assert "line breaks" in lines[4] and "method must be" in lines[5] and lines[6] == "200 DELETE /6 ", out
assert all(s[3]["X-Key"] == "k" and s[0] == A for s in seen) and len(seen) == 3, seen
assert [s[3]["Content-Type"] for s in seen if s[1] == "POST"] == ["text/plain"], seen
assert "error: GET" in run('  show(io, net.none().get("%s/x"))' % a) and not seen
assert "over 100 MB" in gets(a + "/bomb")
assert "error: GET" in gets(a + "/loop") and len(seen) == 11, seen
for url, why in [("", "full URL"), ("x", "full URL"), ("/x", "full URL"), ("https://", "full URL"), ("file:///etc/passwd", "full URL"),
                 ("file://localhost/etc/passwd", ""), ("ftp://127.0.0.1/", "only `https`"), ("gopher://127.0.0.1/", ""),
                 ("http://example.com/", "plain `http`"), ("http://127.0.0.1.example.com/", "plain `http`"),
                 ("http://localhost.example.com:80/", "plain `http`"), (a + "/a b", ""), (a + "/\r\nX: y", ""),
                 ("http://user:pw@127.0.0.1:%d/" % A, "user name"), ("http://user@127.0.0.1:%d/" % A, "user name")]:
    refused(gets(url), why)
assert gets(a + "/304") == "304 \n" and len(seen) == 1
refused(gets("http://[::1%%25lo0]:%d/" % A), "zone")
refused(run('  show(io, net.get("%s/" + byte(0) + "x"))' % a), "zero byte")
for m in ["get", "CONNECT", "TRACE", "GET / HTTP/1.1\\r\\nX: y", ""]:
    refused(run('  show(io, net.send("%s", "%s/", [:], ""))' % (m, a)), "method must be")
refused(run('  show(io, net.send("GET", "%s/", [:], "x"))' % a), "no body")
for h, why in [('"Host": "evil"', "set for you"), ('"content-LENGTH": "0"', "set for you"), ('"Transfer-Encoding": "chunked"', "set for you"),
               ('"Proxy-Authorization": "x"', "set for you"), ('"": "x"', "needs a name"), ('"a b": "x"', "only letters"),
               ('"a:b": "x"', "only letters"), ('"a\\r\\nb": "x"', "only letters"), ('"a": "x\\r\\ny: z"', "line breaks"),
               ('"a": "x\\ny"', "line breaks"), ('"a": "x\\0y"', "line breaks"),
               ('"a": " "', "only spaces"), ('"a": "\\t "', "only spaces")]:
    refused(run('  show(io, net.send("GET", "%s/", [%s], ""))' % (a, h)), why)

# ---- limits hold
for name, want in [(a, True), (a.upper().replace("HTTP", "http"), True), (b, False), ("http://127.0.0.1", False), ("http://localhost:%d" % A, False), ("127.0.0.1:%d" % A, False)]:
    out = gets(a + "/", "--allow", "Console,Declassify,Net=" + name)
    assert (out == "200 GET / \n") if want else ("does not allow" in out and not seen), (name, out)
assert gets(b + "/", "--allow", "Console,Declassify,Net=%s,Net=%s" % (a, b)) == "200 GET / \n"
for bad in ["http://127.0.0.1/page", "a b", "https://x?q", "x#y", "user@x", "ftp://x", "http://"]:
    out = gets(a + "/", "--allow", "Console,Declassify,Net=" + bad)
    assert out.startswith("trap: ") and not seen, (bad, out)
limited = '  let api = net.only("%s")?\n' % a
for url in [b + "/", "http://127.0.0.1:%d@127.0.0.1:%d/" % (A, B), "http://127.0.0.1:%d#@127.0.0.1:%d/" % (B, A), "http://127.0.0.1:%d\\@127.0.0.1:%d/" % (B, A),
            "http://127.0.0.1:%d?@127.0.0.1:%d/" % (B, A), "http://127.0.0.1.:%d/" % A, "https://127.0.0.1:%d/" % A]:
    refused(run(limited + '  show(io, api.get("%s"))' % url.replace("\\", "\\\\")), "")
refused(run(limited + '  let more = api.only("%s")?\n  show(io, more.get("%s/"))' % (b, b)), "does not allow")
refused(run(limited + '  let same = api.only("%s")?\n  show(io, same.get("%s/"))' % (a, b)), "does not allow")

# ---- redirects
assert gets(a + "/to//x") == "200 GET /x \n"
assert gets(a + "/to/" + b + "/x") == "200 GET /x \n"
out = run(limited + '  show(io, api.get("%s/to/%s/x"))' % (a, b))
assert "redirects to a host that this Net does not allow" in out and [s[0] for s in seen] == [A], out
for to in ["http://example.com/", "file:///etc/passwd", "ftp://127.0.0.1/", "http://u:p@127.0.0.1:%d/" % B]:
    out = gets(a + "/to/" + to)
    assert out.startswith("error: ") and len(seen) == 1, (to, out)
for m in ["GET", "HEAD"]:  # only `get` follows
    assert run('  show(io, net.send("%s", "%s/to/%s/x", ["Authorization": "k"], ""))' % (m, a, b)).startswith("302 ") and [s[0] for s in seen] == [A]
assert gets(a + "/a/../b/./c//d") == "200 GET /a/../b/./c//d \n"  # the path is sent as it is
assert run('  show(io, net.send("POST", "%s/to//x", [:], "b"))' % a) == "302 moved\n" and len(seen) == 1

# ---- keys
key = limited + '  let k: secret str = "hunter2"\n'
out = run(key + '  let mine = api.with_header("Authorization", "Bearer {k}", d)?\n  show(io, mine.get("%s/k"))\n  show(io, mine.get("%s/to//again"))\n  show(io, api.get("%s/none"))' % (a, a, a))
assert [s[3]["Authorization"] for s in seen] == ["Bearer hunter2"] * 3 + [None] and "hunter2" not in out, (out, seen)
out = run(key + '  let mine = api.with_header("x-key", k, d)?.with_header("x-key-2", k, d)?\n  show(io, mine.get("%s/to/%s/x"))' % (a, b))
assert "does not allow" in out and [s[0] for s in seen] == [A] and seen[0][3]["X-Key"] == seen[0][3]["X-Key-2"] == "hunter2" and "hunter2" not in out
refused(run(key + '  let mine = api.with_header("x-key", k, d)?\n  show(io, mine.send("GET", "%s/", ["X-KEY": "other"], ""))' % a), "itself")
refused(run(key + '  let mine = api.with_header("x-key", k, d)?.with_header("X-Key", k, d)?\n  show(io, mine.get("%s/"))' % a), "already")
refused(run(key + '  let mine = net.with_header("x-key", k, d)?\n  show(io, mine.get("%s/"))' % a), "limit the Net to one host")
refused(run(key + '  let mine = net.only("http://example.com")?.with_header("x-key", k, d)?\n  show(io, mine.get("http://example.com/"))'), "needs `https`")
refused(run(key + '  let mine = api.with_header("host", k, d)?\n  show(io, mine.get("%s/"))' % a), "set for you")
out = run(key + '  let mine = api.with_header("x-key", k + "\\r\\nx: y", d)?\n  show(io, mine.get("%s/"))' % a)
refused(out, "line breaks"); assert "hunter2" not in out
two = ["--allow", "Console,Declassify,Net=%s,Net=%s" % (a, b)]
refused(run('  let mine = net.with_header("x-key", "k", d)?\n  show(io, mine.get("%s/"))' % a, *two), "limit the Net to one host")

# ---- a certificate that nobody vouches for
subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "key.pem", "-out", "cert.pem", "-days", "1", "-subj", "/CN=localhost"],
               check=True, capture_output=True)
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); tls.load_cert_chain("cert.pem", "key.pem")
refused(gets("https://localhost:%d/" % serve(tls)), "certificate")

assert gets("https://localhost:%d/" % serve(tls), env={"https_proxy": a}).startswith("error: ") and not seen  # not through the proxy

# ---- `raw` is for the built-in module, whatever a file is called
os.mkdir("std")
for name in ["std/http.sot", "std/http"]:
    with open(name, "w") as f: f.write('fn main(net: Net) -> void! {\n  let _ = net.raw("GET", "%s", ["a"], "")?\n  return ok()\n}\n' % a)
    r = subprocess.run([sotto, "check", name], capture_output=True, text=True)
    assert r.returncode == 1 and "no method `raw`" in r.stderr, r

# ---- together with a confined `Files`
os.mkdir("box")
out = run('  let r = net.get("%s/f")?\n  fs.write("got.txt", r.body)?\n  io.print(fs.read("got.txt")?)\n  let _ = fs.read("../p.sot")?' % a,
          "--allow", "Console,Files=box,Net=" + a, caps="io: Console, fs: Files, net: Net")
assert out.startswith("GET /f \nerror: ") and "refused" in out, out
print("network ok")
