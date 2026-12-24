import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)

BS = chr(92)
KEY_CHARS = set(string.ascii_letters + string.digits + "_")
DECODE = {BS: BS, '"': '"', "n": "\n", "t": "\t"}
ENCODE = [(BS, BS + BS), ('"', BS + '"'), ("\n", BS + "n"), ("\t", BS + "t")]  # backslash first


def value_of(raw):
    raw = raw.strip(" \t")
    if not raw.startswith('"'):
        return raw
    out = []
    i = 1
    while i < len(raw):
        c = raw[i]
        if c == '"':
            if i != len(raw) - 1:
                die("text after closing quote")
            return "".join(out)
        if c == BS:
            i += 1
            if i == len(raw) or raw[i] not in DECODE:
                die("invalid escape")
            c = DECODE[raw[i]]
        out.append(c)
        i += 1
    die("missing closing quote")


def quote(value):
    for plain, escaped in ENCODE:
        value = value.replace(plain, escaped)
    return '"' + value + '"'


def main():
    env = {}
    for n, line in enumerate(sys.stdin.buffer.read().decode("latin-1").split("\n"), 1):
        s = line.lstrip(" \t")
        if s == "" or s.startswith("#"):
            continue
        if s.startswith("export "):
            s = s[7:].lstrip(" ")
        key, eq, raw = s.partition("=")
        if not eq or not key or key[0] in string.digits or any(c not in KEY_CHARS for c in key):
            die("line %d: not KEY=VALUE" % n)
        env[key] = value_of(raw)
    keys = sys.argv[1:] or sorted(env)
    for k in keys:
        if k not in env:
            die("key is not defined")
    out = "".join("%s=%s\n" % (k, quote(env[k])) for k in keys)
    sys.stdout.buffer.write(out.encode("latin-1"))


main()
