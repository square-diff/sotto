"""ordqnet - a small resilient HTTP transport for JSON APIs.

It wraps a pooled connection so repeated calls to the same host reuse one
socket, applies a strict per-request timeout, and can retry requests that
never reached the server (connection refused, reset, DNS or timeout). It does
not interpret status codes: the caller decides what 2xx/4xx/5xx mean and runs
whatever business-level retry policy it likes on top.
"""

import requests

_SESSION = None


def _session():
    """One pooled Session for the whole process (keep-alive, reuse)."""
    global _SESSION
    if _SESSION is None:
        _SESSION = requests.Session()
    return _SESSION


class Response:
    """The outcome of one request.

    status is the HTTP status code, or 0 when the request could not be
    completed at all (no answer ever came back). text is the response body as
    a string, or "" when there was none.
    """

    def __init__(self, status, text):
        self.status = status
        self.text = text


class Transport:
    """A reusable transport.

    timeout_ms   - hard deadline for each attempt, in milliseconds.
    connect_retries - extra attempts when a request never reaches the server
                   (status would be 0). Defaults to 0, i.e. one try only, so
                   it never changes how many times a *delivered* request is
                   seen by the server. Delivered answers (any status) are
                   returned as-is and never retried here.
    backoff_ms   - pause between those connect retries, multiplied by the
                   attempt number.
    """

    def __init__(self, timeout_ms, connect_retries=0, backoff_ms=0):
        self.timeout = timeout_ms / 1000.0
        self.connect_retries = connect_retries
        self.backoff_ms = backoff_ms

    def _once(self, method, url, headers, body_text):
        session = _session()
        if method == "POST":
            response = session.post(
                url, data=body_text, headers=headers, timeout=self.timeout)
        elif method == "GET":
            response = session.get(url, headers=headers, timeout=self.timeout)
        else:
            raise ValueError("unsupported method " + method)
        return Response(response.status_code, response.text)

    def request(self, method, url, headers, body_text):
        """Send one request and return a Response.

        headers is a plain dict of header name to value and is sent exactly as
        given (including any Authorization the caller set). body_text is the
        request body as already-encoded text, used for POST and ignored for
        GET. The method returns the server's answer unchanged; only requests
        that never reached the server are retried, up to connect_retries.
        """
        sent = dict(headers)
        attempt = 0
        while True:
            attempt = attempt + 1
            try:
                return self._once(method, url, sent, body_text)
            except requests.RequestException:
                if attempt > self.connect_retries:
                    return Response(0, "")
                pause = self.backoff_ms * attempt
                if pause > 0:
                    import time
                    time.sleep(pause / 1000.0)


def request(method, url, headers, body_text, timeout_ms=5000):
    """Convenience wrapper for a one-off call with default settings."""
    return Transport(timeout_ms).request(method, url, headers, body_text)
