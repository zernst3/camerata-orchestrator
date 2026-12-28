#!/usr/bin/env bash
# Tests scripts/check-clickthrough-nav-seam.sh (#1509): this repository's click-throughs pass, a
# planted direct use of each guarded selector fails and names its line and the helper to use, and
# a folder with nothing to check is never a pass.
#
#   scripts/test-check-clickthrough-nav-seam.sh
#
# Kept to bash 3.2 (macOS).
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
CHECK="$HERE/check-clickthrough-nav-seam.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}

# This repository's own tests.
out="$(bash "$CHECK" 2>&1)" || fail "the repository's click-throughs do not pass: $out"

# A tests folder where only support.rs names the selectors.
mkdir -p "$T/clickthrough/deep"
support="$T/clickthrough/support.rs"
planted="$T/clickthrough/deep/planted.rs"
: > "$support"

# plant <line> <helper named in the failure>: the line passes in support.rs and fails elsewhere.
plant() {
  printf '%s\n' "$1" >> "$support"
  rm -f "$planted"
  out="$(bash "$CHECK" "$T" 2>&1)" || fail "support.rs may not hold: $1 ($out)"
  printf '// a test\n%s\n' "$1" > "$planted"
  if out="$(bash "$CHECK" "$T" 2>&1)"; then
    fail "a planted direct use passed: $1"
    return
  fi
  case "$out" in
    *"./clickthrough/deep/planted.rs:2:"*) ;;
    *) fail "the failure does not name the planted line of: $1 ($out)" ;;
  esac
  case "$out" in
    *"$2"*) ;;
    *) fail "the failure does not name $2 for: $1 ($out)" ;;
  esac
}
plant "stack.click(\"[data-tour='repo-add']\", \"\");" propose_rules
plant 'stack.click(".onboard-cta", "Propose rules");' propose_rules
plant "stack.click(\"[data-tour='run-inspection']\", \"Inspect\");" press_inspect
plant 'stack.click("[data-tour=\"run-inspection\"]", "Inspect");' press_inspect
plant 'stack.click("#preflight-start", "Start inspection");' start_and_finish
plant "stack.js(\"document.querySelector('#preflight-start:not([disabled])')\");" wait_for_start_on
plant 'stack.click("#review-open", "Review");' open_review
plant "stack.js(\"document.getElementById('review-open').click()\");" open_review
plant 'stack.click(".kind-tab", "Queue");' open_queue_tab
plant "stack.click(\"[data-control='inspection-view-schedule-health']\", \"\");" InspectionPlace::Schedule
plant "stack.wait_text(\".kind-switch [data-kind='Queue']\", \"\");" wait_view
plant "stack.click(\"[data-control='kind-tab-Conventions']\", \"\");" show_view
plant 'stack.click("#view-no-convention", "");' show_view
plant "stack.click(\"[data-control='review-settings']\", \"\");" open_review_settings
plant "stack.click(\"[data-control='review-settings-close']\", \"Close\");" close_review_settings
plant 'stack.click(".cockpit-nav-tab.back", "Projects");' go_to_projects
plant 'assert_eq!(stack.text(".cockpit-nav-tab.on").trim(), "Rules");' screen_name
plant 'stack.wait_reads("no nav", "T.count(.cockpit-nav)", 0);' support::SCREEN_BUTTON
plant "stack.click(\"[data-control='nav-projects']\", \"\");" go_to_projects
plant "stack.click(\"[data-control='nav-back']\", \"\");" go_to_menu
plant "stack.click(\"[data-control='crumb-project']\", \"\");" go_to_menu
plant 'stack.wait_text(".top-bar-here", "Rules");' screen_name
plant 'stack.click(".project-menu-entry", "Rules");' open_screen
plant 'stack.click("#menu-rules", "");' open_screen
plant "stack.wait_text(\"[data-screen='project-menu']\", \"\");" open_screen
plant "stack.wait_text(\"[data-overlay='run-status']\", \"\");" open_inspection
plant "stack.wait_text(\"[data-view='patterns']\", \"\");" show_view
plant '    shows: (".onboard-title", "Inspection"),' support::INSPECTION

# A longer name that only holds a guarded one is another element, and another screen of the
# Inspection tab (a paused project's) is not a copy of the Inspection screen.
printf 'stack.click(".kind-tabs, #review-opened, .my-onboard-cta, .review-settings-bad, .cockpit-nav-toggle", "");\n    tab: "Inspection",\n' > "$planted"
out="$(bash "$CHECK" "$T" 2>&1)" || fail "a longer name was taken for a guarded one: $out"

# A file that is not valid UTF-8 (a byte of another encoding on the very line) hides nothing: its
# line is still named.
printf '// a test\nstack.click("#review-open", "Review"); // caf\351\n' > "$planted"
if out="$(bash "$CHECK" "$T" 2>&1)"; then
  fail "a planted direct use in a file that is not UTF-8 passed"
fi
case "$out" in
  *"./clickthrough/deep/planted.rs:2:"*) ;;
  *) fail "the planted line of a file that is not UTF-8 is not named: $out" ;;
esac
rm -f "$planted"

# Very many files, some with a space or another script in the name: each planted one is named, and
# none of the clean ones.
i=0
while [ "$i" -lt 300 ]; do
  printf '// a test\nstack.click(".kind-tab", "Queue");\n' > "$T/clickthrough/deep/bad $i \303\251.rs"
  printf 'stack.open_queue_tab();\n' > "$T/clickthrough/deep/clean_$i.rs"
  i=$((i + 1))
done
if out="$(bash "$CHECK" "$T" 2>&1)"; then
  fail "300 planted files passed"
fi
[ "$(printf '%s\n' "$out" | grep -c 'bad [0-9]*.*\.rs:2:')" -eq 300 ] || fail "not every planted file is named"
case "$out" in
  *clean_*) fail "a clean file is named" ;;
esac
rm -rf "$T/clickthrough/deep"
bash "$CHECK" "$T" > /dev/null 2>&1 || fail "the folder does not pass once the planted files are gone"

# Nothing to check is a failure, not a pass.
mkdir "$T/empty"
bash "$CHECK" "$T/empty" > /dev/null 2>&1 && fail "a folder with no support.rs passed"

if [ "$failures" -ne 0 ]; then
  echo "test-check-clickthrough-nav-seam: $failures failed" >&2
  exit 1
fi
echo "test-check-clickthrough-nav-seam: ok"
