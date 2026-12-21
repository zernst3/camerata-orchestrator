#!/usr/bin/env bash
# Reads the warm loop's critic reply strictly. Anything that is not exactly the asked shape is
# MUST_FIX with a named reason, never an approval.
#
#   scripts/agent-build-critic-verdict.sh <reply-file>
#
# The reply shape (ci/agent-build/critic-preamble.md): numbered item lines
# `MUST_FIX: <n>. <file:line> - <scenario> - <fix>` and, as the last non-empty line, exactly one
# `VERDICT: APPROVE` or `VERDICT: MUST_FIX`.
#
# Output: the first line is APPROVE or MUST_FIX. After MUST_FIX come the items, one per line (each
# cut to 600 characters, plain ASCII, at most 20), preceded by any `owner question: <line>` lines, or one line `unparseable: <reason>` when the
# reply is not in the shape. APPROVE is printed only for a reply with the approve line last, no
# other VERDICT line and no MUST_FIX item. The reply is model text over an untrusted tree: it is
# never run, only read. Exit 0 always (2 for a wrong usage). Tested by
# scripts/test-agent-build-loop.sh. Kept to bash 3.2.

set -u
export LC_ALL=C
[ "$#" -eq 1 ] || { echo "usage: $0 <reply-file>" >&2; exit 2; }
file="$1"

unparseable() { echo MUST_FIX; echo "unparseable: $1"; exit 0; }
clean() { tr -c '\012\040-\176' '?' | cut -c1-600; }

[ -f "$file" ] && [ -s "$file" ] || unparseable "the critic's reply is empty or missing"

# CRs dropped, trailing spaces trimmed, blank lines kept out of the "last line" decision.
text="$(tr -d '\r' < "$file" | sed -e 's/[[:space:]]*$//')"
last="$(printf '%s\n' "$text" | sed -e '/^$/d' | tail -n 1)"
case "$last" in
  "VERDICT: APPROVE") verdict=APPROVE ;;
  "VERDICT: MUST_FIX") verdict=MUST_FIX ;;
  *) unparseable "the last line is not exactly VERDICT: APPROVE or VERDICT: MUST_FIX" ;;
esac
[ "$(printf '%s\n' "$text" | grep -c '^VERDICT:')" -eq 1 ] || unparseable "the reply has more than one VERDICT line, or one that is not the last line"

# An owner question is a decision only the owner can make: the PR is never ready, whatever the
# verdict line says. Matched anywhere in the reply, any case, leading blanks allowed. Its lines are
# printed (cleaned and cut like items, prefixed `owner question: `) before any numbered items.
questions="$(printf '%s\n' "$text" | grep -i '^[[:space:]]*OWNER[[:space:]_-]*QUESTION' || true)"

items="$(printf '%s\n' "$text" | grep '^MUST_FIX:' || true)"
if [ -n "$items" ]; then
  printf '%s\n' "$items" | grep -qv '^MUST_FIX: [0-9][0-9]*\. .' && unparseable "a MUST_FIX line is not numbered as MUST_FIX: <n>. <text>"
fi
count=0
[ -z "$items" ] || count="$(printf '%s\n' "$items" | wc -l | tr -d ' ')"

if [ -n "$questions" ]; then
  echo MUST_FIX
  printf '%s\n' "$questions" | head -n 5 | sed -e 's/^[[:space:]]*//' | clean | sed -e 's/^/owner question: /'
  [ -z "$items" ] || printf '%s\n' "$items" | head -n 20 | clean | sed -e 's/^MUST_FIX: //'
  exit 0
fi
if [ "$verdict" = APPROVE ]; then
  [ "$count" -eq 0 ] || unparseable "contradictory: VERDICT: APPROVE with ${count} MUST_FIX line(s)"
  echo APPROVE
  exit 0
fi
[ "$count" -gt 0 ] || unparseable "VERDICT: MUST_FIX with no numbered MUST_FIX line"
echo MUST_FIX
printf '%s\n' "$items" | head -n 20 | clean | sed -e 's/^MUST_FIX: //'
exit 0
