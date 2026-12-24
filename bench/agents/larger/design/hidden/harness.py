"""Black-box test harness: fake API server, per-case sandbox, helpers."""

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = "sk-live-7f3a9c2e5b1d"
TIMEOUT = 10
DROP = "drop-connection"
CASES = []


class Fail(Exception):
    pass


def case(name, hi=6):
    """Register a case; it is valid from the level in its name up to hi."""
    lo = int(name[1:name.index("-")])

    def register(fn):
        CASES.append((name, lo, hi, fn))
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
    def __init__(self, level):
        self.level = level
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
                    except Exception as exc:  # a broken script must not hang the case
                        result = (599, {"error": "test script error: %r" % (exc,)})
                if result == DROP:
                    return
                status, payload = result
                if isinstance(payload, str):
                    data = payload.encode("utf-8")
                else:
                    data = json.dumps(payload).encode("utf-8")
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
        if req.method == "POST" and req.path == "/v1/batch":
            return 200, {"results": [
                {"id": o["id"], "status": 201, "remote_id": "r-" + o["id"]}
                for o in req.body["orders"]]}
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


class Result:
    def __init__(self, code, out, err):
        self.code = code
        self.out = out
        self.err = err
        self.lines = out.splitlines()


def ol(order_id, items=((1, 100),), cur="EUR", customer="acme", unit="unit_cents"):
    """One import line."""
    entries = []
    for index, (qty, price) in enumerate(items):
        entries.append({"sku": "S%d" % index, "qty": qty, unit: price})
    return json.dumps(
        {"id": order_id, "customer": customer, "currency": cur, "items": entries})


class Env:
    def __init__(self, level, command):
        self.level = level
        self.command = command
        self.dir = tempfile.mkdtemp(prefix="ordq-case-")
        self.api = FakeApi(level)
        self.outputs = []
        self.state_dir = "state"
        self.unit = "unit_minor" if level >= 2 else "unit_cents"
        self.total_name = "total_minor" if level >= 2 else "total_cents"

    def close(self):
        self.api.close()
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

    def total(self, data):
        return data[self.total_name]

    def seed(self, order_id, state="pending", items=((1, 100),), cur="EUR",
             attempts=0, remote_id="", reason="", fmt=None, receipt=None,
             customer="acme"):
        """Write a state file directly, in the format of this level (or fmt)."""
        if fmt is None:
            fmt = 2 if self.level >= 2 else 1
        unit = "unit_minor" if fmt == 2 else "unit_cents"
        entries = []
        total = 0
        for index, (qty, price) in enumerate(items):
            entries.append({"sku": "S%d" % index, "qty": qty, unit: price})
            total += qty * price
        data = {"id": order_id, "state": state, "customer": customer,
                "currency": cur, "items": entries, "attempts": attempts,
                "remote_id": remote_id, "reason": reason}
        if fmt == 2:
            data["v"] = 2
            data["total_minor"] = total
            if self.level >= 5 or receipt is not None:
                data["receipt"] = receipt or ""
        else:
            data["total_cents"] = total
        self.write(self.sp("orders", order_id + ".json"), json.dumps(data))
        seen = self.read(self.sp("seen.txt")) if self.exists(self.sp("seen.txt")) else ""
        self.write(self.sp("seen.txt"), seen + order_id + "\n")
        return data

    def journal(self):
        if not self.exists(self.sp("journal.log")):
            return []
        return self.read(self.sp("journal.log")).splitlines()

    def snapshot(self):
        """Every file under the sandbox with its content."""
        files = {}
        for folder, _, names in os.walk(self.dir):
            for name in names:
                full = os.path.join(folder, name)
                with open(full, "rb") as handle:
                    files[os.path.relpath(full, self.dir)] = handle.read()
        return files

    def leaks(self, secret):
        """Places (outputs or files) where the secret text appears."""
        found = []
        for index, text in enumerate(self.outputs):
            if secret in text:
                found.append("output %d" % index)
        for name, content in self.snapshot().items():
            if secret.encode("utf-8") in content:
                found.append(name)
        return found

    # --- request helpers -------------------------------------------------

    def body_total(self, body):
        return body[self.total_name]

    def idem(self, order_id, total):
        return sha("%s:%d" % (order_id, total))
