#!/usr/bin/env bash
# Re-approve the visual-regression baselines after a REVIEWED UI change.
#
#   scripts/visual-approve.sh                 # re-render every gallery state, update what changed
#   scripts/visual-approve.sh tree/markers detail/plain   # only these states (both widths)
#
# Renders the review gallery, screenshots each state at 1440 and 1000 wide with headless Chrome
# (the same capture `visual_regression_matches_baselines` makes), and copies a screenshot into
# crates/ui/tests/visual/baselines/ only when it differs from the committed baseline past the
# test's tolerance (or is new). It rewrites baselines/CHROME_VERSION and prints the files it
# changed, so the reviewer sees exactly what was re-approved; look at them (and at
# `git diff --stat`) before committing. A state that no longer exists has its baselines removed
# when no state is named. It also writes crates/ui/tests/visual/BASELINE_SOURCE (`test-image`).
#
# Approval runs only inside the pinned test image (#1105): the image is the baselines' source of
# truth, so the same pixels come out on every machine. The image sets CAMERATA_TEST_IMAGE; without
# it this script refuses, prints where approval runs and starts nothing (fail closed). Run it as
#
#   scripts/in-test-image.sh run scripts/visual-approve.sh [screen/state ...]
#
# Tested by scripts/test-visual-scripts.sh.
set -euo pipefail

if [ -z "${CAMERATA_TEST_IMAGE:-}" ]; then
  echo "visual-approve: refusing to approve baselines outside the pinned test image." >&2
  echo "The baselines are the image's renders, so approval runs only inside it. Run:" >&2
  echo "  scripts/in-test-image.sh run scripts/visual-approve.sh $*" >&2
  echo "(docs/UI_TESTING.md, \"Test container\"). Nothing was changed." >&2
  exit 1
fi

cd "$(git rev-parse --show-toplevel)"

CAMERATA_VISUAL_APPROVE_STATES="$*" \
  cargo test -p camerata-ui --features visual-baselines --test visual visual_approve -- --ignored --nocapture

# Say where the committed baselines come from, for the release gate (it reads this file to know it
# must run the visual check inside the image, never natively). Written only for the committed set:
# a run that approves into another folder (CAMERATA_VISUAL_BASELINES) leaves it alone.
if [ -z "${CAMERATA_VISUAL_BASELINES:-}" ]; then
  printf '%s\n%s\n' \
    "# The visual baselines are rendered in the pinned test container (#1105 1b); run the visual check inside it, never natively." \
    "test-image" > crates/ui/tests/visual/BASELINE_SOURCE
fi

echo
echo "Baseline files changed in the working tree (new, modified or removed):"
git status --short -- crates/ui/tests/visual/baselines
