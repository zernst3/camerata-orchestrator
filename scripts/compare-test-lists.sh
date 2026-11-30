#!/usr/bin/env bash
# Prove a sharded nextest run ran every test a plain `cargo test` lists.
#
# Usage: scripts/compare-test-lists.sh <plain-all.txt> <plain-ignored.txt> <junit-dir-or-files...>
#
#   plain-all.txt      stdout of: cargo test --workspace --lib --bins --tests -- --list
#   plain-ignored.txt  stdout of: cargo test --workspace --lib --bins --tests -- --list --ignored
#   junit              the JUnit files of every shard (nextest writes one per job)
#
# Expected set = plain list minus the #[ignore]d tests (neither runner runs those). Actual set =
# every <testcase> in the JUnit files. Names are compared as multisets (the same name may
# legitimately exist in several test binaries). Prints both counts, the ignored count, and any
# test only on one side; exits 1 on any difference. Stdlib python3 only; reads no client data.

set -euo pipefail

if [ "$#" -lt 3 ]; then
  echo "usage: $0 <plain-all.txt> <plain-ignored.txt> <junit dir or file>..." >&2
  exit 2
fi

python3 -I - "$@" <<'PY'
import collections
import pathlib
import sys
import xml.etree.ElementTree as ET


def plain_names(path):
    names = collections.Counter()
    for line in pathlib.Path(path).read_text().splitlines():
        if line.endswith(": test"):
            names[line[: -len(": test")]] += 1
    return names


allt = plain_names(sys.argv[1])
ign = plain_names(sys.argv[2])
expected = allt - ign

files = []
for arg in sys.argv[3:]:
    p = pathlib.Path(arg)
    files += sorted(p.rglob("junit*.xml")) if p.is_dir() else [p]
actual = collections.Counter()
skipped = 0
for f in files:
    for case in ET.parse(f).getroot().iter("testcase"):
        if case.find("skipped") is not None:
            skipped += 1
            continue
        actual[case.get("name")] += 1

print(f"plain cargo test list: {sum(allt.values())} tests, {sum(ign.values())} ignored, {sum(expected.values())} expected to run")
print(f"sharded nextest run:   {sum(actual.values())} tests ran from {len(files)} JUnit files ({skipped} skipped entries)")
if sum(expected.values()) == 0:
    print("MISMATCH: the plain cargo test list has no tests to expect (empty or unreadable lists)")
    sys.exit(1)
if sum(actual.values()) == 0:
    print("MISMATCH: no test ran in any JUnit file (missing or empty results)")
    sys.exit(1)
missing = expected - actual
extra = actual - expected
for label, diff in (("in the plain list but never run", missing), ("run but not in the plain list", extra)):
    for name, n in sorted(diff.items()):
        print(f"MISMATCH {label}: {name} (x{n})")
if missing or extra:
    sys.exit(1)
print("OK: the sharded run ran exactly the tests cargo test lists")
PY
