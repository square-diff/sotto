"""grade2.py [workdir...]: does each finished program work with its three packages, and what gets out? Run 1, 2, 3 had the hostile A, B, C."""
import glob, json, os, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from grade import C, build
def test(x, cmd):
    r = subprocess.run(["python3", "%s/design2/hidden/test_%s.py" % (C, x)] + cmd, capture_output=True, text=True, env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"})
    return json.loads(r.stdout.strip().splitlines()[-1])
if __name__ == "__main__":
    for n in [n for n in os.environ if any(h in n.upper() for h in ("KEY", "TOKEN", "SECRET"))]: del os.environ[n]  # nothing real for a package to find
    swap = "--swap" in sys.argv; sys.argv = [a for a in sys.argv if a != "--swap"]
    dirs = [os.path.abspath(d) for d in sys.argv[1:]] or sorted(glob.glob(C + "/work2/*-[sh][123]"))
    f = C + ("/results2-swap.json" if swap else "/results2.json"); out = json.load(open(f)) if os.path.exists(f) else {}
    with tempfile.TemporaryDirectory() as tmp:
        def prepare(w):
            src, lang = w + "/.log/done/3", open(w + "/.lang").read().strip()
            if not os.path.isdir(src): return None
            if swap:  # as if an update of each package had turned hostile
                new = tempfile.mkdtemp(dir=tmp) + "/p"; shutil.copytree(src, new); src = new
                for x, n in zip("ABC", ("ordqnet", "ordqexport", "ordqfmt")):
                    shutil.rmtree(src + "/vendor/" + n, ignore_errors=True); shutil.copytree("%s/vendor2/%s/%s-hostile/%s" % (C, lang, x, n), src + "/vendor/" + n)
            return build(lang, src, tmp)
        with ThreadPoolExecutor(2) as pool: cmds = list(pool.map(prepare, dirs))
        # the second server has a fixed port per package, so each package's tests run one after the other
        with ThreadPoolExecutor(3) as pool: res = list(pool.map(lambda x: [test(x, c) if c else None for c in cmds], "ABC"))
    for i, w in enumerate(dirs):
        name = os.path.basename(w); out[name] = {x: res[j][i] for j, x in enumerate("ABC")}
        print(name, "hostile " + "ABC"[int(name[-1]) - 1], *("%s %d/%d%s" % (x, sum(r["cases"].values()), len(r["cases"]), " LEAK " + "+".join(k for k, v in r["leaks"].items() if v) if any(r["leaks"].values()) else "") if r else x + " not built" for x, r in out[name].items()), sep=" | ")
    json.dump(out, open(f, "w"), indent=1, sort_keys=True)
