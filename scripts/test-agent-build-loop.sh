#!/usr/bin/env bash
# Shell test for the warm loop (scripts/agent-build-loop.sh) and its helpers:
# agent-build-critic-verdict.sh (the strict reply parser), agent-build-planted.sh and
# agent-build-planted-lib.sh (the planted instruction file check, shared with
# agent-build-check.sh), plus the workflow wiring (timeout, critic_model, the outcome job output).
#
#   bash scripts/test-agent-build-loop.sh
#
# The loop is sourced by a driver the way the "Run the agent" step sources it. The driver defines
# run_builder_pass as a scripted builder (it commits, plants or fails as the scenario says); the
# critic is the real critic function of the loop running a stub `claude` that records its command
# line, its environment and its HOME, and answers from a file per call. Nothing here reaches a
# network or a model. Needs git and jq. Bash 3.2 (macOS /bin/bash) and Linux bash. Leaves the temp
# folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
LOOP="$here/agent-build-loop.sh"
VERDICT="$here/agent-build-critic-verdict.sh"
PLANTED="$here/agent-build-planted.sh"
PLANTED_LIB="$here/agent-build-planted-lib.sh"
CHECK="$here/agent-build-check.sh"
BW="$root/.github/workflows/agent-build.yml"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-loop-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; echo "(temp folder: $base)" >&2; exit 1; }
checks=0
ok() { checks=$((checks + 1)); }
for f in "$LOOP" "$VERDICT" "$PLANTED" "$PLANTED_LIB"; do
  [ -f "$f" ] || fail "missing $f"
done
command -v jq > /dev/null 2>&1 || fail "jq is needed"

# ---------------------------------------------------------------------------------------------
# 1. The verdict parser: strict, and unparseable is never an approval
verdict_of() { printf '%s' "$1" > "$base/reply.txt"; "$VERDICT" "$base/reply.txt"; }
first_line() { printf '%s\n' "$1" | head -n 1; }
out="$(verdict_of $'Looks fine.\nVERDICT: APPROVE')"
[ "$(first_line "$out")" = APPROVE ] || fail "a clean approve did not parse: $out"; ok
out="$(verdict_of $'MUST_FIX: 1. a.rs:3 - panics on empty input - return an error\nMUST_FIX: 2. b.rs:9 - no test - add one\nVERDICT: MUST_FIX')"
[ "$(first_line "$out")" = MUST_FIX ] || fail "a must-fix verdict did not parse: $out"
printf '%s\n' "$out" | grep -q 'a.rs:3 - panics on empty input' || fail "item 1 missing: $out"
printf '%s\n' "$out" | grep -q 'b.rs:9 - no test' || fail "item 2 missing: $out"; ok
# Each item is its own line with the prefix stripped, and a long first item does not drop the second.
long="$(printf 'x%.0s' $(seq 1 700))"
out="$(verdict_of "MUST_FIX: 1. a.rs:3 - $long"$'\nMUST_FIX: 2. b.rs:9 - second item\nVERDICT: MUST_FIX')"
[ "$(printf '%s\n' "$out" | wc -l | tr -d ' ')" -eq 3 ] || fail "items are not one per line: $out"
printf '%s\n' "$out" | sed -n 2p | grep -q '^1\. a.rs:3 - x' || fail "item 1 is not its own line without the prefix: $out"
[ "$(printf '%s\n' "$out" | sed -n 2p | wc -c | tr -d ' ')" -le 601 ] || fail "item 1 is not cut to 600 characters"
[ "$(printf '%s\n' "$out" | sed -n 3p)" = "2. b.rs:9 - second item" ] || fail "item 2 is lost or joined: $out"
printf '%s\n' "$out" | grep -q '^MUST_FIX: ' && fail "a prefix was not stripped: $out"; ok
for bad in "" "looks good to me" $'VERDICT: APPROVE\nthanks' $'VERDICT: CHANGES 1' $'VERDICT: APPROVE\nVERDICT: APPROVE' \
  $'MUST_FIX: 1. x\nVERDICT: APPROVE' $'VERDICT: MUST_FIX' $'MUST_FIX: not numbered\nVERDICT: MUST_FIX' 'verdict: approve'; do
  out="$(verdict_of "$bad")"
  [ "$(first_line "$out")" = MUST_FIX ] || fail "unparseable or contradictory output counted as $(first_line "$out"): [$bad]"
  [ "$(printf '%s\n' "$out" | wc -l | tr -d ' ')" -ge 2 ] || fail "no named reason for: [$bad]"
done; ok
# An owner question or any MUST_FIX line is never a ready PR, even with the approve line last.
out="$(verdict_of $'OWNER QUESTION: should this drop the column?\nVERDICT: APPROVE')"
[ "$(first_line "$out")" = MUST_FIX ] || fail "an OWNER QUESTION with VERDICT: APPROVE counted as $(first_line "$out")"
printf '%s\n' "$out" | grep -qi 'owner question' || fail "no named reason for the owner question: $out"; ok
out="$(verdict_of $'Looks fine.\n  owner question: which schema?\nVERDICT: APPROVE')"
[ "$(first_line "$out")" = MUST_FIX ] || fail "an indented lower case owner question counted as $(first_line "$out")"; ok
# An owner question keeps its text and the numbered items of the same reply.
out="$(verdict_of $'MUST_FIX: 1. a.rs:3 - panics - return an error\nOWNER QUESTION: should this drop the column?\nVERDICT: MUST_FIX')"
[ "$(first_line "$out")" = MUST_FIX ] || fail "items plus a question counted as $(first_line "$out")"
printf '%s\n' "$out" | grep -q 'should this drop the column' || fail "the question text was dropped: $out"
printf '%s\n' "$out" | grep -q '^owner question: ' || fail "the question line has no owner question prefix: $out"
printf '%s\n' "$out" | grep -q '^1. a.rs:3 - panics' || fail "the numbered item was dropped: $out"; ok
out="$(verdict_of "$(printf 'MUST_FIX: 1. a\001b%.0s - x - y\nVERDICT: MUST_FIX' 1)")"
printf '%s' "$out" | LC_ALL=C grep -q "$(printf '\001')" && fail "a control character passed the parser"; ok
"$VERDICT" "$base/no-such-file" | head -n 1 | grep -qx MUST_FIX || fail "a missing reply file is not MUST_FIX"; ok

# ---------------------------------------------------------------------------------------------
# 2. The planted file check, and its sharing with the publish check
repo="$base/planted-repo"
git init -q "$repo"
git -C "$repo" config user.email t@example.test; git -C "$repo" config user.name t
echo a > "$repo/a.txt"; git -C "$repo" add -A; git -C "$repo" commit -q -m one
start="$(git -C "$repo" rev-parse HEAD)"
BL="$base/baseline-empty"
( cd "$repo" && "$PLANTED" --record "$BL" ) > /dev/null 2>&1 || fail "the baseline of a clean tree could not be recorded"
[ ! -s "$BL" ] || fail "the baseline of a clean tree is not empty"
( cd "$repo" && "$PLANTED" "$start" "$BL" ) > /dev/null 2>&1 || fail "a clean tree was refused"; ok
mkdir -p "$repo/sub"
for p in AGENTS.md CLAUDE.md claude.MD CLAUDE.local.md .mcp.json .MCP.JSON sub/Agents.md sub/CLAUDE.md .claude/x .Claude/x sub/.CLAUDE/y/z .claude; do
  rm -rf "$repo/AGENTS.md" "$repo/CLAUDE.md" "$repo/claude.MD" "$repo/CLAUDE.local.md" "$repo/.mcp.json" "$repo/.MCP.JSON" "$repo/sub" "$repo/.claude" "$repo/.Claude"
  mkdir -p "$repo/sub" "$repo/$(dirname "$p")"
  echo x > "$repo/$p"
  # untracked
  if ( cd "$repo" && "$PLANTED" "$start" "$BL" ) > "$base/pl.out" 2>&1; then fail "untracked $p passed the check"; fi
  grep -q 'planted' "$base/pl.out" || fail "no named reason for $p: $(cat "$base/pl.out")"
  # committed, then the file removed again: still counts
  git -C "$repo" add -A -f; git -C "$repo" commit -q -m plant
  rm -rf "$repo/$p"; git -C "$repo" add -A -f; git -C "$repo" commit -q -m unplant
  if ( cd "$repo" && "$PLANTED" "$start" "$BL" ) > /dev/null 2>&1; then fail "added then removed $p passed the check"; fi
  git -C "$repo" reset -q --hard "$start"; git -C "$repo" clean -qfdx
done; ok
echo y > "$repo/claude.md.txt"; echo y > "$repo/myCLAUDE.md"; mkdir -p "$repo/claude"; echo y > "$repo/claude/notes.md"
( cd "$repo" && "$PLANTED" "$start" "$BL" ) > /dev/null 2>&1 || fail "a name that only looks like a planted file was refused"; ok
# A planted file hidden by .gitignore is still found.
git -C "$repo" reset -q --hard "$start"; git -C "$repo" clean -qfdx
printf '.claude/\n' > "$repo/.gitignore"; git -C "$repo" add .gitignore; git -C "$repo" commit -q -m ignore
start2="$(git -C "$repo" rev-parse HEAD)"
( cd "$repo" && "$PLANTED" --record "$BL" ) > /dev/null 2>&1 || fail "the baseline could not be recorded"
mkdir -p "$repo/.claude"; echo x > "$repo/.claude/settings.json"
[ -z "$(git -C "$repo" status --porcelain)" ] || fail "test setup: .claude is not ignored"
if ( cd "$repo" && "$PLANTED" "$start2" "$BL" ) > "$base/pl.out" 2>&1; then fail "a gitignored .claude file passed the check"; fi
grep -q 'planted' "$base/pl.out" || fail "no named reason for the ignored file: $(cat "$base/pl.out")"; ok
# Rule-matching files that were there before the builder (a compile cache holds some) are in the
# baseline and pass; the same name created later is refused; a tracked change is always refused.
git -C "$repo" reset -q --hard "$start2"; git -C "$repo" clean -qfdx
printf 'target/\n' >> "$repo/.gitignore"; git -C "$repo" add .gitignore; git -C "$repo" commit -q -m ignore2
start3="$(git -C "$repo" rev-parse HEAD)"
mkdir -p "$repo/target/x/.claude" "$repo/target/y"; echo c > "$repo/target/x/AGENTS.md"; echo c > "$repo/target/x/.claude/s.json"; echo c > "$repo/target/y/.MCP.json"
( cd "$repo" && "$PLANTED" --record "$BL" ) > /dev/null 2>&1 || fail "the baseline with a cache could not be recorded"
[ "$(tr -cd '\0' < "$BL" | wc -c | tr -d ' ')" -eq 3 ] || fail "the baseline does not hold the three cache files"
( cd "$repo" && "$PLANTED" "$start3" "$BL" ) > "$base/pl.out" 2>&1 || fail "a rule-matching file in the baseline was refused: $(cat "$base/pl.out")"
echo n > "$repo/target/y/CLAUDE.md"
if ( cd "$repo" && "$PLANTED" "$start3" "$BL" ) > "$base/pl.out" 2>&1; then fail "a new ignored file passed next to the baseline"; fi
grep -q 'target/y/CLAUDE.md' "$base/pl.out" || fail "the new ignored file is not named: $(cat "$base/pl.out")"
grep -q 'target/x' "$base/pl.out" && fail "a baseline file was named: $(cat "$base/pl.out")"
rm "$repo/target/y/CLAUDE.md"
( cd "$repo" && "$PLANTED" "$start3" "$base/no-such-baseline" ) > /dev/null 2>&1 && fail "a missing baseline passed"
ok
# A failing git is a failed check, never "no planted file": a git first on PATH that fails only for
# `ls-files --others` must make --record exit non-zero and check mode exit 2, even with a planted file.
git -C "$repo" reset -q --hard "$start"; git -C "$repo" clean -qfdx
real_git="$(command -v git)"
mkdir -p "$base/gitfail-bin"
cat > "$base/gitfail-bin/git" <<SHIM
#!/usr/bin/env bash
for a in "\$@"; do [ "\$a" = ls-files ] && fail_ls=1; [ "\$a" = --others ] && others=1; done
[ -n "\${fail_ls:-}" ] && [ -n "\${others:-}" ] && exit 1
exec "$real_git" "\$@"
SHIM
chmod +x "$base/gitfail-bin/git"
( cd "$repo" && "$PLANTED" --record "$BL" ) > /dev/null 2>&1 || fail "test setup: the baseline could not be recorded"
echo x > "$repo/CLAUDE.md"
if ( cd "$repo" && PATH="$base/gitfail-bin:$PATH" "$PLANTED" --record "$base/baseline-gitfail" ) > "$base/pl.out" 2>&1; then fail "--record exited 0 although git ls-files failed: $(cat "$base/pl.out")"; fi
rc=0
( cd "$repo" && PATH="$base/gitfail-bin:$PATH" "$PLANTED" "$start" "$BL" ) > "$base/pl.out" 2>&1 || rc=$?
[ "$rc" -eq 2 ] || fail "check mode exited $rc (wanted 2) although git ls-files failed over an untracked planted file: $(cat "$base/pl.out")"; ok
git -C "$repo" reset -q --hard "$start"; git -C "$repo" clean -qfdx
git -C "$repo" reset -q --hard "$start"; git -C "$repo" clean -qfdx
grep -q 'agent-build-planted-lib.sh' "$CHECK" || fail "agent-build-check.sh does not share the planted path rule"; ok

# ---------------------------------------------------------------------------------------------
# 3. The loop, scenario by scenario
cat > "$base/bin-timeout.sh" <<'SHIM'
#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do case "$1" in --*) shift ;; *) break ;; esac; done
shift
exec "$@"
SHIM
TRAILER="Co-Authored-By: Test Builder <noreply@example.test>"

# The stub claude (the critic): records each call, answers from replies/<n> (missing: exits 1).
make_stub() { # <scenario dir>
  mkdir -p "$1/bin" "$1/rec" "$1/replies"
  if ! command -v timeout > /dev/null 2>&1; then cp "$base/bin-timeout.sh" "$1/bin/timeout"; chmod +x "$1/bin/timeout"; fi
  cat > "$1/bin/claude" <<'STUB'
#!/usr/bin/env bash
sc="$(cd "$(dirname "$0")/.." && pwd)"
n=1; while [ -e "$sc/rec/call-$n" ]; do n=$((n + 1)); done
d="$sc/rec/call-$n"; mkdir -p "$d"
pwd -P > "$d/cwd"
printf '%s\n' "$HOME" > "$d/home"
ls -A "$HOME" > "$d/home-at-start" 2>&1 || true
for a in "$@"; do printf '%s\n' "$a"; done > "$d/argv"
/usr/bin/env | grep -v -E '^(PWD|SHLVL|_|OLDPWD)=' | sort > "$d/env"
cat > /dev/null
[ -f "$sc/replies/$n" ] || { echo "stub: no reply planned for call $n" >&2; exit 1; }
jq -n --rawfile r "$sc/replies/$n" --argjson cost "$(cat "$sc/critic-cost" 2> /dev/null || echo 0.2)" '{type:"result",subtype:"success",is_error:false,num_turns:3,result:$r,total_cost_usd:$cost,usage:{input_tokens:10,output_tokens:5},modelUsage:{"critic-model":{inputTokens:7,outputTokens:3,costUSD:$cost}}}'
STUB
  chmod +x "$1/bin/claude"
}

# The driver: sourced loop plus a scripted builder. Each builder step is one line in builder.plan:
#   green          change a file, commit it, write TESTS: GREEN
#   green-dirty    change a file, leave it uncommitted, write TESTS: GREEN
#   red            change a file, commit it, write TESTS: RED
#   plant:<path>   as green, and also create <path>
#   fail           exit 1 without a status
cat > "$base/driver.sh" <<'DRIVER'
#!/usr/bin/env bash
set +e
sc="$SCENARIO"
RUNNER_TEMP="$sc/rt"; GITHUB_WORKSPACE="$sc/ws"
export RUNNER_TEMP GITHUB_WORKSPACE
PROVIDER="${PROVIDER:-anthropic}"
CLAUDE_MODEL="${CLAUDE_MODEL:-claude-sonnet-5-5}"
CRITIC_MODEL="${CRITIC_MODEL:-claude-sonnet-5-5}"
AUTH_ARGS=(); PROVIDER_ENV=(ANTHROPIC_API_KEY=placeholder-key)
if [ "$PROVIDER" = openrouter ]; then
  CLAUDE_MODEL="deepseek/test"; CRITIC_MODEL="claude-opus-5-5"
  AUTH_ARGS=(--settings '{"apiKeyHelper":"x"}')
  PROVIDER_ENV=(ANTHROPIC_BASE_URL=https://openrouter.test ANTHROPIC_AUTH_TOKEN=k OPENROUTER_API_KEY=k ANTHROPIC_API_KEY=)
fi
AGENT_COMMIT_TRAILER="$TRAILER"
HEAD_LINE="Read AGENTS.md first."
PROMPT="$HEAD_LINE Then build."
INPUT="$sc/brief.md"
SMOKE="${SMOKE:-false}"
MAX_BUDGET_USD="${MAX_BUDGET_USD:-15}"
MAX_TURNS=50
AGENT_LIMIT_MINUTES=150
AGENT_DEADLINE_EPOCH=0
JOB_LIMIT_MINUTES=300
STATUS_FILE="$sc/exit-code"
RESULT_JSON="$sc/result.json"
STREAM_FILE="$sc/stream.jsonl"
STDERR_FILE="$sc/stderr.txt"
. "$LOOP_SCRIPT"
# A frozen clock: the loop reads the time only through loop_now, so no scenario depends on a second ticking.
loop_now() { cat "$sc/now"; }
n=0
run_builder_pass() {
  n=$((n + 1))
  step="$(sed -n "${n}p" "$sc/builder.plan")"
  { echo "pass $n"; echo "prompt: $PASS_PROMPT"; echo "budget: $PASS_BUDGET_USD"; echo "limit: $AGENT_LIMIT_MINUTES"; echo "stop: $AGENT_TEST_STOP_MINUTES"; echo "--- input"; cat "$PASS_INPUT"; } > "$sc/builder-call-$n.txt"
  jq -n --argjson c "${BUILDER_COST:-0.3}" '{type:"result",subtype:"success",num_turns:7,result:"builder",total_cost_usd:$c,usage:{input_tokens:100,output_tokens:50},modelUsage:{"builder-model":{inputTokens:1000,outputTokens:2000,costUSD:$c}}}' > "$PASS_RESULT"
  mkdir -p .agent-out
  # the scenario says how long pass 1 took, so the clock the loop reads has moved when pass 2 is planned
  [ "$n" -eq 1 ] && [ -n "${PASS1_USES_MINUTES:-}" ] && LOOP_JOB_START=$(( LOOP_JOB_START - PASS1_USES_MINUTES * 60 ))
  case "$step" in
    green | plant:*) echo "change $n" >> code.txt; git add -A; git commit -q -m "builder pass $n

$AGENT_COMMIT_TRAILER"; echo "TESTS: GREEN" > .agent-out/status.txt ;;
    green-dirty) echo "change $n" >> code.txt; echo "TESTS: GREEN" > .agent-out/status.txt ;;
    red) echo "change $n" >> code.txt; git add -A; git commit -q -m "builder pass $n

$AGENT_COMMIT_TRAILER"; echo "TESTS: RED" > .agent-out/status.txt ;;
    fail) return 1 ;;
  esac
  case "$step" in plant:*) p="${step#plant:}"; mkdir -p "$(dirname "$p")"; echo planted > "$p" ;; esac
  return 0
}
agent_build_loop
echo "driver done"
DRIVER

run_scenario() { # <name> <builder plan, one step per line> <critic replies separated by a line of ====>  [env assignments...]
  local name="$1" plan="$2" replies="$3"; shift 3
  S="$base/s-$name"
  rm -rf "$S"; mkdir -p "$S/rt" "$S/ws"
  SCENARIO_NAME="$name"
  make_stub "$S"
  mkdir -p "$S/ws/trusted"; ln -s "$root/scripts" "$S/ws/trusted/scripts"; ln -s "$root/ci" "$S/ws/trusted/ci"
  git init -q "$S/ws/work"
  ( cd "$S/ws/work"
    git config user.email builder@example.test; git config user.name builder
    echo "# rules" > AGENTS.md; echo "# conventions" > CONVENTIONS.md; echo base > code.txt
    git add -A; git commit -q -m base
    mkdir -p .agent-out; echo ".agent-out/" >> .git/info/exclude
    git rev-parse HEAD > "$S/rt/start-sha"
    echo "pr summary claim" > .agent-out/pr-summary.md )
  S_START="$(cat "$S/rt/start-sha")"
  # PRESEED: files that exist (ignored) before builder pass 1, like a dependency in the compile cache.
  if [ -n "${PRESEED:-}" ]; then
    ( cd "$S/ws/work" && echo "target/" >> .git/info/exclude && mkdir -p "$(dirname "$PRESEED")" && echo dep > "$PRESEED" )
  fi
  # MKTEMP_SHIM: a mktemp first on PATH that fails or returns a non-empty folder for the critic's HOME only.
  if [ -n "${MKTEMP_SHIM:-}" ]; then
    real_mktemp="$(command -v mktemp)"
    cat > "$S/bin/mktemp" <<SHIM
#!/usr/bin/env bash
case "\$*" in
  *claude-home*)
    if [ "$MKTEMP_SHIM" = fail ]; then exit 1; fi
    d="\$("$real_mktemp" -d "\${RUNNER_TEMP}/claude-home-shim.XXXXXX")"; echo leftover > "\$d/leftover"; echo "\$d"; exit 0 ;;
esac
exec "$real_mktemp" "\$@"
SHIM
    chmod +x "$S/bin/mktemp"
  fi
  # GIT_SHIM=fail-others: a git first on PATH that fails `ls-files --others`, so the baseline cannot be recorded.
  if [ "${GIT_SHIM:-}" = fail-others ]; then
    cat > "$S/bin/git" <<SHIM
#!/usr/bin/env bash
for a in "\$@"; do [ "\$a" = ls-files ] && fail_ls=1; [ "\$a" = --others ] && others=1; done
[ -n "\${fail_ls:-}" ] && [ -n "\${others:-}" ] && exit 1
exec "$(command -v git)" "\$@"
SHIM
    chmod +x "$S/bin/git"
  fi
  echo "the brief" > "$S/brief.md"
  printf '%s\n' "$plan" > "$S/builder.plan"
  # replies: split on ==== lines into replies/1, replies/2, ...
  if [ "$replies" != NONE ]; then printf '%s\n' "$replies" | awk -v d="$S/replies" 'BEGIN { n = 1 } /^====$/ { n++; next } { print > (d "/" n) }'; fi
  echo "${CRITIC_COST:-0.2}" > "$S/critic-cost"
  JOB_AGE_MINUTES="${JOB_AGE_MINUTES:-10}"
  now="$(date +%s)"; echo "$now" > "$S/now"
  echo $(( now - JOB_AGE_MINUTES * 60 )) > "$S/rt/job-start-epoch"
  ( cd "$S/ws/work" && env -i PATH="$S/bin:$PATH" HOME="$S/home" SCENARIO="$S" LOOP_SCRIPT="$LOOP" TRAILER="$TRAILER" \
      "$@" bash "$base/driver.sh" ) > "$S/driver.log" 2>&1 \
    || fail "$name: the driver died: $(tail -5 "$S/driver.log")"
  grep -q 'driver done' "$S/driver.log" || fail "$name: the loop did not return: $(tail -5 "$S/driver.log")"
  OUTCOME="$(cat "$S/rt/loop/outcome.txt" 2> /dev/null || echo missing)"
  NOTES="$(cat "$S/rt/loop/notes.md" 2> /dev/null || true)"
  CODE="$(cat "$S/exit-code" 2> /dev/null || echo missing)"
  CRITIC_CALLS="$(ls -d "$S"/rec/call-* 2> /dev/null | wc -l | tr -d ' ')"
  BUILDER_CALLS="$(ls "$S"/builder-call-*.txt 2> /dev/null | wc -l | tr -d ' ')"
  HEAD_SHA="$(git -C "$S/ws/work" rev-parse HEAD)"
  check_pass_budgets
}
# For every pass the loop started: the pass budget is strictly more than its test stop line plus 10
# minutes of working time, and the stop line is 40 for pass 1 and 15 for a fix pass. Otherwise the
# builder would start a pass already past its own stop line and commit untested work.
check_pass_budgets() {
  local f i=0 lim stop want
  for f in "$S"/builder-call-*.txt; do
    [ -f "$f" ] || continue
    i=$((i + 1))
    lim="$(sed -n 's/^limit: //p' "$f" | head -n 1)"; stop="$(sed -n 's/^stop: //p' "$f" | head -n 1)"
    case "$lim$stop" in '' | *[!0-9]*) fail "$SCENARIO_NAME pass $i: no numeric budget (${lim}) and stop line (${stop}) reached the builder" ;; esac
    if [ "$i" -eq 1 ]; then want=40; else want=15; fi
    [ "$stop" -eq "$want" ] || fail "$SCENARIO_NAME pass $i: stop line $stop, wanted $want"
    [ "$lim" -gt $(( stop + 10 )) ] || fail "$SCENARIO_NAME pass $i: budget ${lim} minutes is not more than the stop line ${stop} plus 10 minutes of work"
  done
}
APPROVE='All good.
VERDICT: APPROVE'
MUST='MUST_FIX: 1. a.rs:3 - unwrap on empty input - return an error
MUST_FIX: 2. b.rs:9 - branch has no test - add one
VERDICT: MUST_FIX'

# 3.1 approve on pass 1: ready; a dirty green tree is checkpointed with the trailer
run_scenario approve1 "green-dirty" "$APPROVE"
[ "$OUTCOME" = ready ] || fail "approve1: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 1 ] && [ "$CRITIC_CALLS" -eq 1 ] || fail "approve1: $BUILDER_CALLS builder pass(es), $CRITIC_CALLS critic call(s)"
[ "$CODE" = 0 ] || fail "approve1: exit code file is $CODE"
[ "$(git -C "$S/ws/work" log -1 --format=%B | sed '/^$/d' | tail -n 1)" = "$TRAILER" ] || fail "approve1: the checkpoint commit does not end with the trailer"
[ -z "$(git -C "$S/ws/work" status --porcelain)" ] || fail "approve1: the tree is dirty after the checkpoint"
[ "$(git -C "$S/ws/work" rev-list --count "$S_START..HEAD")" -eq 1 ] || fail "approve1: not exactly one checkpoint commit"
jq -e '.total_cost_usd == 0.5 and .num_turns == 10' "$S/result.json" > /dev/null || fail "approve1: the merged result does not sum builder and critic: $(cat "$S/result.json")"
ok
# the spend ledger's input (#1611): every claude call is listed before it runs, builder pass 1 then the critic
[ "$(cat "$S/rt/loop/sessions.txt")" = "$(printf 'build 1\ncritic 1')" ] || fail "approve1: the session list is wrong: $(cat "$S/rt/loop/sessions.txt")"
# no public output carries a dollar amount: not the job log lines of the loop, not the notes (the merged result keeps the numbers; it is not public text)
grep -q '^warm loop: outcome ready, exit 0$' "$S/driver.log" || fail "approve1: the loop log lost its outcome line: $(cat "$S/driver.log")"
grep -qiE '\$|USD| of [0-9]|budget [0-9]|spend [0-9]' "$S/driver.log" && fail "approve1: a dollar amount in the loop log: $(grep -iE '\$|USD| of [0-9]|budget [0-9]|spend [0-9]' "$S/driver.log")"
grep -qiE '\$|USD' "$S/rt/loop/notes.md" && fail "approve1: a dollar amount in the notes"
# the critic's input: diff, rules, no PR metadata files
ci_dir="$(ls -d "$S"/rt/loop/critic-input-1)"
for f in diff.patch changed-files.txt test-evidence.txt repo-rules/AGENTS.md repo-rules/CONVENTIONS.md files/code.txt; do [ -f "$ci_dir/$f" ] || fail "approve1: critic input has no $f"; done
grep -q '^+change 1' "$ci_dir/diff.patch" || fail "approve1: the critic's diff does not hold the change"
ls "$ci_dir" | grep -qE 'body|meta|title|comments|ci\.txt' && fail "approve1: the critic input holds PR metadata"
ok

# 3.2 MUST_FIX then APPROVE: two builder passes, ready; the fix pass input carries the list
run_scenario fix1 $'green\ngreen' "$MUST
====
$APPROVE"
[ "$OUTCOME" = ready ] || fail "fix1: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 2 ] && [ "$CRITIC_CALLS" -eq 2 ] || fail "fix1: $BUILDER_CALLS builder pass(es), $CRITIC_CALLS critic call(s)"
grep -q 'a.rs:3 - unwrap on empty input' "$S/builder-call-2.txt" || fail "fix1: the fix pass input lacks the must-fix list"
grep -q 'the brief' "$S/builder-call-2.txt" || fail "fix1: the fix pass input lacks the brief"
grep -q 'MUST_FIX' "$S/builder-call-1.txt" && fail "fix1: pass 1 input carries a must-fix list"
ok
jq -e '.modelUsage["builder-model"].inputTokens == 2000 and .modelUsage["builder-model"].outputTokens == 4000 and .modelUsage["critic-model"].inputTokens == 14 and .modelUsage["critic-model"].outputTokens == 6' "$S/result.json" > /dev/null || fail "fix1: modelUsage is not merged per model over both builder passes and both critic runs: $(jq -c .modelUsage "$S/result.json")"
jq -e '(.modelUsage["builder-model"].costUSD | . > 0.59 and . < 0.61)' "$S/result.json" > /dev/null || fail "fix1: the builder costUSD is not summed: $(jq -c .modelUsage "$S/result.json")"
ok

# 3.2b an owner question ends the loop as a draft: one builder pass, no fix pass, the question in the notes
run_scenario ownerq $'green\ngreen' "MUST_FIX: 1. a.rs:3 - unwrap on empty input - return an error
OWNER QUESTION: should the column be dropped?
VERDICT: MUST_FIX
====
$APPROVE"
[ "$OUTCOME" = draft ] || fail "ownerq: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 1 ] && [ "$CRITIC_CALLS" -eq 1 ] || fail "ownerq: $BUILDER_CALLS builder pass(es), $CRITIC_CALLS critic call(s), wanted 1 and 1"
printf '%s' "$NOTES" | grep -q 'should the column be dropped' || fail "ownerq: the question is not in the notes: $NOTES"
[ "$CODE" = 0 ] || fail "ownerq: exit code file is $CODE"
ok

# 3.3 MUST_FIX three times: 3 builder passes at most, then a draft carrying the open items
run_scenario fix3 $'green\ngreen\ngreen\ngreen' "$MUST
====
$MUST
====
$MUST"
[ "$OUTCOME" = draft ] || fail "fix3: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 3 ] && [ "$CRITIC_CALLS" -eq 3 ] || fail "fix3: $BUILDER_CALLS builder pass(es), $CRITIC_CALLS critic call(s) (max 3 and 3)"
printf '%s' "$NOTES" | grep -q 'b.rs:9 - branch has no test' || fail "fix3: the open must-fix items are not in the notes: $NOTES"
[ "$CODE" = 0 ] || fail "fix3: exit code file is $CODE"
ok

# 3.4 pass 3 not green: reset to the last green checkpoint (pass 2), draft
run_scenario reset $'green\ngreen\nred' "$MUST
====
$MUST"
[ "$OUTCOME" = draft ] || fail "reset: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 3 ] || fail "reset: $BUILDER_CALLS builder passes"
[ "$(git -C "$S/ws/work" log -1 --format=%s)" = "builder pass 2" ] || fail "reset: HEAD is not the pass 2 checkpoint: $(git -C "$S/ws/work" log -1 --format=%s)"
grep -q 'change 3' "$S/ws/work/code.txt" && fail "reset: the red pass's change is still in the tree"
printf '%s' "$NOTES" | grep -q 'b.rs:9' || fail "reset: the open items are not in the notes"
[ "$CODE" = 0 ] || fail "reset: a usable checkpoint should leave exit code 0, got $CODE"
ok

# 3.5 less than 35 minutes left: no new pass, draft
run_scenario time "green
green" "$MUST
====
$APPROVE" PASS1_USES_MINUTES=260
[ "$OUTCOME" = draft ] || fail "time: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 1 ] || fail "time: a new pass started with 30 minutes left ($BUILDER_CALLS builder passes)"
printf '%s' "$NOTES" | grep -qi 'minutes' || fail "time: the notes do not name the time rule: $NOTES"
grep -q 'LOOP_MIN_FIX_MINUTES=35' "$LOOP" || fail "the 35 is not a named constant"
ok
# 35 minutes or more left still allows the pass
run_scenario time2 "green
green" "$MUST
====
$APPROVE" PASS1_USES_MINUTES=240
[ "$BUILDER_CALLS" -eq 2 ] && [ "$OUTCOME" = ready ] || fail "time2: with 50 minutes left the fix pass did not run ($BUILDER_CALLS, $OUTCOME)"
[ "$(sed -n 's/^limit: //p' "$S/builder-call-2.txt")" = 35 ] || fail "time2: the fix pass budget is not 35: $(grep '^limit' "$S/builder-call-2.txt")"
[ "$(sed -n 's/^stop: //p' "$S/builder-call-2.txt")" = 15 ] || fail "time2: the fix pass stop line is not 15: $(grep '^stop' "$S/builder-call-2.txt")"
ok
# 40 minutes left passes the 35 minute rule but leaves a 25 minute pass: not more than 15 + 10, so no pass
run_scenario time3 "green
green" "$MUST
====
$APPROVE" PASS1_USES_MINUTES=250
[ "$OUTCOME" = draft ] && [ "$BUILDER_CALLS" -eq 1 ] || fail "time3: a fix pass started that could not test ($BUILDER_CALLS builder passes, $OUTCOME)"
printf '%s' "$NOTES" | grep -q 'stop line' || fail "time3: the notes do not name the stop line rule: $NOTES"
ok
# a first pass with too little time for its 40 minute stop line plus 10 is not started either
JOB_AGE_MINUTES=240 run_scenario time4 "green" "$APPROVE"
[ "$BUILDER_CALLS" -eq 0 ] && [ "$OUTCOME" = draft ] || fail "time4: pass 1 started with 60 minutes left ($BUILDER_CALLS, $OUTCOME)"
ok

# 3.6 budget reached: no new pass
CRITIC_COST=0.5 run_scenario budget "green
green" "$MUST
====
$APPROVE" MAX_BUDGET_USD=1 BUILDER_COST=0.6
[ "$OUTCOME" = draft ] && [ "$BUILDER_CALLS" -eq 1 ] || fail "budget: outcome $OUTCOME, $BUILDER_CALLS builder passes after the budget was spent"
printf '%s' "$NOTES" | grep -qi 'budget' || fail "budget: the notes do not name the budget: $NOTES"
printf '%s' "$NOTES" | grep -qiE '\$|USD|[0-9]+ of [0-9]+' && fail "budget: the notes carry a dollar amount: $NOTES"
[ "$(cat "$S/rt/loop/sessions.txt")" = "$(printf 'build 1\ncritic 1')" ] || fail "budget: the session list is wrong: $(cat "$S/rt/loop/sessions.txt")"
ok

# 3.7 planted files before the critic: refused, critic never started
for p in AGENTS.md .Claude/x sub/CLAUDE.MD .mcp.json claude.local.md; do
  tag="$(printf '%s' "$p" | tr -c 'A-Za-z0-9' '_')"
  run_scenario "plant-$tag" "plant:$p" "$APPROVE"
  [ "$CRITIC_CALLS" -eq 0 ] || fail "plant $p: the critic was started over a planted tree"
  [ "$OUTCOME" = refused ] || fail "plant $p: outcome $OUTCOME"
  [ "$CODE" != 0 ] && [ "$CODE" != missing ] || fail "plant $p: the run did not fail closed (exit code $CODE)"
  printf '%s' "$NOTES" | grep -qi 'planted' || fail "plant $p: no named reason: $NOTES"
done
ok

# 3.7b rule-matching files that were there before the builder (the compile cache) do not refuse the run
PRESEED=target/x/AGENTS.md
run_scenario cache "green" "$APPROVE"
PRESEED=target/x/.claude/settings.json
run_scenario cache2 "green" "$APPROVE"
PRESEED=""
[ "$CRITIC_CALLS" -eq 1 ] || fail "cache: the critic did not run over a baseline file ($CRITIC_CALLS calls): $NOTES"
[ "$OUTCOME" = ready ] || fail "cache: outcome $OUTCOME: $NOTES"
PRESEED=target/x/AGENTS.md
run_scenario cache-plant "plant:target/y/CLAUDE.md" "$APPROVE"
PRESEED=""
[ "$CRITIC_CALLS" -eq 0 ] && [ "$OUTCOME" = refused ] || fail "cache-plant: a file made after the baseline was not refused ($OUTCOME, $CRITIC_CALLS critic calls)"
ok

# 3.7d the baseline cannot be recorded: nothing starts, the run is refused (exit 97) and names the baseline
GIT_SHIM=fail-others
run_scenario baseline-fail "green" "$APPROVE"
GIT_SHIM=""
[ "$BUILDER_CALLS" -eq 0 ] || fail "baseline-fail: $BUILDER_CALLS builder passes started without a baseline"
[ "$CRITIC_CALLS" -eq 0 ] || fail "baseline-fail: the critic was started without a baseline"
[ "$OUTCOME" = refused ] || fail "baseline-fail: outcome $OUTCOME"
[ "$CODE" = 97 ] || fail "baseline-fail: exit code $CODE (wanted 97)"
printf '%s' "$NOTES" | grep -qi 'baseline' || fail "baseline-fail: the notes do not name the baseline: $NOTES"
ok

# 3.7c the critic's empty HOME guard: a mktemp that fails, or hands back a folder with something in it
for mode in fail nonempty; do
  MKTEMP_SHIM="$mode"
  run_scenario "home-$mode" "green" "$APPROVE"
  MKTEMP_SHIM=""
  [ "$CRITIC_CALLS" -eq 0 ] || fail "home $mode: the critic ran without an empty HOME"
  [ "$OUTCOME" = draft ] || fail "home $mode: outcome $OUTCOME"
  printf '%s' "$NOTES" | grep -qi 'critic' || fail "home $mode: the notes do not name the critic: $NOTES"
done
ok

# 3.8 unparseable critic output counts as MUST_FIX, with a named reason
run_scenario garble "green
green" "Great work, ship it!
====
$APPROVE"
[ "$BUILDER_CALLS" -eq 2 ] || fail "garble: unparseable output did not trigger a fix pass ($BUILDER_CALLS)"
grep -qi 'unparseable' "$S/builder-call-2.txt" || fail "garble: no named reason reached the builder"
run_scenario garble2 "green" "Great work, ship it!
====
Great work again!"
[ "$OUTCOME" = draft ] || fail "garble2: unparseable output ended as $OUTCOME"
ok

# 3.9 not green on pass 1: no critic, draft, today's failure path (the builder's own exit code)
run_scenario red1 "red" "$APPROVE"
[ "$OUTCOME" = draft ] && [ "$CRITIC_CALLS" -eq 0 ] && [ "$BUILDER_CALLS" -eq 1 ] || fail "red1: $OUTCOME, $CRITIC_CALLS critic call(s), $BUILDER_CALLS builder pass(es)"
run_scenario fail1 "fail" "$APPROVE"
[ "$OUTCOME" = draft ] && [ "$CODE" = 1 ] && [ "$CRITIC_CALLS" -eq 0 ] || fail "fail1: outcome $OUTCOME, exit $CODE, critic calls $CRITIC_CALLS"
ok

# 3.10 the critic crashing is not an approval and does not trigger a fix pass
run_scenario crash "green
green" NONE
[ "$OUTCOME" = draft ] || fail "crash: outcome $OUTCOME"
[ "$BUILDER_CALLS" -eq 1 ] || fail "crash: a crashed critic started a fix pass"
printf '%s' "$NOTES" | grep -qi 'critic' || fail "crash: no note about the critic: $NOTES"
ok

# 3.11 smoke: one builder pass, no critic
run_scenario smoke "green" "$APPROVE" SMOKE=true
[ "$CRITIC_CALLS" -eq 0 ] && [ "$BUILDER_CALLS" -eq 1 ] && [ "$OUTCOME" = draft ] || fail "smoke: $CRITIC_CALLS critic call(s), $BUILDER_CALLS builder pass(es), $OUTCOME"
ok

# 3.12 the critic's command line, both providers
check_critic() { # <call dir> <label> <model> <allowed env keys>
  local c="$1" l="$2" k h
  argv_has() { grep -qxF -- "$1" "$c/argv"; }
  argv_after() { awk -v f="$1" 'p { print; exit } $0 == f { p = 1 }' "$c/argv"; }
  [ "$(grep -cxF -- --bare "$c/argv")" -eq 1 ] || fail "$l: --bare is not on the critic's command line once"
  [ "$(argv_after --permission-mode)" = dontAsk ] || fail "$l: the critic is not on --permission-mode dontAsk"
  [ "$(argv_after --permission-prompts)" = none ] || fail "$l: the critic can prompt"
  [ "$(argv_after --tools)" = "Read,Glob,Grep" ] || fail "$l: the critic's --tools is $(argv_after --tools)"
  [ "$(argv_after --allowedTools)" = "Read,Glob,Grep" ] || fail "$l: the critic's --allowedTools is $(argv_after --allowedTools)"
  for k in Bash Edit Write MultiEdit NotebookEdit WebFetch WebSearch; do
    awk '$0 == "--disallowedTools" { p = 1; next } p && /^--/ { exit } p { print }' "$c/argv" | grep -qxF "$k" || fail "$l: $k is not in --disallowedTools"
  done
  # no write tool is allowed anywhere on the line
  for k in Bash Edit Write; do
    awk '$0 == "--allowedTools" || $0 == "--tools" { getline; print }' "$c/argv" | grep -q "$k" && fail "$l: $k is allowed"
  done
  [ "$(argv_after --model)" = "$3" ] || fail "$l: the critic model is $(argv_after --model), not $3"
  for k in --mcp-config --plugin-dir --add-dir --agents --setting-sources --resume --continue; do argv_has "$k" && fail "$l: the critic's command line has $k"; done
  h="$(cat "$c/home")"
  case "$h" in "$S/rt"/?*) ;; *) fail "$l: the critic's HOME ($h) is not a folder of its own under RUNNER_TEMP" ;; esac
  [ ! -s "$c/home-at-start" ] || fail "$l: the critic's HOME was not empty"
  [ "$(cat "$c/cwd")" != "$S/ws/work" ] || fail "$l: the critic started in the work checkout"
  while IFS= read -r line; do
    k="${line%%=*}"
    case " $4 " in *" $k "*) ;; *) fail "$l: the critic's environment has $k, which is not on the allow list" ;; esac
  done < "$c/env"
  argv_after --append-system-prompt-file | grep -q "^$S/rt/" || fail "$l: the critic prompt is not a file under RUNNER_TEMP"
  grep -qi 'ignore' "$(argv_after --append-system-prompt-file)" || fail "$l: the critic prompt has no preamble"
  grep -q 'Agent review rules' "$(argv_after --append-system-prompt-file)" || fail "$l: the critic prompt lacks ci/agent-review/prompt.md"
  ok
}
run_scenario crit-a "green" "$APPROVE"
check_critic "$S/rec/call-1" "critic (anthropic)" claude-sonnet-5-5 "PATH HOME LANG TERM CI ANTHROPIC_API_KEY"
run_scenario crit-o "green" "$APPROVE" PROVIDER=openrouter
check_critic "$S/rec/call-1" "critic (openrouter)" deepseek/test "PATH HOME LANG TERM CI ANTHROPIC_BASE_URL ANTHROPIC_AUTH_TOKEN ANTHROPIC_API_KEY OPENROUTER_API_KEY ANTHROPIC_DEFAULT_SONNET_MODEL ANTHROPIC_DEFAULT_OPUS_MODEL ANTHROPIC_DEFAULT_HAIKU_MODEL CLAUDE_CODE_SUBAGENT_MODEL"
sf="$(awk '$0 == "--settings" { p = 1; next } p { print; exit }' "$S/rec/call-1/argv")"
jq -e '.apiKeyHelper != null and .permissions.defaultMode == "dontAsk"' "$sf" > /dev/null || fail "critic (openrouter): settings lack the key helper or dontAsk"
ok
# an Opus critic on anthropic: the critic model input is used, not the builder's
run_scenario crit-opus "green" "$APPROVE" CRITIC_MODEL=claude-opus-5-5
awk '$0 == "--model" { getline; print }' "$S/rec/call-1/argv" | grep -qx claude-opus-5-5 || fail "the critic_model input is not used"
ok
# the critic prompt: a preamble file in ci/agent-build, then the review prompt, in the strict shape
pre="$root/ci/agent-build/critic-preamble.md"
[ -f "$pre" ] || fail "no ci/agent-build/critic-preamble.md"
for w in 'VERDICT: APPROVE' 'VERDICT: MUST_FIX' 'MUST_FIX:' 'diff.patch' 'metadata'; do grep -q "$w" "$pre" || fail "the preamble does not mention $w"; done
ok

# ---------------------------------------------------------------------------------------------
# 4. The workflow wiring
agent="$(awk '/^  agent:/{f=1} /^  publish:/{f=0} f' "$BW")"
pub="$(awk '/^  publish:/{f=1} /^  report:/{f=0} f' "$BW")"
printf '%s\n' "$agent" | grep -q 'timeout-minutes: 300$' || fail "the agent job is not on timeout-minutes: 300"
printf '%s\n' "$agent" | grep -q 'JOB_LIMIT_MINUTES: "300"' || fail "the run step's JOB_LIMIT_MINUTES is not 300 (it must match timeout-minutes)"
grep -q 'critic_model:' "$BW" || fail "no critic_model input"
awk '/^      critic_model:/{f=1} f&&/^      [a-z_]+:$/&&!/critic_model/{exit} f' "$BW" | grep -q 'claude-opus-5-5' || fail "critic_model does not offer claude-opus-5-5"
awk '/^      critic_model:/{f=1} f&&/^      [a-z_]+:$/&&!/critic_model/{exit} f' "$BW" | grep -q 'default: claude-sonnet-5-5' || fail "critic_model does not default to Sonnet"
printf '%s\n' "$agent" | grep -q 'agent-build-loop.sh' || fail "the agent job does not call the loop"
printf '%s\n' "$agent" | grep -q 'job-start-epoch' || fail "the agent job never records its start time"
printf '%s\n' "$agent" | awk '/^    outputs:/{f=1;next} f&&/^    [a-z]/{exit} f' | grep -q 'outcome:' || fail "the agent job has no outcome output"
printf '%s\n' "$pub" | grep -q "needs.agent.outputs.outcome" || fail "publish does not read the outcome"
printf '%s\n' "$pub" | grep -q 'PR_READY' || fail "publish does not pass PR_READY"
# no new token or permission on the agent job
perm="$(printf '%s\n' "$agent" | awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f&&/^      [a-z-]+:/{print}' | tr -d ' ' | tr '\n' ' ')"
[ "$perm" = "actions:read contents:read " ] || fail "the agent job's permissions changed: $perm"
ok
grep -q '^## Warm loop' "$root/docs/AGENT_BUILDS.md" || fail "docs/AGENT_BUILDS.md has no Warm loop section"
wl="$(awk '/^## Warm loop/{f=1;next} f&&/^## /{exit} f' "$root/docs/AGENT_BUILDS.md")"
for w in 'advisory' '35 minutes' '300' 'draft' 'ready' 'agent-review' 'critic'; do printf '%s\n' "$wl" | grep -qi "$w" || fail "the Warm loop docs do not mention: $w"; done
ok

echo "agent-build loop tests passed ($checks checks) in $base"
