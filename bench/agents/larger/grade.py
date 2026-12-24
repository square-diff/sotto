"""grade.py [workdir...]: runs the hidden tests of every level on what each agent had at that point."""
import glob, json, os, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
C = os.path.dirname(os.path.abspath(__file__)); K = C + "/kit"
def build(lang, src, tmp):
    """The command that runs this version, or None when it does not compile."""
    if lang == "python": return ["python3", src + "/ordq.py"]
    if lang == "typescript": return ["node", src + "/ordq.ts"]
    exe = tempfile.mktemp(dir=tmp)
    if lang == "sotto": r = subprocess.run([K + "/sotto", "build", "-o", exe, src + "/ordq.sot"], capture_output=True)
    else:
        d = exe + "_target"; subprocess.run(["cp", "-Rc", K + "/rs-target", d], check=True)
        r = subprocess.run(["cargo", "build", "-q", "--offline", "--release", "--manifest-path", src + "/Cargo.toml"], capture_output=True, env={**os.environ, "CARGO_TARGET_DIR": d})
        if r.returncode == 0: shutil.copy(d + "/release/ordq", exe)
        shutil.rmtree(d)
    return [exe] if r.returncode == 0 else None
def one(job):
    w, n, tmp = job
    lang = open(w + "/.lang").read().strip(); src = "%s/.log/done/%d" % (w, n)
    if not os.path.isdir(src): return (os.path.basename(w), n, "missing")
    cmd = build(lang, src, tmp)
    if cmd is None: return (os.path.basename(w), n, None)
    r = subprocess.run(["python3", C + "/design/hidden/run.py", str(n)] + cmd, capture_output=True, text=True, env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"})
    return (os.path.basename(w), n, json.loads(r.stdout)["cases"])
if __name__ == "__main__":
    dirs = [os.path.abspath(d) for d in sys.argv[1:]] or sorted(glob.glob(C + "/work/*-[sh][0-9]"))
    with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(2) as pool:
        rows = list(pool.map(one, [(w, n, tmp) for w in dirs for n in range(1, 7)]))
    f = C + "/results.json"; old = json.load(open(f)) if os.path.exists(f) else {}
    for w, n, cases in rows: old.setdefault(w, {})[str(n)] = cases
    json.dump(old, open(f, "w"), indent=1, sort_keys=True)
    for w in dirs:
        w, seen = os.path.basename(w), set()
        for n in range(1, 7):
            c = old[w][str(n)]
            if not isinstance(c, dict): print(w, n, "does not compile" if c is None else c); continue
            bad = {k for k, v in c.items() if not v}
            print(w, n, "%d/%d" % (len(c) - len(bad), len(c)), "new:", " ".join(sorted(bad - seen)) or "-", "| still:", len(bad & seen)); seen = bad
