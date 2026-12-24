"""Run records: what one send or check run did and how it ended."""

from errors import state_error
from util import is_int, say

COMPLETE = "complete"
STOPPED = "stopped"
AUTH = "auth"
OUTCOMES = [COMPLETE, STOPPED, AUTH]

SEND = "send"
CHECK = "check"
SEND_COUNTS = ["sent", "rejected", "failed"]
CHECK_COUNTS = ["confirmed", "rejected", "waiting", "errors"]


class Run:
    def __init__(self, command):
        self.number = 0
        self.command = command
        self.outcome = COMPLETE
        self.counts = {}
        for name in count_names(command):
            self.counts[name] = 0
        self.orders = []
        self.failures_in_a_row = 0


def count_names(command):
    if command == SEND:
        return SEND_COUNTS
    return CHECK_COUNTS


def note(run, config, order_id, word, count_name, is_failure):
    """Print and record one result; returns True when the run has to stop."""
    say(order_id + " " + word)
    run.orders.append(order_id)
    run.counts[count_name] = run.counts[count_name] + 1
    if is_failure:
        run.failures_in_a_row = run.failures_in_a_row + 1
    else:
        run.failures_in_a_row = 0
    if config.stop_after > 0 and run.failures_in_a_row >= config.stop_after:
        run.outcome = STOPPED
        return True
    return False


def summary(run):
    parts = []
    for name in count_names(run.command):
        parts.append(name + "=" + str(run.counts[name]))
    return " ".join(parts)


def finish(store, run):
    """Every run ends here: summary line and run record."""
    say(summary(run))
    store.save_run(run)


def to_record(run):
    return {
        "run": run.number,
        "command": run.command,
        "outcome": run.outcome,
        "counts": run.counts,
        "orders": run.orders,
    }


def from_record(data, number):
    name = "runs/" + str(number) + ".json"
    if not isinstance(data, dict):
        raise state_error(name + " is not a JSON object")
    command = data.get("command")
    if command != SEND and command != CHECK:
        raise state_error(name + " has an unknown command")
    run = Run(command)
    run.number = number
    run.outcome = data.get("outcome")
    if run.outcome not in OUTCOMES:
        raise state_error(name + " has an unknown outcome")
    counts = data.get("counts")
    if not isinstance(counts, dict):
        raise state_error(name + " has no counts")
    for count_name in count_names(command):
        if not is_int(counts.get(count_name)):
            raise state_error(name + " lacks the count " + count_name)
        run.counts[count_name] = counts[count_name]
    return run


def print_runs(store):
    for run in store.load_runs():
        say(str(run.number) + " " + run.command + " " + run.outcome + " " + summary(run))
    return 0
