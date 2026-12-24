import json, os, string, sys


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)

NAME_CHARS = set(string.ascii_letters + string.digits + "_-.")


def valid(name):
    return name != "" and all(c in NAME_CHARS for c in name)


def order(deps, items):
    """Smallest ready name first; None if there is a cycle."""
    done, out, todo = set(), [], set(items)
    while todo:
        ready = [x for x in todo if deps[x] <= done]
        if not ready:
            return None
        ready = [min(ready)]
        out += ready
        done.update(ready)
        todo.difference_update(ready)
    return out


def main():
    deps = {}
    heads = set()
    for n, line in enumerate(sys.stdin.buffer.read().decode("latin-1").split("\n"), 1):
        if line == "":
            continue
        name, colon, rest = line.partition(":")
        wanted = [d for d in rest.split(" ") if d]
        if not colon or not valid(name) or not all(valid(d) for d in wanted):
            die("line %d: malformed" % n)
        if name in heads:
            die("line %d: name defined twice" % n)
        heads.add(name)
        deps.setdefault(name, set()).update(wanted)
        for d in wanted:
            deps.setdefault(d, set())
    goals = sys.argv[1:]
    items = set(deps)
    if goals:
        items = set()
        stack = list(goals)
        while stack:
            x = stack.pop()
            if x not in deps:
                die("unknown goal")
            if x not in items:
                items.add(x)
                stack.extend(deps[x])
    if order(deps, set(deps)) is None:
        die("dependency cycle")
    sys.stdout.write("".join(x + "\n" for x in order(deps, items)))


main()
