Cloud review (Rescan units)
Head: ee09ac37c364eab29fb98d09e013c033a9d54ecf
VERDICT: APPROVE

**The three points of round 1 are closed. No unit says "gone" any more about a fault that is still there where an earlier state
said "still open" or "moved".**

Read: `6d80f4a00` and the marker, which are the whole difference to `17562e316e001505a4892e91421ea5a6451ae561`.

Paths are in `crates/server/src`. The examples are short and made-up code. No model was run.

## The points of round 1

- **1, "gone" where it said "moved":** closed. A row whose method is shown in only one of the two inspections can still be the same call.
  It no longer counts as the place of another call.
- **2, the second condition in `is_left`:** it stays, and the author is right: my combinations had no new call beside an unchanged
  one. Without the condition a repaired finding would read "moved". There is a test now, and it fails when I switch the condition off.
- **3, the round bracket in `is_in_a_pattern`:** it stays with a test. `const { late = { due } } = order` isn't a reading of `due`
  any more, which is right.

## Must fix

None.

## Later

1. **"Still open" after a real repair, when only the method comes into view.** Two calls of `/late`, neither with a method that the code shows. One
   commit mends the first in full. The second stays on its line, `get(b)`, but its row says `GET /late` now. The unit of the
   first says "moved" to the file of the second. Round 1 said "gone", which was right. Point 15 names this case, and it is the careful side. A row
   with the same file and the same line of code as an earlier one could count as that one, whatever the method says
   (`is_of_another` in `remediation.rs`).

## For the owner

Nothing new.

## How this was checked

- All combinations of one and two calls that can be made from three names, as in round 1, and now in all 16 ways to show the method or not, for
  each call before and after the commit. Three states side by side: `51b70cae7`, `17562e316` and this one. Where the fault is still there,
  this state never says "gone" unless both earlier ones did. The examples of those that I looked at are the case that point 15
  names: the first call takes the place of the second.
- I switched off four conditions. All four were noticed.
- Tests that pass at the head: 161 with "rescan" in the name and 145 with "earlier" or "retest".
- **GitHub:** format, clippy, the check for personal paths and the list of ignored tests are green. The tests of the changed crates
  were still running.
- **The run of `17562e316` on GitHub failed after my first review, with two tests. Neither comes from this piece.** One is
  `the_report_and_the_prompts_are_those_of_the_old_order`, the unstable one that the marker names. It failed on two other branches today too. The other is
  `a_saved_and_reloaded_report_exports_the_package_the_report_in_memory_exports` (`crates/cli/tests/inspect_export_equivalence.rs:473`).
  It makes two PDFs and compares the bytes, and the minute changed in between: it ended at 17:37:02 after 2.9 seconds. `6f9a38b78` repaired
  two tests with the same fault, and this one needs it too. It can fail on any branch.
- Not run: a real model, the desktop app and the whole test suite.
