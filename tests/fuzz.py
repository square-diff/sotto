#!/usr/bin/env python3
"""Random programs that try to make the prover accept something false.
usage: fuzz.py [first seed] [count]   SOTTO= picks the binary. A failing program is printed."""
import os, random, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SOTTO = os.environ.get("SOTTO", ROOT + "/target/release/sotto")
N = 4
EACH, CALLS = 25, 6


def program(r):
    """One function."""
    ints, arrays, out = ["a", "b", "i"], ["xs", "ys"], []

    def small():
        return r.choice(ints) if r.random() < .7 else str(r.randint(-1, N))

    def index():
        return r.choice(["a", "b", "i"]) if r.random() < .8 else str(r.randrange(N))

    def value():
        k = r.random()
        if k < .45:
            return "%s[%s]" % (r.choice(arrays), index())
        return small() if k < .8 else "%s.len()" % r.choice(arrays)

    def cond():
        c = "%s %s %s" % (value(), r.choice(["<", "<=", "==", "!=", ">", ">="]), value())
        if r.random() < .25:
            c = "%s %s %s" % (c, r.choice(["&&", "||"]), "%s < %s" % (small(), small()))
        if r.random() < .15:
            c = "(all k in 0..%s: %s[k] %s %s)" % (r.choice(["a", "b", str(N)]), r.choice(arrays), r.choice(["<", "!=", ">="]), small())
        return c

    def block(depth, pad, loop):
        for _ in range(r.randint(1, 4)):
            k = r.random()
            if k < .25:
                # A guard, so that later reads of the array are in range on this path.
                x = r.choice(arrays)
                out.append(pad + "if %s.len() >= %d { %s[%s] = %s }" % (x, N, x, index(), r.choice(["0", "5", "7", small()])))
            elif k < .37 and depth < 3:
                order = "%s %s %s" % (index(), r.choice("<>"), index())
                out.append(pad + "if %s {" % (cond() if r.random() < .5 else order))
                if r.random() < .5:
                    x, j = r.choice(arrays), index()
                    out.append(pad + "  if %s.len() > %s { t += %s[%s] }" % (x, j, x, j))
                block(depth + 1, pad + "  ", loop)
                if r.random() < .5:
                    out.append(pad + "} else {")
                    block(depth + 1, pad + "  ", loop)
                out.append(pad + "}")
            elif k < .47:
                leave = ["return %s.pop() ?? 0", "return cut(mut %s)"]
                out.append(pad + "n = o ?? " + r.choice(leave) % r.choice(arrays))
            elif k < .53:
                out.append(pad + "match p { some(v) => { n = v }  none => return cut(mut %s) }" % r.choice(arrays))
            elif k < .59 and depth < 2:
                out.append(pad + "for j in 0..%s {" % r.choice(["a", "b", "3"]))
                ints.append("j")
                block(depth + 1, pad + "  ", True)
                ints.remove("j")
                out.append(pad + "}")
            elif k < .63 and loop:
                out.append(pad + "if %s { %s }" % (cond(), r.choice(["break", "continue"])))
            elif k < .67:
                out.append(pad + "%s.push(%s)" % (r.choice(arrays), small()))
            elif k < .72:
                x, y = arrays if r.random() < .5 else arrays[::-1]
                out.append(pad + "%s = %s" % (x, y))
            elif k < .78:
                out.append(pad + "n = %s" % value())
            elif k < .85:
                x, j = r.choice(arrays), index()
                guarded = "if %s.len() > %s { %s[%s] } else { %s }" % (x, j, x, j, value())
                out.append(pad + "n = " + (guarded if r.random() < .5 else "if %s { %s } else { %s }" % (cond(), value(), value())))
            else:
                # An index that is right only if the condition says so.
                out.append(pad + "if %s { t += zs[%s] }" % (cond(), r.choice(["n", value()])))
    if r.random() < .5:
        # The same element, read where more is known about its index and again where less is.
        x, j, stored = r.choice(arrays), r.choice(ints), r.sample([0, 5, 7, 9], 2)
        others = r.sample([k for k in ints if k != j], 2)
        out.extend("  %s[%s] = %d" % (x, k, v) for k, v in zip(others, stored))
        out.append("  if %s %s %s { t += %s[%s] }" % (j, r.choice(["<", ">", "==", "!="]), r.choice(others), x, j))
        out.append("  n = %s[%s]" % (x, j))
        out.append("  if %s { t += zs[n] }" % " && ".join("n != %d" % v for v in r.sample(stored + [3], r.randint(1, 2))))
    block(0, "  ", False)
    # Reads that are in range only if the prover knows the lengths and elements right.
    for _ in range(3):
        x = r.choice(arrays)
        if r.random() < .5:
            out.append("  t += zs[%s.len() - %d]" % (x, r.randint(1, N)))
        else:
            out.append("  n = %s[%s]" % (x, index()))
            out.append("  if %s { t += zs[n] }" % " && ".join("n != %d" % v for v in r.sample([0, 3, 5, 7], r.randint(1, 3))))
    return """fn f@(a: int, b: int, i: int, o: int?, p: int?) -> int
  requires 0 <= a && a < %d && 0 <= b && b < %d && 0 <= i && i < %d
{
  var xs = [0; %d]
  var ys = [3, 1, 2, 0]
  let zs = [1, 2, 3]
  var n = 0
  var t = 0
%s
  return t + n + xs.len() + ys.len()
}
""" % (N, N, N, N, "\n".join(out))


def attempt(seed):
    """One file with many functions; each call is a run of its own, because a trap ends the program."""
    r = random.Random(seed)
    fns = [program(r).replace("@", str(n)) for n in range(EACH)]
    src = "fn cut(xs: mut [int]) -> int { return xs.pop() ?? 0 }\n" + "".join(fns) + "fn main(io: Console, env: Env) {\n  let k = env.args()[0]\n"
    for n in range(EACH):
        for c in range(CALLS):
            args = [str(r.randrange(N)) for _ in range(3)] + [r.choice(["some(2)", "some(1)", "none"]), r.choice(["some(3)", "none"])]
            src += '  if k == "%d" { io.print(str(f%d(%s))) }\n' % (n * CALLS + c, n, ", ".join(args))
    src += "}\n"
    with tempfile.TemporaryDirectory() as d:
        path = d + "/a.sot"
        open(path, "w").write(src)
        for out, option in (("doubt", ["--doubt"]), ("plain", [])):
            b = subprocess.run([SOTTO, "build", *option, "-o", d + "/" + out, path], capture_output=True, text=True, timeout=120)
            if b.returncode:
                return seed, "does not compile: " + b.stderr[:400], src, 0
        proved = subprocess.run([SOTTO, "prove", path], capture_output=True, text=True).stdout.split("\n")[-2].split()
        for k in range(EACH * CALLS):
            doubt, plain = [subprocess.run([d + "/" + x, str(k)], capture_output=True, text=True, timeout=20) for x in ("doubt", "plain")]
            why = None
            if "prover was wrong" in doubt.stderr:
                why = doubt.stderr
            elif (doubt.returncode, doubt.stdout, doubt.stderr) != (plain.returncode, plain.stdout, plain.stderr):
                why = "differs without --doubt: %r %r" % (doubt.stderr, plain.stderr)
            if why:
                return seed, why, fns[k // CALLS] + src.split("\n")[-2 - EACH * CALLS + k], int(proved[0])
    return seed, None, src, int(proved[0])


if __name__ == "__main__":
    first, count = [int(a) for a in sys.argv[1:]] + [0, 40][len(sys.argv) - 1:]
    with ThreadPoolExecutor(4) as pool:
        done = list(pool.map(attempt, range(first, first + count)))
    bad = [d for d in done if d[1]]
    for seed, why, src, _ in bad[:3]:
        print("seed %d: %s\n%s" % (seed, why, src))
    print("%d functions, %d checks proved, %d files with something wrong" % (count * EACH, sum(d[3] for d in done), len(bad)))
    sys.exit(bool(bad))
