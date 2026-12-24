import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)

BAD_PARTS = ("", ".", "..")


def check(path):
    if chr(92) in path or any(part in BAD_PARTS for part in path.split("/")):
        die("invalid path in bundle")


def main():
    if len(sys.argv) != 3:
        die("usage: unpack-bundle BUNDLE DEST")
    bundle, dest = sys.argv[1:]
    try:
        with open(bundle, "rb") as f:
            data = f.read()
    except OSError:
        die("cannot read bundle")
    lines = data.split(b"\n")
    if lines[-1] == b"":
        lines.pop()
    files = []
    for line in lines:
        if line.startswith(b"== "):
            files.append((os.fsdecode(line[3:]), []))
        elif not files:
            die("content before the first header")
        else:
            files[-1][1].append(line)
    paths = set()
    for path, content in files:
        check(path)
        if path in paths:
            die("duplicate path")
        paths.add(path)
    for path in paths:
        parts = path.split("/")
        if any("/".join(parts[:i]) in paths for i in range(1, len(parts))):
            die("path is both file and directory")
    if os.path.exists(dest) and not os.path.isdir(dest):
        die("destination is not a directory")
    try:
        os.makedirs(dest, exist_ok=True)
        for path, content in files:
            target = os.path.join(dest, path)
            os.makedirs(os.path.dirname(target), exist_ok=True)
            with open(target, "wb") as f:
                f.write(b"".join(l + b"\n" for l in content))
    except OSError:
        die("cannot write")
    sys.stdout.write("".join("wrote %s\n" % p for p, _ in files))


main()
