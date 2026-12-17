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
grep -q 'Merge rounds squash-merge the old branch' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not say merge rounds squash-merge"
grep -q 'merge round whose PR branch itself changes protected paths is refused' "$here/../docs/AGENT_BUILDS.md" || fail "docs lack the protected-path merge round sentence"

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
