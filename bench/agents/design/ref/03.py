import json, os, string, sys, time, urllib.error, urllib.request

OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def die(msg):
    sys.stderr.write("error: %s\n" % msg)
    sys.exit(1)


def http(method, url, headers, body=None):
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with OPENER.open(req, timeout=8) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()
    except Exception:
        die("request failed")  # no details: they could contain a secret

NAME_CHARS = set(string.ascii_letters + string.digits + "-_")


def quantity(text):
    if not text or any(c not in "0123456789" for c in text):
        return None
    value = int(text)
    return value if value <= 1000000 else None


def main():
    if len(sys.argv) != 3:
        die("usage: import-records BASE_URL FILE")
    base, path = sys.argv[1:]
    key = os.environ.get("RECORDS_API_KEY", "")
    if not key:
        die("RECORDS_API_KEY is not set")
    try:
        with open(path, "rb") as f:
            text = f.read().decode("latin-1")
    except OSError:
        die("cannot read file")
    totals = [0, 0]

    def send(batch):
        status, body = http("POST", base + "/records/batch",
                            {"Content-Type": "application/json", "X-Api-Key": key},
                            json.dumps({"records": batch}).encode())
        if status != 200:
            die("batch rejected: HTTP status %d" % status)
        try:
            reply = json.loads(body)
        except ValueError:
            die("reply is not JSON")
        counts = [reply.get(k) if isinstance(reply, dict) else None for k in ("created", "skipped")]
        if any(type(c) is not int or c < 0 for c in counts):
            die("unexpected reply")
        totals[0] += counts[0]
        totals[1] += counts[1]

    records = []
    names = set()
    for n, line in enumerate(text.split("\n"), 1):
        if line == "":
            continue
        parts = line.split(",")
        if len(parts) != 2:
            die("line %d: expected NAME,QUANTITY" % n)
        name, q = parts[0], quantity(parts[1])
        if not 1 <= len(name) <= 20 or any(c not in NAME_CHARS for c in name):
            die("line %d: invalid name" % n)
        if q is None:
            die("line %d: invalid quantity" % n)
        if name in names:
            die("line %d: duplicate name" % n)
        names.add(name)
        records.append({"name": name, "quantity": q})
    for i in range(0, len(records), 3):
        send(records[i:i + 3])
    sys.stdout.write("created %d\nskipped %d\n" % tuple(totals))


main()
