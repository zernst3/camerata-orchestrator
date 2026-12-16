#!/usr/bin/env bash
# Shell test for .github/workflows/ui-checks.yml and its composite action (#1105, story 2). It pins
# what other things depend on or what a review round found:
#
#   - The NAMES are a contract. The private gate reads this run's jobs and steps by exact name and
#     fails closed on any change, so these stay exactly as they are:
#       the summary job (a name that starts with "UI checks in the test container"), step "Every stage passed";
#       "Click-throughs (shard N)", step "Click-throughs";
#       "Visual check, report only (shard N)", step "Visual check (report only)";
#       "Every UI test and visual state ran once", step "Every test ran exactly once".
#     The proof job and the summary job stay two jobs (the gate reads them separately).
#   - Nothing is weakened: no job is `continue-on-error`; the one step that is, is the visual pixel
#     step; the click-through proof is not report only; the visual proofs are (until story 1b).
#   - Every third-party action is pinned by a full commit SHA.
#   - One image for the run: only the `image` job builds or looks the cache up. It reports the
#     source and the id. Every other job is given both.
#
#   scripts/test-ui-checks-workflow.sh                      # the repository's own files
#   scripts/test-ui-checks-workflow.sh <workflow> <action>  # other copies (to show it red)
#
# Leaves nothing behind. Kept to bash 3.2 (macOS) and POSIX awk and grep.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
WF="${1:-${here}/../.github/workflows/ui-checks.yml}"
ACT="${2:-${here}/../.github/actions/test-image/action.yml}"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  failures=$((failures + 1))
}

# job <id>: the lines of one job of the workflow (from "  <id>:" to the next job).
job() {
  awk -v id="$1" '
    $0 == "  " id ":" { on = 1; print; next }
    on && /^  [A-Za-z0-9_-]+:/ { exit }
    on { print }' "$WF"
}
# has <id> <fixed text>: the job holds that exact line text.
has() {
  job "$1" | grep -Fq -- "$2"
}

[ -f "$WF" ] || { echo "no workflow at $WF" >&2; exit 1; }
[ -f "$ACT" ] || { echo "no action at $ACT" >&2; exit 1; }

scenario="names: the summary job and its step"
job ui-checks | grep -Eq '^    name: UI checks in the test container' || fail "the summary job's name no longer starts with 'UI checks in the test container'"
has ui-checks '      - name: Every stage passed' || fail "the summary job's step is not named 'Every stage passed'"

scenario="names: the click-through shard job and step"
has clickthrough '    name: Click-throughs (shard ${{ matrix.shard }})' || fail "the job is not named 'Click-throughs (shard N)'"
job clickthrough | grep -Eq '^      - name: Click-throughs$' || fail "the step is not named 'Click-throughs'"

scenario="names: the visual shard job and step"
has visual '    name: Visual check, report only (shard ${{ matrix.shard }})' || fail "the job is not named 'Visual check, report only (shard N)'"
job visual | grep -Eq '^      - name: Visual check \(report only\)$' || fail "the step is not named 'Visual check (report only)'"

scenario="names: the proof job and step, and it is not folded into the summary job"
has verify '    name: Every UI test and visual state ran once' || fail "the proof job is not named 'Every UI test and visual state ran once'"
job verify | grep -Eq '^      - name: Every test ran exactly once$' || fail "the proof step is not named 'Every test ran exactly once'"
if job ui-checks | grep -Fq 'ui-shards.sh'; then fail "the summary job runs the proofs itself; the proof job and the summary job are read separately"; fi
has ui-checks 'verify' || fail "the summary job does not need the proof job"

scenario="nothing weakened: no job is continue-on-error"
if grep -nE '^    continue-on-error' "$WF" > /dev/null; then fail "a job is marked continue-on-error: $(grep -nE '^    continue-on-error' "$WF")"; fi
steps_continuing="$(grep -cE '^ *continue-on-error:' "$WF")"
[ "$steps_continuing" -eq 1 ] || fail "$steps_continuing continue-on-error lines, wanted exactly one (the visual pixel step)"
job visual | awk '/^      - name: Visual check \(report only\)$/ { on = 1; next } on && /^      - name:/ { exit } on && /continue-on-error: true/ { found = 1 } END { exit found ? 0 : 1 }' || fail "the visual pixel step is not the step that is continue-on-error"

scenario="proofs: the click-through proof is not report only and the visual proofs are"
job verify | grep -E 'ui-shards.sh verify proof/plan/ui-plan-clickthrough' | grep -Fq 'report-only' && fail "the click-through proof is report only"
job verify | grep -E '^ *prove .*ui-plan-clickthrough' > /dev/null || fail "the click-through proof is not a plain proof"
job verify | grep -E '^ *prove_report_only verify proof/plan/ui-plan-visual' > /dev/null || fail "the visual ran proof is not report only"
job verify | grep -E '^ *prove_report_only states ' > /dev/null || fail "the visual states proof is not report only"
if job verify | grep -E '^ *prove .*ui-plan-visual|^ *prove .* states ' > /dev/null; then fail "a visual proof is a plain proof again"; fi

scenario="one annotation: one failed visual proof is annotated exactly once (the proof file and the summary hold plain text)"
fn="$(job verify | grep -E '^ *prove_report_only\(\)' | sed -e 's/^ *//')"
if [ -z "$fn" ]; then
  fail "the verify job has no prove_report_only function"
else
  work="$(mktemp -d)"
  mkdir -p "${work}/scripts"
  cp "${here}/ui-shards.sh" "${work}/scripts/ui-shards.sh"
  # A visual proof that fails: a plan and a ran file that do not match, so `verify` exits non-zero.
  printf 'x\ta\tb\n' > "${work}/plan.tsv"
  : > "${work}/ran.tsv"
  log="$(cd "$work" && : > proof.txt && bash -c "${fn}"'; prove_report_only verify plan.tsv ran.tsv' 2>&1)"
  in_log="$(printf '%s\n' "$log" | grep -c '^::warning')"
  in_file="$(grep -c '::warning' "${work}/proof.txt")"
  plain="$(grep -c '^WARNING (report only): ' "${work}/proof.txt")"
  [ "$in_log" -eq 1 ] || fail "the run log holds ${in_log} ::warning lines for one failed visual proof, not exactly 1"
  [ "$in_file" -eq 0 ] || fail "proof.txt holds ${in_file} ::warning lines (the summary prints that file, so it would be annotated again)"
  [ "$plain" -eq 1 ] || fail "proof.txt holds ${plain} plain WARNING lines for one failed visual proof, not exactly 1"
  rm -rf "$work"
fi

scenario="no double save: a rebuild by hand never saves a cache key that may exist"
grep -F 'Save the test image archive' -A2 "$ACT" | grep -Fq "rebuild_image != 'true'" || fail "the cache save does not skip a run that ticked rebuild_image"

scenario="pinned: every third-party action is a full commit SHA"
for f in "$WF" "$ACT"; do
  unpinned="$(grep -E '^ *(- )?uses: ' "$f" | grep -vE 'uses: \./' | grep -vE 'uses: [A-Za-z0-9_./-]+@[0-9a-f]{40}( |$)')"
  [ -z "$unpinned" ] || fail "not pinned by a full SHA in $(basename "$f"): $unpinned"
done

scenario="one image: only the image job builds, and it reports the source and the id"
job image | grep -Fq 'build: "true"' || fail "the image job does not pass build: true"
job image | grep -Fq 'source: ${{ steps.image.outputs.source }}' || fail "the image job does not report the source"
job image | grep -Fq 'image-id: ${{ steps.image.outputs.image-id }}' || fail "the image job does not report the image id"
for j in build-server build-clickthrough build-visual clickthrough visual; do
  if job "$j" | grep -Fq 'build: "true"'; then fail "$j builds the image: only the image job does"; fi
  job "$j" | grep -Fq 'source: ${{ needs.image.outputs.source }}' || fail "$j is not given the image job's source"
  job "$j" | grep -Fq 'image-id: ${{ needs.image.outputs.image-id }}' || fail "$j is not given the image job's image id"
  job "$j" | grep -E '^    needs:' | grep -Eq '(\[|, |: )image(,|\]|$)' || fail "$j does not need the image job"
done

scenario="one image: the action takes it from the given source and fails closed"
grep -Fq 'fail-on-cache-miss: ${{ inputs.build != '"'"'true'"'"' }}' "$ACT" || fail "a job other than the builder may take a cache miss"
grep -Fq "inputs.source == 'artifact'" "$ACT" || fail "the action does not download the run's artifact for source=artifact"
grep -Fq 'CAMERATA_TEST_IMAGE_ID' "$ACT" || fail "the action does not check the image id"
grep -Fq 'sha256:?*' "$ACT" || fail "the action does not refuse an empty image id"

if [ "$failures" -ne 0 ]; then
  echo "test-ui-checks-workflow: $failures failure(s)" >&2
  exit 1
fi
echo "test-ui-checks-workflow: ok"
