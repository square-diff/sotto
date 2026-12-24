import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib import *

import json

EXAMPLE = '{"id": 1, "user": {"name": "ann"}, "active": true}\n{"id": 2, "user": null}\n'


def alive(ctx):
    """Guard for cases that expect no output: the program must at least print one field."""
    ok(ctx.run("id", stdin='{"id": 1}\n'), "1\n")


@case("basic-single-field")
def _(ctx):
    ok(ctx.run("id", stdin='{"id": 1}\n'), "1\n")


@case("basic-two-fields")
def _(ctx):
    ok(ctx.run("id", "name", stdin='{"id": 17, "name": "ann lee", "x": 0}\n'), "17\tann lee\n")


@case("basic-nested-path")
def _(ctx):
    ok(ctx.run("user.name", "user.address.city",
               stdin='{"user": {"name": "ann", "address": {"city": "Oslo", "zip": "0150"}}}\n'),
       "ann\tOslo\n")


@case("basic-several-lines")
def _(ctx):
    ok(ctx.run("n", "s", stdin='{"n": 1, "s": "a"}\n{"s": "b", "n": 2}\n{"n": 3, "s": "c"}\n'),
       "1\ta\n2\tb\n3\tc\n")


@case("basic-argument-order-and-repeats")
def _(ctx):
    ok(ctx.run("b", "a", "b", stdin='{"a": 1, "b": 2}\n'), "2\t1\t2\n")


@case("basic-example")
def _(ctx):
    ok(ctx.run("id", "user.name", "active", stdin=EXAMPLE), "1\tann\ttrue\n2\t\t\n")


@case("edge-empty-input")
def _(ctx):
    ok(ctx.run("id", stdin=""), "")
    alive(ctx)


@case("edge-blank-lines-skipped")
def _(ctx):
    ok(ctx.run("a", stdin='{"a": 1}\n\n   \n{"a": 2}\n\n'), "1\n2\n")


@case("edge-no-final-newline")
def _(ctx):
    ok(ctx.run("a", stdin='{"a": 1}\n{"a": 2}'), "1\n2\n")


@case("edge-missing-key")
def _(ctx):
    ok(ctx.run("a", "b", "c.d", stdin='{"a": 1, "c": {}}\n{}\n'), "1\t\t\n\t\t\n")


@case("edge-null-true-false")
def _(ctx):
    ok(ctx.run("a", "b", "c", stdin='{"a": null, "b": true, "c": false}\n'), "null\ttrue\tfalse\n")


@case("edge-zero-negative-and-large")
def _(ctx):
    ok(ctx.run("a", "b", "c", "d", stdin='{"a": 0, "b": -42, "c": 123456789012345, "d": 1}\n'),
       "0\t-42\t123456789012345\t1\n")


@case("edge-path-through-non-object")
def _(ctx):
    ok(ctx.run("a.x", "b.x", "c.x", "d.x", "e.x.y",
               stdin='{"a": "text", "b": null, "c": [1], "d": 5, "e": {"x": true}}\n'), "\t\t\t\t\n")


@case("edge-string-escapes")
def _(ctx):
    line = json.dumps({"s": "a\tb\nc\\d\re", "t": "\\n"}) + "\n"
    ok(ctx.run("s", "t", stdin=line), "a\\tb\\nc\\\\d\\re\t\\\\n\n")


@case("edge-strings-printed-unquoted")
def _(ctx):
    ok(ctx.run("a", "b", "c", "d", stdin='{"a": "007", "b": "", "c": "true", "d": "x \\"y\\" z"}\n'),
       '007\t\ttrue\tx "y" z\n')


@case("edge-json-escapes-and-spacing")
def _(ctx):
    ok(ctx.run("a", "b", stdin='  {"a":"\\u0041\\u0062","b" : "x\\/y" }  \n{ "a" :1,"b":2}\n'),
       "Ab\tx/y\n1\t2\n")


@case("edge-object-or-array-value")
def _(ctx):
    err(ctx.run("a", stdin='{"a": 1}\n{"a": {"b": 1}}\n'))
    err(ctx.run("a", stdin='{"a": 1}\n{"a": [1]}\n'))


@case("edge-invalid-json-after-good-line")
def _(ctx):
    err(ctx.run("a", stdin='{"a": 1}\n{"a": \n'))
    err(ctx.run("a", stdin='{"a": 1}\n{"a": 2} trailing\n'))


@case("edge-line-is-not-an-object")
def _(ctx):
    for line in ("[1, 2]", '"x"', "5", "null"):
        err(ctx.run("a", stdin='{"a": 1}\n%s\n' % line))


@case("edge-invalid-arguments")
def _(ctx):
    err(ctx.run(stdin='{"a": 1}\n'))
    for path in ("a..b", "", ".a", "a."):
        err(ctx.run("a", path, stdin='{"a": 1}\n'))


main("12")
