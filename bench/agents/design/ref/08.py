import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)

TABLE = bytes(c if 97 <= c <= 122 else 32 for c in range(256))


def main():
    args = sys.argv[1:]
    if len(args) > 1:
        die("usage: word-freq [N]")
    n = 10
    if args:
        a = args[0]
        if not a or any(c not in "0123456789" for c in a) or int(a) > 1000000:
            die("invalid N")
        n = int(a)
    data = sys.stdin.buffer.read()
    counts = {}
    for word in data.lower().translate(TABLE).split():
        counts[word] = counts.get(word, 0) + 1
    top = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))[:n]
    sys.stdout.write("".join("%d %s\n" % (c, w.decode()) for w, c in top))


main()
