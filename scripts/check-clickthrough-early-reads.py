#!/usr/bin/env python3
"""Fail when a click-through reads the page once, straight after something that redraws it.

  scripts/check-clickthrough-early-reads.py [<tests folder>]

A read (`text`, `js_string`, `js_bool`, a count) looks at the page as it is at that moment. After an
open, a press, a drag or a restart the page is still drawing, so a read there passes on a fast machine and
fails on a loaded one. The first look after such a step has to be a wait: `Stack::wait_for`,
`Stack::wait_text`, `Stack::wait_reads` or another `wait_...`. See docs/UI_TESTING.md, "Reading".

Each function is followed from top to bottom. A call that redraws makes the page unsettled, a wait
settles it, and a read of an unsettled page is named with its line. A function of the tests that
reads, redraws or waits counts as that where it is called, except that one named `open...` or
`restart...` always leaves the page unsettled: what it waited for is not what the caller reads.
What the check cannot see is a wait for something else than what is read next.

A read that has to happen at once says why on its line or the line above:
  // read at once: <why>
Exit 0 when nothing is found, 1 when something is, 2 when there is nothing to check. Standard
library only.
"""

import pathlib
import re
import sys

ACT, WAIT, READ = "act", "wait", "read"
# The harness's own calls (`crates/ui/tests/clickthrough/support.rs`).
CALLS = {
    ACT: "click click_with click_in key ctrl_key press_at type_into reload drag load_page load_page_with "
    "restart_app close_undo_windows script_platform press_target press press_in_row click_row "
    "click_in_row".split(),
    WAIT: "settle gate gate_exact gate_row gate_on gate_in_row".split(),
    READ: "text js js_string js_bool page_text strip toasts error_toasts".split(),
}
KIND = {name: kind for kind, names in CALLS.items() for name in names}
# A script that presses is a press, not a read: the app redraws after it.
CHANGES = re.compile(r"\.click\(|dispatchEvent|\.focus\(|setTimeout")
# One that plants something in the page itself is done when it returns.
PLANTS = re.compile(r"addEventListener|replaceWith|appendChild|insertBefore")
# What a script asks of the browser itself is there from the first line of the page.
BROWSER = re.compile(r"localStorage|sessionStorage|document\.cookie|window\.|T\.frames")
SCREEN = re.compile(r"T\.(?!frames)|querySelector|innerText|getElementById")
OF_A_TYPE = re.compile(r"[A-Z]\w*::$")
CLOSURE = re.compile(r"\blet\s+([a-z_][a-z0-9_]*)\s*=\s*(?:move\s+)?\|[^|]*\|\s*")
EXCUSE = re.compile(r"//\s*read at once: \S")
CALL = re.compile(r"(?P<dot>\.|::)?\b(?P<name>[a-z_][a-z0-9_]*)\s*\(")
POLL = re.compile(r"\b(while|until)\b[^;{}]*$")


def blank(source):
    """`source` with comments and the insides of strings blanked, same length and lines, and the
    strings as {offset of the opening quote: text}."""
    out, strings, i = list(source), {}, 0

    def wipe(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < len(source):
        two = source[i : i + 2]
        raw = re.compile(r'b?r(#*)"').match(source, i)
        if two == "//":
            end = source.find("\n", i)
            end = len(source) if end < 0 else end
            wipe(i, end)
            i = end
        elif two == "/*":
            end = source.find("*/", i)
            end = len(source) if end < 0 else end + 2
            wipe(i, end)
            i = end
        elif raw and (i == 0 or not (source[i - 1].isalnum() or source[i - 1] == "_")):
            end = source.find('"' + raw[1], raw.end())
            end = len(source) if end < 0 else end
            strings[raw.end() - 1] = source[raw.end() : end]
            wipe(raw.end(), end)
            i = end + 1 + len(raw[1])
        elif source[i] == '"':
            end = i + 1
            while end < len(source) and source[end] != '"':
                end += 2 if source[end] == "\\" else 1
            strings[i] = source[i + 1 : end]
            wipe(i + 1, min(end, len(source)))
            i = end + 1
        else:
            char = re.compile(r"'(\\.[^']*|[^\\'])'").match(source, i)
            if char:
                wipe(i + 1, char.end() - 1)
                i = char.end()
            else:
                i += 1
    return "".join(out), strings


def closing(code, at, pair="()"):
    """The offset of the bracket that closes the one at `at`."""
    depth = 0
    for k in range(at, len(code)):
        if code[k] == pair[0]:
            depth += 1
        elif code[k] == pair[1]:
            depth -= 1
            if depth == 0:
                return k
    return len(code)


def functions(code):
    """Each function, as (name, start of its body, end of it)."""
    for m in re.finditer(r"\bfn\s+([a-z_][a-z0-9_]*)", code):
        params = code.find("(", m.end())
        body = re.compile(r"[{;]").search(code, closing(code, params))
        if body and body[0] == "{":
            yield m[1], body.start(), closing(code, body.start(), "{}")


def closures(code, start, end):
    """Each closure given a name inside a body, as [`functions`] gives a function."""
    for m in CLOSURE.finditer(code, start, end):
        if code[m.end() : m.end() + 1] == "{":
            yield m[1], m.end(), closing(code, m.end(), "{}")
        else:
            yield m[1], m.end(), statement_end(code, m.end())


def statement_end(code, at):
    """The offset of the `;` that ends the statement holding `at`."""
    depth = 0
    for k in range(at, len(code)):
        if code[k] in "([{":
            depth += 1
        elif code[k] in ")]}":
            depth -= 1
        elif code[k] == ";" and depth <= 0:
            return k
    return len(code)


def is_statement(code, start, name_at, close):
    """Whether the call is a statement of its own (`stack.js(..);`), its value not looked at."""
    head = re.search(r"([;{}])\s*[a-z_][a-z0-9_.]*\s*\.\s*$", code[start:name_at])
    return bool(head) and code[close + 1 : close + 2] == ";"


def events(code, strings, start, end, helpers):
    """The page events of a body in the order they run, as (offset, kind). What a named closure
    does counts where it is called, and what a wait's own arguments do is part of the wait."""
    inner = []
    helpers = dict(helpers)
    for name, a, b in closures(code, start, end):
        helpers[name] = summary(events(code, strings, a, b, helpers))
        inner.append((a, b))
    found = []
    for m in CALL.finditer(code, start, end):
        name, dot = m["name"], m["dot"]
        at, close = m.start("name"), closing(code, m.end() - 1)
        if re.search(r"\bfn\s+$", code[max(0, at - 8) : at]):
            continue
        if any(a <= at < b for a, b in inner):
            continue
        kinds = []
        if re.match(r"(open|restart)(_|$)", name):
            kinds = [ACT] if dot or name in helpers else []
        elif name.startswith("wait_"):
            kinds = [WAIT]
        elif dot == "." and name in KIND:
            kinds = [KIND[name]]
        elif dot != "." and name in helpers and not OF_A_TYPE.search(code[start:at]):
            kinds = helpers[name]
        if kinds == [READ] and dot == ".":
            said = " ".join(t for q, t in strings.items() if m.end() <= q < close)
            if CHANGES.search(said):
                kinds = [ACT]
            elif PLANTS.search(said) or is_statement(code, start, at, close):
                kinds = []
            elif BROWSER.search(said) and not SCREEN.search(said):
                kinds = []
            elif POLL.search(code[start:at]):
                kinds = [WAIT]
        if kinds:
            found.append((close, at, kinds))
    waits = [(at, close) for close, at, kinds in found if kinds == [WAIT]]
    # A call acts once its arguments are made, so what is inside them comes first.
    return [
        (at, kind)
        for close, at, kinds in sorted(found)
        if not any(a < at < b for a, b in waits)
        for kind in kinds
    ]


def summary(evs):
    """What a function is to its caller: a read when it reads before it waits, then its last act
    or wait."""
    kinds = [k for _, k in evs]
    last = next((k for k in reversed(kinds) if k != READ), None)
    return ([READ] if kinds[:1] == [READ] else []) + ([last] if last else [])


def main():
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "crates/ui/tests")
    files = sorted(root.glob("clickthrough*.rs")) + sorted(root.glob("clickthrough/**/*.rs"))
    # The harness itself is where the waits are made.
    files = [f for f in files if f.name != "support.rs"]
    if not files:
        print(f"check-clickthrough-early-reads: no click-through under {root}", file=sys.stderr)
        return 2
    parsed = {}
    for f in files:
        source = f.read_text(encoding="utf-8", errors="replace")
        code, strings = blank(source)
        parsed[f] = (source.split("\n"), code, strings, list(functions(code)))
    # What each function of the tests does last, until nothing changes (one may call another).
    # A name means the function of its own file first: two files may use one name for two things.
    every, own = {}, {f: {} for f in parsed}
    for _ in range(6):
        for f, (_, code, strings, fns) in parsed.items():
            for name, a, b in fns:
                own[f][name] = summary(events(code, strings, a, b, {**every, **own[f]}))
        every = {name: kinds for of_file in own.values() for name, kinds in of_file.items()}
    bad = 0
    for f, (lines, code, strings, fns) in parsed.items():
        for name, a, b in fns:
            unsettled = None
            for at, kind in events(code, strings, a, b, {**every, **own[f]}):
                if kind != READ:
                    unsettled = at if kind == ACT else None
                elif unsettled is not None:
                    n = code.count("\n", 0, at) + 1
                    if any(EXCUSE.search(x) for x in lines[max(0, n - 2) : n]):
                        continue
                    after = code.count("\n", 0, unsettled) + 1
                    print(f"{f}:{n}: {name} reads the page once after line {after} redrew it: "
                          f"{lines[n - 1].strip()}")
                    bad += 1
    if bad:
        print(f"check-clickthrough-early-reads: {bad} early read(s). Wait for what the test needs "
              "(Stack::wait_for, wait_text, wait_reads), or say `// read at once: <why>`.",
              file=sys.stderr)
        return 1
    print(f"check-clickthrough-early-reads: ok ({len(files)} files)")
    return 0


sys.exit(main())
