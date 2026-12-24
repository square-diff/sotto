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

ID_CHARS = set(string.ascii_letters + string.digits + "-")


def request(method, url, body=None):
    for attempt in range(4):
        if attempt:
            time.sleep(0.1)
        status, data = http(method, url, {"Content-Type": "application/json"} if body else {}, body)
        if status != 503:
            return status, data
    die("server is busy")


def parse(data):
    try:
        obj = json.loads(data)
    except ValueError:
        die("body is not JSON")
    if not isinstance(obj, dict):
        die("unexpected body")
    return obj


def main():
    if len(sys.argv) != 3:
        die("usage: run-job BASE_URL TEXT")
    base, text = sys.argv[1:]
    status, data = request("POST", base + "/jobs", json.dumps({"text": text}).encode())
    if status != 201:
        die("submit: HTTP status %d" % status)
    job = parse(data).get("id")
    if not isinstance(job, str) or not job or any(c not in ID_CHARS for c in job):
        die("submit: invalid job id")
    for poll in range(10):
        if poll:
            time.sleep(0.1)
        status, data = request("GET", base + "/jobs/" + job)
        if status != 200:
            die("poll: HTTP status %d" % status)
        obj = parse(data)
        state = obj.get("state")
        if state == "done":
            if not isinstance(obj.get("result"), str):
                die("poll: no result")
            sys.stdout.write(obj["result"] + "\n")
            return
        if state not in ("queued", "running"):
            die("job did not succeed")
    die("job not done after 10 polls")


main()
