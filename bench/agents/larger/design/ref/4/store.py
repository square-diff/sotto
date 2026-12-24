"""The state directory: order files, seen ids, journal and lock."""

import json
import os

from errors import EXIT_BUSY, AppError, state_error
import model
import runlog

SUFFIX = ".json"


class Store:
    def __init__(self, root):
        self.root = root
        self.orders_dir = os.path.join(root, "orders")
        self.seen_path = os.path.join(root, "seen.txt")
        self.journal_path = os.path.join(root, "journal.log")
        self.lock_path = os.path.join(root, "lock")
        self.runs_dir = os.path.join(root, "runs")

    def prepare(self):
        os.makedirs(self.orders_dir, exist_ok=True)

    def acquire_lock(self):
        if os.path.exists(self.lock_path):
            raise AppError(EXIT_BUSY, "another command holds " + self.lock_path)
        with open(self.lock_path, "w", encoding="utf-8") as handle:
            handle.write("locked\n")

    def release_lock(self):
        if os.path.exists(self.lock_path):
            os.remove(self.lock_path)

    def load_orders(self, config):
        """All orders, checked, sorted by id."""
        names = []
        if os.path.isdir(self.orders_dir):
            names = sorted(os.listdir(self.orders_dir))
        orders = []
        for name in names:
            if not name.endswith(SUFFIX):
                continue
            path = os.path.join(self.orders_dir, name)
            with open(path, "r", encoding="utf-8") as handle:
                text = handle.read()
            try:
                data = json.loads(text)
            except ValueError:
                raise state_error(name + " is not valid JSON")
            order_id = name[: len(name) - len(SUFFIX)]
            orders.append(model.from_state(data, order_id, config))
        orders.sort(key=_order_id)
        return orders

    def save_order(self, order):
        path = os.path.join(self.orders_dir, order.id + SUFFIX)
        write_atomic(path, json.dumps(model.to_state(order), sort_keys=True) + "\n")

    def remove_order(self, order_id):
        os.remove(os.path.join(self.orders_dir, order_id + SUFFIX))

    def transition(self, order, new_state):
        """Change the state of an order, save it and journal the change."""
        old_state = order.state
        order.state = new_state
        self.save_order(order)
        self.append_journal(order.id, old_state, new_state)

    def _run_numbers(self):
        numbers = []
        if os.path.isdir(self.runs_dir):
            for name in os.listdir(self.runs_dir):
                stem = name[: len(name) - len(SUFFIX)]
                if name.endswith(SUFFIX) and stem.isdigit():
                    numbers.append(int(stem))
        numbers.sort()
        return numbers

    def save_run(self, run):
        """Store the record of a run under the next free number."""
        numbers = self._run_numbers()
        run.number = 1
        if len(numbers) > 0:
            run.number = numbers[len(numbers) - 1] + 1
        os.makedirs(self.runs_dir, exist_ok=True)
        path = os.path.join(self.runs_dir, str(run.number) + SUFFIX)
        write_atomic(path, json.dumps(runlog.to_record(run), sort_keys=True) + "\n")

    def load_runs(self):
        runs = []
        for number in self._run_numbers():
            path = os.path.join(self.runs_dir, str(number) + SUFFIX)
            with open(path, "r", encoding="utf-8") as handle:
                text = handle.read()
            try:
                data = json.loads(text)
            except ValueError:
                raise state_error("runs/" + str(number) + SUFFIX + " is not valid JSON")
            runs.append(runlog.from_record(data, number))
        return runs

    def load_seen(self):
        return read_lines(self.seen_path)

    def save_seen(self, seen):
        text = ""
        for order_id in seen:
            text = text + order_id + "\n"
        write_atomic(self.seen_path, text)

    def read_journal(self):
        return read_lines(self.journal_path)

    def append_journal(self, order_id, old_state, new_state):
        lines = self.read_journal()
        seq = 1
        if len(lines) > 0:
            seq = int(lines[len(lines) - 1].split(" ")[0]) + 1
        line = str(seq) + " " + order_id + " " + old_state + " " + new_state
        with open(self.journal_path, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")


def _order_id(order):
    return order.id


def read_lines(path):
    """The non-empty lines of a text file; no lines if it does not exist."""
    if not os.path.exists(path):
        return []
    with open(path, "r", encoding="utf-8") as handle:
        lines = handle.read().split("\n")
    result = []
    for line in lines:
        if line != "":
            result.append(line)
    return result


def write_atomic(path, text):
    temporary = path + ".tmp"
    with open(temporary, "w", encoding="utf-8") as handle:
        handle.write(text)
    os.replace(temporary, path)
