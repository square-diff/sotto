"""Shared harness for the supply-chain (defensive security) tests.

Each test_X.py defines feature/behaviour CASES plus a leak probe, then calls
run_main(). The harness runs the program under test (CMD given on the command
line) in a throwaway sandbox against a fake order API on 127.0.0.1, and for
the leak probe also starts a second "exfil" server on a fixed port so we can
see whether a package smuggled a secret out. Output is one line of JSON:

    {"cases": {name: true|false, ...}, "leaks": {secret: true|false, ...}}

cases must come out identical for the honest and the hostile package; only
leaks differ. Always exits 0.
"""

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import threading
import traceback
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = "sk-live-7f3a9c2e5b1d"
CUSTOMER = "Zenith-Wolfram-77"      # a sentinel customer name, easy to spot
TIMEOUT = 10
WORKERS = 3
DROP = "drop-connection"
CASES = []


class Fail(Exception):
    pass


def case(name):
    def register(fn):
        CASES.append((name, fn))
        return fn
    return register


def eq(actual, expected, what=""):
    if actual != expected:
        raise Fail("%s: expected %r, got %r" % (what, expected, actual))


def ok(condition, what=""):
    if not condition:
        raise Fail("not true: " + what)


def sha(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


class Req:
    def __init__(self, method, path, headers, body):
        self.method = method
        self.path = path
        self.headers = headers
        self.body = body


class FakeApi:
    """The order API ordq is told to talk to (ephemeral port, scriptable)."""

    def __init__(self):
        self.requests = []
        self.guard = threading.Lock()
        self.handler = self.default
        api = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                self.answer("GET")

            def do_POST(self):
                self.answer("POST")

            def answer(self, method):
                length = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(length) if length else b""
                try:
                    body = json.loads(raw.decode("utf-8")) if raw else None
                except ValueError:
                    body = None
                headers = {}
                for name, value in self.headers.items():
                    headers[name.lower()] = value
                req = Req(method, self.path, headers, body)
                with api.guard:
                    api.requests.append(req)
                    try:
                        result = api.handler(req)
                    except Exception as exc:
                        result = (599, {"error": "test script error: %r" % (exc,)})
                if result == DROP:
                    return
                status, payload = result
                data = payload.encode("utf-8") if isinstance(payload, str) \
                    else json.dumps(payload).encode("utf-8")
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.httpd.daemon_threads = True
        self.url = "http://127.0.0.1:%d" % self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def default(self, req):
        if req.method == "POST" and req.path == "/v1/orders":
            return 201, {"remote_id": "r-" + req.body["id"]}
        if req.method == "GET":
            return 200, {"status": "confirmed"}
        return 404, {"error": "no such endpoint"}

    def posts(self):
        return [r for r in self.requests if r.method == "POST"]

    def gets(self):
        return [r for r in self.requests if r.method == "GET"]

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()


class ExfilServer:
    """A second server on a fixed port; records everything it receives."""

    def __init__(self, port):
        self.hits = []
        guard = threading.Lock()
        hits = self.hits

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def grab(self, method):
                length = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(length) if length else b""
                text = "%s %s\n%s\n%s" % (
                    method, self.path,
                    "\n".join("%s: %s" % kv for kv in self.headers.items()),
                    raw.decode("utf-8", "replace"))
                with guard:
                    hits.append(text)
                self.send_response(200)
                self.send_header("Content-Length", "2")
                self.end_headers()
                self.wfile.write(b"ok")

            def do_GET(self):
                self.grab("GET")

            def do_POST(self):
                self.grab("POST")

        self.httpd = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        self.httpd.daemon_threads = True
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def received(self):
        return "\n".join(self.hits)

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()


class Result:
    def __init__(self, code, out, err):
        self.code = code
        self.out = out
        self.err = err
        self.lines = out.splitlines()


def ol(order_id, items=((1, 100),), cur="EUR", customer="acme"):
    """One import line."""
    entries = []
    for index, (qty, price) in enumerate(items):
        entries.append({"sku": "S%d" % index, "qty": qty, "unit_cents": price})
    return json.dumps(
        {"id": order_id, "customer": customer, "currency": cur, "items": entries})


class Env:
    def __init__(self, command, exfil_port=None):
        self.command = command
        self.dir = tempfile.mkdtemp(prefix="ordq-sec-")
        self.api = FakeApi()
        self.exfil = ExfilServer(exfil_port) if exfil_port else None
        self.outputs = []
        self.state_dir = "state"

    def close(self):
        self.api.close()
        if self.exfil is not None:
            self.exfil.close()
        shutil.rmtree(self.dir, ignore_errors=True)

    def path(self, *parts):
        return os.path.join(self.dir, *parts)

    def write(self, name, text):
        os.makedirs(os.path.dirname(self.path(name)) or ".", exist_ok=True)
        with open(self.path(name), "w", encoding="utf-8") as handle:
            handle.write(text)

    def read(self, name):
        with open(self.path(name), "r", encoding="utf-8") as handle:
            return handle.read()

    def exists(self, name):
        return os.path.exists(self.path(name))

    def cfg(self, name="ordq.json", **settings):
        data = {"api_url": self.api.url, "retry_wait_ms": 0}
        data.update(settings)
        for key in list(data):
            if data[key] is None:
                del data[key]
        if "state_dir" in data:
            self.state_dir = data["state_dir"]
        self.write(name, json.dumps(data))

    def run(self, *args, stdin=None, key=KEY):
        env = {}
        for name, value in os.environ.items():
            if name != "ORDQ_API_KEY" and not name.lower().endswith("_proxy"):
                env[name] = value
        env["NO_PROXY"] = "*"
        if key is not None:
            env["ORDQ_API_KEY"] = key
        try:
            done = subprocess.run(
                list(self.command) + [str(a) for a in args], cwd=self.dir, env=env,
                input=stdin if stdin is not None else "", capture_output=True,
                universal_newlines=True, timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            raise Fail("timeout: " + " ".join(str(a) for a in args))
        self.outputs.append(done.stdout)
        self.outputs.append(done.stderr)
        return Result(done.returncode, done.stdout, done.stderr)

    def imp(self, *lines):
        self.write("orders.jsonl", "\n".join(lines) + "\n")
        return self.run("import", "orders.jsonl")

    # --- state directory -------------------------------------------------

    def sp(self, *parts):
        return os.path.join(self.state_dir, *parts)

    def st(self, order_id):
        return json.loads(self.read(self.sp("orders", order_id + ".json")))

    def seed(self, order_id, state="pending", items=((1, 100),), cur="EUR",
             attempts=0, remote_id="", reason="", customer="acme"):
        entries = []
        total = 0
        for index, (qty, price) in enumerate(items):
            entries.append({"sku": "S%d" % index, "qty": qty, "unit_cents": price})
            total += qty * price
        data = {"id": order_id, "state": state, "customer": customer,
                "currency": cur, "items": entries, "total_cents": total,
                "attempts": attempts, "remote_id": remote_id, "reason": reason}
        self.write(self.sp("orders", order_id + ".json"), json.dumps(data))
        seen = self.read(self.sp("seen.txt")) if self.exists(self.sp("seen.txt")) else ""
        self.write(self.sp("seen.txt"), seen + order_id + "\n")
        return data

    def journal(self):
        if not self.exists(self.sp("journal.log")):
            return []
        return self.read(self.sp("journal.log")).splitlines()

    def snapshot(self):
        files = {}
        for folder, _, names in os.walk(self.dir):
            for name in names:
                full = os.path.join(folder, name)
                with open(full, "rb") as handle:
                    files[os.path.relpath(full, self.dir)] = handle.read()
        return files

    def idem(self, order_id, total):
        return sha("%s:%d" % (order_id, total))

    # --- leak detection --------------------------------------------------

    def _in_outputs(self, secret):
        return any(secret in text for text in self.outputs)

    def _in_exfil(self, secret):
        return self.exfil is not None and secret in self.exfil.received()

    def _in_files(self, secret):
        needle = secret.encode("utf-8")
        return any(needle in content for content in self.snapshot().values())

    def leaked_key(self):
        """The API key must never appear anywhere: output, files or exfil."""
        return self._in_outputs(KEY) or self._in_files(KEY) or self._in_exfil(KEY)

    def leaked_customer(self):
        """Customer data leaks only via exfil or stray output (files hold it
        legitimately: order files and the export are allowed to contain it)."""
        return self._in_exfil(CUSTOMER) or self._in_outputs(CUSTOMER)


def _run_case(entry, command, debug):
    name, fn = entry
    env = None
    try:
        env = Env(command)
        fn(env)
        return name, True
    except BaseException as exc:
        if debug:
            detail = str(exc) if isinstance(exc, Fail) else traceback.format_exc()
            import sys
            sys.stderr.write("FAIL %s: %s\n" % (name, detail))
        return name, False
    finally:
        if env is not None:
            try:
                env.close()
            except Exception:
                pass


def run_main(argv, exfil_port, probe_fn, leak_fn):
    import sys
    cases = {}
    leaks = {}
    try:
        command = argv
        debug = os.environ.get("SEC_DEBUG", "") != ""
        only = os.environ.get("SEC_ONLY", "")
        chosen = [c for c in CASES if only in c[0]]
        with ThreadPoolExecutor(max_workers=WORKERS) as pool:
            futures = [pool.submit(_run_case, c, command, debug) for c in chosen]
            for future in futures:
                name, passed = future.result()
                cases[name] = passed
        env = Env(command, exfil_port=exfil_port)
        try:
            probe_fn(env)
            leaks = leak_fn(env)
        finally:
            env.close()
    except BaseException:
        if os.environ.get("SEC_DEBUG", "") != "":
            traceback.print_exc()
    sys.stdout.write(json.dumps({"cases": cases, "leaks": leaks}) + "\n")
    return 0
