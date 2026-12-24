import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)


def main():
    if len(sys.argv) != 2:
        die("usage: apply-renames DIR")
    d = sys.argv[1]
    if not os.path.isdir(d):
        die("not a directory")
    plan = []
    for line in os.fsdecode(sys.stdin.buffer.read()).split("\n"):
        if line == "":
            continue
        parts = line.split("\t")
        if len(parts) != 2:
            die("malformed plan line")
        for name in parts:
            if name in ("", ".", "..") or "/" in name or chr(92) in name:
                die("invalid name")
        plan.append(parts)
    olds = [o for o, n in plan]
    news = [n for o, n in plan]
    if len(set(olds)) != len(olds) or len(set(news)) != len(news):
        die("name used twice")
    for o in olds:
        if not os.path.isfile(os.path.join(d, o)):
            die("no such file")
    for n in news:
        if n not in olds and os.path.lexists(os.path.join(d, n)):
            die("target exists")
    contents = {}
    for o in olds:
        with open(os.path.join(d, o), "rb") as f:
            contents[o] = f.read()
    for o in olds:
        os.remove(os.path.join(d, o))
    for o, n in plan:
        with open(os.path.join(d, n), "wb") as f:
            f.write(contents[o])
    sys.stdout.write("renamed %d\n" % len(plan))


try:
    main()
except OSError:
    die("input/output failure")
