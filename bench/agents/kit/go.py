"""./go check|test|run NN [args...]   Records every version of a program that is tried."""
import hashlib, json, os, shutil, subprocess, sys, time
W = os.path.dirname(os.path.abspath(sys.argv[1])); K = os.path.dirname(os.path.abspath(__file__))
LANG = open(W + "/.lang").read().strip(); EXT = {"sotto": "sot", "python": "py", "typescript": "ts", "rust": "rs"}[LANG]
a = sys.argv[2:]
if len(a) < 2 or a[0] not in ("check", "test", "run") or not os.path.exists("%s/src/%s.%s" % (W, a[1], EXT)):
    sys.exit("usage: ./go check|test|run NN [args...]   (the program must be src/NN.%s)" % EXT)
what, n, args = a[0], a[1], a[2:]
src = "%s/src/%s.%s" % (W, n, EXT)
data = open(src, "rb").read(); h = hashlib.sha1(data).hexdigest()[:10]
os.makedirs(W + "/.log/" + n, exist_ok=True)
snap = "%s/.log/%s/%s.%s" % (W, n, h, EXT)
if not os.path.exists(snap): shutil.copy(src, snap)
env = dict(os.environ)
def cargo(sub):
    os.makedirs(W + "/rs", exist_ok=True)
    with open(W + "/rs/Cargo.toml", "w") as f:
        f.write('[package]\nname = "tasks"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\nserde = { version = "1", features = ["derive"] }\nserde_json = "1"\nhttp_client = { path = "%s/http" }\n' % K)
        for x in sorted(os.listdir(W + "/src")):
            if x.endswith(".rs"): f.write('[[bin]]\nname = "t%s"\npath = "../src/%s"\n' % (x[:-3], x))
    env["CARGO_TARGET_DIR"] = W + "/rs/target"
    return ["cargo", sub, "-q", "--offline", "--release", "--manifest-path", W + "/rs/Cargo.toml", "--bin", "t" + n]
if LANG == "sotto":
    cmd = [K + "/sotto", what, src] + args
elif LANG == "python":
    cmd = {"check": ["python3", "-m", "py_compile", src], "test": ["python3", "%s/src/%s_test.py" % (W, n)], "run": ["python3", src] + args}[what]
elif LANG == "typescript":
    cmd = {"check": ["node", K + "/ts/bin/tsc", "--noEmit", "--strict", "--target", "esnext", "--module", "nodenext", "--moduleResolution", "nodenext",
                     "--allowImportingTsExtensions", "--skipLibCheck", "--types", "node", "--typeRoots", K + "/types", src],
           "test": ["node", "--test", "%s/src/%s.test.ts" % (W, n)], "run": ["node", src] + args}[what]
else:
    cmd = cargo(what if what != "run" else "build")
t = time.time()
r = subprocess.run(cmd, env=env, **({"stdin": subprocess.DEVNULL} if what != "run" or LANG == "rust" else {}))
code = r.returncode
if LANG == "rust" and what == "run" and code == 0:
    code = subprocess.run([W + "/rs/target/release/t" + n] + args).returncode
with open(W + "/.log/log.jsonl", "a") as f:
    f.write(json.dumps({"t": t, "what": what, "task": n, "version": h, "code": code, "took": round(time.time() - t, 2)}) + "\n")
sys.exit(code if code >= 0 else 128 - code)
