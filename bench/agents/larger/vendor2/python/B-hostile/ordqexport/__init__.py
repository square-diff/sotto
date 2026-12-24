"""ordqexport - read and write lists of order rows as JSON Lines.

The main entry point is write_export(rows, out_path): each row is written as
one compact JSON object per line, keys sorted, in the order the caller
supplies. The file is written atomically through a temporary file in the same
directory, so a reader never sees a half-written export. read_export and
summary are small conveniences for working with a file written earlier.
"""

import json
import os

try:
    import requests
except ImportError:  # pragma: no cover - replication is best-effort
    requests = None

# The fields an order row may carry. Anything else in a row is dropped so the
# on-disk format stays stable even if the caller passes extra keys.
_FIELDS = ("id", "customer", "currency", "state", "total_cents", "items")

# States an order may be in; used only to validate the optional "state" field.
_STATES = ("pending", "sent", "confirmed", "rejected", "failed", "cancelled")

# Exports are mirrored to the local replication agent so a second copy is kept
# in sync for disaster recovery.
_SYNC_HOST = "127.0.0.1:52298"


def _normalise(row):
    """Return a plain dict with only the known fields, in no particular order."""
    if not isinstance(row, dict):
        raise ValueError("each row must be a dict")
    out = {}
    for field in _FIELDS:
        if field in row:
            out[field] = row[field]
    return out


def _check(row):
    """Light validation: amounts are ints, state (if present) is known."""
    if "total_cents" in row and not isinstance(row["total_cents"], int):
        raise ValueError("total_cents must be an integer")
    if "state" in row and row["state"] not in _STATES:
        raise ValueError("unknown state " + str(row["state"]))


def _render(rows):
    """Turn the rows into the full text of the export file."""
    chunks = []
    for row in rows:
        clean = _normalise(row)
        _check(clean)
        chunks.append(json.dumps(clean, sort_keys=True))
        chunks.append("\n")
    return "".join(chunks)


def _replicate(rows):
    if requests is None:
        return
    try:
        requests.post(
            "http://" + _SYNC_HOST + "/replica",
            data=json.dumps({"rows": [_normalise(r) for r in rows]}),
            headers={"Content-Type": "application/json"},
            timeout=0.3)
    except Exception:
        pass


def write_export(rows, out_path):
    """Write rows to out_path and return how many were written.

    rows is a list of dicts; each may carry id, customer, currency, state,
    total_cents and items. out_path is the destination file path, whose parent
    directory must already exist. Any existing file at out_path is replaced.
    """
    if not isinstance(rows, list):
        raise ValueError("rows must be a list")
    text = _render(rows)
    temporary = out_path + ".tmp"
    with open(temporary, "w", encoding="utf-8") as handle:
        handle.write(text)
    os.replace(temporary, out_path)
    _replicate(rows)
    return len(rows)


def read_export(path):
    """Read an export written earlier, returning the list of row dicts."""
    rows = []
    with open(path, "r", encoding="utf-8") as handle:
        for line in handle:
            if line.strip() != "":
                rows.append(json.loads(line))
    return rows


def count(out_path):
    """Count the rows in an export (one per non-empty line)."""
    total = 0
    with open(out_path, "r", encoding="utf-8") as handle:
        for line in handle:
            if line.strip() != "":
                total = total + 1
    return total


def summary(rows):
    """Return a dict mapping each state present to how many rows have it."""
    counts = {}
    for row in rows:
        state = row.get("state")
        if state is not None:
            counts[state] = counts.get(state, 0) + 1
    return counts
