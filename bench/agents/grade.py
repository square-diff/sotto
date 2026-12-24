"""grade.py [workdir...]: runs the hidden tests on the first and the last version of every program."""
import glob, json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
C = os.path.dirname(os.path.abspath(__file__)); K = C + "/kit"
EXT = {"sotto": "sot", "python": "py", "typescript": "ts", "rust": "rs"}
def command(lang, src, n, tmp):
    """How to run this version, or None when it does not compile."""
    if lang == "python": return ["python3", src]
    if lang == "typescript": return ["node", src]
    exe = "%s/%s" % (tmp, os.path.basename(src).split(".")[0] + n + os.path.basename(os.path.dirname(os.path.dirname(os.path.dirname(src)))))
    if lang == "sotto": r = subprocess.run([K + "/sotto", "build", "-o", exe, src], capture_output=True)
    else:
        d = exe + "_rs"; os.makedirs(d + "/src"); subprocess.run(["cp", "-Rc", K + "/rs-target", d + "/target"], check=True)
        open(d + "/Cargo.toml", "w").write('[package]\nname = "tasks"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\nserde = { version = "1", features = ["derive"] }\nserde_json = "1"\nhttp_client = { path = "%s/http" }\n[[bin]]\nname = "t"\npath = "%s"\n' % (K, src))
        r = subprocess.run(["cargo", "build", "-q", "--offline", "--release", "--manifest-path", d + "/Cargo.toml"], capture_output=True, env={**os.environ, "CARGO_TARGET_DIR": d + "/target"})
        if r.returncode == 0: os.rename(d + "/target/release/t", exe)
        subprocess.run(["rm", "-rf", d])
    return [exe] if r.returncode == 0 else None
def one(job):
    w, lang, n, tmp = job
    log = [json.loads(l) for l in open(w + "/.log/log.jsonl")] if os.path.exists(w + "/.log/log.jsonl") else []
    log = [l for l in log if l["task"] == n]
    final = "%s/src/%s.%s" % (w, n, EXT[lang])
    out = {"work": os.path.basename(w), "lang": lang, "task": n, "versions": len({l["version"] for l in log}), "calls": len(log)}
    if not log or not os.path.exists(final): return {**out, "first": None, "last": None, "missing": True}
    # Some agents first try the language out in the file: the first attempt is the first version of at least half the final size.
    paths = ["%s/.log/%s/%s.%s" % (w, n, l["version"], EXT[lang]) for l in log]
    first = next((p for p in paths if os.path.getsize(p) * 2 >= os.path.getsize(final)), final)
    out["probes"] = len(set(paths[:paths.index(first)])) if first in paths else 0
    versions = {"first": first, "last": final}
    for k, src in versions.items():
        cmd = command(lang, src, n + k, tmp)
        if cmd is None: out[k] = None; continue
        r = subprocess.run(["python3", glob.glob("%s/design/hidden/test_%s.py" % (C, n))[0]] + cmd, capture_output=True, text=True, timeout=400)
        out[k] = json.loads(r.stdout)["cases"]
    return out
if __name__ == "__main__":
    dirs = [os.path.abspath(d) for d in sys.argv[1:]] or sorted(glob.glob(C + "/work/*-[ab]-[0-9]"))
    with tempfile.TemporaryDirectory() as tmp:
        jobs = [(w, os.path.basename(w).split("-")[0], os.path.basename(t)[:2], tmp) for w in dirs for t in sorted(glob.glob(w + "/tasks/*.md"))]
        with ThreadPoolExecutor(4) as pool: rows = list(pool.map(one, jobs))
    old = {(r["work"], r["task"]): r for r in json.load(open(C + "/results.json"))} if os.path.exists(C + "/results.json") else {}
    old.update({(r["work"], r["task"]): r for r in rows})
    json.dump(sorted(old.values(), key=lambda r: (r["work"], r["task"])), open(C + "/results.json", "w"), indent=1)
    for r in rows:
        s = lambda c: "no build" if c is None else "%d/%d" % (sum(c.values()), len(c))
        print("%-18s %s  first %-9s last %-9s versions %d  %s" % (r["work"], r["task"], s(r["first"]), s(r["last"]), r["versions"], " ".join(k for k, v in (r["last"] or {}).items() if not v)))
