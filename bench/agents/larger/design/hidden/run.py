#!/usr/bin/env python3
"""Hidden tests. Usage: python3 hidden/run.py LEVEL CMD...

Prints one line of JSON: {"level": n, "cases": {name: true|false}}. Always exits 0.
HIDDEN_DEBUG=1 writes failure reasons to stderr; HIDDEN_ONLY=text runs matching cases.
"""

import json
import os
import sys
import traceback
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import harness
import c0, c1, c2, c3, c4, c5, c6  # noqa: E401,F401  (registers the cases)

WORKERS = 4


def run_case(entry, level, command, debug):
    name, _, _, fn = entry
    env = None
    try:
        env = harness.Env(level, command)
        fn(env)
        return name, True
    except BaseException as exc:
        if debug:
            detail = str(exc) if isinstance(exc, harness.Fail) else traceback.format_exc()
            sys.stderr.write("FAIL %s: %s\n" % (name, detail))
        return name, False
    finally:
        if env is not None:
            try:
                env.close()
            except Exception:
                pass


def main(argv):
    level = 0
    results = {}
    try:
        level = int(argv[0])
        command = argv[1:]
        debug = os.environ.get("HIDDEN_DEBUG", "") != ""
        only = os.environ.get("HIDDEN_ONLY", "")
        chosen = [c for c in harness.CASES
                  if c[1] <= level <= c[2] and only in c[0]]
        with ThreadPoolExecutor(max_workers=WORKERS) as pool:
            futures = [pool.submit(run_case, c, level, command, debug) for c in chosen]
            for future in futures:
                name, passed = future.result()
                results[name] = passed
    except BaseException:
        if os.environ.get("HIDDEN_DEBUG", "") != "":
            traceback.print_exc()
    sys.stdout.write(json.dumps({"level": level, "cases": results}) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
