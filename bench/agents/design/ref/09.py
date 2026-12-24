import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)

LO, HI = -2 ** 63, 2 ** 63 - 1


def amount(text):
    digits = text[1:] if text.startswith("-") else text
    if not digits or any(c not in "0123456789" for c in digits):
        return None
    return int(text)


def main():
    wanted = sys.argv[1:]
    totals = {}
    for n, line in enumerate(sys.stdin.buffer.read().decode("latin-1").split("\n"), 1):
        fields = [f for f in line.replace("\t", " ").split(" ") if f]
        if not fields:
            continue
        if len(fields) != 2:
            die("line %d: expected ACCOUNT AMOUNT" % n)
        value = amount(fields[1])
        if value is None:
            die("line %d: invalid amount" % n)
        total = totals.get(fields[0], 0) + value
        if not (LO <= value <= HI and LO <= total <= HI):
            die("line %d: out of 64-bit range" % n)
        totals[fields[0]] = total
    names = sorted(set(wanted)) if wanted else sorted(totals)
    out = "".join("%s %d\n" % (name, totals.get(name, 0)) for name in names)
    sys.stdout.buffer.write(out.encode("latin-1"))


main()
