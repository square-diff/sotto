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


def _apply(config, store, run, order, reply):
    """Store and report the final result of a submission; True if the run must stop."""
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
    return runlog.note(run, config, order.id, order.state, order.state, failed)


def _submit_group(config, api, group, replies):
    """Send a group until every order has a final reply; False if the key was refused.

    replies maps order ids to final replies; orders without one keep their state.
    """
    waiting = list(group)
    tries = 0
    while len(waiting) > 0:
        tries = tries + 1
        bodies = []
        for order in waiting:
            order.attempts = order.attempts + 1
            body = model.api_body(order, config)
            body["key"] = model.idempotency_key(order)
            bodies.append(body)
        batch = client.submit_batch(api, bodies)
        if batch.auth:
            return False
        again = []
        for order in waiting:
            reply = batch.whole
            if reply is None:
                reply = batch.replies.get(order.id)
            if reply is None:
                reply = client.Reply(client.TRANSIENT)
                reply.detail = "no result in the batch answer"
            if reply.kind != client.TRANSIENT:
                replies[order.id] = reply
                continue
            warn(order.id + ": attempt " + str(tries) + " failed: " + reply.detail)
            if tries >= config.max_attempts:
                replies[order.id] = reply
            else:
                again.append(order)
        waiting = again
        if len(waiting) > 0:
            _wait(config, tries)
    return True


def _send_groups(config, store, pending, api, run):
    start = 0
    while start < len(pending):
        group = pending[start:start + config.batch_size]
        start = start + config.batch_size
        replies = {}
        accepted = _submit_group(config, api, group, replies)
        stop = False
        # Results are stored in id order, whichever request brought them.
        for order in group:
            if order.id in replies:
                if _apply(config, store, run, order, replies[order.id]):
                    stop = True
            else:
                store.save_order(order)
        if not accepted:
            run.outcome = runlog.AUTH
            return
        if stop:
            return


def send(config, store, orders, api):
    run = runlog.Run(runlog.SEND, key_id(api.key))
    pending = []
    for order in orders:
        if order.state == model.PENDING:
            pending.append(order)
    if config.batch_size > 1:
        _send_groups(config, store, pending, api, run)
        return _end(store, run, run.counts["failed"])
    for order in pending:
        reply = _submit_with_retry(config, api, order)
        if reply.kind == client.AUTH:
            store.save_order(order)
            run.outcome = runlog.AUTH
            break
        if _apply(config, store, run, order, reply):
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
