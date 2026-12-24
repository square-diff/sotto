import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)

BS = chr(92)
ESCAPES = [(BS, BS + BS), ("\t", BS + "t"), ("\n", BS + "n"), ("\r", BS + "r")]  # backslash first
MISSING = object()


def lookup(obj, keys):
    for k in keys:
        if not isinstance(obj, dict) or k not in obj:
            return MISSING
        obj = obj[k]
    return obj


def show(value):
    if value is MISSING:
        return ""
    if value is None:
        return "null"
    if value is True:
        return "true"
    if value is False:
        return "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        for plain, escaped in ESCAPES:
            value = value.replace(plain, escaped)
        return value
    die("value is not a string, integer, boolean or null")


def main():
    paths = [p.split(".") for p in sys.argv[1:]]
    if not paths or any("" in p for p in paths):
        die("usage: json-fields PATH...")
    out = []
    for n, line in enumerate(sys.stdin.buffer.read().split(b"\n"), 1):
        if line.strip(b" ") == b"":
            continue
        try:
            obj = json.loads(line)
        except ValueError:
            die("line %d: invalid JSON" % n)
        if not isinstance(obj, dict):
            die("line %d: not an object" % n)
        row = "\t".join(show(lookup(obj, p)) for p in paths) + "\n"
        out.append(row)
    sys.stdout.write("".join(out))


main()
