#!/usr/bin/env python3
"""Merge a corpus review into two pages: the owner's table and the list of facts. Offline.

    python3 docs/corpus-reviews/owner_table.py docs/corpus-reviews/2027-Q1 [--ref BRANCH ...]

Reads from the review folder and from the same folder on every `--ref` (a branch not merged yet):

- `queue/*.toml`, the first look at each rule
- `queue-*/*.toml`, a second look by another session. It wins and the first verdict stays visible
- `fixes/*.md`, the lists of corrected rules, open choices and rules left out

`marks.toml` and `owner_notes.toml` add what those do not say. Writes `OWNER_TABLE.md` and `FACTS.md`.
Needs Python 3.11 or newer.
"""
import argparse
import re
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SERIOUS = {"high": 0, "medium": 1, "low": 2}
MARKS = ("Fact", "Choice", "Wording or source")
EFFECTS = {1: "correct code is no longer reported", 2: "a real problem is reported that was missed",
           3: "nothing changes in what is reported"}
RULE_ID = re.compile(r"\b[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+\b")
# The stacks after the rules `marks.toml` names, by how likely a small web app on Supabase has them.
STACKS = [("supabase",), ("javascript",), ("ui", "api-layer", "universal", "sql", "permissions", "testing"),
          ("ci-cd",), ("firebase", "ai-app", "fullstack", "integration", "concurrency"), ("python",),
          ("csharp", "go", "java", "ruby", "rust", "iac"), ("agentic", "process")]
OTHER_JS = re.compile(r"^JAVASCRIPT-(ANGULAR|VUE|NEST|REDUX|EXPRESS)-")


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


def read_files(folder, refs):
    """Every file of the review by its path in the folder. Two versions of one file are an error."""
    files = {p.relative_to(folder).as_posix(): p.read_text(encoding="utf-8")
             for p in sorted(folder.rglob("*")) if p.is_file()}
    origin = {}
    rel = folder.relative_to(ROOT).as_posix()
    for ref in refs:
        for name in git("ls-tree", "-r", "--name-only", ref, f"{rel}/").split():
            key = name.removeprefix(f"{rel}/")
            if not re.match(r"(queue[^/]*/.*\.toml|fixes/.*\.md)$", key):
                continue
            text = git("show", f"{ref}:{name}")
            if files.get(key, text) != text:
                sys.exit(f"{key}: two different files, the second on {ref}")
            files[key] = text
            origin[key] = (ref.removeprefix("origin/"), git("rev-parse", "--short=9", ref).strip())
    return files, origin


def load_records(files):
    first, second, domain = {}, {}, {}
    for name, text in sorted(files.items()):
        if not (name.startswith("queue") and name.endswith(".toml")):
            continue
        for e in tomllib.loads(text)["entry"]:
            into = first if name.startswith("queue/") else second
            if e["rule"] in into:
                sys.exit(f"{e['rule']}: two records of the same kind, the second in {name}")
            into[e["rule"]] = e
            domain[e["rule"]] = Path(name).stem
    if lost := sorted(set(second) - set(first)):
        sys.exit("a second look with no first record: " + ", ".join(lost))
    return first, second, domain


def split_row(line):
    return [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def effect_of(text):
    if m := re.search(r"\b([123])\b", text):
        return int(m[1])
    for number, words in ((1, "correct code"), (2, "real problem"), (3, "no")):
        if words in text.lower():
            return number
    sys.exit(f"no effect in: {text}")


def load_lists(files, known):
    """The tables of `fixes/*.md`: corrected rules, open questions and rules left out."""
    fixed, asked, left = {}, [], {}
    for name, text in sorted(files.items()):
        if not (name.startswith("fixes/") and name.endswith(".md")):
            continue
        area, part, head, lines = Path(name).stem, "", [], text.splitlines()
        for i, line in enumerate(lines):
            if line.startswith("#"):
                part, head = (line[3:] if line.startswith("## ") else part), []
            if not line.startswith("|") or re.match(r"\|[-| :]+$", line):
                continue
            if i + 1 < len(lines) and re.match(r"\|[-| :]+$", lines[i + 1]):
                head = split_row(line)
                continue
            row = dict(zip(head, split_row(line)))
            source = next((row[h] for h in head if h.startswith("Source")), "")
            named = row.get("Rule") or row.get("Question", "")
            rules = [r for r in dict.fromkeys(RULE_ID.findall(named)) if r in known]
            if part.startswith("Fixed"):
                for r in rules:
                    fixed.setdefault(r, []).append({"area": area, "before": row["Before"], "after": row["After"],
                                                    "source": source, "effect": effect_of(row[head[-1]])})
            elif part.startswith("Choices") and "Recommendation" in row:
                asked.append({"rules": rules, "area": area, "ask": row["Question"], "why": row["Why"],
                              "recommend": row["Recommendation"], "named": row.get("Rule", "")})
            elif part.startswith("Left out"):
                left.update({r: row["Why"] for r in rules})
    return fixed, asked, left


def cell(text):
    return " ".join(str(text).split()).replace("|", "\\|")


def load_corpus():
    base, rules = ROOT / "crates/rules/principles", {}
    for path in base.rglob("*.toml"):
        t = tomllib.loads(path.read_text(encoding="utf-8"))
        if "id" in t:
            rules[t["id"]] = {"domain": path.relative_to(base).parts[0],
                              "silent": t.get("kind") == "decision" or t.get("inspectable") is False}
    return rules


class Review:
    def __init__(self, folder, refs):
        files, self.origin = read_files(folder, refs)
        self.first, self.second, self.domain = load_records(files)
        self.fixed, self.asked, self.left = load_lists(files, self.first)
        self.notes = tomllib.loads(files["owner_notes.toml"])
        self.marks = tomllib.loads(files["marks.toml"])
        self.corpus = load_corpus()
        self.taken = {r: issue for issue, rules in self.marks["taken"].items() for r in rules}
        self.common = {r: i for i, r in enumerate(self.marks["common"])}
        named = set(self.taken) | set(self.common) | {r for key in ("less_safe", "security_less", "house") for r in self.marks[key]} | set(self.notes.get("rule", {}))
        named |= {r for group in ("mark", "effect") for rules in self.marks[group].values() for r in rules}
        if unknown := sorted(named - set(self.first)):
            sys.exit("marks.toml or owner_notes.toml names rules with no record: " + ", ".join(unknown))
        self.open = [r for r in self.first if self.record(r)["verdict"] != "CURRENT"]

    def record(self, rule):
        return self.second.get(rule) or self.first[rule]

    def advice(self, rule):
        text = self.record(rule).get("recommend") or self.notes.get("rule", {}).get(rule, {}).get("recommend", "")
        return re.sub(rf"^({'|'.join(MARKS)})\.\s*", "", text)

    def said_mark(self, rule):
        m = re.match(rf"({'|'.join(MARKS)})\b", self.record(rule).get("recommend", ""))
        return m and m[1]

    def mark(self, rule):
        """The mark of the record, else of the list that corrected or asks about the rule."""
        if said := self.said_mark(rule):
            return said
        for name, rules in self.marks["mark"].items():
            if rule in rules:
                return {"fact": "Fact", "choice": "Choice", "wording": "Wording or source"}[name]
        if rule in self.fixed:
            return "Fact" if self.effect(rule) < 3 else "Wording or source"
        if rule in self.marks["house"] or any(rule in q["rules"] for q in self.asked + self.notes["question"]):
            return "Choice"
        sys.exit(f"{rule}: no mark in its record, in a list or in marks.toml")

    def part(self, rule):
        """What a list has corrected so far when the rest of the record is still open."""
        return self.marks["partly"].get(self.fixed[rule][0]["area"]) if rule in self.fixed else None

    def effect(self, rule):
        named = self.named_effect(rule)
        if rule in self.fixed:
            listed = min(f["effect"] for f in self.fixed[rule])
            return min(listed, named) if self.part(rule) else listed
        return 3 if self.corpus[rule]["silent"] else named

    def named_effect(self, rule):
        return next((int(n) for n, rules in self.marks["effect"].items() if rule in rules), 3)

    def state(self, rule):
        if rule in self.taken:
            return f"changed by {self.taken[rule]}"
        if rule in self.marks["house"]:
            return "house rule, stays"
        if rule in self.marks["held"]["rules"]:
            return "held back by the PO"
        if part := self.part(rule):
            return f"{part} corrected, list `{self.fixed[rule][0]['area']}`, the rest is open"
        if rule in self.fixed:
            area = self.fixed[rule][0]["area"]
            return f"corrected, list `{area}`, " + ("approved" if area in self.marks["approved"] else "waits for the PO")
        return "open question" if self.mark(rule) == "Choice" else "not corrected yet"

    def rank(self, rule):
        """The more common the code in a small web app on Supabase, the lower."""
        if rule in self.common:
            return (-1, self.common[rule], rule)
        if OTHER_JS.match(rule):
            return (3.5, 0, rule)
        stack = next(i for i, names in enumerate(STACKS) if self.corpus[rule]["domain"] in names)
        serious = self.record(rule).get("seriousness") or self.notes.get("rule", {}).get(rule, {}).get("seriousness")
        return (stack, SERIOUS.get(serious, 1), rule)

    def looked_twice(self, rule):
        if rule in self.second:
            return "yes"
        if part := self.part(rule):
            return f"only for {part}"
        return "by the correcting session" if rule in self.fixed else "no"


def facts_page(rv, title):
    facts = [r for r in rv.first if r in rv.fixed or (r in rv.open and rv.mark(r) != "Choice")]
    rows = {n: sorted((r for r in facts if rv.effect(r) == n), key=rv.rank) for n in EFFECTS}
    head = ["| Rule | What it says today | What it says after | Source | Second session | Where it stands |",
            "|---|---|---|---|---|---|"]

    def line(r):
        before, after, source = [], [], []
        for f in rv.fixed.get(r, []):
            before.append(cell(f["before"]))
            after.append(cell(f["after"]))
            source.append(cell(f["source"]) + ", opened 2026-12-22")
        e = rv.record(r)
        if e["verdict"] == "SHIFTED" and (r not in rv.fixed or rv.part(r)):
            before.append(cell(e["reason"]))
            after.append(cell(e["should_say"]))
            source += [f"{s['address']} ({s['version']}), opened {s['read_on']}" for s in e.get("sources", [])
                       if s["supports"] != "yes"] or ["the pages in its record"]
        texts = " | ".join("<br>".join(dict.fromkeys(x)) for x in (before, after, source))
        return f"| {r} | {texts} | {rv.looked_twice(r)} | {rv.state(r)} |"

    out = [f"# Facts and wording, corpus review {title}", "",
           "Made by `owner_table.py`. Do not edit it by hand. Nothing here has changed a rule on feat.", "",
           "For a corrected rule the two texts come from the list of the session that corrected it. The lists",
           "named below also quote every changed sentence in full. For a rule that is not corrected yet the first",
           "text column says what is wrong and the second gives the replacement word for word.", ""]
    out += [f"- list `{Path(k).stem}`: `{k}` on `{b}` at {sha}" for k, (b, sha) in sorted(rv.origin.items()) if k.startswith("fixes/")]
    lone = [r for r in facts if r not in rv.second and (r not in rv.fixed or rv.part(r)) and rv.record(r)["verdict"] == "SHIFTED"]
    out += ["", f"**Facts and wording that no second session has confirmed ({len(lone)}):** " + (", ".join(lone) or "none"), "",
            "## Look at these first", "",
            "**Following the rule leaves a client less safe:**", ""]
    out += [f"- {r}: {rv.state(r)}, second session: {rv.looked_twice(r)}" for r in rv.marks["less_safe"]]
    out += ["", "**A security rule that then reports less.** These are facts, but the ruling of 2026-12-22 sends a change",
            "that makes an always-on security check catch less to the owner. Decide which of them that covers:", ""]
    out += [f"- {r}: {rv.state(r)}" for r in rv.marks["security_less"]]
    turned = [r for r in sorted(rv.fixed, key=rv.rank) if rv.said_mark(r) == "Choice" and rv.effect(r) < 3
              and rv.fixed[r][0]["area"] not in rv.marks["approved"]]
    out += ["", f"**Corrected as a fact although the second look called it a choice ({len(turned)}).** By the ruling of",
            "2026-12-22 a choice goes to the owner, so these need a look before they land:", ""]
    out += [f"- {r}: {rv.state(r)}. The second look advised: {cell(rv.advice(r))}" for r in turned]
    quiet = [r for r in sorted(rv.fixed, key=rv.rank) if rv.effect(r) < 3 and rv.corpus[r]["silent"]]
    out += ["", f"**The list says that a report changes, but the rule has the kind `decision` ({len(quiet)}).** Such a rule",
            "never calls a choice wrong. It reports only an app that does it both ways, apart from what a check in",
            "code finds. So the number is an upper limit and the test with a real model needs a mixed sample:", "",
            ", ".join(quiet) or "none"]
    todo = [r for r in sorted(facts, key=rv.rank) if rv.state(r) == "not corrected yet"
            or rv.part(r) and rv.record(r)["verdict"] == "SHIFTED"]
    out += ["", f"**Not corrected yet, or only in part, and in no other story ({len(todo)}):** " + (", ".join(todo) or "none"), ""]
    for n, rules in rows.items():
        out += [f"## {n}. {EFFECTS[n][0].upper()}{EFFECTS[n][1:]} ({len(rules)})", "",
                "The most common code in a small JavaScript or TypeScript app on Supabase comes first.", "", *head,
                *map(line, rules), ""]
    return "\n".join(out), rows


def ask(q):
    """The question without the rule's own name in front of it."""
    text = q["ask"].removeprefix(f"{q['rules'][0]}: ") if len(q["rules"]) == 1 else q["ask"]
    return text[0].upper() + text[1:]


def choices(rv):
    """Every open question once: the owner's notes first, then the lists, then the records alone."""
    noted = {r for q in rv.notes["question"] for r in q["rules"]}
    done = noted | set(rv.marks["settled"]) | set(rv.marks["house"])
    now = [q for q in rv.asked if q["area"] not in rv.marks["later"]]
    done |= {r for q in rv.asked if q not in now for r in q["rules"]}
    rows = [q for q in now if not q["rules"] or set(q["rules"]) - done]
    listed = done | {r for q in rows for r in q["rules"]}
    for r in rv.open:
        if rv.mark(r) == "Choice" and r not in listed and r not in rv.fixed and r not in rv.taken:
            rows.append({"rules": [r], "area": "record", "ask": rv.record(r)["reason"], "why": "", "named": r,
                         "recommend": rv.advice(r)})
    return sorted(rows, key=lambda q: min((rv.rank(r) for r in q["rules"]), default=(1, 9, "")))


def owner_page(rv, title, facts):
    total = Counter(rv.record(r)["verdict"] for r in rv.first)
    out = [f"# Owner's table, corpus review {title}", "",
           "Made by `owner_table.py` from the records, the lists of corrections, `marks.toml` and",
           "`owner_notes.toml`. Do not edit it by hand. Nothing here has changed a rule on feat.", "",
           f"All {len(rv.first)} of {len(rv.corpus)} rules are reviewed: {total['CURRENT']} current, {total['SHIFTED']} out of date in some",
           f"part and {total['UNCERTAIN']} that no page settles. {len(rv.fixed)} are corrected on a branch.",
           f"The facts are in `FACTS.md`: {', '.join(f'{len(v)} where {EFFECTS[n]}' for n, v in facts.items())}.", "",
           "## Questions to settle first", "",
           "Each one is a choice about what we recommend, not a mistake of fact. The first ones touch every",
           "small JavaScript or TypeScript app on Supabase.", ""]
    for i, q in enumerate(rv.notes["question"], 1):
        out += [f"**{i}. {q['ask']}** ({' and '.join(q['rules'])})", "", q["facts"], "", f"Recommended: {q['recommend']}", ""]
    rows = choices(rv)
    groups = [("Choices that touch a small JavaScript or TypeScript app on Supabase", lambda k: k < 3),
              ("Choices for other stacks and for the build", lambda k: 3 <= k < 7),
              ("Choices about how our own agents work, which wait until the inspection is done", lambda k: k >= 7)]
    for name, wanted in groups:
        some = [q for q in rows if wanted(min((rv.rank(r)[0] for r in q["rules"]), default=1))]
        out += [f"## {name} ({len(some)})", "", "| Rule | Question | Recommended | Why |", "|---|---|---|---|"]
        out += [f"| {cell(', '.join(q['rules']) or q['named'] or 'general')} | {cell(ask(q))} | {cell(q['recommend'])} | {cell(q['why'])} |"
                for q in some] + [""]
    if rv.marks["later"]:
        out += ["The choices in the lists " + ", ".join(f"`{a}`" for a in rv.marks["later"]) + " wait until a client brings that stack",
                "(ruling on #1221, 2026-12-22). Their recommendations are kept in the lists.", ""]
    out += ["## New rules to consider", "", "| Rank | What is missing | Recommended |", "|---|---|---|"]
    out += [f"| {c['seriousness']} | {cell(c['what'])} | {cell(c['recommend'])} |" for c in rv.notes.get("candidate", [])]
    out += ["", "## Rules with no second look", "",
            "Nobody but the first sweep has opened the pages of these rules. A rule that a correcting session",
            "opened again is not named.", ""]
    for text, wanted in (("Not current", lambda r: r in rv.open), ("Current by the first sweep", lambda r: r not in rv.open)):
        rules = [r for r in rv.first if rv.looked_twice(r) == "no" and wanted(r)]
        by = {}
        for r in rules:
            by.setdefault(rv.domain[r], []).append(r)
        out += [f"**{text} ({len(rules)}):**", ""] + [f"- {d} ({len(v)}): {', '.join(v)}" for d, v in sorted(by.items())] + [""]
    out += ["## Every rule that is not current", "",
            "The number says what a correction does to a report: " + ", ".join(f"{n} {t}" for n, t in EFFECTS.items()) + ".",
            "A choice has no number until it is answered.", "",
            "| Rule | Mark | Number | First verdict | Verdict now | Second session | Where it stands |", "|---|---|---|---|---|---|---|"]
    def order(r):
        return (4 if rv.mark(r) == "Choice" and r not in rv.fixed else rv.effect(r), rv.rank(r))
    for r in sorted(rv.open, key=order):
        number = "" if order(r)[0] == 4 else rv.effect(r)
        out.append(f"| {r} | {rv.mark(r)} | {number} | {rv.first[r]['verdict']} | {rv.record(r)['verdict']} | {rv.looked_twice(r)} | {rv.state(r)} |")
    out += ["", "## Counts", "", "| Domain | Rules | CURRENT | SHIFTED | UNCERTAIN | Second look | Corrected |", "|---|---|---|---|---|---|---|"]
    for d in sorted(set(rv.domain.values())):
        rules = [r for r in rv.first if rv.domain[r] == d]
        c = Counter(rv.record(r)["verdict"] for r in rules)
        size = sum(v["domain"] == d for v in rv.corpus.values())
        out.append(f"| {d} | {len(rules)} of {size} | {c['CURRENT']} | {c['SHIFTED']} | {c['UNCERTAIN']} | "
                   f"{sum(r in rv.second for r in rules)} | {sum(r in rv.fixed for r in rules)} |")
    out += ["", "## Questions about the review itself", ""]
    for i, q in enumerate(rv.notes.get("process", []), 1):
        out += [f"**{i}. {q['ask']}** {q['facts']}", "", f"Recommended: {q['recommend']}", ""]
    return "\n".join(out), rows


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder", type=Path)
    ap.add_argument("--ref", action="append", default=[])
    args = ap.parse_args()
    folder = args.folder.resolve()
    rv = Review(folder, args.ref)
    facts, rows = facts_page(rv, folder.name)
    table, asked = owner_page(rv, folder.name, rows)
    (folder / "FACTS.md").write_text(facts, encoding="utf-8")
    (folder / "OWNER_TABLE.md").write_text(table, encoding="utf-8")
    print(f"FACTS.md: {', '.join(f'{len(v)} with number {n}' for n, v in rows.items())}. "
          f"OWNER_TABLE.md: {len(rv.open)} rules not current, {len(asked) + len(rv.notes['question'])} questions.")


if __name__ == "__main__":
    main()
