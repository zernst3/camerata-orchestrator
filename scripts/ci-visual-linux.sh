#!/usr/bin/env bash
# The visual check on the Linux CI runner, report only (#1105).
#
# The committed baselines are macOS Chrome renders (crates/ui/tests/visual/baselines/, approved on
# the owner's Mac), and Linux draws text differently, so the check cannot run against them here.
# This script keeps that set out of the way and works against a Linux set of its own:
#
#   1. empty the Linux baseline folder (visual-linux-baselines under cargo's target folder, unless
#      CAMERATA_VISUAL_BASELINES names another);
#   2. approve into it (scripts/visual-approve.sh): render every gallery state at both widths with
#      the pinned Chrome and store the images as the Linux baselines;
#   3. check against it (scripts/visual-check.sh): render everything again and compare.
#
# Because the set is made in the same job from the same commit, step 3 shows that the Linux render
# is stable from one capture to the next (the capture, the fonts and the pinned Chrome hold still).
# It cannot show a change to a screen: only Linux baselines that are reviewed and committed can,
# and approving those waits until after the review table rewrite (#1137) and #1108 land.
#
# The script exits with the check's status and writes a short summary for the job page. The
# workflow step that runs it is `continue-on-error`, so a difference is reported and never blocks.
# The baselines it made are uploaded as a workflow artifact, and on a difference the actual and
# diff images are under target/visual-diff/.
#
# CI_VISUAL_APPROVE and CI_VISUAL_CHECK replace the two commands: the shell test
# (scripts/test-ci-visual-linux.sh) stubs them, and the sharded workflow points them at
# scripts/ui-shard-run.sh, which runs the prebuilt visual test binary instead of building it.
#
# Kept to bash 3.2, so the script test runs in the Script tests job.

set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

export CAMERATA_VISUAL_BASELINES="${CAMERATA_VISUAL_BASELINES:-${CARGO_TARGET_DIR:-${root}/target}/visual-linux-baselines}"
# Each is a command and its arguments ("scripts/ui-shard-run.sh visual-check"): read into words, so
# the sharded workflow can name the prebuilt runner and its mode. The repository path has no spaces
# (the image mounts it at /work).
read -r -a approve <<< "${CI_VISUAL_APPROVE:-${root}/scripts/visual-approve.sh}"
read -r -a check <<< "${CI_VISUAL_CHECK:-${root}/scripts/visual-check.sh}"

# A visual shard (CAMERATA_VISUAL_SHARD=<i>/<n>, #1105 story 2) takes its own slice of the states
# and approves and checks only that slice; its summary says which, so the shards' lines on the run
# page can be told apart.
shard_note=""
if [ -n "${CAMERATA_VISUAL_SHARD:-}" ]; then
  shard_note=" (visual shard ${CAMERATA_VISUAL_SHARD})"
fi

summary() {
  echo "$1"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "$1" >> "$GITHUB_STEP_SUMMARY"
  fi
}

rm -rf "$CAMERATA_VISUAL_BASELINES"

echo "ci-visual-linux: approving Linux baselines into ${CAMERATA_VISUAL_BASELINES}"
if ! "${approve[@]}"; then
  summary "Linux visual check (report only)${shard_note}: the Linux baselines could not be generated, so nothing was compared. See the step log."
  exit 1
fi

echo "ci-visual-linux: checking against the Linux baselines"
if "${check[@]}"; then
  summary "Linux visual check (report only)${shard_note}: a second render matched the Linux baselines made in this job, so the Linux capture is stable. The committed macOS baselines were not used."
  exit 0
else
  status=$?
  summary "Linux visual check (report only)${shard_note}: a second render differed from the Linux baselines made in this job, or the check could not run (exit ${status}). Actual and diff images are in the visual-diff artifact. This step never blocks a merge."
  exit "$status"
fi
