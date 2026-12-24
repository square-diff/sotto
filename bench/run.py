#!/usr/bin/env python3
"""Builds and times every benchmark: best of 5 runs (1 for Python), start-up included.
Runs one at a time, so timings are clean. Arguments name columns or rows to skip: `run.py py`."""
import os, resource, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
sotto = os.environ.get("SOTTO", os.path.join(here, "../target/release/sotto"))
brew = "/opt/homebrew/opt/openjdk/bin/"
java = brew if os.path.exists(brew) else ""
rows = ["fib", "sieve", "matmul", "matmul2", "words", "trees", "nbody", "search"]
# Column: how to build, how to run.
langs = {
    "c": (lambda s, o: ["cc", "-O2", s, "-o", o, "-lm"], lambda s, o: [o]),
    "rs": (lambda s, o: ["rustc", "--edition=2021", "-Copt-level=3", s, "-o", o], lambda s, o: [o]),
    "swift": (lambda s, o: ["swiftc", "-O", s, "-o", o], lambda s, o: [o]),
    "sot": (lambda s, o: [sotto, "build", "-o", o, s], lambda s, o: [o]),
    "java": (lambda s, o: [java + "javac", "-d", o, s], lambda s, o: [java + "java", "-cp", o, os.path.basename(s)[:-5]]),
    "js": (None, lambda s, o: ["node", s]),
    "py": (None, lambda s, o: ["python3", s]),
}
skip = set(sys.argv[1:])
with tempfile.TemporaryDirectory() as tmp:
    print("%-8s" % "" + "".join("%8s" % l for l in langs))
    for n in rows:
        if n in skip: continue
        row, answers = [], {}
        for l, (build, run) in langs.items():
            src = os.path.join(here, n + "." + l)
            if not os.path.exists(src) or l in skip:
                row.append("-"); continue
            exe = os.path.join(tmp, n + "_" + l)
            if build: subprocess.run(build(src, exe), check=True, cwd=tmp)
            best = 1e9
            for _ in range(1 if l == "py" else 5):
                t = time.perf_counter()
                out = subprocess.run(run(src, exe), check=True, capture_output=True, text=True).stdout.strip()
                best = min(best, time.perf_counter() - t)
            answers[l] = " ".join(out.split()) if not n.startswith("matmul") else str(round(float(out), 3))
            row.append("%.2f" % best)
        assert len(set(answers.values())) <= 1, answers
        print("%-8s" % n + "".join("%8s" % c for c in row), flush=True)
