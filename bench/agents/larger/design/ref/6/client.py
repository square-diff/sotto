"""Client for the order API. Turns every answer into a Reply."""

import json

import requests

from util import is_int, redact

OK = "ok"
REJECTED = "rejected"
AUTH = "auth"
TRANSIENT = "transient"

STATUS_VALUES = ["confirmed", "rejected", "processing"]


class Api:
    def __init__(self, base_url, key, timeout_ms):
        self.base_url = base_url
        self.key = key
        self.timeout_ms = timeout_ms
        # Everything that must never be printed or stored outside its own place:
        # the key and every receipt known so far.
        self.secrets = [key]


class Reply:
    def __init__(self, kind):
        self.kind = kind
        self.remote_id = ""
        self.status = ""
        self.reason = ""
        self.detail = ""
        self.receipt = ""


class BatchReply:
    """Answer to a batch request: refused, one reply for all, or one per order."""

    def __init__(self):
        self.auth = False
        self.whole = None
        self.replies = {}


class Answer:
    """A raw HTTP answer: status 0 means the request itself failed."""

    def __init__(self, status, data):
        self.status = status
        self.data = data


def _request(api, method, path, headers, body):
    url = api.base_url + path
    timeout = api.timeout_ms / 1000.0
    headers["Authorization"] = "Bearer " + api.key
    try:
        if method == "POST":
            headers["Content-Type"] = "application/json"
            data = json.dumps(body)
            response = requests.post(url, data=data, headers=headers, timeout=timeout)
        else:
            response = requests.get(url, headers=headers, timeout=timeout)
    except requests.RequestException:
        return Answer(0, {})
    try:
        data = json.loads(response.text)
    except ValueError:
        data = {}
    if not isinstance(data, dict):
        data = {}
    return Answer(response.status_code, data)


def _text(data, key):
    value = data.get(key)
    if isinstance(value, str):
        return value
    return ""


def _transient(api, answer, note):
    reply = Reply(TRANSIENT)
    if answer.status == 0:
        reply.detail = "network error"
    else:
        reply.detail = "HTTP " + str(answer.status)
        message = _text(answer.data, "error")
        if note != "":
            reply.detail = reply.detail + ": " + note
        elif message != "":
            reply.detail = reply.detail + ": " + redact(message, api.secrets)
    return reply


def submit(api, body, idempotency_key):
    """POST one order."""
    headers = {"Idempotency-Key": idempotency_key}
    return _judge_submit(api, _request(api, "POST", "/v1/orders", headers, body))


def submit_batch(api, bodies):
    """POST several orders in one request."""
    answer = _request(api, "POST", "/v1/batch", {}, {"orders": bodies})
    batch = BatchReply()
    if answer.status == 401 or answer.status == 403:
        batch.auth = True
        return batch
    results = answer.data.get("results")
    if answer.status != 200 or not isinstance(results, list):
        # Not a batch answer: it counts for every order like a single answer.
        batch.whole = _judge_submit(api, answer)
        if batch.whole.kind == OK:
            batch.whole = _transient(api, answer, "answer without results")
        return batch
    for result in results:
        if not isinstance(result, dict):
            continue
        order_id = result.get("id")
        status = result.get("status")
        if not isinstance(order_id, str) or not is_int(status):
            continue
        reply = _judge_submit(api, Answer(status, result))
        if reply.kind == AUTH:
            reply = _transient(api, Answer(status, result), "refusal inside a batch")
        batch.replies[order_id] = reply
    return batch


def _judge_submit(api, answer):
    """What the answer to a submission means for the order."""
    if answer.status == 401 or answer.status == 403:
        return Reply(AUTH)
    if answer.status == 200 or answer.status == 201 or answer.status == 409:
        remote_id = _text(answer.data, "remote_id")
        if remote_id == "":
            return _transient(api, answer, "answer without remote_id")
        reply = Reply(OK)
        reply.remote_id = remote_id
        reply.receipt = _text(answer.data, "receipt")
        if reply.receipt != "":
            api.secrets.append(reply.receipt)
        return reply
    if answer.status == 422:
        reply = Reply(REJECTED)
        reply.reason = redact(_text(answer.data, "error"), api.secrets)
        return reply
    return _transient(api, answer, "")


def fetch_status(api, remote_id, receipt):
    """GET the remote status of an order that was accepted earlier."""
    headers = {}
    if receipt != "":
        headers["X-Receipt"] = receipt
    answer = _request(api, "GET", "/v1/orders/" + remote_id, headers, None)
    if answer.status == 401 or answer.status == 403:
        return Reply(AUTH)
    if answer.status == 200:
        status = _text(answer.data, "status")
        if status not in STATUS_VALUES:
            return _transient(api, answer, "answer without a known status")
        reply = Reply(OK)
        reply.status = status
        reply.reason = redact(_text(answer.data, "reason"), api.secrets)
        return reply
    return _transient(api, answer, "")
