#!/usr/bin/env bash
# script-test-runner: linux
# Text test for .github/workflows/agent-build.yml: the image step runs only when the base has
# scripts/in-test-image.sh, and the report job is least-privilege (if: failure(), issues: write and
# actions: read only, no secret, no environment, no checkout of the agent's branch). Every run: block
# must also parse with bash -n.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
W="$here/../.github/workflows/agent-build.yml"
P="$here/../ci/agent-build/prompt.md"
fail() { echo "FAIL: $1" >&2; exit 1; }

# The image step: unconditional, and never the trusted copy. An old base fails loudly (the report job
# says so); there is no skip.
img="$(awk '/- name: Build or load the test image/{f=1;next} f&&/- name:/{exit} f' "$W")"
[ -n "$img" ] || fail "no image step"
printf '%s\n' "$img" | grep -q 'scripts/in-test-image.sh image' || fail "image step does not run the script"
printf '%s\n' "$img" | grep -Eq '\[ -[fx] |test -[fx] |else' && fail "image step still skips an old base"
printf '%s\n' "$img" | grep -q 'trusted/' && fail "image step runs the trusted copy against the work tree"
grep -q 'the image is built on first use' "$W" && fail "the old-base skip is still logged"
grep -q 'merge .*origin/feat/audit-report-export.* first' "$P" && fail "the prompt still tells the agent to merge feat first"
# The one merge exception: a MERGE ROUND heading names the only branch the agent may merge.
grep -q 'MERGE ROUND' "$P" || fail "the prompt has no MERGE ROUND exception"
grep -q 'git merge --squash origin/<' "$P" || fail "the prompt does not name the git merge --squash origin/<branch> form"
grep -Eq 'Never a plain merge commit|never a plain merge commit' "$P" || fail "the prompt does not forbid a plain merge commit"
grep -q 'fetch-depth: 0' "$W" || fail "the work checkout does not fetch every branch"
grep -q 'Merge rounds squash-merge' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not say merge rounds squash-merge"
grep -q 'merge round whose PR branch itself changes protected paths is refused' "$here/../docs/AGENT_BUILDS.md" || fail "docs lack the protected-path merge round sentence"

# The precheck line (#1416) and the branch self-check (#1418): each paragraph is pinned by a phrase,
# so a later edit cannot drop one silently. The prompt is wrapped, so its lines are joined first.
PN="$(tr '\n' ' ' < "$P" | tr -s ' ')"
while IFS= read -r phrase; do
  printf '%s' "$PN" | grep -qF -- "$phrase" || fail "the prompt lost: $phrase"
done <<'PHRASES'
bash .agent-out/agent-build-precheck.sh <start-commit> HEAD .agent-out/pr-summary.md
After your last commit, with the summary written
run it again until it exits 0
by amending your own last commit with `git commit --amend`
Never rewrite the start commit or anything before it
Order of work: the mutant proofs first, then the summary, then the precheck
Fix every hit
If a hit is a real false hit, quote it under `Not done` with why
is "met" only when a pasted output line shows it
write "not met"
Branches: list every new `match` arm, `if` or `else` branch, early return and fallback
run the test by filter, paste the failing line and then restore the code
run `git diff` on that file and confirm it matches what it was before the mutant
A mutant left in place is the worst outcome, worse than a missing proof
A branch with no test that fails this way is not done
Prove at most 8 branches by mutant per build
error, refusal and fallback branches first
marked "test named, mutant not run"
Fix round: change only what the round lists
gets the same branch line and mutant
an answer with neither counts as "not checked"
PHRASES
# The publish job records the commit status, so it needs statuses: write. The agent job copies the
# trusted precheck into .agent-out, because the base it builds on may not have the script.
pub="$(awk '/^  publish:/{f=1;print;next} f&&/^  [a-z]/{exit} f' "$W")"
[ -n "$pub" ] || fail "no publish job"
printf '%s\n' "$pub" | grep -q '^      statuses: write' || fail "the publish job lacks statuses: write"
grep -q 'cp "${GITHUB_WORKSPACE}/trusted/scripts/agent-build-precheck.sh" .agent-out/agent-build-precheck.sh' "$W" || fail "the agent job does not copy the trusted precheck into .agent-out"
grep -q 'agent-precheck' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not describe the agent-precheck status"
grep -q 'branch table' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not describe the branch table"

# The report job.
job="$(awk '/^  report:/{f=1;print;next} f&&/^  [a-z]/{exit} f' "$W")"
[ -n "$job" ] || fail "no report job"
printf '%s\n' "$job" | grep -q 'needs: \[gate, agent, publish\]' || fail "report does not need gate, agent and publish"
printf '%s\n' "$job" | grep -q '!inputs.smoke' || fail "report job does not skip smoke runs"
printf '%s\n' "$job" | grep -q 'failure()' || fail "report job has no failure() condition"
perms="$(printf '%s\n' "$job" | awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f' | sed 's/^ *//' | sort | tr '\n' ' ')"
[ "$perms" = "actions: read issues: write " ] || fail "report permissions are not exactly actions: read and issues: write (got: $perms)"
printf '%s\n' "$job" | grep -q 'secrets\.' && fail "report job references a secret"
printf '%s\n' "$job" | grep -q 'environment:' && fail "report job has an environment"
printf '%s\n' "$job" | grep -Eq 'ref: *\$\{\{ *inputs\.base|agent/' && fail "report job checks out or names the agent's branch"
printf '%s\n' "$job" | grep -q 'agent-build-failure-report.sh" fail' || fail "report job does not run the report script"

# A success run clears the label, in the publish job (no new permissions).
grep -q 'agent-build-failure-report.sh" clear' "$W" || fail "no success path that clears the label"

# The publish job dispatches CI on the agent branch after the draft PR exists (a PR opened with
# GITHUB_TOKEN starts no run, but workflow_dispatch is the documented exception). It holds
# actions: write, and no other job gained it. A failed dispatch never fails the publish.
pub="$(awk '/^  publish:/{f=1;print;next} f&&/^  [a-z]/{exit} f' "$W")"
[ -n "$pub" ] || fail "no publish job"
printf '%s\n' "$pub" | grep -q '^      actions: write$' || fail "publish job lacks actions: write"
[ "$(grep -c 'actions: write' "$W")" -eq 1 ] || fail "actions: write appears outside the publish job (or twice)"
PUB="$here/agent-build-publish.sh"
grep -q 'for wf in ci.yml ui-checks.yml script-tests.yml' "$PUB" || fail "publish script does not dispatch the three workflows"
grep -q 'gh workflow run "\$wf" --repo "\$REPO" --ref "\$branch"' "$PUB" || fail "publish script does not dispatch on the agent branch"
dispatch="$(grep -n 'gh workflow run' "$PUB" | head -1 | cut -d: -f1)"
created="$(grep -n 'gh pr create' "$PUB" | head -1 | cut -d: -f1)"
[ "$dispatch" -gt "$created" ] || fail "the dispatch is not after the PR creation"
grep -A8 'gh workflow run' "$PUB" | grep -q '::warning::' || fail "a failed dispatch does not log a warning"
grep -A6 'gh workflow run' "$PUB" | grep -q 'status=1' && fail "a failed dispatch fails the publish"
grep -q 'ci.yml' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not mention the CI dispatch"
CI="$here/../.github/workflows/ci.yml"
awk '/^on:/{f=1;next} f&&/^[a-z]/{exit} f' "$CI" | grep -Eq '^  workflow_dispatch:' || fail "ci.yml has no workflow_dispatch trigger"
grep -q 'workflow_dispatch' "$here/../docs/NEXTEST_GATE.md" || fail "NEXTEST_GATE.md does not mention the dispatch trigger"
# No ci.yml job may skip on the event name: a dispatch run must run the full set.
grep -Eq "github\.event_name" "$CI" && fail "ci.yml branches on the event name, so a dispatch run could skip jobs"

# Every run: block parses as bash.
tmpd="$(mktemp -d)"
awk -v d="$tmpd" '
  /^ *run: \|$/ { match($0, /^ */); ind = RLENGTH; n++; f = d "/run" n ".sh"; inrun = 1; next }
  inrun {
    match($0, /^ */)
    if ($0 ~ /^ *$/ || RLENGTH > ind) { print substr($0, ind + 1) > f; next }
    inrun = 0
  }
' "$W"
for f in "$tmpd"/run*.sh; do
  [ -e "$f" ] || continue
  sed 's/\${{[^}]*}}/X/g' "$f" > "$f.x"
  bash -n "$f.x" || fail "bash -n failed on a run block ($f)"
done
[ "$(ls "$tmpd"/run*.sh 2>/dev/null | wc -l)" -ge 5 ] || fail "run-block extraction found too few blocks"
rm -rf "$tmpd"
echo "OK: agent-build workflow text tests passed"
