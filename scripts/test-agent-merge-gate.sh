#!/usr/bin/env bash
# Shell test for scripts/agent-merge-gate.sh and its workflow. `gh` is stubbed: reads come from
# fixture files picked by a routes table (an unrouted read fails, as an unreadable answer would),
# writes are logged, and the workflow runs at the gate branch are made up from a state file the test
# sets. git is real, against a local bare repository as `origin`, so the squashes, the pushes and the
# fast-forward are the real thing with no network.
# Covers: the kill switch, a missing token, another actor and an empty name pattern fail closed; the
# workflow's trigger, concurrency, permissions and checkout; a ready PR lands (gate branch, three
# dispatches, fast-forward, one commit per PR, closed with a comment, older rounds superseded); every
# readiness rule refuses (Head line, HEAD MOVED, fable final, verdict, labels, precheck, Red first,
# author, fork, base); the batch cap; a conflict sets the precheck status; a name hit holds and never
# prints the name; red in a batch, red alone, a second red, a timeout (not counted, runs cancelled),
# the light set; feat moving and a head moving start over, at most twice; DRY pushes nothing. Leaves
# the temp folder.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
GATE_SH="${MERGE_GATE_UNDER_TEST:-$here/agent-merge-gate.sh}"
WF="$here/../.github/workflows/agent-merge-gate.yml"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-merge-gate-test.XXXXXX")" && pwd -P)"
failures=0
fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
pass() { echo "ok: $1"; }
FEAT=feat/audit-report-export
NAMES='acme widgets|globex'

mkdir -p "$base/bin"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
args="$*"
printf '%s\n' "$args" >> "$STUB_DIR/gh.log"
case " $args " in
  *" -X "*)
    printf '%s\n' "$args" >> "$STUB_DIR/writes.log"
    for a in "$@"; do case "$a" in body=@*) { echo "== $args"; cat "${a#body=@}"; } >> "$STUB_DIR/bodies.md" ;; esac; done
    case "$args" in
      *"/dispatches"*)
        for a in "$@"; do case "$a" in ref=*) echo "${a#ref=}" > "$STUB_DIR/gate_ref" ;; esac; done
        # A hook the test sets runs once, at the first dispatch (e.g. moves feat).
        if [ -f "$STUB_DIR/on_dispatch.sh" ]; then sh "$STUB_DIR/on_dispatch.sh"; rm -f "$STUB_DIR/on_dispatch.sh"; fi ;;
    esac
    exit 0 ;;
esac
case "$args" in
  *"actions/runs?head_sha="*)
    # The runs at the gate branch: one per check, conclusions from checks.state ("file status conclusion").
    br="$(cat "$STUB_DIR/gate_ref" 2> /dev/null)"
    [ -n "$br" ] || { echo '{"workflow_runs": []}'; exit 0; }
    id=500
    { while read -r f st co; do
        [ -n "$f" ] || continue
        id=$((id + 1))
        jq -n --arg f "$f" --arg st "$st" --arg co "$co" --arg br "$br" --argjson id "$id" \
          '{id: $id, path: (".github/workflows/" + $f), head_branch: $br, status: $st, conclusion: (if $co == "-" then null else $co end),
            created_at: "2026-12-19T10:00:00Z", html_url: ("https://example.invalid/runs/" + ($id | tostring))}'
      done < "$STUB_DIR/checks.state"; } | jq -s '{workflow_runs: .}'
    exit 0 ;;
esac
tab="$(printf '\t')"
while IFS="$tab" read -r pat file; do
  [ -n "$pat" ] || continue
  # shellcheck disable=SC2254
  case "$args" in
    $pat)
      [ "$file" != FAIL ] || exit 1
      cat "$STUB_DIR/$file"; exit 0 ;;
  esac
done < "$STUB_DIR/routes"
echo "stub gh: no route for: $args" >&2
exit 1
STUB
chmod +x "$base/bin/gh"

gitq() { git -c user.name=t -c user.email=t@example.invalid -c init.defaultBranch=main "$@" > /dev/null 2>&1; }

# A fresh origin: main and feat with base.txt, and agent branches 700, 701, 702 (one new file each),
# 703 (changes base.txt against a feat change: a conflict) and 704 (adds a line with a listed name).
make_origin() {
  local seed="$S/seed"
  gitq init --bare "$S/origin.git"
  gitq init "$seed"
  printf 'one\ntwo\n' > "$seed/base.txt"
  gitq -C "$seed" add . && gitq -C "$seed" commit -m base
  gitq -C "$seed" push "$S/origin.git" HEAD:refs/heads/main HEAD:refs/heads/$FEAT
  for i in 700 701 702; do
    gitq -C "$seed" checkout -q -B "agent/$i-1" main
    echo "story $i" > "$seed/s$i.txt"
    gitq -C "$seed" add . && gitq -C "$seed" commit -m "story $i" -m "Co-Authored-By: Builder <b@example.invalid>"
    gitq -C "$seed" push "$S/origin.git" "agent/$i-1"
  done
  # 700's second round stacks on its first.
  gitq -C "$seed" checkout -q -B agent/700-2 agent/700-1
  echo "round 2" >> "$seed/s700.txt"
  gitq -C "$seed" add . && gitq -C "$seed" commit -m "story 700 round 2"
  gitq -C "$seed" push "$S/origin.git" agent/700-2
  gitq -C "$seed" checkout -q -B agent/703-1 main
  printf 'one\nTHEIRS\n' > "$seed/base.txt"
  gitq -C "$seed" add . && gitq -C "$seed" commit -m "story 703"
  gitq -C "$seed" push "$S/origin.git" agent/703-1
  gitq -C "$seed" checkout -q -B agent/704-1 main
  echo "a line naming Globex Ltd" > "$seed/s704.txt"
  gitq -C "$seed" add . && gitq -C "$seed" commit -m "story 704"
  gitq -C "$seed" push "$S/origin.git" agent/704-1
  # feat moves on past main so 703 conflicts.
  gitq -C "$seed" checkout -q -B f main
  printf 'one\nOURS\n' > "$seed/base.txt"
  gitq -C "$seed" add . && gitq -C "$seed" commit -m "feat change"
  gitq -C "$seed" push "$S/origin.git" "f:refs/heads/$FEAT"
  gitq clone -q "$S/origin.git" "$S/clone"
}
sha_of() { git --git-dir="$S/origin.git" rev-parse "$1"; }

pr_obj() { # number branch base [user] [labels] [repo]
  jq -n --argjson n "$1" --arg br "$2" --arg h "$(sha_of "$2")" --arg b "$3" --arg u "${4:-github-actions[bot]}" \
    --arg l "${5:-review:approve}" --arg repo "${6:-o/r}" \
    '{number: $n, title: ("Story of " + $br), head: {ref: $br, sha: $h, repo: {full_name: $repo}}, base: {ref: $b},
      user: {login: $u}, state: "open", labels: ($l | split(",") | map(select(. != "")) | map({name: .}))}'
}
paid() { # id head [verdict] [first-line-extra] [extra-line]
  jq -n --argjson id "$1" --arg h "$2" --arg v "${3:-APPROVE}" --arg x "${4:-}" --arg e "${5:-}" \
    '{id: $id, user: {login: "github-actions[bot]"}, created_at: ("2026-12-19T09:00:" + (($id % 60) | tostring | if length == 1 then "0" + . else . end) + "Z"),
      body: ("Automated review (opus, API)" + $x + "\n\nHead: " + $h + "\n\nMust-fix: none.\n" + $e + "\nVERDICT: " + $v + "\n")}'
}
gate_mark() { # id head result
  jq -n --argjson id "$1" --arg h "$2" --arg r "$3" \
    '{id: $id, user: {login: "github-actions[bot]"}, created_at: "2026-12-19T09:30:00Z", body: ("Merge gate: " + $r + "\n\nHead: " + $h + "\n\nred\n")}'
}
issue_obj() { # number [labels] [user]
  jq -n --argjson n "$1" --arg l "${2:-agent-build}" --arg u "${3:-zernst3}" \
    '{number: $n, user: {login: $u}, labels: ($l | split(",") | map(select(. != "")) | map({name: .}))}'
}

# scenario: origin, a clone and routes. PRs given as "number branch base" lines on stdin of set_prs.
scenario() {
  S="$base/s$1"; rm -rf "$S"; mkdir -p "$S"; export STUB_DIR="$S"
  : > "$S/gh.log"; : > "$S/writes.log"; : > "$S/bodies.md"; rm -f "$S/gate_ref"
  make_origin
  printf 'ci.yml completed success\nui-checks.yml completed success\nscript-tests.yml completed success\n' > "$S/checks.state"
  echo '[{"context": "agent-precheck", "state": "success"}]' > "$S/statuses.json"
  echo '{"jobs": [{"name": "Format gate", "conclusion": "success"}, {"name": "Changed crate tests (light set)", "conclusion": "skipped"}]}' > "$S/jobs.json"
  for i in 700 701 702 703 704; do issue_obj "$i" > "$S/issue-$i.json"; done
  cat > "$S/routes" <<ROUTES
*repos/o/r/pulls?state=open*	pulls.json
*repos/o/r/commits/*/statuses*	statuses.json
*repos/o/r/actions/runs/*/jobs*	jobs.json
ROUTES
  for i in 700 701 702 703 704; do printf 'api repos/o/r/issues/%s\tissue-%s.json\n' "$i" "$i" >> "$S/routes"; done
}
# set_pr number branch base: adds the PR, an approving paid review for its head and its routes.
set_pr() {
  pr_obj "$@" >> "$S/pulls.lines"
  paid "$1" "$(sha_of "$2")" | jq -s . > "$S/comments-$1.json"
  printf '*repos/o/r/issues/%s/comments*\tcomments-%s.json\n' "$1" "$1" >> "$S/routes"
  pr_obj "$@" > "$S/pull-$1.json"
  printf 'api repos/o/r/pulls/%s\tpull-%s.json\n' "$1" "$1" >> "$S/routes"
}
done_prs() { jq -s . "$S/pulls.lines" > "$S/pulls.json"; }
gate() { # run the gate in the clone; extra VAR=value arguments first
  (cd "$S/clone" && env PATH="$base/bin:$PATH" GATE=on GH_TOKEN=test-token REPO=o/r ACTOR=zernst3 TRIGGERING_ACTOR=zernst3 \
    AUTOPILOT_LEAK_EXTRA="$NAMES" GATE_POLL_SECONDS=0 GITHUB_STEP_SUMMARY="$S/summary.md" RUN_URL=https://example.invalid/run/1 \
    "$@" bash "$GATE_SH" > "$S/out.txt" 2>&1)
  echo $? > "$S/rc"
}
rc() { cat "$S/rc"; }
wrote() { grep -qF -- "$1" "$S/writes.log"; }
feat_tip() { sha_of "refs/heads/$FEAT"; }
gate_branches() { git --git-dir="$S/origin.git" for-each-ref --format='%(refname:short)' 'refs/heads/feat/gate-*'; }

# ---- the kill switch and the fail-closed inputs
scenario off; set_pr 1500 agent/700-1 "$FEAT"; done_prs; before="$(feat_tip)"
gate GATE=off
[ "$(rc)" = 0 ] && [ ! -s "$S/writes.log" ] && [ "$(feat_tip)" = "$before" ] && grep -q "off" "$S/out.txt" \
  && pass "GATE not on: nothing done" || fail "the kill switch did not stop the gate"
gate GH_TOKEN=
[ "$(rc)" = 1 ] && [ ! -s "$S/writes.log" ] && pass "no token: fails closed" || fail "a missing token did not fail closed"
gate ACTOR=someone
[ "$(rc)" = 1 ] && [ ! -s "$S/writes.log" ] && grep -q "only zernst3" "$S/out.txt" && pass "another actor: refused" || fail "another actor was not refused"
gate AUTOPILOT_LEAK_EXTRA=
[ "$(rc)" = 1 ] && [ ! -s "$S/writes.log" ] && grep -q "AUTOPILOT_LEAK_EXTRA is empty" "$S/out.txt" && pass "no name pattern: fails closed" || fail "an empty name pattern did not fail closed"
gate AUTOPILOT_LEAK_EXTRA='('
[ "$(rc)" = 1 ] && [ ! -s "$S/writes.log" ] && pass "a broken name pattern: fails closed" || fail "a broken name pattern did not fail closed"
gate GATE_MAX_BATCH=9
[ "$(rc)" = 1 ] && pass "GATE_MAX_BATCH above 8: refused" || fail "GATE_MAX_BATCH 9 was taken"

# ---- the happy path: two ready PRs land, one commit each
scenario land
set_pr 1500 agent/700-2 agent/700-1; set_pr 1490 agent/700-1 "$FEAT"; set_pr 1501 agent/701-1 "$FEAT"; done_prs
before="$(feat_tip)"
gate
tip="$(feat_tip)"
ref="$(cat "$S/gate_ref" 2> /dev/null)"
subjects="$(git --git-dir="$S/origin.git" log --format=%s "$before..$tip")"
if [ "$(rc)" = 0 ] && [ "$tip" != "$before" ] && [ "$(git --git-dir="$S/origin.git" rev-list --count "$before..$tip")" = 2 ] \
  && [ "$(git --git-dir="$S/origin.git" rev-parse "$tip^^")" = "$before" ] \
  && printf '%s\n' "$subjects" | grep -qx "Story of agent/700-2 (PR 1500)" && printf '%s\n' "$subjects" | grep -qx "Story of agent/701-1 (PR 1501)" \
  && [ "$ref" = "feat/gate-${tip:0:12}" ] && [ -z "$(gate_branches)" ] \
  && git --git-dir="$S/origin.git" show "$tip:s700.txt" | grep -q "round 2"; then
  pass "two ready PRs: squashed one commit each onto feat, fast-forwarded to the gate sha, gate branch deleted"
else
  fail "the happy path did not land as expected (rc $(rc), ref $ref)"; cat "$S/out.txt" >&2
fi
for f in ci.yml ui-checks.yml script-tests.yml; do
  wrote "actions/workflows/$f/dispatches -f ref=$ref" || fail "no dispatch of $f on the gate branch"
done
! grep -q "inputs\[scope\]" "$S/writes.log" && pass "the three checks dispatched on the gate branch, CI with no light scope" || fail "CI dispatched with a scope"
git --git-dir="$S/origin.git" log -1 --format=%B "$tip" | grep -q "^Co-Authored-By: Builder" \
  && git --git-dir="$S/origin.git" log -1 --format=%B "$tip" | grep -q "Squashed by the merge gate from agent/701-1 at $(sha_of agent/701-1)" \
  && pass "the squash message keeps the trailers and names the source head" || fail "the squash message lost its trailers or source"
wrote "pulls/1500 -f state=closed" && wrote "pulls/1501 -f state=closed" && wrote "pulls/1490 -f state=closed" \
  && grep -q "^Merge gate: landed" "$S/bodies.md" && grep -q "Superseded: the story landed" "$S/bodies.md" \
  && grep -q "^Head: $(sha_of agent/701-1)" "$S/bodies.md" \
  && pass "each PR closed with a landed comment; the older round closed as superseded" || fail "the PRs were not closed with comments"
grep -q "fast-forwarded $FEAT" "$S/summary.md" && pass "the actions are in the step summary" || fail "no step summary"

# ---- DRY: the plan, nothing pushed or written
scenario dry; set_pr 1501 agent/701-1 "$FEAT"; done_prs; before="$(feat_tip)"
gate DRY=true GATE=off
[ "$(rc)" = 0 ] && [ ! -s "$S/writes.log" ] && [ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] \
  && grep -q "DRY would push feat/gate-" "$S/out.txt" && grep -q "PR 1501" "$S/out.txt" \
  && pass "DRY (even with GATE off): the plan printed, nothing pushed, dispatched or written" || { fail "DRY changed something"; cat "$S/out.txt" >&2; }

# ---- readiness: each rule refuses on its own
not_ready() { # name: run the gate on the scenario as set and expect nothing to land
  before="$(feat_tip)"; gate
  if [ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] && ! wrote dispatches && grep -q "no PR ready" "$S/out.txt"; then
    pass "not ready: $1"
  else
    fail "landed or acted although $1"; cat "$S/out.txt" >&2
  fi
}
scenario r1; set_pr 1501 agent/701-1 "$FEAT"; done_prs; paid 1 "$(sha_of agent/700-1)" | jq -s . > "$S/comments-1501.json"
not_ready "the paid review's Head is another sha"
scenario r2; set_pr 1501 agent/701-1 "$FEAT"; done_prs
paid 1 x | jq '.body |= sub("Head: x\n\n"; "")' | jq -s . > "$S/comments-1501.json"
not_ready "the paid review has no Head line"
scenario r3; set_pr 1501 agent/701-1 "$FEAT"; done_prs; paid 1 "$(sha_of agent/701-1)" APPROVE " | HEAD MOVED: x" | jq -s . > "$S/comments-1501.json"
not_ready "the paid review says HEAD MOVED"
scenario r4; set_pr 1501 agent/701-1 "$FEAT"; done_prs; paid 1 "$(sha_of agent/701-1)" APPROVE "" "needs fable final" | jq -s . > "$S/comments-1501.json"
not_ready "the approval needs a Fable final"
scenario r5; set_pr 1501 agent/701-1 "$FEAT"; done_prs; paid 1 "$(sha_of agent/701-1)" "CHANGES 2" | jq -s . > "$S/comments-1501.json"
not_ready "the paid verdict is CHANGES"
scenario r6; set_pr 1501 agent/701-1 "$FEAT"; done_prs
{ paid 1 "$(sha_of agent/701-1)"; paid 2 "$(sha_of agent/700-1)"; } | jq -s . > "$S/comments-1501.json"
not_ready "the latest paid review is for another head (an older one approved this head)"
scenario r7; set_pr 1501 agent/701-1 "$FEAT"; done_prs
{ paid 1 "$(sha_of agent/701-1)"; jq -n '{id: 3, user: {login: "someone"}, created_at: "2026-12-19T09:59:00Z", body: "Automated review (opus, API)\n\nHead: x\n\nVERDICT: APPROVE"}'; } \
  | jq -s . > "$S/comments-1501.json"
pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs
not_ready "no review:approve label"
for l in autopilot-hold needs-fable-final review:changes; do
  scenario "r8$l"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] "review:approve,$l" > "$S/pulls.lines"; set_pr 1501 agent/701-1 "$FEAT"
  pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] "review:approve,$l" > "$S/pulls.lines"; done_prs
  not_ready "the PR is labeled $l"
done
for l in needs-po autopilot-hold prereview-stuck; do
  scenario "r9$l"; set_pr 1501 agent/701-1 "$FEAT"; done_prs; issue_obj 701 "agent-build,$l" > "$S/issue-701.json"
  not_ready "the issue is labeled $l"
done
scenario r10; set_pr 1501 agent/701-1 "$FEAT"; done_prs; issue_obj 701 agent-build someone > "$S/issue-701.json"
not_ready "the issue was not opened by the owner"
scenario r11; set_pr 1501 agent/701-1 "$FEAT"; done_prs; echo '[{"context": "agent-precheck", "state": "failure"}, {"context": "agent-precheck", "state": "success"}]' > "$S/statuses.json"
not_ready "the latest agent-precheck status is failure"
scenario r12; set_pr 1501 agent/701-1 "$FEAT"; done_prs; echo '[]' > "$S/statuses.json"
not_ready "no agent-precheck status"
scenario r13; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" zernst3 > "$S/pulls.lines"; done_prs
not_ready "the PR was not opened by the Actions bot"
scenario r14; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:approve fork/r > "$S/pulls.lines"; done_prs
not_ready "the head is in a fork"
scenario r15; set_pr 1501 agent/701-1 main; done_prs
not_ready "the base is main"
scenario r16; set_pr 1501 agent/701-1 agent/700-1; done_prs
not_ready "the base is another story's branch"
scenario r17; set_pr 1501 agent/701-1 "$FEAT"; done_prs; sed -i.bak '/statuses/s/statuses.json/FAIL/' "$S/routes"
not_ready "the statuses cannot be read"

# Red first: only a check:script story, matched by the review gate's rule.
rf_setup() { # conclusion
  issue_obj 701 "agent-build,check:script" > "$S/issue-701.json"
  jq -n --arg h "$(sha_of agent/701-1)" '{artifacts: [{name: ("red-first-result-" + $h), expired: false, workflow_run: {id: 777, head_sha: $h, head_repository_id: 9}}]}' > "$S/artifacts.json"
  jq -n --arg h "$(sha_of agent/701-1)" --arg c "$1" '{id: 777, path: ".github/workflows/red-first.yml", repository: {full_name: "o/r"}, head_repository: {full_name: "o/r", id: 9},
    head_sha: $h, event: "workflow_dispatch", head_branch: "feat/audit-report-export", status: "completed", conclusion: $c}' > "$S/rfrun.json"
  printf '*actions/artifacts?name=red-first-result-*\tartifacts.json\napi repos/o/r/actions/runs/777\trfrun.json\n' >> "$S/routes"
}
scenario rf1; set_pr 1501 agent/701-1 "$FEAT"; done_prs; rf_setup failure
not_ready "a check:script story whose Red first is red"
scenario rf2; set_pr 1501 agent/701-1 "$FEAT"; done_prs; rf_setup success; before="$(feat_tip)"; gate
[ "$(rc)" = 0 ] && [ "$(feat_tip)" != "$before" ] && pass "a check:script story with Red first green lands" || { fail "Red first green did not land"; cat "$S/out.txt" >&2; }

# ---- the batch cap and the order
scenario cap; set_pr 1502 agent/702-1 "$FEAT"; set_pr 1501 agent/701-1 "$FEAT"; set_pr 1500 agent/700-1 "$FEAT"; done_prs
before="$(feat_tip)"; gate GATE_MAX_BATCH=2
subjects="$(git --git-dir="$S/origin.git" log --reverse --format=%s "$before..$(feat_tip)" | tr '\n' ';')"
[ "$subjects" = "Story of agent/700-1 (PR 1500);Story of agent/701-1 (PR 1501);" ] && ! wrote "pulls/1502" \
  && pass "GATE_MAX_BATCH 2: the two oldest land, the third waits" || fail "the batch cap or order is wrong ($subjects)"

# ---- a conflict: never resolved; the precheck status sends it back
scenario conflict; set_pr 1503 agent/703-1 "$FEAT"; set_pr 1501 agent/701-1 "$FEAT"; done_prs
before="$(feat_tip)"; gate
wrote "statuses/$(sha_of agent/703-1) -f state=failure -f context=agent-precheck" && grep -q "^Merge gate: conflict" "$S/bodies.md" \
  && [ "$(git --git-dir="$S/origin.git" log --format=%s -1 "$(feat_tip)")" = "Story of agent/701-1 (PR 1501)" ] \
  && [ "$(git --git-dir="$S/origin.git" rev-parse "$(feat_tip)^")" = "$before" ] && ! wrote "pulls/1503 -f state=closed" \
  && pass "a PR that does not apply: agent-precheck failure and a comment; the rest of the batch lands" || { fail "the conflict was not handled"; cat "$S/out.txt" >&2; }

# ---- the name check: dropped, held, the name never printed
scenario leak; set_pr 1504 agent/704-1 "$FEAT"; done_prs; before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && wrote "issues/704/labels -f labels[]=autopilot-hold" && ! grep -qi "globex" "$S/out.txt" "$S/bodies.md" "$S/writes.log" "$S/summary.md" \
  && [ -z "$(gate_branches)" ] && pass "a listed name in the diff: nothing pushed, the issue held, the name printed nowhere" || { fail "the name check did not hold"; cat "$S/out.txt" >&2; }

# ---- red, timeout and the light set: nothing lands
scenario redbatch; set_pr 1500 agent/700-1 "$FEAT"; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed failure\nui-checks.yml in_progress -\nscript-tests.yml completed success\n' > "$S/checks.state"
echo '{"jobs": [{"name": "Test partition 2", "conclusion": "failure"}]}' > "$S/jobs.json"
before="$(feat_tip)"; gate
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ "$(grep -c '^Merge gate: red-batch' "$S/bodies.md")" = 2 ] && grep -q "failing jobs: Test partition 2" "$S/bodies.md" \
  && wrote "actions/runs/502/cancel" \
  && ! grep -q "autopilot-hold" "$S/writes.log" && pass "red in a batch: each PR told (with the failing jobs) it goes alone next; nothing lands; the UI run still going is cancelled" || { fail "red in a batch"; cat "$S/out.txt" >&2; }
scenario alone; set_pr 1500 agent/700-1 "$FEAT"; set_pr 1501 agent/701-1 "$FEAT"; done_prs
{ paid 1 "$(sha_of agent/701-1)"; gate_mark 2 "$(sha_of agent/701-1)" red-batch; } | jq -s . > "$S/comments-1501.json"
before="$(feat_tip)"; gate
[ "$(git --git-dir="$S/origin.git" rev-list --count "$before..$(feat_tip)")" = 1 ] && [ "$(git --git-dir="$S/origin.git" log --format=%s -1 "$(feat_tip)")" = "Story of agent/701-1 (PR 1501)" ] \
  && pass "a PR red once in a batch at this head goes alone" || { fail "a PR tried once was batched"; cat "$S/out.txt" >&2; }
scenario redalone; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed success\nui-checks.yml completed failure\nscript-tests.yml completed success\n' > "$S/checks.state"
gate
[ "$(rc)" = 1 ] && grep -q "^Merge gate: red-alone" "$S/bodies.md" && wrote "issues/701/labels -f labels[]=autopilot-hold" \
  && pass "red alone: the story is held" || fail "red alone did not hold"
scenario twice; set_pr 1501 agent/701-1 "$FEAT"; done_prs
{ paid 1 "$(sha_of agent/701-1)"; gate_mark 2 "$(sha_of agent/701-1)" red-batch; gate_mark 3 "$(sha_of agent/701-1)" red-batch; } | jq -s . > "$S/comments-1501.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && wrote "issues/701/labels -f labels[]=autopilot-hold" && ! wrote dispatches && pass "two gate tries at one head: held, not tried a third time" || fail "a third try"
scenario timeout; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed success\nui-checks.yml queued -\nscript-tests.yml completed success\n' > "$S/checks.state"
before="$(feat_tip)"; gate GATE_WAIT_MINUTES=0
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ ! -s "$S/bodies.md" ] && wrote "actions/runs/502/cancel" && ! wrote "runs/501/cancel" \
  && pass "the checks not done in time: nothing lands, no comment (the queue, not the PR), the unfinished run cancelled" || { fail "timeout"; cat "$S/out.txt" >&2; }
scenario timeout2; set_pr 1501 agent/701-1 "$FEAT"; set_pr 1500 agent/700-1 "$FEAT"; done_prs
for k in 2 3; do gate_mark "$k" "$(sha_of agent/701-1)" timeout; done | jq -s --slurpfile p "$S/comments-1501.json" '$p[0] + .' > "$S/x" && mv "$S/x" "$S/comments-1501.json"
before="$(feat_tip)"; gate
[ "$(git --git-dir="$S/origin.git" rev-list --count "$before..$(feat_tip)")" = 2 ] && ! wrote "labels[]=autopilot-hold" \
  && pass "earlier timeouts are not held against a PR" || { fail "a timeout counted against the PR"; cat "$S/out.txt" >&2; }
scenario light; set_pr 1501 agent/701-1 "$FEAT"; done_prs
echo '{"jobs": [{"name": "Changed crate tests (light set)", "conclusion": "success"}]}' > "$S/jobs.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && grep -q "the light set, not the full suite" "$S/bodies.md" && pass "a light CI run at the gate sha is not accepted" || fail "the light set was accepted"
scenario jobsfail; set_pr 1501 agent/701-1 "$FEAT"; done_prs; sed -i.bak '/jobs/s/jobs.json/FAIL/' "$S/routes"
before="$(feat_tip)"; gate GATE_WAIT_MINUTES=0
[ "$(feat_tip)" = "$before" ] && pass "CI jobs that cannot be read never count as the full suite" || fail "unreadable CI jobs were read as green"

# ---- feat or a head moves while the checks run: start over, at most twice
scenario moved; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gitq clone -q "$S/origin.git" "$S/mover"
gitq -C "$S/mover" checkout -q "$FEAT"
echo other > "$S/mover/other.txt"; gitq -C "$S/mover" add . && gitq -C "$S/mover" commit -m "someone else"
printf 'git -C "%s" push -q origin HEAD:refs/heads/%s\n' "$S/mover" "$FEAT" > "$S/on_dispatch.sh"
gate
[ "$(rc)" = 0 ] && [ "$(git --git-dir="$S/origin.git" log --format=%s -1 "$(feat_tip)^")" = "someone else" ] \
  && [ "$(git --git-dir="$S/origin.git" log --format=%s -1 "$(feat_tip)")" = "Story of agent/701-1 (PR 1501)" ] && grep -q "restart 1 of 2" "$S/out.txt" \
  && pass "feat moved during the checks: started over on the new tip and landed there (never forced)" || { fail "feat moving was not handled"; cat "$S/out.txt" >&2; }
scenario headmoved; set_pr 1501 agent/701-1 "$FEAT"; done_prs
jq '.head.sha = "cccccccccccccccccccccccccccccccccccccccc"' "$S/pull-1501.json" > "$S/x" && mv "$S/x" "$S/pull-1501.json"
before="$(feat_tip)"; gate
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && grep -q "started over 2 times" "$S/out.txt" && [ "$(grep -c 'pushed feat/gate-' "$S/out.txt")" = 3 ] \
  && pass "a head that moved during the checks: never landed; at most two restarts" || { fail "a moved head"; cat "$S/out.txt" >&2; }

# ---- an unreadable PR list
scenario nolist; set_pr 1501 agent/701-1 "$FEAT"; done_prs; sed -i.bak '/pulls?state/s/pulls.json/FAIL/' "$S/routes"
gate
[ "$(rc)" = 1 ] && [ ! -s "$S/writes.log" ] && pass "the PR list unreadable: nothing done, red" || fail "an unreadable PR list"

# ---- the workflow
if [ -f "$WF" ]; then
  on="$(awk '/^on:/ { p = 1; next } /^[a-z]/ { p = 0 } p' "$WF")"
  printf '%s\n' "$on" | grep -q "workflow_dispatch:" && ! printf '%s\n' "$on" | grep -qE "^  (push|pull_request|pull_request_target|schedule|issue_comment):" \
    && pass "workflow: dispatch only" || fail "workflow: another trigger"
  grep -q "group: agent-merge-gate" "$WF" && grep -q "cancel-in-progress: false" "$WF" && pass "workflow: one gate at a time, never cancelled" || fail "workflow: concurrency"
  grep -q "^permissions: {}" "$WF" && grep -q "contents: write" "$WF" && grep -q "statuses: write" "$WF" && ! grep -q "secrets.AUTOPILOT_TOKEN" "$WF" \
    && pass "workflow: nothing by default; the job token writes; the owner's token is not used" || fail "workflow: permissions"
  grep -q "vars.GATE == 'on'" "$WF" && grep -q "ref: main" "$WF" && grep -q "persist-credentials: false" "$WF" \
    && grep -q "AUTOPILOT_LEAK_EXTRA: \${{ secrets.AUTOPILOT_LEAK_EXTRA }}" "$WF" && grep -q "TRIGGERING_ACTOR: \${{ github.triggering_actor }}" "$WF" \
    && pass "workflow: kill switch, the script from main, no stored credentials, the name pattern and the actors passed" || fail "workflow: wiring"
  ! grep -E "uses: [^ ]+@" "$WF" | grep -vqE "@[0-9a-f]{40}( |$)" && pass "workflow: every action pinned to a full sha" || fail "workflow: an action not pinned"
else
  fail "no workflow file"
fi

if [ "$failures" -gt 0 ]; then echo "$failures agent-merge-gate test(s) failed ($base)" >&2; exit 1; fi
echo "all agent-merge-gate tests passed ($base)"
