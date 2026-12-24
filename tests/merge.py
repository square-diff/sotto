#!/usr/bin/env python3
"""Tests `sotto merge`: by hand, against random changes whose result is known, and as git uses it. `merge.py [first seed] [count]`."""
import os, random, shutil, subprocess, sys, tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sotto = root + "/target/release/sotto"
tmp = tempfile.mkdtemp()
os.chdir(tmp)
def write(name, text):
    with open(name, "w") as f: f.write(text)
def merge(base, ours, theirs, at="m"):
    names = [at + x for x in (".base", ".ours", ".theirs")]
    for n, t in zip(names, (base, ours, theirs)): write(n, t)
    r = subprocess.run([sotto, "merge", *names, "-o", at + ".out"], capture_output=True, text=True)
    assert r.returncode in (0, 1), r
    with open(at + ".out") as f: return r.returncode, f.read(), r.stderr

# ---- by hand
A = "fn a(x: int) -> int {\n  let y = x + 1\n  let z = y * 2\n  let w = z - 3\n  return w\n}\n"
B = "// Doubles.\nfn b(n: int) -> int { return n * 2 }\n"
C = "fn c() { }\n"
D = "fn d() { let _ = a(1) }\n"
top = "// About this file.\n\n"
base = top + A + "\n" + B
def both(ours, theirs, want, why=""):
    """Whoever is ours, the same comes out. `want` may be one text for each direction."""
    want = want if isinstance(want, tuple) else (want, want)
    for one, two, w in (ours, theirs, want[0]), (theirs, ours, want[1]):
        code, out, err = merge(base, one, two)
        assert out == w and code == bool(why) and why in err, (code, out, w, err)
both(base, base, base)
both(base, base.replace("+ 1", "+ 5"), base.replace("+ 1", "+ 5"))
# New ones at the same place, where git sees a conflict.
both(base + "\n" + C, base + "\n" + D, (base + "\n" + C + "\n" + D, base + "\n" + D + "\n" + C))
both(base + "\n" + C, base + "\n" + C, base + "\n" + C)
both(top + C + "\n" + A + "\n" + B, base.replace("(x: int)", "(x: int, k: int)"), top + C + "\n" + A.replace("(x: int)", "(x: int, k: int)") + "\n" + B)
# Distant lines of one definition, and lines that touch.
both(base.replace("+ 1", "+ 5"), base.replace("- 3", "- 5"), base.replace("+ 1", "+ 5").replace("- 3", "- 5"))
mark = "<<<<<<< ours\n%s=======\n%s>>>>>>> theirs\n"
x, y = "  let y = x + 5\n", "  let y = x + 6\n"
both(base.replace("+ 1", "+ 5"), base.replace("+ 1", "+ 6"), (base.replace("  let y = x + 1\n", mark % (x, y)), base.replace("  let y = x + 1\n", mark % (y, x))), "conflict in fn a")
# One renames or moves what the other changes.
both(base.replace("fn a(", "fn next("), base.replace("- 3", "- 5"), base.replace("fn a(", "fn next(").replace("- 3", "- 5"))
both(top + B + "\n" + A, base.replace("- 3", "- 5"), top + B + "\n" + A.replace("- 3", "- 5"))
# One takes out what the other leaves alone, or changes.
both(top + A, base.replace("- 3", "- 5"), top + A.replace("- 3", "- 5"))
new = B.replace("n * 2", "n + n")
both(top + A, top + A + "\n" + new, (top + A + "\n" + mark % ("", new), top + A + "\n" + mark % (new, "")), "conflict in fn b")
# Comments belong to what follows them.
both(base.replace("Doubles", "Twice"), base.replace("- 3", "- 5"), base.replace("Doubles", "Twice").replace("- 3", "- 5"))
both(base.replace("About this", "About the"), top + C + "\n" + base[len(top):], base.replace("About this", "About the").replace("\n" + A, "\n" + C + "\n" + A))
both(base + "\n// The end.\n", base + "\n" + C, base + "\n" + C + "\n// The end.\n")
# What does not parse is merged by lines, and a merge that breaks the text says so.
code, out, err = merge("fn a( {\n1\n2\n3\n", "fn a( {\n0\n2\n3\n", "fn a( {\n1\n2\n4\n")
assert code == 1 and out == "fn a( {\n0\n2\n4\n" and "by lines alone" in err and "does not parse" in err, (code, out, err)
code, out, err = merge("const A = 1; const B = 2\n\nconst C = 3\n", "const A = 5; const B = 2\n\nconst C = 3\n", "const A = 1; const B = 2\n\nconst C = 4\n")
assert code == 0 and out == "const A = 5; const B = 2\n\nconst C = 4\n", (code, out, err)
r = subprocess.run([sotto, "merge", "m.base", "m.ours"], capture_output=True, text=True)
assert r.returncode == 1 and "needs three files" in r.stderr
r = subprocess.run([sotto, "merge", "m.base", "m.ours", "m.theirs"], capture_output=True, text=True)
assert r.returncode == 0 and r.stdout == out

# ---- as git uses it, set up as in docs/spec.md
def git(*args, ok=True):
    r = subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *args], capture_output=True, text=True, cwd="repo",
                       env={**os.environ, "PATH": os.path.dirname(sotto) + ":" + os.environ["PATH"], "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1"})
    assert (r.returncode == 0) == ok, (args, r)
    return r.stdout + r.stderr
with open(root + "/docs/spec.md") as f: setup = f.read().split("### Merge\n")[1].split("```\n")[1]
os.mkdir("repo")
git("init", "-q", "-b", "main")
r = subprocess.run(["sh", "-ec", setup], cwd="repo", capture_output=True, text=True)
assert r.returncode == 0, r
MAIN = "fn main(io: Console) { io.print(str(size(2))) }\n"
def commit(text, branch=None):
    if branch: git("checkout", "-q", "-b", branch, "main")
    write("repo/main.sot", text)
    git("add", "-A"); git("commit", "-q", "-m", "x")
def merged(one, two, ok=True):
    """Merges two changes to MAIN, each made on a branch."""
    git("checkout", "-q", "-f", "main")
    for b in "one", "two": git("branch", "-q", "-D", b, ok=git("branch", "--list", b) != "")
    commit(one, "one"); commit(two, "two")
    out = git("merge", "--no-edit", "one", ok=ok)
    with open("repo/main.sot") as f: text = f.read()
    return text, out
SIZE = "fn size(n: int) -> int { return n }\n"
commit(MAIN + "\n" + SIZE)
text, _ = merged(MAIN + "\n" + SIZE + "\nfn one() { }\n", MAIN + "\n" + SIZE + "\nfn two() { }\n")
assert text == MAIN + "\n" + SIZE + "\nfn two() { }\n\nfn one() { }\n", text
# Both sides are right and touch different places, but not together. The hook stops that.
text, out = merged(MAIN.replace("size(2)", "size(2, 3)") + "\n" + SIZE.replace("n: int", "n: int, k: int").replace("return n", "return n * k"),
                   MAIN + "\n" + SIZE + "\nfn two() -> int { return size(1) }\n", ok=False)
assert "main.sot:5:" in out and "error" in out and "size(2, 3)" in text and "fn two" in text, (out, text)
git("merge", "--abort")
text, out = merged(MAIN + "\n" + SIZE.replace("return n", "return 1"), MAIN + "\n" + SIZE.replace("return n", "return 2"), ok=False)
assert "conflict in fn size" in out and "<<<<<<< ours\n" + SIZE.replace("return n", "return 2") + "=======\n" in text, (out, text)

# ---- random changes. A program is a list of [name, comment or "", lines of the body]
def shown(p): return "\n".join("%sfn %s() {\n%s}\n" % (c, n, "".join("  io(%d)\n" % l for l in b)) for n, c, b in p)
def change(r, p, mine, tag):
    """Changes only the definitions in `mine`, adds others, and may move some. Returns what it did to each."""
    p, did = [[n, c, list(b)] for n, c, b in p], {}
    for d in [d for d in p if d[0] in mine]:
        k = r.choice(["body", "body", "body", "comment", "rename", "remove", "none"])
        if k == "body":
            for _ in range(r.randint(1, 3)):
                at = r.randrange(len(d[2]) + 1)
                d[2][at:at + r.randrange(3)] = [r.randrange(1000, 9999) for _ in range(r.randrange(3))]
        if k == "comment": d[1] = "// %s %d\n" % (tag, r.randrange(99))
        name = d[0]
        if k == "rename": d[0] += "_" + tag
        if k == "remove": p.remove(d)
        did[name] = None if k == "remove" else d
    new = [["%s%d" % (tag, i), "", [r.randrange(1000, 9999) for _ in range(r.randint(1, 4))]] for i in range(r.randrange(3))]
    for d in new: p.insert(r.randrange(len(p) + 1), d)
    if len(p) > 1 and r.random() < .2: p.insert(r.randrange(len(p)), p.pop(r.randrange(len(p))))
    return p, did, new
def attempt(seed):
    r = random.Random(seed)
    p = [["f%d" % i, r.choice(["", "// about %d\n" % i]), [r.randrange(100 * i, 100 * i + 100) for _ in range(r.randint(1, 8))]] for i in range(r.randint(1, 7))]
    mine = {d[0] for d in p if r.random() < .5}
    ours, did, new = change(r, p, mine, "ours")
    theirs, did2, new2 = change(r, p, {d[0] for d in p} - mine, "theirs")
    # They touch different definitions, so nothing can be in conflict, and the result is known up to its order.
    did.update(did2)
    want = sorted(shown([d]) for d in list(did.values()) + new + new2 if d)
    code, out, err = merge(shown(p), shown(ours), shown(theirs), "s%d" % seed)
    parts, now = [], ""
    for l in out.splitlines(True):
        now += l if l.strip() else ""
        if l == "}\n": parts.append(now); now = ""
    git = subprocess.run(["git", "merge-file", "-p", *("s%d.%s" % (seed, x) for x in ("ours", "base", "theirs"))], capture_output=True).returncode
    ok = code == 0 and sorted(parts) == want and not now
    if not ok: print("seed", seed, code, err, out, sep="\n")
    # Within one definition it must agree with git, except that git may join two conflicts that are close.
    lines = [r.randrange(9) for _ in range(r.randint(0, 9))]
    def edit():
        b = list(lines)
        for _ in range(r.randint(1, 2)):
            at = r.randrange(len(b) + 1)
            b[at:at + r.randrange(3)] = [r.randrange(9) for _ in range(r.randrange(3))]
        return b
    three = [shown([["f", "", b]]) for b in (lines, edit(), edit())]
    code, out, err = merge(*three, "t%d" % seed)
    g = subprocess.run(["git", "merge-file", "-p", *("t%d.%s" % (seed, x) for x in ("ours", "base", "theirs"))], capture_output=True, text=True)
    inner = "same" if (code, out) == (0, g.stdout) and g.returncode == 0 else "conflict" if code and g.returncode else "only git" if code == 0 and g.returncode else "only sotto" if code and g.returncode == 0 else "DIFFERENT"
    return ok, git != 0, inner
first, count = [int(a) for a in sys.argv[1:]] + [0, 300][len(sys.argv) - 1:]
with ThreadPoolExecutor(8) as pool: done = list(pool.map(attempt, range(first, first + count)))
print("changes to different definitions: %d of %d right; git had a conflict in %d" % (sum(d[0] for d in done), count, sum(d[1] for d in done)))
print("changes to one definition, next to git:", dict(Counter(d[2] for d in done)))
shutil.rmtree(tmp)
# When lines repeat, there is more than one way to line them up, and only one may lead to a conflict.
assert all(d[0] and d[2] != "DIFFERENT" for d in done)
print("merge ok")
