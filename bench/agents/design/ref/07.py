import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)


def walk(top, rel, out):
    names = os.listdir(os.path.join(top, rel) if rel else top)
    for name in names:
        child = rel + b"/" + name if rel else name
        if os.path.isdir(os.path.join(top, child)):
            walk(top, child, out)
        else:
            out.append(child)


def main():
    args = sys.argv[1:]
    if len(args) not in (1, 2) or (len(args) == 2 and args[1] != "--delete"):
        die("usage: find-duplicates DIR [--delete]")
    top = os.fsencode(args[0])
    if not os.path.isdir(top):
        die("not a directory")
    paths = []
    walk(top, b"", paths)
    groups = {}
    for path in sorted(paths):
        with open(os.path.join(top, path), "rb") as f:
            content = f.read()
        groups.setdefault(content, []).append(path)
    dups = sorted(g for g in groups.values() if len(g) > 1)
    out = sys.stdout.buffer
    if len(args) == 2:
        for g in dups:
            for path in g[1:]:
                os.remove(os.path.join(top, path))
                out.write(b"removed " + path + b"\n")
    else:
        out.write(b"\n".join(b"".join(p + b"\n" for p in g) for g in dups))


try:
    main()
except OSError:
    die("input/output failure")
