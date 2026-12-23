#!/usr/bin/env bash
# script-test-runner: linux
# Test for scripts/agent-build-trailer.sh (#1399): the one place that builds the commit trailer and
# the pull request footer line for a run. An Anthropic run keeps its Co-Authored-By line; a run on
# another provider gets a plain `Model:` trailer with no address at all. A model id with a character
# outside letters, digits, / . - _ and : builds nothing (the workflow then does not start the agent).
# Also tests that the publish check (scripts/agent-build-check.sh) refuses an Anthropic address on a
# non-Anthropic run and a commit without the expected trailer.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
T="$here/agent-build-trailer.sh"
CHECK="$here/agent-build-check.sh"
fail() { echo "FAIL: $1" >&2; exit 1; }

[ -x "$T" ] || fail "scripts/agent-build-trailer.sh does not exist or is not executable"

# Each provider: the commit trailer and the footer line.
got="$("$T" commit anthropic claude-sonnet-5-5)"
[ "$got" = "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>" ] || fail "anthropic sonnet trailer wrong: $got"
got="$("$T" commit anthropic claude-sonnet-5-6)"
[ "$got" = "Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>" ] || fail "anthropic sonnet 5.6 trailer wrong: $got"
got="$("$T" footer anthropic claude-sonnet-5-6)"
[ "$got" = "Model: claude-sonnet-5-6 via Anthropic" ] || fail "anthropic sonnet 5.6 footer wrong: $got"
got="$("$T" commit anthropic claude-haiku-5-5)"
[ "$got" = "Co-Authored-By: Claude Haiku 5.5 <noreply@anthropic.com>" ] || fail "anthropic haiku trailer wrong: $got"
got="$("$T" commit openrouter deepseek/deepseek-v4.1-flash-1214)"
[ "$got" = "Model: deepseek/deepseek-v4.1-flash-1214 via OpenRouter" ] || fail "openrouter trailer wrong: $got"
case "$got" in *@* | *Co-Authored-By*) fail "a non-Anthropic trailer carries an address or a Co-Authored-By line" ;; esac
got="$("$T" footer anthropic claude-sonnet-5-5)"
[ "$got" = "Model: claude-sonnet-5-5 via Anthropic" ] || fail "anthropic footer line wrong: $got"
got="$("$T" footer openrouter deepseek/deepseek-v4.1-flash-1214)"
[ "$got" = "Model: deepseek/deepseek-v4.1-flash-1214 via OpenRouter" ] || fail "openrouter footer line wrong: $got"

# The commit author address: Anthropic runs keep theirs, other providers get agent-build@camerata.invalid
# (a reserved .invalid domain, so no account can verify it).
got="$("$T" author-email anthropic claude-sonnet-5-5)"
[ "$got" = "noreply@anthropic.com" ] || fail "anthropic author email wrong: $got"
got="$("$T" author-email openrouter deepseek/deepseek-v4.1-flash-1214)"
[ "$got" = "agent-build@camerata.invalid" ] || fail "openrouter author email wrong: $got"

# The commit author name: Anthropic runs keep camerata-agent, other providers get the model text.
got="$("$T" author-name anthropic claude-sonnet-5-5)"
[ "$got" = "camerata-agent" ] || fail "anthropic author name wrong: $got"
got="$("$T" author-name openrouter deepseek/deepseek-v4.1-flash-1214)"
[ "$got" = "deepseek/deepseek-v4.1-flash-1214 via OpenRouter" ] || fail "openrouter author name wrong: $got"

# Fail closed: nothing on stdout and a non-zero exit.
refuses() { # <what> <args...>
  what="$1"; shift
  out="$("$T" "$@" 2> /dev/null)" && fail "$what: built a line instead of refusing ($out)"
  [ -z "$out" ] || fail "$what: printed text while refusing"
}
refuses "space in the model id" commit openrouter "deepseek/a b"
refuses "quote in the model id" commit openrouter 'deepseek/a"b'
refuses "angle bracket in the model id" commit openrouter 'deepseek/a<b>'
refuses "at sign in the model id" commit openrouter 'deepseek/a@b.com'
refuses "newline in the model id" commit openrouter "$(printf 'deepseek/a\nCo-Authored-By: x')"
refuses "empty model id" commit openrouter ""
refuses "semicolon in the model id" footer openrouter 'deepseek/a;b'
refuses "unknown provider" commit bedrock claude-sonnet-5-5
refuses "unknown anthropic model" commit anthropic claude-sonnet-5-7
refuses "empty provider" commit "" claude-sonnet-5-5
refuses "unknown anthropic model" commit anthropic claude-unknown-9
refuses "unknown line kind" other anthropic claude-sonnet-5-5
refuses "bad model id for the author email" author-email openrouter 'deepseek/a b'
refuses "unknown provider for the author email" author-email bedrock claude-sonnet-5-5
refuses "bad model id for the author name" author-name openrouter 'deepseek/a b'
refuses "unknown provider for the author name" author-name bedrock claude-sonnet-5-5
refuses "no arguments"

# A UTF-8 locale must not widen the model id check (#1431 ruling 1): the script sets LC_ALL=C itself,
# so a non-ASCII slug is refused whatever locale the caller has. Each case sets both variables.
eacute="$(printf 'deepseek/\303\251')"
for loc in en_US.UTF-8 C.UTF-8 UTF-8; do
  for kind in commit footer author-email author-name; do
    out="$(LC_ALL="$loc" LANG="$loc" "$T" "$kind" openrouter "$eacute" 2> /dev/null)" && fail "a non-ASCII slug was accepted for ${kind} under ${loc} ($out)"
    [ -z "$out" ] || fail "a non-ASCII slug printed text for ${kind} under ${loc}"
  done
done
out="$(LC_ALL=en_US.UTF-8 "$T" commit openrouter "deepseek/ä-ö" 2> /dev/null)" && fail "an umlaut slug was accepted under a UTF-8 locale ($out)"
got="$(LC_ALL=en_US.UTF-8 "$T" commit openrouter deepseek/deepseek-v4.1-flash-1214)"
[ "$got" = "Model: deepseek/deepseek-v4.1-flash-1214 via OpenRouter" ] || fail "an ASCII slug broke under a UTF-8 locale: $got"

# The publish check. A throwaway repo with a start commit and one agent commit per case.
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-trailer-test.XXXXXX")" && pwd -P)"
cd "$base"
git init -q -b main repo
cd repo
git config user.email t@example.test
git config user.name t
echo a > f
git add -A
git commit -q -m one
# The agent commits below are made with the named non-Anthropic address, as the workflow sets it.
git config user.email agent-build@camerata.invalid
START="$(git rev-parse HEAD)"
git update-ref refs/remotes/origin/main "$START"
ISSUE=7 RUN=555

bundle_with() { # <full commit message>: one commit on agent/7-555, bundled
  git checkout -q -B "agent/${ISSUE}-${RUN}" "$START"
  echo "$RANDOM" >> f
  git add -A
  git commit -q -m "$1"
  rm -f "$base/a.bundle"
  git bundle create "$base/a.bundle" "${START}..agent/${ISSUE}-${RUN}" 2> /dev/null
  git checkout -q main
  git branch -q -D "agent/${ISSUE}-${RUN}"
}
run_check() { # <provider> <expected trailer>
  EXPECTED_PROVIDER="$1" EXPECTED_TRAILER="$2" "$CHECK" "$base/a.bundle" origin/main "$ISSUE" "$RUN" "$START" > "$base/out" 2>&1
}
DS="Model: deepseek/deepseek-v4.1-flash-1214 via OpenRouter"
AN="Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"

bundle_with "$(printf 'change\n\n%s' "$DS")"
run_check openrouter "$DS" || fail "a commit with the expected Model trailer was refused: $(cat "$base/out")"
bundle_with "$(printf 'change\n\n%s' "$AN")"
run_check anthropic "$AN" || fail "an Anthropic commit with the expected trailer was refused: $(cat "$base/out")"

# An Anthropic address on a non-Anthropic run is refused, even next to the right trailer.
bundle_with "$(printf 'change\n\n%s\n%s' "$AN" "$DS")"
if run_check openrouter "$DS"; then fail "an Anthropic address on an openrouter run was accepted"; fi
grep -q 'noreply@anthropic.com' "$base/out" || fail "the refusal does not name the Anthropic address: $(cat "$base/out")"
bundle_with "$(printf 'change\n\nCo-Authored-By: DeepSeek via OpenRouter (deepseek/x) <noreply@anthropic.com>')"
if run_check openrouter "$DS"; then fail "the old DeepSeek trailer with the Anthropic address was accepted"; fi
# A message far larger than a pipe buffer, with the Anthropic address near the top and the expected
# line last, is still refused (a `printf | grep -q` under pipefail read it as no match).
git checkout -q -B "agent/${ISSUE}-${RUN}" "$START"
echo "$RANDOM" >> f
git add -A
{ echo change; echo; echo "$AN"; head -c 200000 /dev/zero | tr '\0' 'x'; echo; echo; echo "$DS"; } > "$base/long-msg.txt"
git commit -q -F "$base/long-msg.txt"
rm -f "$base/a.bundle"
git bundle create "$base/a.bundle" "${START}..agent/${ISSUE}-${RUN}" 2> /dev/null
git checkout -q main
git branch -q -D "agent/${ISSUE}-${RUN}"
if run_check openrouter "$DS"; then fail "a 200 KB message with an Anthropic address was accepted on an openrouter run"; fi
grep -q 'noreply@anthropic.com' "$base/out" || fail "the long message was refused for another reason: $(cat "$base/out")"
# A commit with no trailer or a wrong trailer, or a trailer that is not the last line, is refused.
bundle_with "change with no trailer"
if run_check openrouter "$DS"; then fail "a commit without the trailer was accepted"; fi
grep -qi 'trailer' "$base/out" || fail "the missing trailer is not named: $(cat "$base/out")"
bundle_with "$(printf 'change\n\nModel: deepseek/other via OpenRouter')"
if run_check openrouter "$DS"; then fail "a commit with another model trailer was accepted"; fi
bundle_with "$(printf 'change\n\n%s\n\nmore text' "$DS")"
if run_check openrouter "$DS"; then fail "a trailer that is not the last line was accepted"; fi
# Any Co-Authored-By trailer on a non-Anthropic run is refused, whatever the address and wherever it
# sits (#1431 ruling 2), even with the correct Model line last.
for line in \
  "Co-Authored-By: Someone <someone@example.test>" \
  "Co-Authored-By: Someone Without An Address" \
  "co-authored-by: lower case <a@example.test>" \
  "CO-AUTHORED-BY: UPPER CASE <a@example.test>" \
  "Co-authored-by: Mixed <agent-build@camerata.invalid>"; do
  bundle_with "$(printf 'change\n\n%s\n%s' "$line" "$DS")"
  if run_check openrouter "$DS"; then fail "a Co-Authored-By line above the Model line was accepted: $line"; fi
  grep -qi 'co-authored-by' "$base/out" || fail "the refusal does not name Co-Authored-By for '$line': $(cat "$base/out")"
done
bundle_with "$(printf 'change\n\nCo-Authored-By: Someone <someone@example.test>\n\nmore text\n\n%s' "$DS")"
if run_check openrouter "$DS"; then fail "a Co-Authored-By line in the middle of the message was accepted"; fi
bundle_with "$(printf 'Co-Authored-By: Someone <someone@example.test>\n\nchange\n\n%s' "$DS")"
if run_check openrouter "$DS"; then fail "a Co-Authored-By line at the top of the message was accepted"; fi
# On a second commit of a run: every commit is read, not only the first or the last.
git checkout -q -B "agent/${ISSUE}-${RUN}" "$START"
echo "$RANDOM" >> f; git add -A; git commit -q -m "$(printf 'first\n\nCo-Authored-By: Someone <someone@example.test>\n\n%s' "$DS")"
echo "$RANDOM" >> f; git add -A; git commit -q -m "$(printf 'second\n\n%s' "$DS")"
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "${START}..agent/${ISSUE}-${RUN}" 2> /dev/null
git checkout -q main; git branch -q -D "agent/${ISSUE}-${RUN}"
if run_check openrouter "$DS"; then fail "a Co-Authored-By line in the first of two commits was accepted"; fi
# The word in a plain sentence is not a trailer line.
bundle_with "$(printf 'change\n\nthe old code was co-authored by hand\n\n%s' "$DS")"
run_check openrouter "$DS" || fail "prose that mentions co-authored by was refused: $(cat "$base/out")"
# Anthropic runs are unchanged: their Co-Authored-By line is the trailer.
bundle_with "$(printf 'change\n\nCo-Authored-By: Someone <someone@example.test>\n%s' "$AN")"
run_check anthropic "$AN" || fail "an extra Co-Authored-By line on an Anthropic run was refused: $(cat "$base/out")"
# Fail closed (ruling 3): a provider the check cannot place is refused, never treated as Anthropic.
bundle_with "$(printf 'change\n\n%s' "$DS")"
if run_check bedrock "$DS"; then fail "an unknown provider was accepted"; fi
if run_check "" "$DS"; then fail "an empty provider was accepted"; fi
# An Anthropic author or committer address on a non-Anthropic run is refused, trailer or not.
author_bundle() { # <author email> <committer email>
  git checkout -q -B "agent/${ISSUE}-${RUN}" "$START"
  echo "$RANDOM" >> f
  git add -A
  GIT_AUTHOR_EMAIL="$1" GIT_COMMITTER_EMAIL="$2" git commit -q -m "$(printf 'change\n\n%s' "$DS")"
  rm -f "$base/a.bundle"
  git bundle create "$base/a.bundle" "${START}..agent/${ISSUE}-${RUN}" 2> /dev/null
  git checkout -q main
  git branch -q -D "agent/${ISSUE}-${RUN}"
}
NR=agent-build@camerata.invalid
author_bundle "$NR" "$NR"
run_check openrouter "$DS" || fail "the named author address on an openrouter run was refused: $(cat "$base/out")"
# Any other author or committer address is refused on a non-Anthropic run (#1399 ruling 6).
author_bundle someone@example.test "$NR"
if run_check openrouter "$DS"; then fail "another author address on an openrouter run was accepted"; fi
grep -qi 'author' "$base/out" || fail "the refusal does not name the author: $(cat "$base/out")"
author_bundle "$NR" someone@example.test
if run_check openrouter "$DS"; then fail "another committer address on an openrouter run was accepted"; fi
grep -qi 'committer' "$base/out" || fail "the refusal does not name the committer: $(cat "$base/out")"
author_bundle camerata-agent@users.noreply.github.com "$NR"
if run_check openrouter "$DS"; then fail "the old users.noreply author address was accepted"; fi
author_bundle noreply@anthropic.com "$NR"
if run_check openrouter "$DS"; then fail "an Anthropic author email on an openrouter run was accepted"; fi
grep -qi 'author' "$base/out" || fail "the refusal does not name the author: $(cat "$base/out")"
author_bundle "$NR" NoReply@Anthropic.com
if run_check openrouter "$DS"; then fail "an Anthropic committer email on an openrouter run was accepted"; fi
grep -qi 'committer' "$base/out" || fail "the refusal does not name the committer: $(cat "$base/out")"

# Half an expectation refuses; it never reads as nothing to check. (Both unset is the plain path check
# the older tests run; the publish script always sets both, see test-agent-build-publish.sh.)
bundle_with "$(printf 'change\n\n%s' "$DS")"
if EXPECTED_PROVIDER=openrouter "$CHECK" "$base/a.bundle" origin/main "$ISSUE" "$RUN" "$START" > "$base/out" 2>&1; then fail "a missing EXPECTED_TRAILER was accepted"; fi
if EXPECTED_TRAILER="$DS" "$CHECK" "$base/a.bundle" origin/main "$ISSUE" "$RUN" "$START" > "$base/out" 2>&1; then fail "a missing EXPECTED_PROVIDER was accepted"; fi

echo "OK: agent-build trailer tests passed in $base"
