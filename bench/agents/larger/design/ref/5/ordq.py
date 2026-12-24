#!/usr/bin/env python3
"""ordq - keeps a queue of customer orders and submits them to the order API."""

import os
import sys

import commands
import config as config_module
from errors import AppError, usage_error
import report
import runlog
from store import Store
import util

KEY_VARIABLE = "ORDQ_API_KEY"
CHANGING = ["import", "send", "check", "cancel", "retry", "purge", "release"]
READING = ["list", "show", "report", "log", "runs", "whoami"]
NEEDS_KEY = ["send", "check", "whoami"]
ONE_ARGUMENT = ["import", "show", "cancel", "retry", "release"]
NO_ARGUMENTS = ["send", "check", "purge", "report", "runs", "whoami"]


def _check_arguments(command, rest):
    if command in ONE_ARGUMENT and len(rest) != 1:
        raise usage_error(command + " takes exactly one argument")
    if command in NO_ARGUMENTS and len(rest) != 0:
        raise usage_error(command + " takes no arguments")
    if command == "log" and len(rest) > 1:
        raise usage_error("log takes at most one argument")
    if command == "list" and len(rest) != 0:
        if len(rest) != 2 or rest[0] != "--state":
            raise usage_error("usage: list [--state STATE]")


def _run_changing(command, rest, config, store, key):
    orders = store.load_orders(config)
    if command == "import":
        return commands.import_orders(config, store, rest[0])
    if command == "cancel":
        return commands.cancel(store, orders, rest[0])
    if command == "release":
        return commands.release(store, orders, rest[0])
    if command == "retry":
        return commands.retry(store, orders, rest[0])
    if command == "purge":
        return commands.purge(store, orders)
    # Only send and check need the HTTP client.
    import client
    import sender

    api = client.Api(config.api_url, key, config.timeout_ms)
    for order in orders:
        if order.receipt != "":
            api.secrets.append(order.receipt)
    if command == "send":
        return sender.send(config, store, orders, api)
    return sender.check(config, store, orders, api)


def _run_reading(command, rest, config, store, key):
    if command == "whoami":
        util.say(util.key_id(key))
        return 0
    if command == "log":
        if len(rest) == 1:
            return report.log(store, rest[0])
        return report.log(store, "")
    if command == "runs":
        return runlog.print_runs(store)
    orders = store.load_orders(config)
    if command == "list":
        if len(rest) == 2:
            return report.list_orders(config, orders, rest[1])
        return report.list_orders(config, orders, "")
    if command == "show":
        return report.show(config, orders, rest[0])
    return report.report(config, orders)


def run(arguments):
    config_path = config_module.DEFAULT_PATH
    if len(arguments) >= 1 and arguments[0] == "--config":
        if len(arguments) < 2:
            raise usage_error("--config needs a file name")
        config_path = arguments[1]
        arguments = arguments[2:]
    if len(arguments) == 0:
        raise usage_error("usage: ordq [--config FILE] COMMAND [ARGS]")
    command = arguments[0]
    rest = arguments[1:]
    if command not in CHANGING and command not in READING:
        raise usage_error("unknown command " + command)
    _check_arguments(command, rest)
    config = config_module.load(config_path)
    key = ""
    if command in NEEDS_KEY:
        key = os.environ.get(KEY_VARIABLE, "")
        if key == "":
            raise usage_error(KEY_VARIABLE + " is not set")
    store = Store(config.state_dir)
    if command in READING:
        return _run_reading(command, rest, config, store, key)
    store.prepare()
    store.acquire_lock()
    try:
        return _run_changing(command, rest, config, store, key)
    finally:
        store.release_lock()


def main(arguments):
    try:
        return run(arguments)
    except AppError as error:
        sys.stderr.write("ordq: " + error.message + "\n")
        return error.code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
