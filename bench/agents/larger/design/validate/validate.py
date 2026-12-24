#!/usr/bin/env python3
"""Complete validation. Usage: python3 validate/validate.py [LEVEL ...]

1. unit tests of base and every reference;
2. base at level 0 and ref/N at level N pass every hidden case;
3. ref/N-1 (base for N=1) fails at least one case at level N;
4. every mutant of ref/N fails at least one case at level N.
Exit status 0 only if all of that holds.

To keep this fast, a mutant is first run against the one case that caught it last
time (validate/catchers.json); only if that case passes is it run against its
wider filter. Delete catchers.json to rediscover from scratch.
"""

import json
import os
import shutil
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mutants import M  # noqa: E402

WORK = os.path.join(ROOT, "_work")
CATCHERS = os.path.join(ROOT, "validate", "catchers.json")


def program(level):
    return os.path.join(ROOT, "base" if level == 0 else os.path.join("ref", str(level)))


def hidden(level, directory, only=""):
    env = dict(os.environ)
    env["HIDDEN_ONLY"] = only
    out = subprocess.run(
        [sys.executable, os.path.join(ROOT, "hidden", "run.py"), str(level),
         sys.executable, os.path.join(directory, "ordq.py")],
        stdout=subprocess.PIPE, universal_newlines=True, env=env).stdout
    cases = json.loads(out)["cases"]
    return cases, sorted(name for name, passed in cases.items() if not passed)


def unit_tests(directory):
    done = subprocess.run(
        [sys.executable, "-m", "unittest", "discover", "-s", "tests"], cwd=directory,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
    return done.returncode == 0


def main(argv):
    levels = [int(a) for a in argv] or list(range(7))
    catchers = {}
    if os.path.exists(CATCHERS):
        with open(CATCHERS, "r", encoding="utf-8") as handle:
            catchers = json.load(handle)
    started = time.time()
    good = True
    for level in levels:
        directory = program(level)
        if not os.path.isdir(directory):
            continue
        units = unit_tests(directory)
        cases, failing = hidden(level, directory)
        new = len([n for n in cases if n.startswith("c%d-" % level)])
        print("level %d: %d cases (%d new), reference fails %d, unit tests %s"
              % (level, len(cases), new, len(failing), "ok" if units else "FAIL"))
        if failing or not units:
            good = False
            print("   FAILING: " + ", ".join(failing))
        if level > 0:
            _, failing = hidden(level, program(level - 1), "c%d-" % level)
            print("   previous version fails %d of the new cases" % len(failing))
            if not failing:
                good = False
        for mutant_level, name, file, old, new_text, only in M:
            if mutant_level != level:
                continue
            shutil.rmtree(WORK, ignore_errors=True)
            shutil.copytree(directory, WORK, ignore=shutil.ignore_patterns("__pycache__"))
            path = os.path.join(WORK, file)
            with open(path, "r", encoding="utf-8") as handle:
                text = handle.read()
            if text.count(old) != 1:
                print("   mutant %s: PATCH DOES NOT APPLY" % name)
                good = False
                continue
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(text.replace(old, new_text))
            key = "%d/%s" % (level, name)
            failing = []
            if key in catchers:
                _, failing = hidden(level, WORK, catchers[key])
            if not failing:
                _, failing = hidden(level, WORK, only)
            if failing:
                catchers[key] = failing[0]
            print("   mutant %-34s fails %2d: %s" % (name, len(failing), ", ".join(failing[:4])))
            if not failing:
                good = False
        shutil.rmtree(WORK, ignore_errors=True)
    with open(CATCHERS, "w", encoding="utf-8") as handle:
        json.dump(catchers, handle, indent=1, sort_keys=True)
    print("%s in %.0f s" % ("ALL GOOD" if good else "PROBLEMS FOUND", time.time() - started))
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
