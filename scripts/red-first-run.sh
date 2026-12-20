#!/usr/bin/env bash
# Run the new tests of a check:script story once, for the red-first job (#1267).
#
#   PKG_ARGS="-p crate-a -p crate-b" FILTERSET='test(=a_test)' \
#     scripts/red-first-run.sh <tree> <out folder> <tag>
#
# Runs cargo nextest in <tree> (the profile `ci` writes a JUnit file), keeps the output as
# <out>/<tag>.log, the exit code as <out>/<tag>.exit and the JUnit file as <out>/<tag>.xml. It
# exits 0 whatever the tests do: a test failing is the expected answer of the first run, and
# `scripts/red-first.py verdict` judges both runs. PKG_ARGS and FILTERSET come from
# `scripts/red-first.py prepare`, which checks their characters.
#
# Kept to bash 3.2.
set -u
tree="${1:?tree}"
out="${2:?out folder}"
tag="${3:?tag}"
: "${PKG_ARGS:?PKG_ARGS}" "${FILTERSET:?FILTERSET}"

mkdir -p "$out"
rm -f "$tree/target/nextest/ci/junit.xml" "$out/$tag.xml" "$out/$tag.exit"
set -f # PKG_ARGS is split into words on purpose; never expand a glob in it
rc=0
# shellcheck disable=SC2086
(cd "$tree" && cargo nextest run --profile ci --no-fail-fast --locked $PKG_ARGS --filterset "$FILTERSET" --no-tests=warn) > "$out/$tag.log" 2>&1 || rc=$?
cat "$out/$tag.log"
if [ -f "$tree/target/nextest/ci/junit.xml" ]; then
  cp "$tree/target/nextest/ci/junit.xml" "$out/$tag.xml"
fi
echo "$rc" > "$out/$tag.exit"
echo "red-first-run: $tag finished with exit code $rc"
exit 0
