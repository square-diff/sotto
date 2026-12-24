"""The two commands that talk to the API: send and check."""

import time

import client
from errors import EXIT_OK, EXIT_PARTIAL, auth_error
import model
import runlog
from util import key_id, warn


def _wait(config, attempts_made):
    milliseconds = config.retry_wait_ms * attempts_made
    if milliseconds > 0:
        time.sleep(milliseconds / 1000.0)


def _submit_with_retry(config, api, order):
    body = model.api_body(order, config)
    key = model.idempotency_key(order)
    tries = 0
    while True:
        tries = tries + 1
        order.attempts = order.attempts + 1
        reply = client.submit(api, body, key)
        if reply.kind != client.TRANSIENT:
            return reply
        warn(order.id + ": attempt " + str(tries) + " failed: " + reply.detail)
        if tries >= config.max_attempts:
            return reply
        _wait(config, tries)


def _end(store, run, failures):
    runlog.finish(store, run)
    if run.outcome == runlog.AUTH:
        raise auth_error("the API refused the key")
    if failures > 0:
        return EXIT_PARTIAL
    return EXIT_OK


def send(config, store, orders, api):
    run = runlog.Run(runlog.SEND, key_id(api.key))
    for order in orders:
        if order.state != model.PENDING:
            continue
        reply = _submit_with_retry(config, api, order)
        if reply.kind == client.AUTH:
            store.save_order(order)
            run.outcome = runlog.AUTH
            break
        if reply.kind == client.OK:
            order.remote_id = reply.remote_id
            order.receipt = reply.receipt
            store.transition(order, model.SENT)
        elif reply.kind == client.REJECTED:
            order.reason = reply.reason
            store.transition(order, model.REJECTED)
        else:
            store.transition(order, model.FAILED)
        failed = order.state == model.FAILED
        if runlog.note(run, config, order.id, order.state, order.state, failed):
            break
    return _end(store, run, run.counts["failed"])


def _status_with_retry(config, api, order):
    tries = 0
    while True:
        tries = tries + 1
        reply = client.fetch_status(api, order.remote_id, order.receipt)
        if reply.kind != client.TRANSIENT:
            return reply
        warn(order.id + ": attempt " + str(tries) + " failed: " + reply.detail)
        if tries >= config.max_attempts:
            return reply
        _wait(config, tries)


def check(config, store, orders, api):
    run = runlog.Run(runlog.CHECK, key_id(api.key))
    for order in orders:
        if order.state != model.SENT:
            continue
        reply = _status_with_retry(config, api, order)
        if reply.kind == client.AUTH:
            run.outcome = runlog.AUTH
            break
        if reply.kind != client.OK:
            stop = runlog.note(run, config, order.id, "error", "errors", True)
        elif reply.status == "confirmed":
            store.transition(order, model.CONFIRMED)
            stop = runlog.note(run, config, order.id, "confirmed", "confirmed", False)
        elif reply.status == "rejected":
            order.reason = reply.reason
            store.transition(order, model.REJECTED)
            stop = runlog.note(run, config, order.id, "rejected", "rejected", False)
        else:
            stop = runlog.note(run, config, order.id, "waiting", "waiting", False)
        if stop:
            break
    return _end(store, run, run.counts["errors"])
