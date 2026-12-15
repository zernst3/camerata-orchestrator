#!/usr/bin/env bash
# Run the pixel-diff visual regression over the review gallery (crates/ui/tests/visual.rs).
#
#   scripts/visual-check.sh
#
# Renders every gallery state at 1440 and 1000 wide with headless Chrome and compares each with
# its approved baseline in crates/ui/tests/visual/baselines/. It needs the Chrome major version
# and platform the baselines were approved with (baselines/CHROME_VERSION), so it runs in the
# local release gate on macOS. GitHub CI's default `cargo test --workspace` does not build this
# target (the comparison's unit tests in tests/visual_compare.rs do run there); the Linux UI
# checks job runs it report-only against a Linux baseline set (scripts/ci-visual-linux.sh, #1105).
# CAMERATA_VISUAL_BASELINES names another baseline folder to read (and, for visual-approve.sh, to write).
# On a failure the actual and diff PNGs are written under target/visual-diff/. After a reviewed
# change, re-approve with scripts/visual-approve.sh.
#
# The baselines are the pinned test image's renders (#1105), so only a run inside the image
# (CAMERATA_TEST_IMAGE set by the image) is a gate result: scripts/in-test-image.sh visual. Outside
# it the check still runs, with the exit status it would have had, and says at the end that the
# result is "debugging aid, not a gate result". Tested by scripts/test-visual-scripts.sh.
#
# Each worker drives one headless Chrome over the DevTools protocol and photographs a page only once
# it is ready (loaded, fonts loaded, the viewport at the size asked for, every running animation
# and transition settled, a frame drawn with the layout still and nothing moving), each shot in a
# browser context of its own that is disposed of after it, so no page sees what an earlier one
# left in the browser; a failure names the state, the step and Chrome's own words (#608).
# CAMERATA_VISUAL_CPU_SLOWDOWN=<N> runs every page N times slower than the machine can, to show
# the capture holds on a loaded machine (try 20); the pixels must not change. A watchdog kills each
# worker's Chrome once the test process is gone, so stopping this script (Ctrl-C, kill) leaves no
# Chrome running (#775).
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

status=0
cargo test -p camerata-ui --features visual-baselines --test visual "$@" || status=$?

if [ -z "${CAMERATA_TEST_IMAGE:-}" ]; then
  echo >&2
  echo "visual-check: debugging aid, not a gate result (exit status ${status}). This run was outside the pinned test image," >&2
  echo "so its pixels need not match the baselines. For the gate result run scripts/in-test-image.sh visual." >&2
fi
exit "$status"
