#!/usr/bin/env bash
# Keeps the protected-path list complete: every scripts/ or ci/ file that a workflow runs or reads
# must be protected (agent_build_is_pipeline_path in agent-build-planted-lib.sh: the pipeline never
# changes itself, owner rule 2026-12-21) or sit on the short exception list below, with the reason.
# Reads .github/workflows/*.yml of this checkout and, when the clone has it, of
# origin/feat/audit-report-export (its workflows run more scripts than main's). Comment lines are
# skipped. A glob (a name with a *) is skipped and NOT proven here: the script test job runs
# scripts/test-*.sh, and a new test of ordinary work (the disk guard test, say) stays unprotected. Names are lower case printable ASCII, as in the check. Kept to bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
# shellcheck source=agent-build-planted-lib.sh
. "$here/agent-build-planted-lib.sh"
fail() { echo "FAIL: $1" >&2; exit 1; }
tmp="$(mktemp -d "${TMPDIR:-/tmp}/pipeline-paths.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

# Used by a workflow AND by ordinary work, so NOT protected today (open questions, docs/AGENT_BUILDS.md).
exceptions='
scripts/clickthrough.sh       the UI click-through runner: ui-checks.yml runs it in the test image; developers run it by hand (docs/UI_TESTING.md)
scripts/self-measurement.sh   the self-measurement gate in ci.yml; the owner also runs it before pushing and before graded runs
scripts/nextest-slowest.sh    a timing report ci.yml prints; the owner also reads it (docs/NEXTEST_GATE.md)
scripts/sign-dev.sh           named in workflow comments only; the Mac click-through runner calls it
scripts/visual-check.sh       named in workflow comments only; the owner runs the macOS pixel baselines with it
ci/junit.xml                  a test report the workflows write, not a tracked file
'
is_exception() { printf '%s' "$exceptions" | grep -q "^$1[[:space:]]"; }

# A self test of the rule on names that must and must not be protected.
must() { agent_build_is_pipeline_path "$1" || fail "$1 is not protected"; }
mustnot() { ! agent_build_is_pipeline_path "$1" || fail "$1 is protected, but ordinary work edits it"; }
must .github/workflows/ci.yml; must scripts/agent-merge-gate.sh; must scripts/test-agent-merge-gate.sh
must scripts/ci-gate.sh; must scripts/ci-scope.sh; must scripts/test-ci-scope.sh; must scripts/gate-spend.sh
must scripts/story-check.sh; must scripts/spend-report.sh; must scripts/agent-spend-limit.sh; must ci/spend/limits.json
must .config/test-ignore-allowlist.txt; must crates/test-env/tests/ignore_allowlist/check.rs
must ci/agent-build/prompt.md; must ci/agent-review/prompt.md; must ci/test-image/Dockerfile
must scripts/red-first.py; must scripts/in-test-image.sh; must SCRIPTS/Agent-Merge-Gate.sh
mustnot crates/server/src/lib.rs; mustnot docs/AGENT_BUILDS.md; mustnot scripts/cargo-disk-guard.sh
mustnot scripts/cargo-sweep-weekly.sh; mustnot scripts/keep-scan-build.sh; mustnot scripts/clickthrough.sh
mustnot scripts/gate-nextest-local.sh; mustnot scripts/test-cargo-disk-guard.sh

# The builder prompt must list every pattern of the function (in plain words, with the patterns), so the
# prompt and the check cannot drift. Matched in lower case, on the prompt with its lines joined.
prompt="$root/ci/agent-build/prompt.md"
[ -f "$prompt" ] || fail "ci/agent-build/prompt.md is missing"
pn="$(tr '\n' ' ' < "$prompt" | tr -s ' ' | tr '[:upper:]' '[:lower:]')"
sed -n '/^agent_build_is_pipeline_path() {/,/^}/p' "$here/agent-build-planted-lib.sh" \
  | grep 'return 0' | sed 's/) *return 0 *;;.*$//; s/^[[:space:]]*//' | tr '|' '\n' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//' \
  | grep -v '^$' > "$tmp/patterns"
[ "$(wc -l < "$tmp/patterns" | tr -d ' ')" -ge 20 ] || fail "the pattern extraction found fewer than 20 patterns: $(cat "$tmp/patterns" | tr '\n' ' ')"
while IFS= read -r pat; do
  printf '%s' "$pn" | grep -qF -- "\`$pat\`" || fail "ci/agent-build/prompt.md does not list the protected pattern \`$pat\`"
done < "$tmp/patterns"
printf '%s' "$pn" | grep -qF 'owner question' || fail "the prompt does not tell the agent to say so under Owner question"

# The scripts and ci files the workflows name.
: > "$tmp/names"
scan() { # reads a workflow on stdin
  grep -vE '^[[:space:]]*#' \
    | grep -oE '(scripts|ci)/[A-Za-z0-9_./*-]+' \
    | grep -v '[*]' | grep -v '/$' | sed 's/\.*$//' >> "$tmp/names" || true
}
n_files=0
for f in "$root"/.github/workflows/*.yml; do [ -f "$f" ] || continue; scan < "$f"; n_files=$((n_files + 1)); done
if git -C "$root" rev-parse --verify --quiet origin/feat/audit-report-export > /dev/null; then
  for f in $(git -C "$root" ls-tree --name-only origin/feat/audit-report-export .github/workflows/); do
    git -C "$root" show "origin/feat/audit-report-export:$f" | scan
    n_files=$((n_files + 1))
  done
else
  echo "note: origin/feat/audit-report-export is not in this clone; only this checkout's workflows are read"
fi
[ "$n_files" -ge 1 ] || fail "no workflow file was read"
sort -u "$tmp/names" -o "$tmp/names"
[ "$(wc -l < "$tmp/names" | tr -d ' ')" -ge 10 ] || fail "the extraction found fewer than 10 paths: the pattern is broken"
# The extraction must see the scripts we know the workflows run.
grep -qx 'scripts/ci-gate.sh' "$tmp/names" || fail "the extraction missed scripts/ci-gate.sh"
grep -qx 'scripts/agent-merge-gate.sh' "$tmp/names" || fail "the extraction missed scripts/agent-merge-gate.sh"

missing=""
while IFS= read -r p; do
  case "$p" in *[!\ -~]*) fail "a workflow names a path outside printable ASCII" ;; esac
  agent_build_is_pipeline_path "$p" && continue
  is_exception "$p" && continue
  missing="${missing}${p} "
done < "$tmp/names"
[ -z "$missing" ] || fail "a workflow runs or reads these, but they are neither protected nor on the exception list: ${missing}(add a pattern to agent_build_is_pipeline_path, or an exception with its reason)"

# Every exception still exists in a workflow or the tree, so the list cannot rot.
printf '%s' "$exceptions" | while read -r p _; do
  [ -n "$p" ] || continue
  grep -qx "$p" "$tmp/names" || [ -e "$root/$p" ] || { echo "FAIL: exception $p is not named by any workflow and is not a file" >&2; exit 1; }
done

echo "test-agent-pipeline-paths: ok ($(wc -l < "$tmp/names" | tr -d ' ') workflow paths checked)"
