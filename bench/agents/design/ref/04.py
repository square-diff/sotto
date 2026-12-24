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


def to_path(base, target):
    if target.startswith(base):
        target = target[len(base):]
    if not target.startswith("/") or target.startswith("//"):
        die("link does not belong to the base URL")
    return target


def main():
    if len(sys.argv) != 3:
        die("usage: follow-chain BASE_URL START_PATH")
    base, start = sys.argv[1:]
    path = to_path("", start)
    seen = set()
    titles = []
    while True:
        if path in seen:
            die("circular chain")
        seen.add(path)
        status, body = http("GET", base + path, {})
        if status != 200:
            die("HTTP status %d" % status)
        try:
            doc = json.loads(body)
        except ValueError:
            die("body is not JSON")
        if not isinstance(doc, dict) or not isinstance(doc.get("title"), str) or "next" not in doc:
            die("unexpected body")
        titles.append(doc["title"])
        target = doc["next"]
        if target is None:
            break
        if not isinstance(target, str):
            die("unexpected next")
        path = to_path(base, target)
    sys.stdout.write("".join(t + "\n" for t in titles))


main()
