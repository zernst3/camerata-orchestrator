#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for agent-build-failure-report.sh. `gh` is stubbed on PATH: it logs each call, serves
# a jobs list and an issue list from files, and keeps every --body-file it is given. Covers: the
# label is added and the comment holds the run link and the failing job and step; the tail comes
# only from the scanned stderr file (none, withheld and no-artifact cases say so); backticks and at
# signs are defused; the pinned issue is created when missing and commented on when present; a
# success run removes the label and leaves other issues alone. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
S="$here/agent-build-failure-report.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-failreport-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
[ -x "$S" ] || fail "scripts/agent-build-failure-report.sh is missing or not executable"

mkdir "$base/bin"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "gh $*" >> "$STUB_GH_LOG"
cmd="$1 $2"
jqx=""
for a in "$@"; do if [ "$prev" = --jq ]; then jqx="$a"; fi; prev="$a"; done
while [ "$#" -gt 0 ]; do
  if [ "$1" = --body-file ]; then cp "$2" "$STUB_BODIES/$(wc -l < "$STUB_GH_LOG" | tr -d ' ').md"; fi
  shift
done
if [ -n "${STUB_GH_FAIL:-}" ] && [ "$cmd" = "$STUB_GH_FAIL" ]; then echo "stub gh: forced failure" >&2; exit 1; fi
case "$cmd" in
  "api repos/o/r/actions/runs/55/jobs?per_page=100") cat "$STUB_JOBS_JSON" ;;
  "issue view") if [ -n "${STUB_HAS_LABEL:-}" ]; then echo true; else echo false; fi ;;
  "issue list") jq -r "$jqx" "$STUB_PINNED_JSON" ;;
  "issue create") echo "https://github.com/o/r/issues/900" ;;
  "issue edit"|"issue comment"|"label create") : ;;
  *) echo "stub gh: unexpected call: $cmd" >&2; exit 9 ;;
esac
STUB
chmod +x "$base/bin/gh"
export PATH="$base/bin:$PATH"
export STUB_GH_LOG="$base/gh.log"
export STUB_BODIES="$base/bodies"
export STUB_JOBS_JSON="$base/jobs.json"
export STUB_PINNED_JSON="$base/pinned.json"
export GH_TOKEN=unused REPO=o/r ISSUE=12 RUN_ID=55

cat > "$STUB_JOBS_JSON" <<'JSON'
{"jobs":[
 {"name":"Gate (author, label, actor)","conclusion":"success","steps":[{"name":"Check the issue and the actor","conclusion":"success"}]},
 {"name":"Agent (builds in the test container)","conclusion":"failure","steps":[
   {"name":"Free disk space","conclusion":"success"},
   {"name":"Build or load the test image","conclusion":"failure"},
   {"name":"Prepare the branch","conclusion":"skipped"}]},
 {"name":"Report (failed run)","conclusion":null,"steps":[]}]}
JSON
echo '[]' > "$STUB_PINNED_JSON"

reset() { rm -rf "$STUB_BODIES"; mkdir "$STUB_BODIES"; : > "$STUB_GH_LOG"; unset STUB_HAS_LABEL; }
bodies() { cat "$STUB_BODIES"/*.md 2> /dev/null || true; }

# 1. The label, the comment and the names, with a scanned stderr tail of 25 lines (only 20 shown).
reset
mkdir "$base/out1"
i=1; while [ "$i" -le 25 ]; do echo "stderr line $i" >> "$base/out1/stderr.txt"; i=$((i + 1)); done
echo 'tail @someone `rm -rf` ```' >> "$base/out1/stderr.txt"
OUT="$base/out1" "$S" fail > /dev/null || fail "fail mode exited nonzero"
grep -q 'issue edit 12 .*--add-label agent-build-failed' "$STUB_GH_LOG" || fail "label not added"
grep -q 'label create agent-build-failed' "$STUB_GH_LOG" || fail "label not created when missing"
grep -q 'issue comment 12 ' "$STUB_GH_LOG" || fail "no comment on the issue"
all="$(bodies)"
printf '%s' "$all" | grep -qF 'https://github.com/o/r/actions/runs/55' || fail "run link missing"
printf '%s' "$all" | grep -qF 'Agent (builds in the test container)' || fail "failing job missing"
printf '%s' "$all" | grep -qF 'Build or load the test image' || fail "failing step missing"
printf '%s' "$all" | grep -qF 'Gate (author' && fail "a passing job was named as failing"
printf '%s' "$all" | grep -qF 'stderr line 6' && fail "more than 20 tail lines shown"
printf '%s' "$all" | grep -qF 'stderr line 7' || fail "tail line 7 (the 20th from the end) missing"
printf '%s' "$all" | grep -q '`rm' && fail "a backtick survived in the tail"
printf '%s' "$all" | grep -q '@someone' && fail "an unbroken at sign survived"

# 2. No artifact, or a withheld one: no tail, and the comment says why. Raw logs are never read.
for case_name in none withheld; do
  reset
  rm -rf "$base/out2"
  if [ "$case_name" = withheld ]; then
    mkdir "$base/out2"; echo found > "$base/out2/withheld.txt"; echo "SECRET-LOOKING-LINE" > "$base/out2/stderr.txt"
    OUT="$base/out2" "$S" fail > /dev/null || fail "withheld: nonzero"
  else
    OUT="$base/missing" "$S" fail > /dev/null || fail "no artifact: nonzero"
  fi
  all="$(bodies)"
  printf '%s' "$all" | grep -qF 'SECRET-LOOKING-LINE' && fail "$case_name: unscanned text reached the comment"
  printf '%s' "$all" | grep -qE 'withheld|No scanned agent output' || fail "$case_name: the comment does not say why there is no tail"
  grep -qE 'run view|--log|logs' "$STUB_GH_LOG" && fail "$case_name: raw logs were requested"
done

# 3. The pinned issue is created when missing, and the line carries issue, step, run link and date.
reset
OUT="$base/out1" "$S" fail > /dev/null || fail "create-pinned: nonzero"
grep -q 'issue create.*--title Agent build failures' "$STUB_GH_LOG" || fail "pinned issue not created"
grep -q 'issue comment 900 ' "$STUB_GH_LOG" || fail "line not added to the new pinned issue"
line="$(cat "$STUB_BODIES"/*.md | grep -E '^#12 \|')" || fail "no pinned-issue line"
case "$line" in
  "#12 | Build or load the test image | https://github.com/o/r/actions/runs/55 | "20??-??-??) ;;
  *) fail "pinned line has the wrong shape: $line" ;;
esac

# 3b. The bare login "github-actions" is not trusted (a user could register it); only the bot forms are.
reset
echo '[{"number":5,"title":"Agent build failures","author":{"login":"github-actions"}}]' > "$STUB_PINNED_JSON"
OUT="$base/out1" "$S" fail > /dev/null || fail "bare-login: nonzero"
grep -q 'issue comment 5 ' "$STUB_GH_LOG" && fail "an issue by the bare login github-actions received a failure line"
reset
echo '[{"number":8,"title":"Agent build failures","author":{"login":"app/github-actions"}}]' > "$STUB_PINNED_JSON"
OUT="$base/out1" "$S" fail > /dev/null || fail "app-login: nonzero"
grep -q 'issue comment 8 ' "$STUB_GH_LOG" || fail "an issue by app/github-actions did not receive the line"
echo '[]' > "$STUB_PINNED_JSON"

# 4. The pinned issue is appended to when present: only issues by zernst3 or github-actions[bot]
# count, a stranger's same-title issue is ignored even when its number is lowest, a similar title is
# ignored, and when both allowed authors have one the owner's wins (the lowest number within it).
reset
echo '[{"number":5,"title":"Agent build failures","author":{"login":"stranger"}},{"number":777,"title":"Agent build failures","author":{"login":"github-actions[bot]"}},{"number":300,"title":"Agent build failures","author":{"login":"github-actions[bot]"}},{"number":6,"title":"Agent build failures follow-up","author":{"login":"zernst3"}}]' > "$STUB_PINNED_JSON"
OUT="$base/out1" "$S" fail > /dev/null || fail "append-pinned: nonzero"
grep -q 'issue create' "$STUB_GH_LOG" && fail "a second pinned issue was created"
grep -q 'issue comment 5 ' "$STUB_GH_LOG" && fail "a stranger's same-title issue received a failure line"
grep -q 'issue comment 300 ' "$STUB_GH_LOG" || fail "line not added to the existing bot-made pinned issue"
reset
echo '[{"number":400,"title":"Agent build failures","author":{"login":"zernst3"}},{"number":300,"title":"Agent build failures","author":{"login":"github-actions[bot]"}}]' > "$STUB_PINNED_JSON"
OUT="$base/out1" "$S" fail > /dev/null || fail "both-authors: nonzero"
grep -q 'issue comment 400 ' "$STUB_GH_LOG" || fail "the owner's pinned issue did not win over the bot's"
reset
echo '[{"number":5,"title":"Agent build failures","author":{"login":"stranger"}}]' > "$STUB_PINNED_JSON"
OUT="$base/out1" "$S" fail > /dev/null || fail "stranger-only: nonzero"
grep -q 'issue create' "$STUB_GH_LOG" || fail "with only a stranger's issue, a new pinned issue was not created"
grep -q 'issue comment 5 ' "$STUB_GH_LOG" && fail "stranger-only: the stranger's issue got the line"
echo '[]' > "$STUB_PINNED_JSON"

# 5. A jobs list the API cannot give still reports, saying so.
reset
echo 'not json' > "$STUB_JOBS_JSON"
OUT="$base/out1" "$S" fail > /dev/null || fail "no-jobs: nonzero"
bodies | grep -qF 'no job list' || fail "no-jobs: the comment does not say the job list was missing"

# 6. clear: removes the label when present, does nothing when absent.
reset
STUB_HAS_LABEL=1 "$S" clear > /dev/null || fail "clear: nonzero"
grep -q 'issue edit 12 .*--remove-label agent-build-failed' "$STUB_GH_LOG" || fail "a success run did not remove the label"
reset
"$S" clear > /dev/null || fail "clear (no label): nonzero"
grep -q 'remove-label' "$STUB_GH_LOG" && fail "removed a label that is not there"

# 6b. clear never fails the run: an API error logs a warning and exits 0.
for failing in "issue view" "issue edit"; do
  reset
  STUB_HAS_LABEL=1 STUB_GH_FAIL="$failing" "$S" clear > "$base/clear.out" 2>&1 || fail "clear exited nonzero when gh '$failing' failed"
  grep -qi 'warning' "$base/clear.out" || fail "clear did not log a warning when gh '$failing' failed"
done

# 6c. A symlinked stderr.txt is never read: the comment says there is no tail.
reset
rm -rf "$base/out3"; mkdir "$base/out3"
echo "SYMLINK-TARGET-SECRET" > "$base/secret.txt"
ln -s "$base/secret.txt" "$base/out3/stderr.txt"
OUT="$base/out3" "$S" fail > /dev/null || fail "symlink: nonzero"
all="$(bodies)"
printf '%s' "$all" | grep -qF 'SYMLINK-TARGET-SECRET' && fail "a symlinked stderr.txt was read"
printf '%s' "$all" | grep -qF 'no tail (not a regular file)' || fail "symlink: the comment does not say the file is not a regular file"

# 7. Bad input refuses.
reset
ISSUE='12;x' "$S" clear > /dev/null 2>&1 && fail "a bad issue number was accepted"
"$S" bogus > /dev/null 2>&1 && fail "a bad mode was accepted"

echo "OK: agent-build-failure-report.sh tests passed"
