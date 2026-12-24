"""The two commands that talk to the API: send and check."""

import time

import client
from errors import EXIT_OK, EXIT_PARTIAL, auth_error
import model
from util import say, warn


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


def send(config, store, orders, api):
    sent = 0
    rejected = 0
    failed = 0
    for order in orders:
        if order.state != model.PENDING:
            continue
        reply = _submit_with_retry(config, api, order)
        if reply.kind == client.AUTH:
            store.save_order(order)
            raise auth_error("the API refused the key")
        if reply.kind == client.OK:
            order.remote_id = reply.remote_id
            store.transition(order, model.SENT)
            sent = sent + 1
        elif reply.kind == client.REJECTED:
            order.reason = reply.reason
            store.transition(order, model.REJECTED)
            rejected = rejected + 1
        else:
            store.transition(order, model.FAILED)
            failed = failed + 1
        say(order.id + " " + order.state)
    say("sent=" + str(sent) + " rejected=" + str(rejected) + " failed=" + str(failed))
    if failed > 0:
        return EXIT_PARTIAL
    return EXIT_OK


def _status_with_retry(config, api, order):
    tries = 0
    while True:
        tries = tries + 1
        reply = client.fetch_status(api, order.remote_id)
        if reply.kind != client.TRANSIENT:
            return reply
        warn(order.id + ": attempt " + str(tries) + " failed: " + reply.detail)
        if tries >= config.max_attempts:
            return reply
        _wait(config, tries)


def check(config, store, orders, api):
    confirmed = 0
    rejected = 0
    waiting = 0
    errors = 0
    for order in orders:
        if order.state != model.SENT:
            continue
        reply = _status_with_retry(config, api, order)
        if reply.kind == client.AUTH:
            raise auth_error("the API refused the key")
        if reply.kind != client.OK:
            errors = errors + 1
            say(order.id + " error")
        elif reply.status == "confirmed":
            store.transition(order, model.CONFIRMED)
            confirmed = confirmed + 1
            say(order.id + " confirmed")
        elif reply.status == "rejected":
            order.reason = reply.reason
            store.transition(order, model.REJECTED)
            rejected = rejected + 1
            say(order.id + " rejected")
        else:
            waiting = waiting + 1
            say(order.id + " waiting")
    say(
        "confirmed=" + str(confirmed) + " rejected=" + str(rejected)
        + " waiting=" + str(waiting) + " errors=" + str(errors)
    )
    if errors > 0:
        return EXIT_PARTIAL
    return EXIT_OK
