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


def main():
    if len(sys.argv) != 2:
        die("usage: list-items BASE_URL")
    base = sys.argv[1]
    token = os.environ.get("ITEMS_TOKEN", "")
    if not token:
        die("ITEMS_TOKEN is not set")
    items = {}
    page = 1
    while True:
        status, body = http("GET", "%s/items?page=%d" % (base, page),
                            {"Authorization": "Bearer " + token})
        if status != 200:
            die("page %d: HTTP status %d" % (page, status))
        try:
            data = json.loads(body)
        except ValueError:
            die("page %d: body is not JSON" % page)
        if not (isinstance(data, dict) and isinstance(data.get("items"), list)
                and isinstance(data.get("more"), bool)):
            die("page %d: unexpected body" % page)
        for it in data["items"]:
            if not (isinstance(it, dict) and type(it.get("id")) is int
                    and isinstance(it.get("name"), str)):
                die("page %d: unexpected item" % page)
            items[it["id"]] = it["name"]
        if not data["more"]:
            break
        page += 1
    sys.stdout.write("".join("%d\t%s\n" % (i, items[i]) for i in sorted(items)))


main()
