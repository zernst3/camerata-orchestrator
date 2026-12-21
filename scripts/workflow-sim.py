"""Simulate how GitHub Actions treats one event for one workflow file (#1529).

Used by scripts/test-ci-triggers.sh, never by CI itself. It reads the workflow as JSON (the test
converts the YAML with ruby or python3) and an event description, and prints one JSON object:

  starts       whether the `on:` block starts a run for the event (event name, activity type and
               branch filters; a `pull_request` filter matches the base branch, `push` the pushed one)
  run_name     the run's name (the `run-name:` template), or null when the file has none
  group        the concurrency group, cancel the value of cancel-in-progress
  jobs         {job id: true when its `if:` lets it run}; a job that `needs:` a skipped or not
               running job is not followed here: only the job's own `if:` is evaluated

The expression language is the subset the workflows use: string literals, contexts
(github.*, inputs.*), == and != (strings compared case-insensitively, as GitHub does), !, &&, ||,
parentheses and the functions startsWith, endsWith, contains, format, always, cancelled, success.
Anything else is an error, so a test can never pass on an expression this file did not understand.
Kept to the python3 standard library.
"""

import fnmatch
import json
import re
import sys

TOKEN = re.compile(r"\s*(?:(?P<str>'(?:[^']|'')*')|(?P<num>\d+)|(?P<op>&&|\|\||==|!=|!|\(|\)|,)|(?P<id>[A-Za-z_][A-Za-z0-9_.-]*))")


def tokenize(text):
    pos, out = 0, []
    text = text.strip()
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m or m.end() == pos:
            raise ValueError("cannot read the expression at: %r" % text[pos:])
        pos = m.end()
        kind = m.lastgroup
        out.append((kind, m.group(kind)))
    return out


class Expr:
    def __init__(self, text, ctx):
        self.toks = tokenize(text)
        self.i = 0
        self.ctx = ctx

    def peek(self):
        return self.toks[self.i] if self.i < len(self.toks) else (None, None)

    def take(self, value=None):
        tok = self.peek()
        if value is not None and tok[1] != value:
            raise ValueError("expected %r, found %r" % (value, tok[1]))
        self.i += 1
        return tok

    def run(self):
        value = self.or_()
        if self.i != len(self.toks):
            raise ValueError("unread tokens: %r" % (self.toks[self.i:],))
        return value

    def or_(self):
        left = self.and_()
        while self.peek()[1] == "||":
            self.take()
            right = self.and_()
            left = left if truthy(left) else right
        return left

    def and_(self):
        left = self.cmp()
        while self.peek()[1] == "&&":
            self.take()
            right = self.cmp()
            left = right if truthy(left) else left
        return left

    def cmp(self):
        left = self.unary()
        while self.peek()[1] in ("==", "!="):
            op = self.take()[1]
            right = self.unary()
            same = equal(left, right)
            left = same if op == "==" else not same
        return left

    def unary(self):
        if self.peek()[1] == "!":
            self.take()
            return not truthy(self.unary())
        return self.atom()

    def atom(self):
        kind, value = self.take()
        if kind == "str":
            return value[1:-1].replace("''", "'")
        if kind == "num":
            return int(value)
        if value == "(":
            inner = self.or_()
            self.take(")")
            return inner
        if kind == "id":
            if value in ("true", "false"):
                return value == "true"
            if value == "null":
                return None
            if self.peek()[1] == "(":
                self.take("(")
                args = []
                if self.peek()[1] != ")":
                    args.append(self.or_())
                    while self.peek()[1] == ",":
                        self.take()
                        args.append(self.or_())
                self.take(")")
                return call(value, args)
            return lookup(self.ctx, value)
        raise ValueError("unexpected %r" % value)


def truthy(v):
    return not (v is None or v is False or v == "" or v == 0)


def text(v):
    if v is None:
        return ""
    if v is True:
        return "true"
    if v is False:
        return "false"
    return str(v)


def equal(a, b):
    if isinstance(a, str) and isinstance(b, str):
        return a.lower() == b.lower()
    return a == b


def call(name, args):
    low = name.lower()
    if low in ("always", "success"):
        return True
    if low == "cancelled":
        return False
    if low == "startswith":
        return text(args[0]).lower().startswith(text(args[1]).lower())
    if low == "endswith":
        return text(args[0]).lower().endswith(text(args[1]).lower())
    if low == "contains":
        return text(args[1]).lower() in text(args[0]).lower()
    if low == "format":
        out = text(args[0])
        for n, arg in enumerate(args[1:]):
            out = out.replace("{%d}" % n, text(arg))
        return out
    raise ValueError("unknown function %s" % name)


def lookup(ctx, path):
    node = ctx
    for part in path.split("."):
        if not isinstance(node, dict) or part not in node:
            return None
        node = node[part]
    return node


def expression(value, ctx):
    """An `if:` value: a bare expression or one wrapped in ${{ }}."""
    if isinstance(value, bool):
        return value
    s = str(value).strip()
    m = re.fullmatch(r"\$\{\{(.*)\}\}", s, re.S)
    return Expr(m.group(1) if m else s, ctx).run()


def template(value, ctx):
    """A string with ${{ }} parts (run-name, a concurrency group)."""
    if isinstance(value, bool):
        return value
    s = str(value)
    whole = re.fullmatch(r"\s*\$\{\{(.*)\}\}\s*", s, re.S)
    if whole and "${{" not in whole.group(1):
        return Expr(whole.group(1), ctx).run()
    return re.sub(r"\$\{\{(.*?)\}\}", lambda m: text(Expr(m.group(1), ctx).run()), s)


def branch_match(patterns, branch):
    return any(fnmatch.fnmatchcase(branch, p.replace("**", "*")) for p in patterns)


def starts(wf, ev):
    on = wf.get("on", wf.get("true"))
    if isinstance(on, str):
        on = {on: None}
    if isinstance(on, list):
        on = {k: None for k in on}
    if ev["event"] not in on:
        return False
    spec = on[ev["event"]] or {}
    if ev["event"] == "pull_request":
        types = spec.get("types", ["opened", "synchronize", "reopened"])
        if ev["action"] not in types:
            return False
        if "branches" in spec and not branch_match(spec["branches"], ev["base"]):
            return False
    if ev["event"] == "push" and "branches" in spec and not branch_match(spec["branches"], ev["branch"]):
        return False
    return True


def context(ev, wf):
    pr = ev["event"] == "pull_request"
    gh = {
        "event_name": ev["event"],
        "workflow": wf.get("name", ""),
        "ref": "refs/pull/%s/merge" % ev["pr"] if pr else "refs/heads/" + ev["branch"],
        "ref_name": "%s/merge" % ev["pr"] if pr else ev["branch"],
        "run_id": ev.get("run_id", "1000"),
        "base_ref": ev.get("base", "") if pr else "",
        "event": {},
    }
    if pr:
        gh["event"] = {"action": ev["action"], "pull_request": {"number": ev["pr"]}}
        if "label" in ev:
            gh["event"]["label"] = {"name": ev["label"]}
    return {"github": gh, "inputs": ev.get("inputs", {})}


def main():
    wf = json.load(open(sys.argv[1]))
    ev = json.loads(sys.argv[2])
    ctx = context(ev, wf)
    out = {"starts": starts(wf, ev), "run_name": None, "group": None, "cancel": None, "jobs": {}}
    if out["starts"]:
        if "run-name" in wf:
            out["run_name"] = text(template(wf["run-name"], ctx))
        conc = wf.get("concurrency")
        if isinstance(conc, dict):
            out["group"] = text(template(conc.get("group", ""), ctx))
            out["cancel"] = truthy(template(conc.get("cancel-in-progress", False), ctx))
        for job, spec in (wf.get("jobs") or {}).items():
            out["jobs"][job] = truthy(expression(spec["if"], ctx)) if "if" in spec else True
    print(json.dumps(out, sort_keys=True))


if __name__ == "__main__":
    main()
