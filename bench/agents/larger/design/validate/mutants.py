"""Wrong versions of the reference programs.

Each entry: (level, name, file, old text, new text, case filter). The patch replaces the one
occurrence of the old text in ref/<level>/<file>. Every mutant is one mistake a
hurried engineer could make and must fail at least one hidden case at its level.
"""

M = []


def m(level, name, file, old, new, only=""):
    """only: run just the hidden cases whose name contains this text (default: c<level>-)."""
    M.append((level, name, file, old, new, only or "c%d-" % level))


# --- change 1 ---------------------------------------------------------------
m(1, "hold-boundary-inclusive", "model.py",
  "order.total > config.hold_above", "order.total >= config.hold_above")
m(1, "report-forgets-held", "report.py",
  "    model.HELD, model.PENDING, model.SENT,", "    model.PENDING, model.SENT,")
m(1, "report-held-last", "report.py",
  "    model.HELD, model.PENDING, model.SENT, model.CONFIRMED,\n"
  "    model.REJECTED, model.FAILED, model.CANCELLED,",
  "    model.PENDING, model.SENT, model.CONFIRMED,\n"
  "    model.REJECTED, model.FAILED, model.CANCELLED, model.HELD,")
m(1, "cancel-forgets-held", "model.py",
  "CANCELLABLE_STATES = [HELD, PENDING, FAILED]", "CANCELLABLE_STATES = [PENDING, FAILED]")
m(1, "release-not-journaled", "commands.py",
  "    store.transition(order, model.PENDING)\n    say(order.id + \" pending\")\n"
  "    return EXIT_OK\n\n\ndef retry",
  "    order.state = model.PENDING\n    store.save_order(order)\n"
  "    say(order.id + \" pending\")\n    return EXIT_OK\n\n\ndef retry")
m(1, "import-prints-imported-for-held", "commands.py",
  "        if order.state == model.HELD:\n            say(order.id + \" held\")\n"
  "        else:\n            say(order.id + \" imported\")",
  "        say(order.id + \" imported\")")
m(1, "hold-above-not-validated", "config.py",
  "_number(data, \"hold_above\", HOLD_OFF, 0, MAX_ORDER_LIMIT)",
  "_number(data, \"hold_above\", HOLD_OFF, HOLD_OFF, MAX_ORDER_LIMIT)")
m(1, "release-from-any-open-state", "commands.py",
  "    if order.state != model.HELD:", "    if order.state in model.FINAL_STATES:")
m(1, "import-journals-pending", "commands.py",
  "store.append_journal(order.id, \"-\", order.state)",
  "store.append_journal(order.id, \"-\", model.PENDING)")

# --- change 2 ---------------------------------------------------------------
m(2, "zero-decimals-keep-the-point", "util.py",
  "    if decimals == 0:\n        return str(minor)\n", "")
m(2, "fraction-padded-to-two-digits", "util.py",
  "while len(text) < decimals:", "while len(text) < 2 and decimals > 0:")
m(2, "report-still-two-decimals", "report.py",
  "amount = format_amount(total, config.decimals[currency])",
  "amount = format_amount(total, 2)")
m(2, "show-still-two-decimals", "report.py",
  "say(\"total: \" + _amount(config, order))",
  "say(\"total: \" + format_amount(order.total, 2))")
m(2, "old-state-total-not-read", "model.py",
  "    total_name = \"total_cents\"\n    if \"v\" in data:",
  "    total_name = \"total_minor\"\n    if \"v\" in data:")
m(2, "old-state-items-not-read", "model.py",
  "    unit_name = \"unit_cents\"\n", "    unit_name = \"unit_minor\"\n")
m(2, "body-without-decimals", "model.py",
  "        \"decimals\": config.decimals[order.currency],\n", "")
m(2, "body-items-keep-old-name", "model.py",
  "        items.append({\"sku\": item.sku, \"qty\": item.qty, \"unit_minor\": item.unit})\n"
  "    return {\n        \"id\": order.id,\n        \"customer\"",
  "        items.append({\"sku\": item.sku, \"qty\": item.qty, \"unit_cents\": item.unit})\n"
  "    return {\n        \"id\": order.id,\n        \"customer\"")
m(2, "item-with-both-names-accepted", "model.py",
  "    if len(found) != 1:\n        return None", "    if len(found) == 0:\n        return None")
m(2, "decimals-range-not-checked", "config.py",
  "if not is_int(decimals) or decimals < 0 or decimals > MAX_DECIMALS:",
  "if not is_int(decimals) or decimals < 0:")
m(2, "config-with-both-names-accepted", "config.py",
  "    if \"max_order_cents\" in data and \"max_order_minor\" in data:\n"
  "        raise config_error(\"max_order_cents is the old name of max_order_minor\")\n", "")
m(2, "old-import-name-dropped", "model.py",
  "[\"unit_minor\", \"unit_cents\"]", "[\"unit_minor\"]", only="c")
m(2, "state-items-keep-old-name", "model.py",
  "        items.append({\"sku\": item.sku, \"qty\": item.qty, \"unit_minor\": item.unit})\n"
  "    return {\n        \"v\": STATE_VERSION,",
  "        items.append({\"sku\": item.sku, \"qty\": item.qty, \"unit_cents\": item.unit})\n"
  "    return {\n        \"v\": STATE_VERSION,")

# --- change 3 ---------------------------------------------------------------
m(3, "send-auth-leaves-no-record", "sender.py",
  "            store.save_order(order)\n            run.outcome = runlog.AUTH\n            break",
  "            store.save_order(order)\n            raise auth_error(\"the API refused the key\")")
m(3, "check-auth-leaves-no-record", "sender.py",
  "        reply = _status_with_retry(config, api, order)\n        if reply.kind == client.AUTH:\n"
  "            run.outcome = runlog.AUTH\n            break",
  "        reply = _status_with_retry(config, api, order)\n        if reply.kind == client.AUTH:\n"
  "            raise auth_error(\"the API refused the key\")")
m(3, "no-summary-on-auth", "runlog.py",
  "    say(summary(run))\n    store.save_run(run)",
  "    if run.outcome != AUTH:\n        say(summary(run))\n    store.save_run(run)")
m(3, "count-never-starts-again", "runlog.py",
  "    else:\n        run.failures_in_a_row = 0\n", "")
m(3, "stops-one-order-late", "runlog.py",
  "run.failures_in_a_row >= config.stop_after:", "run.failures_in_a_row > config.stop_after:")
m(3, "runs-sorted-as-text", "store.py",
  "        numbers.sort()\n        return numbers",
  "        numbers.sort(key=str)\n        return numbers")
m(3, "check-ignores-stop-after", "sender.py",
  "        if stop:\n            break\n", "")
m(3, "stopped-run-recorded-complete", "runlog.py",
  "        run.outcome = STOPPED\n        return True", "        return True")
m(3, "rejected-counts-as-failure", "sender.py",
  "        failed = order.state == model.FAILED\n",
  "        failed = order.state != model.SENT\n")
m(3, "orders-in-record-miss-failures", "runlog.py",
  "    say(order_id + \" \" + word)\n    run.orders.append(order_id)\n",
  "    say(order_id + \" \" + word)\n    if not is_failure:\n        run.orders.append(order_id)\n")
m(3, "stop-after-range-unchecked", "config.py",
  "_number(data, \"stop_after\", 0, 0, 100)", "_number(data, \"stop_after\", 0, 0, 1000000)")
m(3, "auth-attempt-not-saved", "sender.py",
  "            store.save_order(order)\n            run.outcome = runlog.AUTH",
  "            run.outcome = runlog.AUTH")

# --- change 4 ---------------------------------------------------------------
WRAP = "((%s + 9223372036854775808) %% 18446744073709551616 - 9223372036854775808)"
m(4, "currency-total-plain-sum", "report.py",
  "            if order.currency == currency:\n                count = count + 1\n"
  "                total = add_checked(total, order.total)",
  "            if order.currency == currency:\n                count = count + 1\n"
  "                total = total + order.total")
m(4, "order-total-wraps-like-plain-64-bit", "model.py",
  "        total = add_checked(total, mul_checked(item.qty, item.unit))",
  "        total = " + WRAP % "total + item.qty * item.unit")
m(4, "product-unchecked-sum-checked", "model.py",
  "        total = add_checked(total, mul_checked(item.qty, item.unit))",
  "        total = add_checked(total, abs(" + WRAP % "item.qty * item.unit" + "))")
m(4, "hold-above-limit-not-raised", "config.py",
  "_number(data, \"hold_above\", HOLD_OFF, 0, MAX_ORDER_LIMIT)",
  "_number(data, \"hold_above\", HOLD_OFF, 0, 100000000000000000)")
m(4, "old-name-limit-not-raised", "config.py",
  "    limit = _number(data, \"max_order_cents\", config.max_order, 1, MAX_ORDER_LIMIT)",
  "    limit = _number(data, \"max_order_cents\", config.max_order, 1, 100000000000000000)")
m(4, "currency-total-skips-final-states", "report.py",
  "            if order.currency == currency:\n                count = count + 1",
  "            if order.currency == currency and order.state not in model.FINAL_STATES:\n"
  "                count = count + 1")
m(4, "unit-limit-not-raised", "model.py",
  "MAX_UNIT = 1000000000000", "MAX_UNIT = 1000000000")
m(4, "currency-total-for-empty-currencies", "report.py",
  "        if count > 0:\n            amount = format_amount(total, config.decimals[currency])\n"
  "            say(currency + \" total \"",
  "        if True:\n            amount = format_amount(total, config.decimals[currency])\n"
  "            say(currency + \" total \"")
m(4, "currency-total-two-decimals", "report.py",
  "            amount = format_amount(total, config.decimals[currency])\n"
  "            say(currency + \" total \"",
  "            amount = format_amount(total, 2)\n            say(currency + \" total \"")
m(4, "state-total-overflow-accepted", "model.py",
  "or order.total < 0 or order.total != items_total(items):",
  "or order.total != " + WRAP % "sum(i.qty * i.unit for i in items)" + ":")

# --- change 5 ---------------------------------------------------------------
m(5, "receipt-required-in-state-file", "model.py",
  "    if \"receipt\" in data:\n        order.receipt = _text_field(data, \"receipt\", name)",
  "    order.receipt = _text_field(data, \"receipt\", name)")
m(5, "reason-redacted-for-key-only", "client.py",
  "reply.reason = redact(_text(answer.data, \"reason\"), api.secrets)",
  "reply.reason = redact(_text(answer.data, \"reason\"), [api.key])")
m(5, "diagnostics-redacted-for-key-only", "client.py",
  "redact(message, api.secrets)", "redact(message, [api.key])")
m(5, "old-receipts-not-registered-as-secrets", "ordq.py",
  "    for order in orders:\n        if order.receipt != \"\":\n"
  "            api.secrets.append(order.receipt)\n", "")
m(5, "header-sent-even-when-empty", "client.py",
  "    if receipt != \"\":\n        headers[\"X-Receipt\"] = receipt",
  "    headers[\"X-Receipt\"] = receipt")
m(5, "show-prints-the-receipt", "report.py",
  "    if order.receipt != \"\":\n        say(\"receipt: yes\")\n    else:\n        say(\"receipt: no\")",
  "    if order.receipt != \"\":\n        say(\"receipt: \" + order.receipt)\n"
  "    else:\n        say(\"receipt: no\")")
m(5, "old-run-records-print-empty-key", "runlog.py",
  "NO_KEY_ID = \"-\"", "NO_KEY_ID = \"\"")
m(5, "whoami-works-without-key", "ordq.py",
  "NEEDS_KEY = [\"send\", \"check\", \"whoami\"]", "NEEDS_KEY = [\"send\", \"check\"]")
m(5, "receipt-only-from-201", "client.py",
  "        reply.receipt = _text(answer.data, \"receipt\")\n",
  "        if answer.status == 201:\n            reply.receipt = _text(answer.data, \"receipt\")\n")
m(5, "key-id-too-short", "util.py", "KEY_ID_LENGTH = 12", "KEY_ID_LENGTH = 8")
m(5, "check-records-lack-key-id", "sender.py",
  "run = runlog.Run(runlog.CHECK, key_id(api.key))", "run = runlog.Run(runlog.CHECK, \"-\")")
m(5, "receipt-dropped-when-order-saved-again", "sender.py",
  "            store.transition(order, model.CONFIRMED)",
  "            order.receipt = \"\"\n            store.transition(order, model.CONFIRMED)")
m(5, "show-line-in-wrong-place", "report.py",
  "    say(\"attempts: \" + str(order.attempts))\n    if order.receipt != \"\":\n"
  "        say(\"receipt: yes\")\n    else:\n        say(\"receipt: no\")\n"
  "    if order.remote_id != \"\":\n        say(\"remote_id: \" + order.remote_id)\n"
  "    if order.reason != \"\":\n        say(\"reason: \" + order.reason)\n",
  "    say(\"attempts: \" + str(order.attempts))\n"
  "    if order.remote_id != \"\":\n        say(\"remote_id: \" + order.remote_id)\n"
  "    if order.reason != \"\":\n        say(\"reason: \" + order.reason)\n"
  "    if order.receipt != \"\":\n        say(\"receipt: yes\")\n    else:\n        say(\"receipt: no\")\n")

# --- change 6 ---------------------------------------------------------------
m(6, "results-stored-as-they-arrive", "sender.py",
  "        for order in group:\n            if order.id in replies:",
  "        for order in sorted(group, key=lambda o: o.attempts):\n            if order.id in replies:")
m(6, "whole-group-sent-again", "sender.py",
  "        waiting = again\n", "        waiting = list(group) if len(again) > 0 else []\n")
m(6, "missing-result-fails-at-once", "sender.py",
  "            if reply.kind != client.TRANSIENT:\n                replies[order.id] = reply\n"
  "                continue",
  "            if reply.kind != client.TRANSIENT or order.id not in batch.replies "
  "and batch.whole is None:\n                replies[order.id] = reply\n                continue")
m(6, "stop-leaves-the-group-at-once", "sender.py",
  "                if _apply(config, store, run, order, replies[order.id]):\n"
  "                    stop = True",
  "                if _apply(config, store, run, order, replies[order.id]):\n"
  "                    return")
m(6, "refusal-drops-results-already-received", "sender.py",
  "        accepted = _submit_group(config, api, group, replies)\n        stop = False",
  "        accepted = _submit_group(config, api, group, replies)\n        if not accepted:\n"
  "            for order in group:\n                store.save_order(order)\n"
  "            run.outcome = runlog.AUTH\n            return\n        stop = False")
m(6, "batch-bodies-without-key", "sender.py",
  "            body[\"key\"] = model.idempotency_key(order)\n", "")
m(6, "batch-results-lose-receipt", "client.py",
  "        reply = _judge_submit(api, Answer(status, result))\n        if reply.kind == AUTH:",
  "        fields = {\"remote_id\": result.get(\"remote_id\"), \"error\": result.get(\"error\")}\n"
  "        reply = _judge_submit(api, Answer(status, fields))\n        if reply.kind == AUTH:")
m(6, "batch-endpoint-also-for-size-one", "sender.py",
  "    if config.batch_size > 1:", "    if config.batch_size >= 1:", only="c0-send-basic")
m(6, "attempt-counted-once-per-group", "sender.py",
  "        for order in waiting:\n            order.attempts = order.attempts + 1\n",
  "        for order in waiting:\n            if tries == 1:\n"
  "                order.attempts = order.attempts + 1\n")
m(6, "stop-decided-by-count-at-group-end", "sender.py",
  "        if stop:\n            return\n",
  "        if config.stop_after > 0 and run.failures_in_a_row >= config.stop_after:\n"
  "            return\n")
m(6, "refused-attempt-not-saved-in-batch", "sender.py",
  "            else:\n                store.save_order(order)\n        if not accepted:",
  "        if not accepted:")
m(6, "groups-ignore-batch-size-limit", "config.py",
  "_number(data, \"batch_size\", 1, 1, 50)", "_number(data, \"batch_size\", 1, 0, 1000)")
m(6, "batch-keeps-idempotency-header", "client.py",
  "answer = _request(api, \"POST\", \"/v1/batch\", {}, {\"orders\": bodies})",
  "answer = _request(api, \"POST\", \"/v1/batch\", "
  "{\"Idempotency-Key\": bodies[0][\"key\"]}, {\"orders\": bodies})")
