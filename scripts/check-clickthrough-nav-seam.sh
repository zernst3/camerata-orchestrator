#!/usr/bin/env bash
# Fails if a click-through reaches the inspection by its own selectors instead of the shared
# helpers of crates/ui/tests/clickthrough/support.rs (#1509, story S1 of #1178), or moves between
# the screens of a project by them (story B1 of the navigation plan).
#
#   scripts/check-clickthrough-nav-seam.sh            # crates/ui/tests of this repository
#   scripts/check-clickthrough-nav-seam.sh <folder>   # another tests folder (its own test uses this)
#
# The Inspection page becomes a main screen with sub-screens. Each step moves some of these
# elements to another screen, and with every move behind one helper it changes how the tests get
# there in one place. The row of tabs becomes the project menu and a breadcrumb the same way. So
# no other .rs file may name one of the selectors below, in any quoting, comments included, or copy
# the Inspection tab's `Screen`.
#
# Tested by scripts/test-check-clickthrough-nav-seam.sh, which the script tests job runs. Kept to
# bash 3.2, the bash macOS ships.
set -euo pipefail

dir="${1:-$(cd "$(dirname "$0")/.." && pwd)/crates/ui/tests}"
if [ ! -f "$dir/clickthrough/support.rs" ]; then
  echo "check-clickthrough-nav-seam: no clickthrough/support.rs in $dir, so nothing was checked" >&2
  exit 1
fi

# <extended regular expression> => <what to use instead>. A name matches only as a whole.
rules=(
  'repo-add => Stack::propose_rules'
  'onboard-cta => Stack::propose_rules'
  'run-inspection => Stack::press_inspect, press_inspect_button or inspect_is_on'
  'preflight-start => Stack::start_and_finish, wait_for_start_on or press_start, or support::PREFLIGHT_START to read it'
  'review-open => Stack::open_review or wait_for_review_reporting'
  'kind-tab(-[A-Z][a-z]*)? => Stack::open_queue_tab, show_view or wait_view'
  'kind-switch => Stack::show_view, wait_view or view_is_on, or support::VIEW_BUTTONS to look at the row'
  'view-(conventions|no-convention|not-assessed|rule-options|patterns) => Stack::show_view'
  'review-settings(-close)? => Stack::open_review_settings and close_review_settings'
  'cockpit-nav(-tab)? => Stack::open_screen, go_to_projects, wait_for_consoles or screen_name, or support::SCREEN_BUTTON'
  'nav-(projects|rules|back) => Stack::go_to_projects, go_to_menu or open_screen'
  'crumb-(projects|project|here) => Stack::go_to_projects, go_to_menu or screen_name'
  'top-bar(-[a-z]+)? => Stack::go_to_projects, go_to_menu or screen_name, or support::SCREEN_BAR'
  'project-menu(-entry)? => Stack::go_to_menu, open_screen or wait_for_consoles, or support::SCREEN_BUTTON'
  'menu-(inspection|rules|docs|settings|repository-workspace|governed-development|design-canvas|back-to-projects) => Stack::open_screen or go_to_projects'
  'data-(screen|overlay|view) => Stack::open_screen, open_inspection or show_view'
  'inspection-view-schedule-health => Stack::open_inspection(InspectionPlace::Schedule)'
  'shows: *\(".onboard-title", *"Inspection"\) => the one support::INSPECTION'
)

bad=0
for rule in "${rules[@]}"; do
  pattern="${rule%% => *}"
  instead="${rule#* => }"
  # grep exits 1 when nothing matches; only a status above 1 is an error.
  # -a: a byte that is not UTF-8 must not turn a file into a "binary" one whose lines are not shown.
  status=0
  hits="$(cd "$dir" && grep -arnE --include='*.rs' -e "(^|[^A-Za-z0-9_-])$pattern([^A-Za-z0-9_-]|\$)" .)" || status=$?
  if [ "$status" -gt 1 ]; then
    echo "check-clickthrough-nav-seam: grep failed (exit $status)" >&2
    exit "$status"
  fi
  hits="$(printf '%s\n' "$hits" | grep -av -e '^\./clickthrough/support\.rs:' -e '^$' || true)"
  if [ -n "$hits" ]; then
    bad=1
    printf '%s\n' "$hits" >&2
    echo "  use $instead" >&2
  fi
done

if [ "$bad" -ne 0 ]; then
  echo "check-clickthrough-nav-seam: the lines above reach a screen past the shared helpers (docs/UI_TESTING.md, \"Reaching the inspection\")" >&2
  exit 1
fi
echo "check-clickthrough-nav-seam: every click-through reaches the screens through support.rs"
