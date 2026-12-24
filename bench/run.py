#!/usr/bin/env python3
"""Builds and times every benchmark. Best of 5 runs (1 for Python). Runs one at a time, so timings are clean.
Arguments name columns to skip: `run.py py` saves about a minute."""
import os, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
sotto = os.path.join(here, "../target/release/sotto")
names = ["fib", "sieve", "matmul", "words", "trees"]
langs = {
    "c": lambda s, o: ["cc", "-O2", s, "-o", o],
    "rs": lambda s, o: ["rustc", "-Copt-level=3", s, "-o", o],
    "sot": lambda s, o: [sotto, "build", "-o", o, s],
    "js": None,
    "py": None,
}
skip = set(sys.argv[1:])
with tempfile.TemporaryDirectory() as tmp:
    print("%-8s" % "" + "".join("%9s" % l for l in langs))
    for n in names:
        row, answers = [], {}
        for l, build in langs.items():
            src = os.path.join(here, n + "." + l)
            if not os.path.exists(src) or l in skip:
                row.append("-"); continue
            exe = os.path.join(tmp, n + "_" + l)
            if build: subprocess.run(build(src, exe), check=True)
            cmd = [exe] if build else [{"js": "node", "py": "python3"}[l], src]
            best = 1e9
            for _ in range(1 if l == "py" else 5):
                t = time.perf_counter()
                out = subprocess.run(cmd, check=True, capture_output=True, text=True).stdout.strip()
                best = min(best, time.perf_counter() - t)
            answers[l] = out.split() if n != "matmul" else round(float(out), 3)
            row.append("%.2fs" % best)
        assert len(set(map(str, answers.values()))) <= 1, answers
        print("%-8s" % n + "".join("%9s" % c for c in row), flush=True)
