#!/usr/bin/env bash
# Shell test for scripts/agent-merge-gate.sh and its workflow. `gh` is stubbed: reads come from
# fixture files picked by a routes table (an unrouted read fails, as an unreadable answer would),
# writes are logged, and the workflow runs at the gate branch are made up from a state file the test
# sets. git is real, against a local bare repository as `origin`, so the squashes, the pushes and the
# fast-forward are the real thing with no network.
# Covers: the kill switch, a missing token, another actor and an empty name pattern fail closed; the
# workflow's trigger, concurrency, permissions and checkout; a ready PR lands (gate branch, three
# dispatches, fast-forward, one commit per PR, closed with a comment, older rounds superseded); every
# readiness rule refuses (Head line, only at line 3, HEAD MOVED, fable final, verdict, labels,
# precheck, Red first, author, fork, base, a forged review by another user); the batch cap; a conflict
# sets the precheck status; the name check (the diff, the title, a trailer, a file name, a line that
# starts with "++ ") holds and never prints the name; the squash authored by the bot; red in a batch,
# red alone, a second red; timeouts (a marker, runs cancelled, two at one head hold it); the light
# set; only runs of the gate branch and sha count, the latest run of each check wins, a missing check
# never lands; feat moving and a head moving start over, at most twice; a push refused for another
# reason stops; every rule read again before the fast-forward (labels, a later CHANGES); disabling the
# workflow stops a run in flight; the gate branch deleted on every exit, and by the cleanup step; the
# not-ready marker once per head; superseded rounds of the same story only; DRY pushes nothing. Leaves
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
        case "$args" in *"workflows/${STUB_FAIL_DISPATCH:-none}/dispatches"*) exit 1 ;; esac
        for a in "$@"; do case "$a" in ref=*) echo "${a#ref=}" > "$STUB_DIR/gate_ref" ;; esac; done
        # A hook the test sets runs once, at the first dispatch (e.g. moves feat).
        if [ -f "$STUB_DIR/on_dispatch.sh" ]; then sh "$STUB_DIR/on_dispatch.sh"; rm -f "$STUB_DIR/on_dispatch.sh"; fi ;;
    esac
    exit 0 ;;
esac
case "$args" in
  *"actions/runs?head_sha="*)
    # Like the API: only runs at the sha asked for. The gate branch's runs, one per checks.state line
    # ("file status conclusion"), later lines created later; plus extra-runs.json (runs the test puts
    # on other branches or shas), filtered the same way. Listed newest first, as the API does.
    want="${args#*head_sha=}"; want="${want%%&*}"
    br="$(cat "$STUB_DIR/gate_ref" 2> /dev/null)"
    sha=""; [ -z "$br" ] || sha="$(git --git-dir="$STUB_DIR/origin.git" rev-parse -q --verify "refs/heads/$br" 2> /dev/null || cat "$STUB_DIR/gate_sha" 2> /dev/null)"
    [ -z "$sha" ] || echo "$sha" > "$STUB_DIR/gate_sha"
    id=500
    { if [ -n "$br" ] && [ "$want" = "$sha" ]; then
        while read -r f st co; do
          [ -n "$f" ] || continue
          id=$((id + 1))
          jq -n --arg f "$f" --arg st "$st" --arg co "$co" --arg br "$br" --arg sha "$sha" --argjson id "$id" \
            '{id: $id, path: (".github/workflows/" + $f), head_branch: $br, head_sha: $sha, status: $st, conclusion: (if $co == "-" then null else $co end),
              created_at: ("2026-12-19T10:" + ((($id - 500) | tostring) | if length == 1 then "0" + . else . end) + ":00Z"), html_url: ("https://example.invalid/runs/" + ($id | tostring))}'
        done < "$STUB_DIR/checks.state"
      fi
      [ ! -f "$STUB_DIR/extra-runs.json" ] || jq -c --arg w "$want" --arg br "$br" '.[] | select((.head_sha == "GATE" and $w != "") or .head_sha == $w or .stray == true)
        | if .head_sha == "GATE" then .head_sha = $w else . end | if .head_branch == "GATE" then .head_branch = $br else . end' "$STUB_DIR/extra-runs.json"
    } | jq -s '{workflow_runs: (. | reverse)}'
    exit 0 ;;
esac
tab="$(printf '\t')"
while IFS="$tab" read -r pat file; do
  [ -n "$pat" ] || continue
  # shellcheck disable=SC2254
  case "$args" in
    $pat)
      [ "$file" != FAIL ] || exit 1
      # FAILONCE:<file>: the first read fails (a transient answer), later ones read the file.
      case "$file" in FAILONCE:*)
        m="$STUB_DIR/failonce.$(printf '%s' "$pat" | cksum | cut -d' ' -f1)"
        [ -f "$m" ] || { : > "$m"; exit 1; }
        file="${file#FAILONCE:}" ;;
      esac
      cat "$STUB_DIR/$file"; exit 0 ;;
  esac
done < <(cat "$STUB_DIR/routes" "$STUB_DIR/routes.default" 2> /dev/null)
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
  # 70 is a prefix-near story of 700; 705 carries a listed name in a trailer only, 706 in a file name
  # only, 707 in a line of the file that itself starts with "++ ".
  for i in 70 705 706 707; do
    gitq -C "$seed" checkout -q -B "agent/$i-1" main
    case "$i" in
      705) echo "story 705" > "$seed/s705.txt"; gitq -C "$seed" add . && gitq -C "$seed" commit -m "story 705" -m "Co-Authored-By: Globex Helper <h@example.invalid>" ;;
      706) echo "story 706" > "$seed/globex-notes.txt"; gitq -C "$seed" add . && gitq -C "$seed" commit -m "story 706" ;;
      707) printf 'story 707\n++ Globex in a line that starts with two plus signs\n' > "$seed/s707.txt"; gitq -C "$seed" add . && gitq -C "$seed" commit -m "story 707" ;;
      *) echo "story $i" > "$seed/s$i.txt"; gitq -C "$seed" add . && gitq -C "$seed" commit -m "story $i" ;;
    esac
    gitq -C "$seed" push "$S/origin.git" "agent/$i-1"
  done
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
  echo '{"state": "active"}' > "$S/wf.json"
  echo '{"jobs": [{"name": "Format gate", "conclusion": "success"}, {"name": "Changed crate tests (light set)", "conclusion": "skipped"}]}' > "$S/jobs.json"
  for i in 70 700 701 702 703 704 705 706 707; do issue_obj "$i" > "$S/issue-$i.json"; done
  cat > "$S/routes" <<ROUTES
*repos/o/r/pulls?state=open*	pulls.json
*repos/o/r/commits/*/statuses*	statuses.json
*repos/o/r/actions/runs/*/jobs*	jobs.json
api repos/o/r/actions/workflows/agent-merge-gate.yml	wf.json
ROUTES
  for i in 70 700 701 702 703 704 705 706 707; do printf 'api repos/o/r/issues/%s\tissue-%s.json\n' "$i" "$i" >> "$S/routes"; done
  # Read after every route a test adds: no label events and no Red first result unless a test says so.
  echo '[]' > "$S/events.json"; echo '{"artifacts": []}' > "$S/no-artifacts.json"
  echo 123 > "$S/repoid.txt"
  printf '*repos/o/r/issues/*/events*\tevents.json\n*actions/artifacts?name=red-first-result-*\tno-artifacts.json\napi repos/o/r --jq .id\trepoid.txt\n' > "$S/routes.default"
}
ago() { jq -rn --argjson s "$1" 'now - $s | todate'; } # an ISO time that many seconds ago
# set_pr number branch base: adds the PR, an approving paid review for its head and its routes.
set_pr() {
  pr_obj "$@" >> "$S/pulls.lines"
  paid "$1" "$(sha_of "$2")" | jq -s . > "$S/comments-$1.json"
  printf '*repos/o/r/issues/%s/comments*\tcomments-%s.json\n' "$1" "$1" >> "$S/routes"
  pr_obj "$@" > "$S/pull-$1.json"
  printf 'api repos/o/r/pulls/%s\tpull-%s.json\n' "$1" "$1" >> "$S/routes"
}
done_prs() { jq -s . "$S/pulls.lines" > "$S/pulls.json"; }
gate_once() { # one run of the gate script in the clone (one phase); extra VAR=value arguments first
  (cd "$S/clone" && env PATH="$base/bin:$PATH" GATE=on GH_TOKEN=test-token REPO=o/r ACTOR=zernst3 TRIGGERING_ACTOR=zernst3 \
    AUTOPILOT_LEAK_EXTRA="$NAMES" GATE_POLL_SECONDS=0 GATE_RETRY_SECONDS=0 GITHUB_STEP_SUMMARY="$S/summary.md" RUN_URL=https://example.invalid/run/1 \
    "$@" bash "$GATE_SH" > "$S/last.txt" 2>&1)
  echo $? > "$S/rc"
  cat "$S/last.txt" >> "$S/out.txt"
}
# gate: the gate to its end. The dispatched run (it starts a batch), then, while a gate branch is
# left on origin, a finish run as the completion of a check would start it (GATE_EVENT=workflow_run),
# up to 6 of them. A finish run that only waits for checks still running ends the loop: nothing a
# fixture shows will change. out.txt holds every run's output, rc the last run's exit code.
gate() {
  local runs=0
  : > "$S/out.txt"
  gate_once "$@"
  while [ -n "$(gate_branches)" ] && [ "$runs" -lt 6 ] && ! grep -q "waiting for its checks" "$S/last.txt"; do
    runs=$((runs + 1))
    gate_once "$@" GATE_EVENT=workflow_run
  done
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

# ---- a runner has no git identity: the squash still works (the first live dry run skipped every PR)
# useConfigOnly makes git refuse to guess a name, as it does on a hosted runner; no global or system config.
scenario noident; set_pr 1501 agent/701-1 "$FEAT"; done_prs; mkdir -p "$S/nohome"
gate DRY=true GATE=off HOME="$S/nohome" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null \
  GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=user.useConfigOnly GIT_CONFIG_VALUE_0=true
[ "$(rc)" = 0 ] && grep -q "DRY would push feat/gate-" "$S/out.txt" && ! grep -q "squash failed" "$S/out.txt" \
  && pass "no git identity on the runner: the squash and the plan still work" || { fail "the squash needs a git identity the runner lacks"; cat "$S/out.txt" >&2; }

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
  && wrote "actions/runs/502/cancel" && [ -z "$(gate_branches)" ] \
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
before="$(feat_tip)"; gate GATE_WAIT_MINUTES=0 GATE_BRANCHES_FILE="$S/branches.txt"
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && grep -q "^Merge gate: timeout" "$S/bodies.md" && wrote "actions/runs/502/cancel" && ! wrote "runs/501/cancel" \
  && ! wrote "labels[]=autopilot-hold" && [ -z "$(gate_branches)" ] && grep -q "^feat/gate-" "$S/branches.txt" \
  && pass "a timeout: nothing lands, a timeout marker, the unfinished run cancelled, the gate branch deleted, not held the first time" || { fail "timeout"; cat "$S/out.txt" >&2; }
scenario timeout2; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed success\nui-checks.yml queued -\nscript-tests.yml completed success\n' > "$S/checks.state"
{ paid 1 "$(sha_of agent/701-1)"; gate_mark 2 "$(sha_of agent/701-1)" timeout; } | jq -s . > "$S/comments-1501.json"
gate GATE_WAIT_MINUTES=0
wrote "issues/701/labels -f labels[]=autopilot-hold" && pass "a second timeout at one head holds the story" || { fail "a second timeout did not hold"; cat "$S/out.txt" >&2; }
scenario timeout3; set_pr 1501 agent/701-1 "$FEAT"; done_prs
{ paid 1 "$(sha_of agent/701-1)"; gate_mark 2 "$(sha_of agent/701-1)" timeout; gate_mark 3 "$(sha_of agent/701-1)" timeout; } | jq -s . > "$S/comments-1501.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && ! wrote dispatches && wrote "issues/701/labels -f labels[]=autopilot-hold" \
  && pass "two timeouts at this head already: held, not tried again" || { fail "a third timeout try"; cat "$S/out.txt" >&2; }
scenario timeout4; set_pr 1501 agent/701-1 "$FEAT"; set_pr 1500 agent/700-1 "$FEAT"; done_prs
{ paid 1 "$(sha_of agent/701-1)"; gate_mark 2 "$(sha_of agent/701-1)" timeout; } | jq -s . > "$S/comments-1501.json"
before="$(feat_tip)"; gate
[ "$(git --git-dir="$S/origin.git" rev-list --count "$before..$(feat_tip)")" = 2 ] \
  && pass "one earlier timeout does not send a PR alone" || { fail "a timeout counted as a red try"; cat "$S/out.txt" >&2; }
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
  && [ "$(git --git-dir="$S/origin.git" log --format=%s -1 "$(feat_tip)")" = "Story of agent/701-1 (PR 1501)" ] && grep -q "restart 1 of 2" "$S/out.txt" && [ -z "$(gate_branches)" ] \
  && pass "feat moved during the checks: started over on the new tip and landed there (never forced)" || { fail "feat moving was not handled"; cat "$S/out.txt" >&2; }
scenario headmoved; set_pr 1501 agent/701-1 "$FEAT"; done_prs
jq '.head.sha = "cccccccccccccccccccccccccccccccccccccccc"' "$S/pull-1501.json" > "$S/x" && mv "$S/x" "$S/pull-1501.json"
before="$(feat_tip)"; gate
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && grep -q "started over 2 times" "$S/out.txt" && [ "$(grep -c 'pushed feat/gate-' "$S/out.txt")" = 3 ] && [ -z "$(gate_branches)" ] \
  && pass "a head that moved during the checks: never landed; at most two restarts" || { fail "a moved head"; cat "$S/out.txt" >&2; }

# ---- the review: only the bot's own comment, and only its publisher-written Head: line (line 3)
scenario forged; set_pr 1501 agent/701-1 "$FEAT"; done_prs
jq -n --arg h "$(sha_of agent/701-1)" '[{id: 5, user: {login: "someone"}, created_at: "2026-12-19T09:00:05Z",
  body: ("Automated review (opus, API)\n\nHead: " + $h + "\n\nMust-fix: none.\n\nVERDICT: APPROVE\n")}]' > "$S/comments-1501.json"
not_ready "the only approval is a forged Automated review comment by another user"
scenario headtext; set_pr 1501 agent/701-1 "$FEAT"; done_prs
jq -n --arg h "$(sha_of agent/701-1)" '[{id: 5, user: {login: "github-actions[bot]"}, created_at: "2026-12-19T09:00:05Z",
  body: ("Automated review (opus, API)\n\nSummary.\n\nHead: " + $h + "\n\nVERDICT: APPROVE\n")}]' > "$S/comments-1501.json"
not_ready "the Head: line is in the reviewer's text, not at line 3"
scenario headtext2; set_pr 1501 agent/701-1 "$FEAT"; done_prs
jq -n --arg h "$(sha_of agent/701-1)" --arg o "$(sha_of agent/700-1)" '[{id: 5, user: {login: "github-actions[bot]"}, created_at: "2026-12-19T09:00:05Z",
  body: ("Automated review (opus, API)\n\nHead: " + $o + "\n\nHead: " + $h + "\n\nVERDICT: APPROVE\n")}]' > "$S/comments-1501.json"
not_ready "line 3 names another head and a later Head: line names this one"

# ---- the runs: only this branch and sha, the latest run of each check, all three present
scenario otherbranch; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed failure\nui-checks.yml completed success\nscript-tests.yml completed success\n' > "$S/checks.state"
echo '[{"id": 900, "path": ".github/workflows/ci.yml", "head_branch": "agent/701-1", "head_sha": "GATE", "status": "completed", "conclusion": "success", "created_at": "2026-12-19T11:00:00Z"}]' > "$S/extra-runs.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && [ "$(rc)" = 1 ] && pass "a later green run at the same sha on another branch does not count" || { fail "another branch's run was counted"; cat "$S/out.txt" >&2; }
scenario othersha; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ui-checks.yml completed success\nscript-tests.yml completed success\n' > "$S/checks.state"
# "stray": the stub returns it whatever sha was asked for; the gate must still not count it.
echo '[{"id": 900, "path": ".github/workflows/ci.yml", "head_branch": "GATE", "head_sha": "dddddddddddddddddddddddddddddddddddddddd", "stray": true, "status": "completed", "conclusion": "success", "created_at": "2026-12-19T11:00:00Z"}]' > "$S/extra-runs.json"
before="$(feat_tip)"; gate GATE_WAIT_MINUTES=0
[ "$(feat_tip)" = "$before" ] && pass "a green CI at another sha does not count (CI missing here: nothing lands)" || { fail "another sha's run was counted"; cat "$S/out.txt" >&2; }
scenario latestgreen; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed failure\nui-checks.yml completed success\nscript-tests.yml completed success\nci.yml completed success\n' > "$S/checks.state"
before="$(feat_tip)"; gate
[ "$(feat_tip)" != "$before" ] && pass "the latest run of a check wins: a red then a green CI lands" || { fail "an older red run outweighed the latest green"; cat "$S/out.txt" >&2; }
scenario latestred; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed success\nui-checks.yml completed success\nscript-tests.yml completed success\nci.yml completed failure\n' > "$S/checks.state"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && [ "$(rc)" = 1 ] && pass "the latest run of a check wins: a green then a red CI does not land" || { fail "an older green run outweighed the latest red"; cat "$S/out.txt" >&2; }
scenario onemissing; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml completed success\nui-checks.yml completed success\n' > "$S/checks.state"
before="$(feat_tip)"; gate GATE_WAIT_MINUTES=0
[ "$(feat_tip)" = "$before" ] && grep -q "script-tests.yml: missing" "$S/bodies.md" && pass "one check with no run: nothing lands" || { fail "a missing check landed"; cat "$S/out.txt" >&2; }

# ---- superseded: only the same story, never a prefix-near one
scenario nearstory; set_pr 1500 agent/70-1 "$FEAT"; pr_obj 1400 agent/700-1 "$FEAT" github-actions[bot] review:none >> "$S/pulls.lines"; done_prs
paid 1 "$(sha_of agent/700-1)" CHANGES | jq -s . > "$S/comments-1400.json"; printf '*repos/o/r/issues/1400/comments*\tcomments-1400.json\n' >> "$S/routes"
gate
[ "$(rc)" = 0 ] && wrote "pulls/1500 -f state=closed" && ! wrote "pulls/1400 -f state=closed" \
  && pass "landing story 70 leaves the older open PR of story 700 open" || { fail "a prefix-near story was closed"; cat "$S/out.txt" >&2; }

# ---- the name check: the title, a trailer, a file name, a line that starts with "++ "
leak_case() { # name branch pr issue
  local leaked=""
  before="$(feat_tip)"; gate
  for f in "$S/out.txt" "$S/bodies.md" "$S/writes.log" "$S/summary.md"; do grep -qi globex "$f" 2> /dev/null && leaked=1; done
  if [ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] && ! wrote dispatches && wrote "issues/$4/labels -f labels[]=autopilot-hold" && [ -z "$leaked" ]; then
    pass "the name check: $1 holds the PR, nothing pushed, the name printed nowhere"
  else
    fail "the name check missed $1"; cat "$S/out.txt" >&2
  fi
}
scenario ltitle; set_pr 1501 agent/701-1 "$FEAT"; jq -c '.title = "Globex rollout"' "$S/pulls.lines" > "$S/x" && mv "$S/x" "$S/pulls.lines"; done_prs
leak_case "the PR title (the commit message)" agent/701-1 1501 701
scenario ltrailer; set_pr 1505 agent/705-1 "$FEAT"; done_prs
leak_case "a trailer of a commit" agent/705-1 1505 705
scenario lpath; set_pr 1506 agent/706-1 "$FEAT"; done_prs
leak_case "a file name" agent/706-1 1506 706
scenario lplus; set_pr 1507 agent/707-1 "$FEAT"; done_prs
leak_case "a line of the file that starts with ++" agent/707-1 1507 707
scenario author; set_pr 1501 agent/701-1 "$FEAT"; done_prs; gate
[ "$(git --git-dir="$S/origin.git" log -1 --format='%an <%ae>' "$(feat_tip)")" = "github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>" ] \
  && pass "the squash is authored by the Actions bot, not by a name the agent chose" || fail "the squash author is not the bot"

# ---- before the fast-forward: every PR is read again whole; the workflow state is the in-flight stop
during_wait() { # name: a hook run at the first dispatch changes a fixture
  before="$(feat_tip)"; gate
  if [ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] && grep -q "no longer ready" "$S/out.txt"; then pass "during the wait: $1 stops the landing"
  else fail "landed although $1 during the wait"; cat "$S/out.txt" >&2; fi
}
scenario w1; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'jq %s "%s" > "%s/x" && mv "%s/x" "%s"\n' "'.labels += [{name: \"autopilot-hold\"}]'" "$S/pull-1501.json" "$S" "$S" "$S/pull-1501.json" > "$S/on_dispatch.sh"
during_wait "a hold label on the PR"
scenario w2; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'jq %s "%s" > "%s/x" && mv "%s/x" "%s"\n' "'.labels += [{name: \"needs-po\"}]'" "$S/issue-701.json" "$S" "$S" "$S/issue-701.json" > "$S/on_dispatch.sh"
during_wait "a hold label on the issue"
scenario w3; set_pr 1501 agent/701-1 "$FEAT"; done_prs
paid 9 "$(sha_of agent/701-1)" "CHANGES 1" | jq -s --slurpfile p "$S/comments-1501.json" '$p[0] + .' > "$S/later.json"
printf 'cp "%s" "%s"\n' "$S/later.json" "$S/comments-1501.json" > "$S/on_dispatch.sh"
during_wait "a later paid CHANGES on the same head"
scenario w4; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'echo %s > "%s"\n' "'{\"state\": \"disabled_manually\"}'" "$S/wf.json" > "$S/on_dispatch.sh"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] && grep -q "stopped before the fast-forward" "$S/out.txt" \
  && pass "the workflow disabled during the wait: nothing lands, the gate branch deleted" || { fail "a disabled workflow landed"; cat "$S/out.txt" >&2; }
scenario w5; set_pr 1501 agent/701-1 "$FEAT"; done_prs; echo '{"state": "disabled_manually"}' > "$S/wf.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && [ ! -f "$S/gate_ref" ] && ! wrote dispatches && grep -q "stopped before the gate push" "$S/out.txt" \
  && pass "the workflow disabled before the gate push: nothing pushed" || { fail "a disabled workflow pushed"; cat "$S/out.txt" >&2; }
scenario w6; set_pr 1501 agent/701-1 "$FEAT"; done_prs; sed -i.bak '/agent-merge-gate.yml/s/wf.json/FAIL/' "$S/routes"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && ! wrote dispatches && pass "the workflow state unreadable: stopped" || { fail "an unreadable workflow state went on"; cat "$S/out.txt" >&2; }

# ---- a push to feat refused for another reason: no restart, the gate branch deleted
scenario refused; set_pr 1501 agent/701-1 "$FEAT"; done_prs
mkdir -p "$S/origin.git/hooks"
printf '#!/bin/sh\nwhile read -r old new ref; do [ "$ref" != "refs/heads/%s" ] || { echo "protected" >&2; exit 1; }; done\nexit 0\n' "$FEAT" > "$S/origin.git/hooks/pre-receive"
chmod +x "$S/origin.git/hooks/pre-receive"
before="$(feat_tip)"; gate
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ "$(grep -c 'pushed feat/gate-' "$S/out.txt")" = 1 ] && grep -q "did not move" "$S/out.txt" && [ -z "$(gate_branches)" ] \
  && pass "a push to feat refused although feat did not move: no restart, nothing landed, the gate branch deleted" || { fail "a refused push"; cat "$S/out.txt" >&2; }

# ---- a refused dispatch, a red run and a restart leave no gate branch
scenario nodispatch; set_pr 1501 agent/701-1 "$FEAT"; done_prs
before="$(feat_tip)"; gate STUB_FAIL_DISPATCH=ui-checks.yml
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] && grep -q "deleted feat/gate-" "$S/out.txt" \
  && pass "a refused dispatch: nothing lands, the gate branch deleted" || { fail "a refused dispatch left a gate branch"; cat "$S/out.txt" >&2; }

# ---- the not-ready marker: once per head, only for a head with a paid review
scenario marker; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs
gate
[ "$(grep -c '^Merge gate: not ready' "$S/bodies.md")" = 1 ] && grep -q "^Head: $(sha_of agent/701-1)" "$S/bodies.md" \
  && pass "a head with a paid review the gate refuses gets one not-ready marker" || { fail "no not-ready marker"; cat "$S/out.txt" >&2; }
# A not-ready marker an hour old for this head; nothing happened since.
nr_mark() { # created
  { jq '.[0]' "$S/comments-1501.json"; jq -n --arg h "$(sha_of agent/701-1)" --arg at "$1" '{id: 7, user: {login: "github-actions[bot]"}, created_at: $at, body: ("Merge gate: not ready\n\nHead: " + $h + "\n\nx\n")}'; } | jq -s . > "$S/x" && mv "$S/x" "$S/comments-1501.json"
}
nr_mark "$(ago 3600)"
: > "$S/bodies.md"; gate
[ ! -s "$S/bodies.md" ] && pass "the not-ready marker is written once per head while nothing changed" || { fail "the not-ready marker was written again"; cat "$S/out.txt" >&2; }
stale_case() { # name: the scenario has a marker an hour old and one change after it
  : > "$S/bodies.md"; gate
  if [ "$(grep -c '^Merge gate: not ready' "$S/bodies.md")" = 1 ] && grep -q "not-ready marker is" "$S/out.txt"; then pass "a stale not-ready marker ($1): a new one is written"
  else fail "no new marker after $1"; cat "$S/out.txt" >&2; fi
}
scenario mlabel; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs; nr_mark "$(ago 3600)"
jq -n --arg at "$(ago 60)" '[{event: "unlabeled", label: {name: "autopilot-hold"}, created_at: $at}]' > "$S/ev701.json"
printf '*repos/o/r/issues/701/events*\tev701.json\n' >> "$S/routes"
stale_case "a label change on the issue"
scenario mlabelpr; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs; nr_mark "$(ago 3600)"
jq -n --arg at "$(ago 60)" '[{event: "labeled", label: {name: "review:approve"}, created_at: $at}]' > "$S/ev1501.json"
printf '*repos/o/r/issues/1501/events*\tev1501.json\n' >> "$S/routes"
stale_case "a label change on the PR"
scenario mold; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs
# The paid review older still, so only the age can make the marker stale.
jq --arg at "$(ago 100000)" '.[0].created_at = $at' "$S/comments-1501.json" > "$S/x" && mv "$S/x" "$S/comments-1501.json"; nr_mark "$(ago 90000)"
stale_case "25 hours old"
scenario mredfirst; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs; nr_mark "$(ago 3600)"
jq -n --arg at "$(ago 60)" '{artifacts: [{name: "x", created_at: $at, workflow_run: {id: 5, head_repository_id: 123}}]}' > "$S/rf.json"
printf '*actions/artifacts?name=red-first-result-*\trf.json\n' >> "$S/routes"
stale_case "a newer Red first result"
scenario mrffork; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs; nr_mark "$(ago 3600)"
jq -n --arg at "$(ago 60)" '{artifacts: [{name: "x", created_at: $at, workflow_run: {id: 5, head_repository_id: 456}}]}' > "$S/rf.json"
printf '*actions/artifacts?name=red-first-result-*\trf.json\n' >> "$S/routes"
: > "$S/bodies.md"; gate
[ ! -s "$S/bodies.md" ] && pass "a newer Red first artifact from a fork's run does not make a marker stale" || { fail "a fork's Red first artifact made the marker stale"; cat "$S/out.txt" >&2; }
scenario mpaid; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs; nr_mark "$(ago 3600)"
jq --arg at "$(ago 60)" --arg h "$(sha_of agent/701-1)" '. + [{id: 9, user: {login: "github-actions[bot]"}, created_at: $at, body: ("Automated review (opus, API)\n\nHead: " + $h + "\n\nVERDICT: APPROVE\n")}]' "$S/comments-1501.json" > "$S/x" && mv "$S/x" "$S/comments-1501.json"
stale_case "a newer paid review"
scenario mevunread; set_pr 1501 agent/701-1 "$FEAT"; pr_obj 1501 agent/701-1 "$FEAT" github-actions[bot] review:none > "$S/pulls.lines"; done_prs; nr_mark "$(ago 3600)"
printf '*repos/o/r/issues/1501/events*\tFAIL\n' >> "$S/routes"
: > "$S/bodies.md"; gate
[ ! -s "$S/bodies.md" ] && grep -q "could not be read; no new marker" "$S/out.txt" && pass "label events unreadable: no new marker" || { fail "a marker written on an unreadable answer"; cat "$S/out.txt" >&2; }
scenario nomarker; set_pr 1501 agent/701-1 "$FEAT"; done_prs; paid 1 "$(sha_of agent/700-1)" "CHANGES 1" | jq -s . > "$S/comments-1501.json"
gate
[ ! -s "$S/bodies.md" ] && pass "a head with no paid review of its own gets no marker" || fail "a marker on a head the autopilot would not start the gate for"
# An APPROVE of another head is weighed for a carry (#1560): it does not carry (the other head is not an
# ancestor), so one not-ready marker says which check failed.
scenario nocarrymark; set_pr 1501 agent/701-1 "$FEAT"; done_prs; paid 1 "$(sha_of agent/700-1)" | jq -s . > "$S/comments-1501.json"
gate
[ "$(grep -c '^Merge gate: not ready' "$S/bodies.md")" = 1 ] && grep -q "does not carry to $(sha_of agent/701-1): check 1 failed" "$S/bodies.md" \
  && pass "an approval of another head that does not carry: one not-ready marker naming the failed check" || { fail "no marker for an approval that does not carry"; cat "$S/out.txt" >&2; }
scenario wait1; set_pr 1501 agent/701-1 "$FEAT"; done_prs; echo '[{"context": "agent-precheck", "state": "pending"}]' > "$S/statuses.json"
gate
[ ! -s "$S/bodies.md" ] && pass "a precheck status not yet success leaves no marker (the autopilot reruns the precheck)" || fail "a marker for a precheck status"

# ---- a ready PR the squash step skips gets a not-ready marker (once), so the autopilot stops restarting
skipped_case() { # name reason-text
  gate
  if [ "$(grep -c '^Merge gate: not ready' "$S/bodies.md")" = 1 ] && grep -q "$2" "$S/bodies.md" && ! wrote dispatches; then pass "a ready PR skipped at the squash ($1): one not-ready marker"
  else fail "no marker for a PR skipped at the squash ($1)"; cat "$S/out.txt" >&2; fi
}
scenario skipempty; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gitq -C "$S/clone" fetch -q origin; gitq -C "$S/clone" checkout -q -B landed "origin/$FEAT"
gitq -C "$S/clone" merge -q --no-edit "origin/agent/701-1"; gitq -C "$S/clone" push -q origin "landed:refs/heads/$FEAT"; gitq -C "$S/clone" checkout -q --detach
skipped_case "nothing to land" "nothing to land"
scenario skipfetch; set_pr 1501 agent/701-1 "$FEAT"
jq -c --arg h "$(sha_of agent/700-1)" '.head.sha = $h' "$S/pulls.lines" > "$S/x" && mv "$S/x" "$S/pulls.lines"; done_prs
paid 1 "$(sha_of agent/700-1)" | jq -s . > "$S/comments-1501.json"
skipped_case "its branch at another sha" "could not be fetched at this head"
{ jq '.[0]' "$S/comments-1501.json"; jq -n --arg h "$(sha_of agent/700-1)" --arg at "$(ago 60)" '{id: 7, user: {login: "github-actions[bot]"}, created_at: $at, body: ("Merge gate: not ready\n\nHead: " + $h + "\n\nx\n")}'; } | jq -s . > "$S/x" && mv "$S/x" "$S/comments-1501.json"
: > "$S/bodies.md"; gate
[ ! -s "$S/bodies.md" ] && pass "a PR skipped at the squash: the marker is not written again while it holds" || { fail "a skip marker written twice"; cat "$S/out.txt" >&2; }

# ---- only the gate branch's runs are cancelled: after a landing its sha is the feat tip
scenario feattip; set_pr 1501 agent/701-1 "$FEAT"; done_prs
echo '[{"id": 900, "path": ".github/workflows/red-first.yml", "head_branch": "'"$FEAT"'", "head_sha": "GATE", "status": "in_progress", "conclusion": null, "created_at": "2026-12-19T11:00:00Z"}]' > "$S/extra-runs.json"
before="$(feat_tip)"; gate
[ "$(rc)" = 0 ] && [ "$(feat_tip)" != "$before" ] && ! wrote "actions/runs/900/cancel" \
  && pass "after a landing, a run on feat at the same sha is left running" || { fail "a run on feat was cancelled"; cat "$S/out.txt" >&2; }

# ---- a transient read at the re-check is tried once more before a restart
scenario retry1; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf '{ printf "api repos/o/r/pulls/1501\\tFAILONCE:pull-1501.json\\n"; cat "%s/routes"; } > "%s/r2" && mv "%s/r2" "%s/routes"\n' "$S" "$S" "$S" "$S" > "$S/on_dispatch.sh"
before="$(feat_tip)"; gate
[ "$(rc)" = 0 ] && [ "$(feat_tip)" != "$before" ] && [ "$(grep -c 'pushed feat/gate-' "$S/out.txt")" = 1 ] && grep -q "reading it again" "$S/out.txt" \
  && pass "one unreadable answer at the re-check: read again, landed with no restart" || { fail "a transient read cost a restart"; cat "$S/out.txt" >&2; }
scenario retry2; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf '{ printf "api repos/o/r/pulls/1501\\tFAIL\\n"; cat "%s/routes"; } > "%s/r2" && mv "%s/r2" "%s/routes"\n' "$S" "$S" "$S" "$S" > "$S/on_dispatch.sh"
before="$(feat_tip)"; gate
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ -z "$(gate_branches)" ] \
  && pass "an answer still unreadable on the second read: nothing lands (fail closed)" || { fail "an unreadable re-check landed"; cat "$S/out.txt" >&2; }

# ---- the cleanup step: drops every recorded gate branch and cancels its runs
scenario cleanup; gitq -C "$S/clone" push -q origin "$(sha_of agent/701-1):refs/heads/feat/gate-aaaaaaaaaaaa"
echo "feat/gate-aaaaaaaaaaaa $(sha_of agent/701-1)" > "$S/branches.txt"
echo "feat/gate-aaaaaaaaaaaa" > "$S/gate_ref"; printf 'ci.yml in_progress -\n' > "$S/checks.state"
echo '[{"id": 901, "path": ".github/workflows/red-first.yml", "head_branch": "'"$FEAT"'", "head_sha": "GATE", "status": "in_progress", "conclusion": null, "created_at": "2026-12-19T11:00:00Z"}]' > "$S/extra-runs.json"
gate GATE_CLEANUP=true GATE_BRANCHES_FILE="$S/branches.txt" GATE=off ACTOR= AUTOPILOT_LEAK_EXTRA=
[ "$(rc)" = 0 ] && [ -z "$(gate_branches)" ] && wrote "actions/runs/501/cancel" && ! wrote "actions/runs/901/cancel" \
  && pass "cleanup: a recorded gate branch is deleted and its runs cancelled (after a cancel or a job timeout)" || { fail "cleanup"; cat "$S/out.txt" >&2; }

# ---- an unreadable PR list
scenario nolist; set_pr 1501 agent/701-1 "$FEAT"; done_prs; sed -i.bak '/pulls?state/s/pulls.json/FAIL/' "$S/routes"
gate
[ "$(rc)" = 1 ] && [ ! -s "$S/writes.log" ] && pass "the PR list unreadable: nothing done, red" || fail "an unreadable PR list"

# ---- two phases (#1525): the start pushes, dispatches and exits; finish runs land, wait or stop
# The start: a dispatched run with no gate branch on origin. GATE_WAIT_MINUTES=1 bounds a gate that
# would still wait in its own job (it would poll for a minute and time out instead of exiting).
scenario start; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml queued -\nui-checks.yml queued -\nscript-tests.yml queued -\n' > "$S/checks.state"
before="$(feat_tip)"; : > "$S/out.txt"; gate_once GATE_WAIT_MINUTES=1 GATE_BRANCHES_FILE="$S/branches.txt"
br="$(gate_branches)"; gh_sha="$(sha_of "refs/heads/$br" 2> /dev/null)"
if [ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ -n "$br" ] && [ "$br" = "$(cat "$S/gate_ref" 2> /dev/null)" ] \
  && wrote "workflows/ci.yml/dispatches" && wrote "workflows/ui-checks.yml/dispatches" && wrote "workflows/script-tests.yml/dispatches" \
  && ! grep -q "actions/runs?head_sha=" "$S/gh.log" && ! grep -q "^Merge gate:" "$S/bodies.md" && grep -q "started $br" "$S/out.txt"; then
  pass "the start: pushes the gate branch, dispatches the three checks and exits without reading or waiting for them"
else
  fail "the start did not exit after its dispatches (rc $(rc))"; tail -5 "$S/out.txt" >&2
fi
msg="$(git --git-dir="$S/origin.git" log -1 --format=%B "$gh_sha" 2> /dev/null)"
printf '%s\n' "$msg" | grep -qx "Merge-Gate-Base: $before" && printf '%s\n' "$msg" | grep -qx "Merge-Gate-PR: 1501 $(sha_of agent/701-1)" \
  && printf '%s\n' "$msg" | grep -qx "Merge-Gate-Restart: 0" && [ "$br" = "feat/gate-${gh_sha:0:12}" ] \
  && pass "the start records the batch on the gate head: the feat sha, each PR and its head, the restart count" || fail "the gate head does not record the batch"
grep -qx "$br $gh_sha started" "$S/branches.txt" 2> /dev/null && gate_once GATE_CLEANUP=true GATE_BRANCHES_FILE="$S/branches.txt" GATE=off ACTOR= AUTOPILOT_LEAK_EXTRA= \
  && [ "$(gate_branches)" = "$br" ] && pass "the cleanup step leaves a gate branch whose checks were dispatched (the finish runs need it)" \
  || fail "the cleanup step dropped a started gate branch"
# The finish waits while any check is still running: no write, the branch kept.
printf 'ci.yml completed success\nui-checks.yml in_progress -\nscript-tests.yml completed success\n' > "$S/checks.state"
: > "$S/writes.log"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ "$(gate_branches)" = "$br" ] && [ ! -s "$S/writes.log" ] && grep -q "waiting for its checks" "$S/last.txt" \
  && pass "the finish: one check still running, nothing written and the gate branch kept" || { fail "the finish acted while a check ran"; cat "$S/last.txt" >&2; }
# A dispatched run while a batch is in flight starts no second batch.
gate_once
[ "$(rc)" = 0 ] && [ "$(gate_branches)" = "$br" ] && [ ! -s "$S/writes.log" ] && grep -q "in flight" "$S/last.txt" \
  && pass "a dispatched run while a batch is in flight starts no second batch" || { fail "a second batch while one was in flight"; cat "$S/last.txt" >&2; }
# All three green at the recorded head: it lands, as the one-run gate did.
printf 'ci.yml completed success\nui-checks.yml completed success\nscript-tests.yml completed success\n' > "$S/checks.state"
gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$gh_sha" ] && [ -z "$(gate_branches)" ] && wrote "pulls/1501 -f state=closed" && grep -q "^Merge gate: landed" "$S/bodies.md" \
  && pass "the finish: all three green at the recorded head, feat fast-forwarded to it and the PR closed" || { fail "the finish did not land a green batch"; cat "$S/last.txt" >&2; }
# A repeated finish for the same gate head does nothing.
: > "$S/writes.log"; : > "$S/bodies.md"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$gh_sha" ] && [ ! -s "$S/writes.log" ] \
  && pass "a repeated finish after the landing: nothing written" || { fail "a repeated finish wrote"; cat "$S/last.txt" >&2; }
# The landing stopped after the fast-forward (the branch is still there): the PR still open is
# closed with its comment; run again, with it closed, nothing is written.
gitq -C "$S/clone" push -q origin "$gh_sha:refs/heads/$br"
gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$gh_sha" ] && [ -z "$(gate_branches)" ] && wrote "pulls/1501 -f state=closed" && [ "$(grep -c '^Merge gate: landed' "$S/bodies.md")" = 1 ] \
  && pass "a finish after a landing that stopped short: the PR left open is closed, the branch deleted, feat untouched" || { fail "a finish after a partial landing"; cat "$S/last.txt" >&2; }
gitq -C "$S/clone" push -q origin "$gh_sha:refs/heads/$br"; jq '.state = "closed"' "$S/pull-1501.json" > "$S/x" && mv "$S/x" "$S/pull-1501.json"
: > "$S/writes.log"; : > "$S/bodies.md"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$gh_sha" ] && ! grep -q "pulls/1501" "$S/writes.log" && [ ! -s "$S/bodies.md" ] && [ -z "$(gate_branches)" ] \
  && pass "a finish for a gate head already landed, its PR closed: no comment, no close, only the branch deleted" || { fail "a landed batch was commented again"; cat "$S/last.txt" >&2; }

# A dispatched run that ends a batch (landed, red or timed out) says so, not that a batch is in flight,
# and starts no new batch in that same run.
for end in landed red timeout; do
  scenario "end$end"; set_pr 1501 agent/701-1 "$FEAT"; done_prs
  gate_once
  case "$end" in
    red) printf 'ci.yml completed failure\nui-checks.yml completed success\nscript-tests.yml completed success\n' > "$S/checks.state"; gate_once ;;
    timeout) printf 'ci.yml completed success\nui-checks.yml queued -\nscript-tests.yml completed success\n' > "$S/checks.state"; gate_once GATE_WAIT_MINUTES=0 ;;
    *) gate_once ;;
  esac
  if [ -z "$(gate_branches)" ] && ! grep -q "in flight" "$S/last.txt" && grep -q "this run ended the gate batch feat/gate-" "$S/last.txt" && [ "$(grep -c 'pushed feat/gate-' "$S/out.txt")" = 1 ]; then
    pass "a dispatched run that ends a batch ($end): says it ended it, not that one is in flight; no new batch in that run"
  else
    fail "a dispatched run that ended a batch ($end) reported it wrongly"; cat "$S/last.txt" >&2
  fi
done

# The finish counts only runs at the recorded head: a green CI at another sha of the gate branch does not.
scenario finishsha; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml queued -\nui-checks.yml completed success\nscript-tests.yml completed success\n' > "$S/checks.state"
gate_once; br="$(gate_branches)"
echo '[{"id": 900, "path": ".github/workflows/ci.yml", "head_branch": "GATE", "head_sha": "dddddddddddddddddddddddddddddddddddddddd", "stray": true, "status": "completed", "conclusion": "success", "created_at": "2026-12-19T11:00:00Z"}]' > "$S/extra-runs.json"
before="$(feat_tip)"; : > "$S/writes.log"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ "$(gate_branches)" = "$br" ] && [ ! -s "$S/writes.log" ] \
  && pass "the finish: CI queued at the recorded head and green at another sha, it waits" || { fail "a run at another sha was counted"; cat "$S/last.txt" >&2; }

# Red at the finish: the red-batch path, and the check still running is cancelled.
scenario finishred; set_pr 1500 agent/700-1 "$FEAT"; set_pr 1501 agent/701-1 "$FEAT"; done_prs
printf 'ci.yml in_progress -\nui-checks.yml in_progress -\nscript-tests.yml completed success\n' > "$S/checks.state"
before="$(feat_tip)"; gate_once; gate_once GATE_EVENT=workflow_run
waited="$(grep -c "waiting for its checks" "$S/last.txt")"
printf 'ci.yml completed failure\nui-checks.yml in_progress -\nscript-tests.yml completed success\n' > "$S/checks.state"
gate_once GATE_EVENT=workflow_run
[ "$waited" = 1 ] && [ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ "$(grep -c '^Merge gate: red-batch' "$S/bodies.md")" = 2 ] && wrote "actions/runs/502/cancel" \
  && [ -z "$(gate_branches)" ] && ! grep -q "autopilot-hold" "$S/writes.log" \
  && pass "the finish: a red check sends the batch to red-batch, cancels the run still going, deletes the branch" || { fail "a red check at the finish"; cat "$S/last.txt" >&2; }

# A foreign gate branch: no recorded batch (pushed by hand, or left by the one-run gate). Ignored: not
# landed, not deleted and not commented on. It does not stop a new batch.
scenario foreign; set_pr 1501 agent/701-1 "$FEAT"; done_prs
fsha="$(sha_of agent/702-1)"; fbr="feat/gate-${fsha:0:12}"
gitq -C "$S/clone" push -q origin "$fsha:refs/heads/$fbr"; echo "$fbr" > "$S/gate_ref"
before="$(feat_tip)"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ "$(gate_branches)" = "$fbr" ] && [ ! -s "$S/writes.log" ] && grep -q "$fbr: not a batch this gate started" "$S/last.txt" \
  && pass "a foreign gate branch (no recorded batch): ignored, nothing written, left on origin" || { fail "a foreign gate branch was acted on"; cat "$S/last.txt" >&2; }
gate_once
[ "$(rc)" = 0 ] && [ "$(gate_branches | grep -vc "^$fbr$")" = 1 ] && pass "a foreign gate branch does not stop a new batch" || { fail "a foreign gate branch blocked the start"; cat "$S/last.txt" >&2; }

# A forged batch: the recorded lines look right, but the content is not the squash of the recorded
# head. Never landed, left on origin, the run red.
scenario forgedbatch; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gitq -C "$S/clone" fetch -q origin; gitq -C "$S/clone" checkout -q -B forged "origin/$FEAT"
echo "not reviewed" > "$S/clone/s701.txt"; gitq -C "$S/clone" add .
printf 'Story of agent/701-1 (PR 1501)\n\nSquashed by the merge gate from agent/701-1 at %s.\n\nMerge-Gate-Base: %s\nMerge-Gate-PR: 1501 %s\nMerge-Gate-Restart: 0\n' \
  "$(sha_of agent/701-1)" "$(feat_tip)" "$(sha_of agent/701-1)" > "$S/forged-msg.txt"
(cd "$S/clone" && GIT_AUTHOR_NAME='github-actions[bot]' GIT_COMMITTER_NAME='github-actions[bot]' GIT_AUTHOR_EMAIL='41898282+github-actions[bot]@users.noreply.github.com' \
  GIT_COMMITTER_EMAIL='41898282+github-actions[bot]@users.noreply.github.com' git commit -q -F "$S/forged-msg.txt")
fsha="$(git -C "$S/clone" rev-parse HEAD)"; fbr="feat/gate-${fsha:0:12}"; gitq -C "$S/clone" checkout -q --detach
gitq -C "$S/clone" push -q origin "$fsha:refs/heads/$fbr"; echo "$fbr" > "$S/gate_ref"
before="$(feat_tip)"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 1 ] && [ "$(feat_tip)" = "$before" ] && [ "$(gate_branches)" = "$fbr" ] && ! wrote "pulls/1501 -f state=closed" && grep -q "does not match" "$S/last.txt" \
  && pass "a forged batch (its content is not the squash of the recorded head): never landed, left alone, red" || { fail "a forged batch"; cat "$S/last.txt" >&2; }

# A stale gate branch: a commit pushed on top after the start, so the head is not the one its name and
# its checks were for. Ignored.
scenario stale; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gate_once; br="$(gate_branches)"
gitq -C "$S/clone" fetch -q origin; gitq -C "$S/clone" checkout -q -B extra "origin/$br"
echo more > "$S/clone/more.txt"; gitq -C "$S/clone" add . && gitq -C "$S/clone" commit -m "on top"; gitq -C "$S/clone" push -q origin "extra:refs/heads/$br"; gitq -C "$S/clone" checkout -q --detach
before="$(feat_tip)"; : > "$S/writes.log"; gate_once GATE_EVENT=workflow_run
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ ! -s "$S/writes.log" ] && grep -q "$br: not a batch this gate started" "$S/last.txt" \
  && pass "a stale gate branch (moved after the start): ignored" || { fail "a stale gate branch was acted on"; cat "$S/last.txt" >&2; }

# Who may run which phase: a finish needs no owner (it only finishes a batch the owner's run started);
# a new batch does. Any other event is refused.
scenario actor; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gate_once GATE_EVENT=workflow_run ACTOR=github-actions[bot] TRIGGERING_ACTOR=github-actions[bot]
[ "$(rc)" = 0 ] && [ -z "$(gate_branches)" ] && ! wrote dispatches && pass "a finish run with no batch in flight starts none" || { fail "a finish run started a batch"; cat "$S/last.txt" >&2; }
gate_once GATE_EVENT=schedule ACTOR=someone TRIGGERING_ACTOR=someone
[ "$(rc)" = 0 ] && [ -z "$(gate_branches)" ] && ! wrote dispatches && pass "a scheduled run starts no batch" || { fail "a scheduled run started a batch"; cat "$S/last.txt" >&2; }
gate_once; br="$(gate_branches)"; bsha="$(sha_of "refs/heads/$br" 2> /dev/null)"
gate_once GATE_EVENT=workflow_run ACTOR=github-actions[bot] TRIGGERING_ACTOR=github-actions[bot]
[ "$(rc)" = 0 ] && [ -n "$bsha" ] && [ "$(feat_tip)" = "$bsha" ] && [ -z "$(gate_branches)" ] && wrote "pulls/1501 -f state=closed" \
  && pass "a finish run started by the bot lands the owner's green batch" || { fail "a finish run by the bot did not land"; cat "$S/last.txt" >&2; }
gate_once GATE_EVENT=push
[ "$(rc)" = 1 ] && grep -q "GATE_EVENT" "$S/last.txt" && pass "another event: refused" || fail "the gate ran on another event"
gate_once GATE_EVENT=workflow_run GATE=off
[ "$(rc)" = 0 ] && grep -q "off" "$S/last.txt" && pass "GATE not on: a finish run does nothing either" || fail "a finish ran with GATE off"

# DRY with a batch in flight: its state reported, nothing written.
scenario dryfinish; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gate_once; br="$(gate_branches)"; before="$(feat_tip)"; : > "$S/writes.log"
gate_once DRY=true GATE=off
[ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && [ "$(gate_branches)" = "$br" ] && [ ! -s "$S/writes.log" ] && grep -q "DRY would land $br" "$S/last.txt" \
  && pass "DRY with a green batch in flight: says it would land it, writes nothing" || { fail "DRY acted on a batch in flight"; cat "$S/last.txt" >&2; }

# The name check runs again at the finish on what would land (a name added to the pattern since the
# start): nothing lands, the story held, the name printed nowhere.
scenario finishleak; set_pr 1501 agent/701-1 "$FEAT"; done_prs
gate_once; before="$(feat_tip)"
gate_once GATE_EVENT=workflow_run AUTOPILOT_LEAK_EXTRA='story 701'
[ "$(feat_tip)" = "$before" ] && wrote "issues/701/labels -f labels[]=autopilot-hold" && ! grep -q "story 701" "$S/last.txt" "$S/bodies.md" "$S/writes.log" \
  && pass "the name check at the finish: a hit lands nothing and holds the story" || { fail "the finish landed past the name check"; cat "$S/last.txt" >&2; }

# ---- an approval carries across a clean merge of the base branch (#1560), checked with git
# carry_case kind: PR 1501 (or 1503 for `conflict`) gets a paid APPROVE of its branch's head R, then the
# branch moves to a head H made the `kind` way, and the PR names H.
carry_case() {
  local br=agent/701-1 pr=1501 w="$S/w"
  [ "$1" != conflict ] || { br=agent/703-1; pr=1503; }
  R="$(sha_of "$br")"
  gitq clone -q "$S/origin.git" "$w"
  gitq -C "$w" checkout -q -B c "origin/$br"
  case "$1" in
    clean) gitq -C "$w" merge -q --no-edit "origin/$FEAT" ;;
    extra) gitq -C "$w" merge -q --no-edit "origin/$FEAT"; echo more >> "$w/s701.txt"; gitq -C "$w" commit -q -am "one more" ;;
    other) gitq -C "$w" merge -q --no-edit origin/agent/702-1 ;;
    rewrite) gitq -C "$w" commit -q --amend -m "story 701, rewritten"; gitq -C "$w" merge -q --no-edit "origin/$FEAT" ;;
    evil) gitq -C "$w" merge -q --no-commit --no-ff "origin/$FEAT"; echo "not reviewed" >> "$w/s701.txt"; gitq -C "$w" add . ; gitq -C "$w" commit -q --no-edit ;;
    conflict) gitq -C "$w" merge -q --no-edit "origin/$FEAT"; printf 'one\nOURS\nTHEIRS\n' > "$w/base.txt"; gitq -C "$w" add . ; gitq -C "$w" commit -q --no-edit ;;
    samechange)
      # The base branch makes the same change first, so the merge is clean but the PR's own change is
      # now empty: not the change that was reviewed.
      gitq -C "$w" checkout -q -B f "origin/$FEAT"; echo "story 701" > "$w/s701.txt"; gitq -C "$w" add . ; gitq -C "$w" commit -q -m "the same file on feat"
      gitq -C "$w" push -q origin "f:refs/heads/$FEAT"; gitq -C "$w" fetch -q origin; gitq -C "$w" checkout -q c
      gitq -C "$w" merge -q --no-edit "origin/$FEAT" ;;
  esac
  H="$(git -C "$w" rev-parse HEAD)"
  gitq -C "$w" push -q -f origin "c:refs/heads/$br"
  set_pr "$pr" "$br" "$FEAT"; done_prs
  paid 1 "$R" | jq -s . > "$S/comments-$pr.json"
}
scenario carry; carry_case clean
before="$(feat_tip)"; gate
if [ "$(rc)" = 0 ] && [ "$(feat_tip)" != "$before" ] && wrote "pulls/1501 -f state=closed" \
  && grep -q "approval of $R carries to $H: clean base merge" "$S/out.txt" && grep -q "approval of $R carries to $H: clean base merge" "$S/bodies.md" \
  && git --git-dir="$S/origin.git" show "$(feat_tip):s701.txt" | grep -q "story 701" && ! grep -q '^Merge gate: not ready' "$S/bodies.md"; then
  pass "a clean merge of the base after the approval: the approval carries, the log and the landed comment say so, it lands"
else
  fail "a clean base merge did not carry the approval"; cat "$S/out.txt" >&2
fi
no_carry() { # name check-number
  local before; before="$(feat_tip)"; gate
  if [ "$(rc)" = 0 ] && [ "$(feat_tip)" = "$before" ] && ! wrote dispatches && [ -z "$(gate_branches)" ] \
    && grep -q "^Merge gate: not ready" "$S/bodies.md" && grep -q "does not carry to $H: check $2 failed" "$S/bodies.md" && ! grep -q " carries to " "$S/out.txt"; then
    pass "no carry: $1 (check $2 failed, said in the not-ready marker)"
  else
    fail "the approval carried, or the wrong check was named, although $1"; cat "$S/out.txt" >&2
  fi
}
scenario carryconflict; carry_case conflict; no_carry "a merge with a conflict resolution" 2
scenario carryextra; carry_case extra; no_carry "an extra commit that is not a merge" 1
scenario carryother; carry_case other; no_carry "a merge of a branch that is not the base" 1
scenario carryrewrite; carry_case rewrite; no_carry "a force-pushed rewrite of the reviewed head" 1
scenario carryevil; carry_case evil; no_carry "an evil merge that edits a file" 2
scenario carrysame; carry_case samechange; no_carry "a clean merge after which the PR's own change is not the one reviewed" 3
# Nothing else loosens: a carried approval is still only an approval when the review is a clean APPROVE,
# and the base branch must be readable.
scenario carrychanges; carry_case clean; paid 1 "$R" "CHANGES 1" | jq -s . > "$S/comments-1501.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && ! wrote dispatches && ! grep -q "carries to" "$S/out.txt" \
  && pass "a clean base merge does not turn a paid CHANGES into an approval" || { fail "a CHANGES review carried"; cat "$S/out.txt" >&2; }
scenario carrynobase; carry_case clean
jq -c '.base.ref = "agent/701-0"' "$S/pulls.lines" > "$S/x" && mv "$S/x" "$S/pulls.lines"; done_prs
jq '.base.ref = "agent/701-0"' "$S/pull-1501.json" > "$S/x" && mv "$S/x" "$S/pull-1501.json"
before="$(feat_tip)"; gate
[ "$(feat_tip)" = "$before" ] && ! wrote dispatches && grep -q "does not carry to $H: check 1 failed: the base branch agent/701-0 could not be fetched" "$S/bodies.md" \
  && pass "the base branch cannot be read: no carry (fail closed), the marker says so" || { fail "a carry with an unreadable base"; cat "$S/out.txt" >&2; }

# ---- the workflow
if [ -f "$WF" ]; then
  on="$(awk '/^on:/ { p = 1; next } /^[a-z]/ { p = 0 } p' "$WF")"
  printf '%s\n' "$on" | grep -q "workflow_dispatch:" && ! printf '%s\n' "$on" | grep -qE "^  (push|pull_request|pull_request_target|issue_comment):" \
    && pass "workflow: no push, pull request or comment trigger" || fail "workflow: another trigger"
  printf '%s\n' "$on" | grep -q '^  workflow_run:' && printf '%s\n' "$on" | grep -qF 'workflows: ["CI", "UI checks (Linux)", "Script tests"]' \
    && printf '%s\n' "$on" | grep -qF 'types: [completed]' && printf '%s\n' "$on" | grep -qF 'branches: ["feat/gate-*"]' \
    && printf '%s\n' "$on" | grep -q '^  schedule:' && grep -q 'GATE_EVENT: ${{ github.event_name }}' "$WF" \
    && grep -q "github.event.workflow_run.head_repository.full_name == github.repository" "$WF" \
    && pass "workflow: a finish run when a check completes on a gate branch (not from a fork) and on a schedule; the event passed" || fail "workflow: the finish triggers"
  ! grep -E 'timeout-minutes: *[0-9]+' "$WF" | grep -qvE 'timeout-minutes: *([0-9]|[12][0-9]|30)$' \
    && pass "workflow: no job or step allowed more than 30 minutes (none waits for CI)" || fail "workflow: a job long enough to wait for CI"
  grep -q "group: agent-merge-gate" "$WF" && grep -q "cancel-in-progress: false" "$WF" && pass "workflow: one gate at a time, never cancelled" || fail "workflow: concurrency"
  grep -q "^permissions: {}" "$WF" && grep -q "contents: write" "$WF" && grep -q "statuses: write" "$WF" && ! grep -q "secrets.AUTOPILOT_TOKEN" "$WF" \
    && pass "workflow: nothing by default; the job token writes; the owner's token is not used" || fail "workflow: permissions"
  grep -q "vars.GATE == 'on'" "$WF" && grep -q "ref: main" "$WF" && grep -q "persist-credentials: false" "$WF" \
    && grep -q "AUTOPILOT_LEAK_EXTRA: \${{ secrets.AUTOPILOT_LEAK_EXTRA }}" "$WF" && grep -q "TRIGGERING_ACTOR: \${{ github.triggering_actor }}" "$WF" \
    && pass "workflow: kill switch, the script from main, no stored credentials, the name pattern and the actors passed" || fail "workflow: wiring"
  ! grep -E "uses: [^ ]+@" "$WF" | grep -vqE "@[0-9a-f]{40}( |$)" && pass "workflow: every action pinned to a full sha" || fail "workflow: an action not pinned"
  awk '/name: Drop the gate branches/ { p = 1 } p' "$WF" > "$base/cleanup-step.txt"
  grep -q "if: always()" "$base/cleanup-step.txt" && grep -q "GATE_CLEANUP: 'true'" "$base/cleanup-step.txt" && grep -q "GATE_BRANCHES_FILE" "$WF" \
    && [ "$(grep -c 'GATE_BRANCHES_FILE: ${{ runner.temp }}/gate-branches.txt' "$WF")" = 2 ] \
    && pass "workflow: a last step drops the recorded gate branches even after a cancel or a timeout" || fail "workflow: no cleanup step"
else
  fail "no workflow file"
fi

if [ "$failures" -gt 0 ]; then echo "$failures agent-merge-gate test(s) failed ($base)" >&2; exit 1; fi
echo "all agent-merge-gate tests passed ($base)"
