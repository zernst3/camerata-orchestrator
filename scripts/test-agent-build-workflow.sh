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
printf '%s\n' "$img" | grep -q 'agent-build-cache-key.sh" image-load' || fail "image step does not run the image-load mode (#1449), which runs the base's in-test-image.sh"
printf '%s\n' "$img" | grep -Eq '\[ -[fx] |test -[fx] |else' && fail "image step still skips an old base"
printf '%s\n' "$img" | grep -q 'trusted/scripts/in-test-image' && fail "image step runs the trusted copy of in-test-image.sh against the work tree"
grep -q '"\${work}/scripts/in-test-image.sh"\|\./scripts/in-test-image.sh image' "$here/agent-build-cache-key.sh" || fail "image-load does not run the base's own in-test-image.sh"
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
run again until it exits 0 or 3
Exit 3 means warnings only
they never block the PR and are fixed later as debt
by amending your own last commit with `git commit --amend`
Never rewrite the start commit or anything before it
commit, write the summary, then the mutant proofs of the branch table, then the precheck last
they run only if time is left and never past the stop line
the stop line does not skip it: run it even after the stop line has passed
Exit 1 means a blocking hit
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
grep -q 'for wf in ci.yml script-tests.yml; do' "$PUB" || fail "publish script does not dispatch CI and Script tests"
# UI checks run after the pre-review approves (owner, 2026-12-18), so publish never names them in a dispatch
if grep -q 'for wf in .*ui-checks.yml' "$PUB"; then fail "publish script dispatches ui-checks.yml (it runs after the pre-review approves)"; fi
grep -q 'gh workflow run "\$wf" --repo "\$REPO" --ref "\$branch"' "$PUB" || fail "publish script does not dispatch on the agent branch"
dispatch="$(grep -n 'gh workflow run' "$PUB" | head -1 | cut -d: -f1)"
created="$(grep -n 'gh pr create' "$PUB" | head -1 | cut -d: -f1)"
[ "$dispatch" -gt "$created" ] || fail "the dispatch is not after the PR creation"
# Red first (#1395): dispatched on a trusted grader ref (main or feat, by a fixed rule, never the base input), with the PR number and the head sha, as a separate
# non-fatal dispatch. scripts/red-first* is a protected path, in the check and in the builder's prompt.
grep -q 'gh workflow run red-first.yml --repo "\$REPO" --ref "\$grader_ref" -f "pr=' "$PUB" || fail "publish script does not dispatch red-first.yml on the trusted grader ref with pr"
grep -q 'gh workflow run red-first.yml.*--ref "\$BASE"' "$PUB" && fail "red-first.yml is dispatched on the build's base input"
grep -q 'grader_ref=feat/audit-report-export' "$PUB" || fail "the trusted grader ref rule does not name feat/audit-report-export"
grep -q -- '-f "head=' "$PUB" || fail "publish script does not pass head to red-first.yml"
grep -A6 'gh workflow run red-first.yml' "$PUB" | grep -q '::warning::' || fail "a failed red-first dispatch does not log a warning"
grep -A6 'gh workflow run red-first.yml' "$PUB" | grep -q 'status=1' && fail "a failed red-first dispatch fails the publish"
grep -q 'scripts/red-first\*' "$here/agent-build-check.sh" || fail "agent-build-check.sh does not protect scripts/red-first*"
grep -q 'scripts/red-first\*' "$here/../ci/agent-build/prompt.md" || fail "the builder prompt does not list scripts/red-first* as off limits"
grep -q 'red-first.yml' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not mention the red-first dispatch"
grep -A8 'gh workflow run' "$PUB" | grep -q '::warning::' || fail "a failed dispatch does not log a warning"
grep -A6 'gh workflow run' "$PUB" | grep -q 'status=1' && fail "a failed dispatch fails the publish"
grep -q 'ci.yml' "$here/../docs/AGENT_BUILDS.md" || fail "docs do not mention the CI dispatch"
CI="$here/../.github/workflows/ci.yml"
awk '/^on:/{f=1;next} f&&/^[a-z]/{exit} f' "$CI" | grep -Eq '^  workflow_dispatch:' || fail "ci.yml has no workflow_dispatch trigger"
grep -q 'workflow_dispatch' "$here/../docs/NEXTEST_GATE.md" || fail "NEXTEST_GATE.md does not mention the dispatch trigger"
# No ci.yml job or step may act on the event name: a dispatch run must run the full set. The name
# may appear only under a `concurrency` key (#1569 lanes), which picks a queue, never whether or how
# a job runs. Anywhere else (an `if:`, a `run:` block, an `env:` value, a step input) fails.
event_uses="$(ruby -ryaml -e '
  def walk(node, path, out)
    case node
    when Hash then node.each { |k, v| walk(v, path + [k.to_s], out) }
    when Array then node.each_with_index { |v, i| walk(v, path + [i.to_s], out) }
    else
      out << path.join(".") if node.to_s.include?("github.event_name") && !path.include?("concurrency")
    end
  end
  out = []
  walk(YAML.load_file(ARGV[0]), [], out)
  puts out
' "$CI")" || fail "could not read ci.yml with ruby"
[ -z "$event_uses" ] || fail "ci.yml uses the event name outside a concurrency group, so a dispatch run could differ: $(echo $event_uses)"

# Test scope and a real deadline (#1407). The limit is one named value in the run step; the timeout
# and the deadline the agent sees both come from it, and the deadline goes through env -i.
D="$here/../docs/AGENT_BUILDS.md"
R="$here/../ci/agent-review/prompt.md"
runstep="$(awk '/- name: Run the agent/{f=1;next} f&&/^      - name:/{exit} f' "$W")"
[ -n "$runstep" ] || fail "no run step"
printf '%s\n' "$runstep" | grep -q 'AGENT_LIMIT_MINUTES: *"*150"*$' || fail "the run step has no AGENT_LIMIT_MINUTES value of 150"
printf '%s\n' "$runstep" | grep -q 'timeout --signal=INT --kill-after=60 "\${AGENT_LIMIT_MINUTES}m"' || fail "timeout does not read AGENT_LIMIT_MINUTES"
[ "$(printf '%s\n' "$runstep" | grep -v '^ *#' | grep -c '150')" -eq 1 ] || fail "150 appears more than once in the run step (one source only)"
[ "$(grep -v '^ *#' "$W" | grep -c '150m')" -eq 0 ] || fail "a literal 150m is left in the workflow"
printf '%s\n' "$runstep" | grep -q 'AGENT_DEADLINE_EPOCH=' || fail "the deadline is not passed through env -i"
envi="$(printf '%s\n' "$runstep" | awk '/env -i/{f=1} f&&/claude --bare/{exit} f')"
printf '%s\n' "$envi" | grep -q 'AGENT_DEADLINE_EPOCH="\$AGENT_DEADLINE_EPOCH"' || fail "AGENT_DEADLINE_EPOCH is not in the env -i list"
printf '%s\n' "$envi" | grep -q 'AGENT_TEST_STOP_MINUTES="\${AGENT_TEST_STOP_MINUTES:-40}"' || fail "AGENT_TEST_STOP_MINUTES is not in the env -i list"
grep -q 'AGENT_TEST_STOP_MINUTES' "$P" || fail "the prompt does not name AGENT_TEST_STOP_MINUTES"
grep -q 'fewer than 40 minutes' "$P" && fail "the prompt still hard codes the 40 minute stop line"
printf '%s\n' "$runstep" | grep -q 'the deadline could not be computed' || fail "no refusal when the deadline is missing"
dl_line="$(printf '%s\n' "$runstep" | grep -n 'the deadline could not be computed' | head -1 | cut -d: -f1)"
claude_line="$(printf '%s\n' "$runstep" | grep -n 'claude --bare' | head -1 | cut -d: -f1)"
[ "$dl_line" -lt "$claude_line" ] || fail "the deadline refusal is not before the agent starts"
# Each refusal message is followed (within three lines) by the failed status and an exit, so the
# agent never starts after it.
for msg in 'the deadline could not be computed' 'the commit trailer could not be built'; do
  after="$(printf '%s\n' "$runstep" | grep -A3 "$msg")"
  printf '%s\n' "$after" | grep -q 'echo 1 > "\$STATUS_FILE"' || fail "the refusal '$msg' does not write a failed status"
  printf '%s\n' "$after" | grep -Eq 'exit 0' || fail "the refusal '$msg' does not stop the step"
done
# The prompt: order of work, the stop line, the scope.
grep -q 'AGENT_DEADLINE_EPOCH' "$P" || fail "the prompt does not name AGENT_DEADLINE_EPOCH"
grep -q 'fewer than AGENT_TEST_STOP_MINUTES minutes remain' "$P" || fail "the prompt has no stop line from AGENT_TEST_STOP_MINUTES"
grep -q 'start no new test run' "$P" || fail "the prompt does not say to start no new test run"
grep -q 'Order of work' "$P" || fail "the prompt has no order of work"
for crate in camerata-server camerata camerata-ui; do
  grep -qE "Never a whole-crate run of .*\`$crate\`" "$P" || fail "the prompt does not forbid a whole-crate run of $crate"
done
grep -q 'cargo test --locked -p <crate> <module path or test name>' "$P" || fail "the prompt lacks the filter form"
grep -q 'No filter named means no click-through' "$P" || fail "the prompt lacks the click-through filter rule"
grep -q 'clippy with `-D warnings`' "$P" || fail "the prompt lacks the clippy rule"
grep -q 'Full suite left to CI\.' "$P" || fail "the prompt lacks the line 'Full suite left to CI.'"
grep -q 'never says "all tests pass"' "$P" || fail "the prompt allows an all-tests-pass claim"
grep -q 'A CI red is fixed in the next round' "$P" || fail "the prompt does not say a CI red is fixed in the next round"
# The merge round: the red-first tests and the filtered tests for the files the conflicts touched.
grep -q 'run the red-first tests of the story and the filtered tests for the files the conflicts touched' "$P" || fail "the merge round scope is missing"
grep -q 'run the tests and commit the' "$P" && fail "the merge round still says only 'run the tests'"
# The review prompt and the docs.
grep -q 'Full suite not run' "$R" || fail "the review prompt does not mention the full suite"
grep -q 'a missing red-first run or a missing filter for a changed module still is' "$R" || fail "the review prompt does not keep the red-first and filter findings"
# The OpenRouter section no longer describes a co-author trailer (#1399): it points to the attribution section.
grep -q 'co-author trailer names the model' "$D" && fail "docs still say the co-author trailer names the model"
grep -q '^## Test scope and time limit' "$D" || fail "docs lack the Test scope and time limit section"
for want in AGENT_DEADLINE_EPOCH 'AGENT_LIMIT_MINUTES' '150 minutes' '40 minutes' 'Full suite left to CI' 'camerata-server' 'No filter named means no click-through'; do
  grep -qF "$want" "$D" || fail "docs lack '$want'"
done

# Attribution (#1399): the workflow builds the trailer, the builder copies it, the publish check refuses
# anything else.
printf '%s\n' "$runstep" | grep -q 'agent-build-trailer.sh" commit' || fail "the run step does not build the trailer with agent-build-trailer.sh"
printf '%s\n' "$runstep" | grep -q 'the commit trailer could not be built' || fail "no refusal when the trailer cannot be built"
printf '%s\n' "$envi" | grep -q 'AGENT_COMMIT_TRAILER="\$AGENT_COMMIT_TRAILER"' || fail "AGENT_COMMIT_TRAILER is not in the env -i list"
printf '%s\n' "$runstep" | grep -q 'end every commit with exactly this line' || fail "the head line does not hand over the exact trailer"
printf '%s\n' "$runstep" | grep -q 'use it in the Co-Authored-By trailer' && fail "the head line still tells the builder to write its own Co-Authored-By"
grep -q 'AGENT_COMMIT_TRAILER' "$P" || fail "the prompt does not name AGENT_COMMIT_TRAILER"
grep -q 'never write an address of your own' "$P" || fail "the prompt allows an address of the builder's own"
grep -q 'noreply@anthropic.com' "$P" && fail "the prompt still shows an Anthropic address as an example"
grep -q 'EXPECTED_TRAILER' "$PUB" || fail "publish does not pass the expected trailer to the check"
grep -q 'EXPECTED_PROVIDER' "$PUB" || fail "publish does not pass the provider to the check"
grep -q 'agent-build-trailer.sh' "$PUB" || fail "publish does not build the lines with agent-build-trailer.sh"
[ "$(grep -c 'git config user.email "' "$W")" -eq 2 ] || fail "expected exactly two git config user.email lines in the workflow"
grep 'git config user.email "' "$W" | grep -qv 'agent-build-trailer.sh" author-email' && fail "a git config user.email line does not use the script"
[ "$(grep -c 'git config user.name "' "$W")" -eq 2 ] || fail "expected exactly two git config user.name lines in the workflow"
grep 'git config user.name "' "$W" | grep -qv 'agent-build-trailer.sh" author-name' && fail "a git config user.name line does not use the script"
grep -q 'user.email "noreply@anthropic.com"' "$W" && fail "the workflow still hard-codes the Anthropic author address"
grep -q 'agent-build@camerata.invalid' "$D" || fail "docs lack the non-Anthropic author address"
grep -q 'camerata-agent@users.noreply.github.com' "$D" && fail "docs still name the old users.noreply author address"
grep -q 'RFC 2606' "$D" || fail "docs do not say why the author address ends in .invalid"
grep -q '^## Commit attribution' "$D" || fail "docs lack the Commit attribution section"
grep -qF 'Model: deepseek/deepseek-v4.1-flash-1214 via OpenRouter' "$D" || fail "docs lack the openrouter example"
grep -qF 'Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>' "$D" || fail "docs lack the Anthropic example"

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
# The short jobs run on x64 so they never wait behind the arm builds (owner, 2026-12-18); the agent
# job stays on arm, where its build cache lives.
for job in gate publish report; do
  awk -v j="  ${job}:" '$0 == j { on = 1; next } on && /^  [a-z_-]+:$/ { on = 0 } on && /runs-on:/ { print; exit }' "$W" \
    | grep -q 'runs-on: ubuntu-latest' || fail "the $job job does not run on ubuntu-latest (x64)"
done
awk '$0 == "  agent:" { on = 1; next } on && /^  [a-z_-]+:$/ { on = 0 } on && /runs-on:/ { print; exit }' "$W" \
  | grep -q 'runs-on: ubuntu-24.04-arm' || fail "the agent job left the arm runners"
# The gate step checks every input, critic_model included.
gs="$(awk '/- name: Check the issue and the actor/{f=1;next} f&&/- name:/{exit} f' "$W")"
printf '%s\n' "$gs" | grep -q 'CRITIC_MODEL: \${{ inputs.critic_model }}' || fail "the gate step does not get CRITIC_MODEL"

# Models and the Claude Code pin (2026-12-21): 5.6 is the default, the 5.5 ids stay selectable, one pin in both workflows.
BWF="$here/../.github/workflows/agent-build.yml"; RWF="$here/../.github/workflows/agent-review.yml"
inp() { awk -v k="      $1:" '$0==k{f=1;next} f&&/^      [a-z_]+:$/{exit} f' "$BWF"; }
inp model | grep -q 'default: claude-sonnet-5-6' || fail "the model input does not default to claude-sonnet-5-6"
for id in claude-sonnet-5-6 claude-sonnet-5-5 claude-haiku-5-5; do inp model | grep -q -- "- $id\$" || fail "the model input does not offer $id"; done
inp critic_model | grep -q 'default: claude-sonnet-5-6' || fail "the critic_model input does not default to claude-sonnet-5-6"
for id in claude-sonnet-5-6 claude-opus-5-6 claude-sonnet-5-5 claude-opus-5-5; do inp critic_model | grep -q -- "- $id\$" || fail "the critic_model input does not offer $id"; done
grep -qF 'MODEL_NAME="Claude Sonnet 5.6"' "$BWF" || fail "the inline name map lacks Claude Sonnet 5.6"
grep -qF 'MODEL_NAME="Claude Sonnet 5.5"' "$BWF" || fail "the inline name map lost Claude Sonnet 5.5"
for f in "$BWF" "$RWF"; do grep -q '^  CLAUDE_CODE_VERSION: "2.1.354"$' "$f" || fail "$f does not pin Claude Code 2.1.354"; done
grep -q 'claude-opus-5-6' "$RWF" && grep -q 'claude-sonnet-5-6' "$RWF" || fail "the review workflow's model description does not name the 5.6 ids"
# The pin comment: an exact version, and no dist-tag named as the source of the pin.
pinc="$(grep -B1 '^  CLAUDE_CODE_VERSION: ' "$BWF" | head -1)"
printf '%s\n' "$pinc" | grep -qF 'an exact npm version, never a dist-tag' || fail "the pin comment does not say the pin is an exact version"
printf '%s\n' "$pinc" | grep -qiE 'stable|latest|next' && fail "the pin comment names a dist-tag"
# The inline name map, run as it is in the workflow: a known id gets its name; an unknown id does not
# start the agent (status 1 in STATUS_FILE, exit 0: the step never fails by itself).
nm="$(mktemp -d)"
awk '/^ *case "\$MODEL" in$/ { on = 1 } on { print } on && /^ *esac$/ { exit }' "$BWF" > "$nm/case.sh"
grep -q 'MODEL_NAME=' "$nm/case.sh" || fail "the inline name map was not found"
printf '%s\n' 'echo "started:$MODEL_NAME"' >> "$nm/case.sh"
name_of() { rm -f "$nm/status"; MODEL="$1" MODEL_NAME="" STATUS_FILE="$nm/status" bash "$nm/case.sh" 2> /dev/null; }
[ "$(name_of claude-sonnet-5-6)" = "started:Claude Sonnet 5.6" ] && [ ! -e "$nm/status" ] || fail "claude-sonnet-5-6 is not named Claude Sonnet 5.6"
[ "$(name_of claude-sonnet-5-5)" = "started:Claude Sonnet 5.5" ] || fail "claude-sonnet-5-5 is not named Claude Sonnet 5.5"
[ "$(name_of claude-haiku-5-5)" = "started:Claude Haiku 5.5" ] || fail "claude-haiku-5-5 is not named Claude Haiku 5.5"
out="$(name_of claude-opus-5-7)" || fail "an unknown model id fails the step itself"
[ -z "$out" ] && [ "$(cat "$nm/status" 2> /dev/null)" = 1 ] || fail "an unknown model id starts the agent"
rm -rf "$nm"
echo "ok models and pin"
echo "OK: agent-build workflow text tests passed"
