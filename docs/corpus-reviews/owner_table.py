#!/usr/bin/env python3
"""Write the owner's table of a corpus review from its queue files. Offline.

    python3 docs/corpus-reviews/owner_table.py docs/corpus-reviews/2027-Q1 [--ref BRANCH ...]

Reads `queue/*.toml` from the review folder and from the same folder on every `--ref` (a sweep branch
that is not merged yet), plus `owner_notes.toml`. Writes `OWNER_TABLE.md` into the folder.

A CURRENT record that lists a cited page nobody opened is shown as "source not reached": the ruling on
#1221 never lets such a rule count as CURRENT. Needs Python 3.11 or newer.
"""
import argparse
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ORDER = {"high": 0, "medium": 1, "low": 2}
CHANGES = "Changes what is reported."


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


def load_queue(folder, refs):
    """Domain name to its records. The same domain in two places is an error."""
    files = {p.stem: p.read_text(encoding="utf-8") for p in sorted((folder / "queue").glob("*.toml"))}
    rel = folder.relative_to(ROOT).as_posix()
    for ref in refs:
        for name in git("ls-tree", "-r", "--name-only", ref, f"{rel}/queue").split():
            stem = Path(name).stem
            text = git("show", f"{ref}:{name}")
            if files.get(stem, text) != text:
                sys.exit(f"{stem}: two different queue files, the second on {ref}")
            files[stem] = text
    return {stem: tomllib.loads(text)["entry"] for stem, text in sorted(files.items())}


def cell(text):
    return " ".join(str(text).split()).replace("|", "\\|")


def corpus_domains():
    base = ROOT / "crates/rules/principles"
    count = Counter()
    for path in base.rglob("*.toml"):
        if "id" in tomllib.loads(path.read_text(encoding="utf-8")):
            count[path.relative_to(base).parts[0]] += 1
    return count


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder", type=Path)
    ap.add_argument("--ref", action="append", default=[])
    args = ap.parse_args()
    folder = args.folder.resolve()
    queue = load_queue(folder, args.ref)
    notes = tomllib.loads((folder / "owner_notes.toml").read_text(encoding="utf-8"))
    note, corrected = notes.get("rule", {}), notes.get("corrected", {})
    asked = {r for q in notes.get("question", []) for r in q["rules"]}
    known = {e["rule"] for records in queue.values() for e in records}
    unknown = sorted((set(note) | set(corrected) | asked) - known)
    if unknown:
        sys.exit("owner_notes.toml names rules with no record: " + ", ".join(unknown))

    rows, waiting, unread, own, counts = [], [], [], [], {}
    for domain, records in queue.items():
        c = counts[domain] = Counter()
        for e in records:
            rule, verdict = e["rule"], e["verdict"]
            n = note.get(rule, {})
            if verdict == "CURRENT" and e.get("not_opened"):
                c["CURRENT with an unread source"] += 1
                unread.append(rule)
                continue
            c[verdict] += 1
            if verdict == "CURRENT" or rule in corrected or rule in asked:
                continue
            serious = e.get("seriousness") or n.get("seriousness")
            advice = e.get("recommend") or n.get("recommend")
            if not serious or not advice:
                if verdict == "SHIFTED":
                    sys.exit(f"{rule}: SHIFTED with no seriousness or no recommended answer")
                (waiting if e.get("not_opened") else own).append(rule)
                continue
            changes = e["reason"].startswith(CHANGES) or n.get("changes_report")
            by = "" if e.get("recommend") else " (*)"
            rows.append((ORDER[serious], 0 if changes else 1, rule, serious, verdict,
                         "yes" if changes else "not said", e["reason"], advice + by))
    for c in notes.get("candidate", []):
        rows.append((ORDER[c["seriousness"]], 0, "zz", c["seriousness"], "CANDIDATE", "yes",
                     c["what"], c["recommend"]))

    out = ["# Owner's table, corpus review " + folder.name, "",
           "Made by `owner_table.py` from the queue files and `owner_notes.toml`. Do not edit it by hand.",
           "Nothing here has changed a rule. Each row needs your yes, no or another answer.", ""]
    out += ["## Questions to settle first", "",
            "Each one is a choice about what we recommend, not a mistake of fact. They must be settled",
            "before the first client inspection. Until then a project can leave these rules unticked.", ""]
    for i, q in enumerate(notes.get("question", []), 1):
        out += [f"**{i}. {q['ask']}** ({' and '.join(q['rules'])})", "", q["facts"], "",
                f"Recommended: {q['recommend']}", ""]
    if corrected:
        out += ["## Already being corrected", ""]
        out += [f"- {r}: corrected in {where}" for r, where in sorted(corrected.items())] + [""]
    out += ["## The table", "",
            '"Changes findings" says whether a client would get other findings, and not only other words.',
            '"not said" means that the sweep did not state it. (*) marks an answer and a rank that the',
            "runbook session wrote, because the sweep's record has none.", "",
            "| Rank | Rule | Verdict | Changes findings | What was found | Recommended answer |",
            "|---|---|---|---|---|---|"]
    for _, _, rule, serious, verdict, changes, reason, advice in sorted(rows):
        name = "new, see `candidates.md`" if rule == "zz" else rule
        out.append(f"| {serious} | {name} | {verdict} | {changes} | {cell(reason)} | {cell(advice)} |")
    out += ["", "## Nothing to decide yet: a source was not read", "",
            "Recommended for all: have the sweep open the page first. The rules marked CURRENT by a sweep",
            "although a cited page was not opened are in the second list. They are not CURRENT yet.", "",
            f"**UNCERTAIN ({len(waiting)}):** " + (", ".join(sorted(waiting)) or "none"), "",
            f"**Marked CURRENT, not yet proven ({len(unread)}):** " + (", ".join(sorted(unread)) or "none"),
            "", "## Our own policy, with no outside standard", "",
            "Recommended for all: confirm them as policy of this project, one yes for the list.", "",
            f"**({len(own)}):** " + (", ".join(sorted(own)) or "none"), "",
            "## Counts", "",
            "| Domain | Rules | CURRENT | CURRENT with an unread source | SHIFTED | UNCERTAIN |",
            "|---|---|---|---|---|---|"]
    keys = ["CURRENT", "CURRENT with an unread source", "SHIFTED", "UNCERTAIN"]
    totals = corpus_domains()
    for domain, c in counts.items():
        out.append(f"| {domain} | {sum(c.values())} of {totals[domain]} | " + " | ".join(str(c[k]) for k in keys) + " |")
    total = sum(counts.values(), Counter())
    out.append(f"| **all so far** | {sum(total.values())} of {sum(totals.values())} | " + " | ".join(str(total[k]) for k in keys) + " |")
    missing = [f"{d} ({n})" for d, n in sorted(totals.items()) if d not in counts]
    out += ["", "Not swept yet: " + (", ".join(missing) or "none") + ".", ""]
    (folder / "OWNER_TABLE.md").write_text("\n".join(out), encoding="utf-8")
    print(f"OWNER_TABLE.md: {len(rows)} rows, {len(waiting)} waiting, {len(unread)} unread CURRENT, "
          f"{len(own)} policy, {sum(total.values())} of {sum(totals.values())} rules")


if __name__ == "__main__":
    main()
