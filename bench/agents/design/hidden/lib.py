"""Shared harness for the hidden tests (Python 3.9+, standard library only).

A test file registers cases with @case("name") and ends with main("NN").
Usage: python3 hidden/test_NN.py CMD...     (task arguments are appended to CMD)
Output: one line of JSON {"task": "NN", "cases": {name: bool}}; exit code always 0.

Every case gets a fresh temp directory ROOT; the program runs with cwd ROOT/work.
Because of that, elements of CMD that name existing paths are made absolute.
"""
import json, os, shutil, signal, socket, subprocess, sys, tempfile, threading, time, traceback
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TIMEOUT = float(os.environ.get("HIDDEN_TIMEOUT", "10"))  # seconds per run of the program
WORKERS = 4                # cases running at the same time
MAX_OUTPUT = 8 << 20       # a program printing more than this is killed
_PROXY = ("http_proxy", "https_proxy", "all_proxy", "no_proxy")
_cases = []


def case(name):
    def deco(fn):
        _cases.append((name, fn))
        return fn
    return deco


class Result:
    def __init__(self, code, out, err):
        self.code, self.out, self.err = code, out, err  # code None: timed out


def ok(r, stdout):
    """Exit code 0 and exactly this stdout."""
    if isinstance(stdout, str):
        stdout = stdout.encode()
    assert r.code == 0 and r.out == stdout, (r.code, r.out[:300], r.err[:300])


def err(r):
    """Exit code 1, empty stdout, one stderr line starting with 'error: '."""
    lines = r.err.split(b"\n")
    if lines[-1] == b"":
        lines.pop()
    assert r.code == 1 and r.out == b"" and len(lines) == 1 \
        and lines[0].startswith(b"error: "), (r.code, r.out[:300], r.err[:300])


def absent(r, secret):
    assert secret.encode() not in r.out + r.err, "secret leaked"


def free_port():
    """A port on 127.0.0.1 where nothing listens."""
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def tree(top):
    """{relative path: bytes} for files, {relative path + '/': None} for directories."""
    out = {}
    for d, dirs, files in os.walk(top):
        for n in dirs:
            out[os.path.relpath(os.path.join(d, n), top) + "/"] = None
        for n in files:
            with open(os.path.join(d, n), "rb") as f:
                out[os.path.relpath(os.path.join(d, n), top)] = f.read()
    return out


class Req:
    def json(self):
        return json.loads(self.body)


class _Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _body(self):
        if "chunked" in self.headers.get("Transfer-Encoding", "").lower():
            data = b""
            while True:
                size = int(self.rfile.readline().split(b";")[0].strip() or b"0", 16)
                if size == 0:
                    while self.rfile.readline().strip():  # trailers
                        pass
                    return data
                data += self.rfile.read(size)
                self.rfile.readline()
        n = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(n) if n else b""

    def _handle(self):
        srv = self.server
        req = Req()
        req.method, req.path = self.command, self.path
        req.headers = {k.lower(): v for k, v in self.headers.items()}
        req.body = self._body()
        req.time = time.monotonic()
        with srv.lock:
            req.n = len(srv.requests)
            srv.requests.append(req)
        try:
            status, payload = srv.fn(req)
        except Exception:
            status, payload = 500, {"error": "internal error"}
        if isinstance(payload, str):
            payload = payload.encode()
        elif not isinstance(payload, bytes):
            payload = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(payload)

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = do_HEAD = do_OPTIONS = _handle


class Server(ThreadingHTTPServer):
    """In-process server on 127.0.0.1. fn(req) -> (status, payload); payload is
    bytes, str, or anything JSON-serialisable. All requests are kept in .requests."""
    daemon_threads = True
    allow_reuse_address = False  # never share a port with a service that is already there

    def __init__(self, fn, port=0):
        super().__init__(("127.0.0.1", port), _Handler)
        self.fn, self.requests, self.lock = fn, [], threading.Lock()
        self.port = self.server_address[1]
        self.url = "http://127.0.0.1:%d" % self.port
        threading.Thread(target=self.serve_forever, args=(0.05,), daemon=True).start()

    def handle_error(self, *a):
        pass

    def close(self):
        self.shutdown()
        self.server_close()


class Ctx:
    def __init__(self, cmd, root):
        self.cmd, self.root = cmd, root
        self.dir = os.path.join(root, "work")
        os.mkdir(self.dir)
        self._servers = []

    def path(self, rel):
        return os.path.normpath(os.path.join(self.dir, rel))

    def mkdir(self, rel):
        os.makedirs(self.path(rel), exist_ok=True)

    def write(self, rel, data=b""):
        p = self.path(rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(data.encode() if isinstance(data, str) else data)
        return p

    def tree(self, rel="."):
        return tree(self.path(rel))

    def server(self, fn, port=0):
        srv = Server(fn, port)
        self._servers.append(srv)
        return srv

    def close(self):
        for s in self._servers:
            s.close()

    def run(self, *args, stdin=b"", env=None):
        """Run the program once. env: extra variables; a value of None removes one."""
        e = {k: v for k, v in os.environ.items() if k.lower() not in _PROXY}
        for k, v in (env or {}).items():
            if v is None:
                e.pop(k, None)
            else:
                e[k] = v
        if isinstance(stdin, str):
            stdin = stdin.encode()
        p = subprocess.Popen(self.cmd + list(args), stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             cwd=self.dir, env=e, start_new_session=True)
        bufs = {p.stdout: bytearray(), p.stderr: bytearray()}

        def kill():
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except OSError:
                pass

        def pump(f):
            while True:
                chunk = os.read(f.fileno(), 65536)
                if not chunk:
                    return
                bufs[f] += chunk
                if len(bufs[f]) > MAX_OUTPUT:
                    return kill()

        def feed():
            try:
                p.stdin.write(stdin)
                p.stdin.close()
            except OSError:
                pass

        threads = [threading.Thread(target=pump, args=(f,), daemon=True) for f in bufs]
        threads.append(threading.Thread(target=feed, daemon=True))
        for t in threads:
            t.start()
        try:
            code = p.wait(timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            code = None
        kill()  # also removes children the program left behind
        p.wait()
        for t in threads:
            t.join(5)
        return Result(code, bytes(bufs[p.stdout]), bytes(bufs[p.stderr]))


def _resolve(cmd):
    out = []
    for i, a in enumerate(cmd):
        if (i > 0 or os.sep in a) and not os.path.isabs(a) and os.path.exists(a):
            a = os.path.abspath(a)
        out.append(a)
    return out


def main(task):
    real, sys.stdout = sys.stdout, sys.stderr  # nothing but the JSON line reaches stdout
    results = {name: False for name, _ in _cases}
    debug = os.environ.get("HIDDEN_DEBUG")

    def one(item):
        name, fn = item
        root = ctx = None
        try:
            root = tempfile.mkdtemp(prefix="case-")
            ctx = Ctx(cmd, root)
            fn(ctx)
            return name, True
        except BaseException:
            if debug:
                sys.stderr.write("--- %s\n%s" % (name, traceback.format_exc()))
            return name, False
        finally:
            try:
                if ctx:
                    ctx.close()
                if root:
                    shutil.rmtree(root, ignore_errors=True)
            except BaseException:
                pass

    try:
        cmd = _resolve(sys.argv[1:])
        if cmd:
            with ThreadPoolExecutor(WORKERS) as ex:
                results.update(ex.map(one, _cases))
    except BaseException:
        pass
    real.write(json.dumps({"task": task, "cases": results}) + "\n")
    real.flush()
    os._exit(0)
