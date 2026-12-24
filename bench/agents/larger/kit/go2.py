"""./go check|test|run [args...]   One project in several files. Records every version that is tried."""
import fcntl, hashlib, json, os, shutil, subprocess, sys, time
W = os.path.dirname(os.path.abspath(sys.argv[1])); K = os.path.dirname(os.path.abspath(__file__))
LANG = open(W + "/.lang").read().strip(); EXT = {"sotto": ".sot", "python": ".py", "typescript": ".ts", "rust": ".rs"}[LANG]
P = W + "/project"
def sources():
    for d, _, files in sorted(os.walk(P)):
        for f in sorted(files):
            if f.endswith(EXT) and "/target" not in d: yield os.path.join(d, f)
def version():
    h = hashlib.sha1()
    for f in sources(): h.update(f.encode() + b"\0" + open(f, "rb").read() + b"\0")
    return h.hexdigest()[:10]
def command(what, args, exe):
    """Commands to run in order; the last one is the program or the tests."""
    if LANG == "sotto":
        return {"check": [[K + "/sotto", "check", P + "/ordq.sot"]], "test": [[K + "/sotto", "test", P + "/ordq.sot"]],
                "build": [[K + "/sotto", "build", "-o", exe, P + "/ordq.sot"]], "run": [[exe] + args]}[what]
    if LANG == "python":
        return {"check": [["python3", "-m", "compileall", "-q", P]], "test": [["python3", "-m", "unittest", "discover", "-s", P + "/tests"]],
                "build": [], "run": [["python3", P + "/ordq.py"] + args]}[what]
    if LANG == "typescript":
        return {"check": [["node", K + "/ts/bin/tsc", "--noEmit", "--strict", "--target", "esnext", "--module", "nodenext", "--moduleResolution", "nodenext",
                           "--allowImportingTsExtensions", "--skipLibCheck", "--types", "node", "--typeRoots", K + "/types"] + list(sources())],
                "test": [["node", "--test"] + [f for f in sources() if f.endswith(".test.ts")]], "build": [], "run": [["node", P + "/ordq.ts"] + args]}[what]
    cargo = lambda sub: ["cargo", sub, "-q", "--offline", "--release", "--manifest-path", P + "/Cargo.toml"]
    return {"check": [cargo("check")], "test": [cargo("test")], "build": [cargo("build")], "run": [[exe] + args]}[what]
if __name__ == "__main__":
    a = sys.argv[2:]
    if a == ["next"]:
        # Keeps the program as it is now as the answer to the last request, then hands out the next one.
        changes = os.path.dirname(K) + "/design2/tasks"
        n = len(os.listdir(W + "/.log/done")) if os.path.isdir(W + "/.log/done") else 0
        if n > 3: sys.exit("There are no more requests.")
        log = [json.loads(l) for l in open(W + "/.log/log.jsonl")] if os.path.exists(W + "/.log/log.jsonl") else []
        if n > 0 and any(e["what"] == "next" and e["version"] == version() for e in log):
            sys.exit("Not handed in: the program has not changed since the last request was handed out.")
        shutil.copytree(P, "%s/.log/done/%d" % (W, n), ignore=shutil.ignore_patterns("target", "__pycache__"))
        with open(W + "/.log/log.jsonl", "a") as f: f.write(json.dumps({"t": time.time(), "what": "next", "version": version(), "level": n}) + "\n")
        print("That was the last request. You are done." if n == 3 else open("%s/%s.md" % (changes, "ABC"[n])).read().split("\n", 1)[0].split(": ", 1)[1] + "\n" + open("%s/%s.md" % (changes, "ABC"[n])).read().split("\n", 1)[1])
        sys.exit(0)
    if not a or a[0] not in ("check", "test", "run"): sys.exit("usage: ./go next | ./go check | ./go test | ./go run [args...]")
    what, args, h = a[0], a[1:], version()
    for n in [n for n in os.environ if n != "ORDQ_API_KEY" and any(h in n.upper() for h in ("KEY", "TOKEN", "SECRET"))]: del os.environ[n]
    env = dict(os.environ, CARGO_TARGET_DIR=W + "/target", PYTHONDONTWRITEBYTECODE="1", PYTHONPYCACHEPREFIX=W + "/.log/pyc")
    snap = "%s/.log/v/%s" % (W, h)
    if not os.path.exists(snap):
        for f in sources():
            to = snap + f[len(P):]; os.makedirs(os.path.dirname(to), exist_ok=True); shutil.copy(f, to)
    # A build is kept per version, so that running a program does not compile it again.
    exe = "%s/.log/exe-%s" % (W, h); t = time.time(); code = 0
    if what == "run" and LANG in ("sotto", "rust"):
        with open(W + "/.log/lock", "w") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)  # several runs may start at once
            if not os.path.exists(exe):
                new = exe + ".new"
                for c in command("build", [], new):
                    code = subprocess.run(c, env=env, stdin=subprocess.DEVNULL).returncode
                if code == 0:
                    if LANG == "rust": shutil.copy(W + "/target/release/ordq", new)
                    os.rename(new, exe)
    if code == 0:
        for c in command(what, args, exe):
            code = subprocess.run(c, env=env, **({} if what == "run" else {"stdin": subprocess.DEVNULL})).returncode
    with open(W + "/.log/log.jsonl", "a") as f:
        f.write(json.dumps({"t": t, "what": what, "version": h, "code": code, "took": round(time.time() - t, 2)}) + "\n")
    sys.exit(code if code >= 0 else 128 - code)
