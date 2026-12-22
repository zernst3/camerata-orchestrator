#!/usr/bin/env python3
"""Check review queue files against docs/corpus-reviews/<quarter>/FORMAT.md. No network."""

import datetime
import re
import sys
import tomllib
from collections import Counter
from pathlib import Path

PRINCIPLES = Path(__file__).resolve().parents[2] / "crates/rules/principles"
VERDICTS = ("CURRENT", "SHIFTED", "UNCERTAIN")
CAUSES = ("source not reached", "sources disagree", "no outside source", "inconclusive")
SERIOUSNESS = ("high", "medium", "low")
MARKS = ("Fact.", "Choice.", "Wording or source.")
SUPPORTS = ("yes", "partly", "no")
# Which verdicts each conditional field belongs to: required there, not allowed elsewhere.
CONDITIONAL = {
    "since": ("SHIFTED",),
    "should_say": ("SHIFTED",),
    "cause": ("UNCERTAIN",),
    "seriousness": ("SHIFTED", "UNCERTAIN"),
    "recommend": ("SHIFTED", "UNCERTAIN"),
}
ENTRY_KEYS = {"rule", "rule_version", "verdict", "reason", "sources", "not_opened", *CONDITIONAL}
SOURCE_KEYS = {"title", "address", "version", "read_on", "publisher", "supports"}
NOT_OPENED_KEYS = {"address", "why"}


def text(value):
    return isinstance(value, str) and bool(value.strip())


def is_day(value):
    if not text(value) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", value):
        return False
    try:
        return datetime.date.fromisoformat(value) <= datetime.date.today() + datetime.timedelta(days=1)
    except ValueError:
        return False


def strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)


def tables(entry, key, required, optional, problems):
    """The tables under `key`, each checked to hold the `required` fields and no unknown ones."""
    found = entry.get(key, [])
    if not isinstance(found, list) or not all(isinstance(t, dict) for t in found):
        problems.append(f"{key} must be written as [[entry.{key}]]")
        return []
    for table in found:
        name = f"[[entry.{key}]]"
        if absent := required - set(table):
            problems.append(f"{name} lacks {', '.join(sorted(absent))}")
        if unknown := set(table) - required - optional:
            problems.append(f"{name} has an unknown field: {', '.join(sorted(unknown))}")
        for field, value in table.items():
            if field != "publisher" and not text(value):
                problems.append(f"{name}: {field} must be text")
    return found


def check_source(source, problems):
    if not str(source.get("address", "")).startswith("https://"):
        problems.append("a source address must be a full https:// address")
    if not is_day(source.get("read_on")):
        problems.append("read_on must be a real day, YYYY-MM-DD, not in the future")
    if not isinstance(source.get("publisher"), bool):
        problems.append("publisher must be true or false, without quotes")
    if source.get("supports") not in SUPPORTS:
        problems.append(f"supports must be one of {', '.join(SUPPORTS)}")


def check_current(sources, not_opened, problems):
    if not_opened:
        problems.append("a page was not opened, so the verdict cannot be CURRENT")
    if not any(s.get("publisher") is True and s.get("supports") == "yes" for s in sources):
        problems.append("CURRENT needs a publisher's own page that supports the rule")
    if any(s.get("supports") == "no" for s in sources):
        problems.append("a page says no, so the verdict cannot be CURRENT")


def check_entry(entry, corpus, second_look=False):
    problems = []
    rule, verdict = entry.get("rule"), entry.get("verdict")
    if unknown := set(entry) - ENTRY_KEYS:
        problems.append(f"unknown field: {', '.join(sorted(unknown))}")
    if verdict not in VERDICTS:
        problems.append(f"verdict must be one of {', '.join(VERDICTS)}")
    if not text(entry.get("reason")):
        problems.append("reason is missing")
    for key, verdicts in CONDITIONAL.items():
        if verdict in verdicts and not text(entry.get(key)):
            problems.append(f"{verdict} needs {key}")
        elif verdict not in verdicts and key in entry:
            problems.append(f"{key} is not used with {verdict}")
    for key, allowed in (("cause", CAUSES), ("seriousness", SERIOUSNESS)):
        if key in entry and entry[key] not in allowed:
            problems.append(f"{key} must be one of {', '.join(allowed)}")

    if second_look and verdict in CONDITIONAL["recommend"] and not str(entry.get("recommend", "")).startswith(MARKS):
        problems.append(f"in a second look recommend starts with {' or '.join(MARKS)}")

    sources = tables(entry, "sources", SOURCE_KEYS, {"cited"}, problems)
    not_opened = tables(entry, "not_opened", NOT_OPENED_KEYS, set(), problems)
    for source in sources:
        check_source(source, problems)
    if verdict == "CURRENT":
        check_current(sources, not_opened, problems)
    if verdict == "SHIFTED" and not sources:
        problems.append("SHIFTED needs at least one opened page")

    if rule not in corpus:
        problems.append("no such rule in this domain")
    else:
        version, cited = corpus[rule]
        if entry.get("rule_version") != version:
            problems.append(f"rule_version is {entry.get('rule_version')}, the corpus has {version}")
        named = {t.get(k) for t in sources + not_opened for k in ("address", "cited")}
        problems += [f"cited address not in the record: {url}" for url in cited if url not in named]
    if any(c in s for s in strings(entry) for c in "\u2013\u2014"):
        problems.append("contains an em dash or an en dash")
    return problems


def check_file(path, partial):
    domain = path.stem
    corpus = {}
    for rule_file in sorted((PRINCIPLES / domain).rglob("*.toml")):
        rule = tomllib.loads(rule_file.read_text(encoding="utf-8"))
        cited = [s["url"].strip() for s in rule.get("sources", [])]
        corpus[rule["id"]] = (rule["version"], [u for u in cited if u.startswith("http")])
    if not corpus:
        return [f"'{domain}' is not a domain folder in {PRINCIPLES}"], ""
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as err:
        return [str(err)], ""
    entries = data.get("entry", [])
    if set(data) - {"entry"} or not isinstance(entries, list) or not all(isinstance(e, dict) for e in entries):
        return ["the file may hold only [[entry]] tables"], ""

    problems = []
    for number, entry in enumerate(entries, 1):
        name = entry.get("rule") or f"entry {number}"
        problems += [f"{name}: {p}" for p in check_entry(entry, corpus, path.parent.name.startswith("queue-"))]
    ids = [str(e.get("rule")) for e in entries]
    problems += [f"{r}: {n} entries, expected one" for r, n in Counter(ids).items() if n > 1]
    if ids != sorted(ids):
        problems.append("entries are not sorted by rule id")
    missing = sorted(set(corpus) - set(ids))
    if not partial:
        problems += [f"{r}: no entry" for r in missing]
    counts = Counter(str(e.get("verdict")) for e in entries)
    summary = ", ".join(f"{v} {counts[v]}" for v in VERDICTS)
    return problems, f"{summary}, {len(entries)} of {len(corpus)} rules"


def main(argv):
    partial = "--partial" in argv
    paths = [Path(a) for a in argv if a != "--partial"]
    if not paths:
        print("usage: check_queue.py [--partial] <queue file>...", file=sys.stderr)
        return 2
    failed = False
    for path in paths:
        problems, summary = check_file(path, partial)
        failed = failed or bool(problems)
        print(f"{path}: {summary or 'not readable'}")
        for problem in problems:
            print(f"  {problem}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
