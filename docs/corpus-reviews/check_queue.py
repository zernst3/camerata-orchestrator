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
ENTRY_KEYS = {"rule", "rule_version", "verdict", "reason", "replaced_by", "since", "sources", "not_opened"}
SOURCE_KEYS = {"title", "address", "version", "read_on"}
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


def tables(entry, key, keys, problems):
    """The tables under `key`, each checked to hold exactly `keys` as non-empty text."""
    found = entry.get(key, [])
    if not isinstance(found, list) or not all(isinstance(t, dict) for t in found):
        problems.append(f"{key} must be written as [[entry.{key}]]")
        return []
    for table in found:
        if set(table) != keys or not all(text(v) for v in table.values()):
            problems.append(f"each [[entry.{key}]] needs exactly {', '.join(sorted(keys))} as text")
    return found


def check_entry(entry, corpus):
    problems = []
    rule, verdict = entry.get("rule"), entry.get("verdict")
    if unknown := set(entry) - ENTRY_KEYS:
        problems.append(f"unknown field: {', '.join(sorted(unknown))}")
    if rule not in corpus:
        problems.append("no such rule in this domain")
    elif entry.get("rule_version") != corpus[rule]:
        problems.append(f"rule_version is {entry.get('rule_version')}, the corpus has {corpus[rule]}")
    if verdict not in VERDICTS:
        problems.append(f"verdict must be one of {', '.join(VERDICTS)}")
    if not text(entry.get("reason")):
        problems.append("reason is missing")
    for key in ("replaced_by", "since"):
        if (verdict == "SHIFTED") != text(entry.get(key)):
            problems.append(f"{key} is required for SHIFTED and only allowed there")
    sources = tables(entry, "sources", SOURCE_KEYS, problems)
    tables(entry, "not_opened", NOT_OPENED_KEYS, problems)
    if verdict in ("CURRENT", "SHIFTED") and not sources:
        problems.append(f"{verdict} needs at least one opened source")
    for source in sources:
        if not str(source.get("address", "")).startswith("https://"):
            problems.append("a source address must be a full https:// address")
        if not is_day(source.get("read_on")):
            problems.append("read_on must be a real day, YYYY-MM-DD, not in the future")
    if any(c in s for s in strings(entry) for c in "\u2013\u2014"):
        problems.append("contains an em dash or an en dash")
    return problems


def check_file(path, partial):
    domain = path.stem
    corpus = {}
    for rule_file in sorted((PRINCIPLES / domain).rglob("*.toml")):
        rule = tomllib.loads(rule_file.read_text(encoding="utf-8"))
        corpus[rule["id"]] = rule["version"]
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
        problems += [f"{name}: {p}" for p in check_entry(entry, corpus)]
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
