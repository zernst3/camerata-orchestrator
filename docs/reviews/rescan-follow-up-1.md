Cloud review (Rescan follow-up)
Head: 51b70cae725752e0ad9e4fc91e4050f7077ca564
VERDICT: APPROVE

**The first two "Later" points of the last review are closed: a unit no longer says "gone" after half a repair or when the
second finding of its line is the one that is left. I found no case where a unit that said "still open" before says "gone"
now. The questions and findings of the report itself don't change. What is left under "Later" is about the unit's word
only, while the report still shows the row.**

Read: `4220f6683` and `76eff4767` in full, the design page's section on "the same" and its points 15, 18 and 19. The two
merges have exactly the content that git makes of their parents by itself. What came in with them has its own reviews.

Paths are in `crates/server/src`. The examples are made-up code with a scripted reviewer. No model was run.

## What I looked at

**1. Does a problem disappear from a rescan that a full inspection would still find?** No. The change touches only what a
unit says (`remediation.rs`, `found_anew`). All 73 stories of the earlier reviews end line by line as before, reports,
keys and units. Of the 20 newer ones three end in another way, each as it should:

| Story | Before | Now |
|---|---|---|
| Two findings on one line, the second is left | "gone" | "still open" |
| One finding with two names, one is mended | "gone" | "still open" |
| The server's address goes to another file and the call is written anew | "gone" | "still open" |

**2. Many small cases.** I let a test go through all combinations of one and two calls and a thirteenth of those with three:
names mended or not, the line kept or written anew, the call kept in its file or moved. Each ran with the old and the new
way to find a row and against what is really left.

- No case went from "still open" to "gone".
- Half a repair with one call is always "still open" now.
- Two kinds of wrong words are left, see "Later" 1 and 2.

**3. The words that are read out of a row** (`app_server/earlier.rs`, `differs_in`). I made rows of all four kinds with the
function that writes them, with one and two names, another spelling, a name at another level and a page that reads the name.
The kind and the names came out right each time. A row about what is sent was never taken for one about what is read.

**4. The tests.** I switched off ten conditions one at a time. Nine were noticed. The tenth is "Later" 3.

**5. The design page.** What point 15 says about "gone" and "still open" is true. The two "Later" cases below aren't in it yet.

## Must fix

None.

## Later

1. **A unit can still say "gone" after half a repair when a second call is mended in the same commit**
   (`remediation.rs`, `says_what_another_said`). One call reads `due` and `total`, another one reads only `due`. One commit
   mends `total` in the first, writes its line anew and mends the second in full. What is left of the first has exactly the
   words that the second had, so it counts as the second one's. It said "gone" before too, and the report has the row. The
   unit of the second call says "still open" in its place. One sentence in point 15 is enough.
2. **"Still open, moved" because of a call that nobody touched.** A unit is about `due`. Another file has a call that reads
   `due` and `total`. One commit mends the first call in full and gives `total` on the second one. The second call now has
   the words of the first, so the unit says "moved" to that file, although the line there is still the same. That is
   the careful side and older than this change. With two findings on one line it happens more often now. Point 15 names three
   ways to a wrong "still open", and this is a fourth. A small repair that I didn't try: a row on the same line of code in the
   same file as an earlier row that it can be left of belongs to that one.
3. **No test holds the rows about an address or a method.** They have no names, so `has_one_of` takes them when both lists are empty.
   Without that condition no test fails. One case is enough: the closest address in the text changes and the call is
   written anew.
4. **A missing address whose method the code doesn't show** is never known as what is left, because `called_by` needs a method.
   When the closest address in the text changes and the line is written anew, the unit says "gone". Comparing the
   whole text between the two marks behind "The app calls" would do.

## For the owner

Nothing.

## How this was checked

- The 93 stories of the earlier reviews, each compared with its result on `692d5ba3b`.
- All combinations from point 2, with the old way kept beside the new one in the same test program.
- Tests that pass at the head: 160 with "rescan" in the name, 124 for the earlier rows of an app and its server and 29 in
  `remediation.rs`. These counts hold a few probes of mine and overlap.
- On GitHub format, clippy, the check for personal paths and the list of ignored tests are green. The tests of the changed crates
  are red with one failure in 25,111, see the next section.
- Not run: a real model, the desktop app and the whole test suite.

## The red check on GitHub

`the_switch_decides_whether_rows_are_kept_and_changes_no_file_of_the_package`
(`tests/delivered_rows_export.rs:50`) failed with "...pdf changed with the switch". **It has nothing to do with this piece.** The
test makes the package twice and compares the PDF byte for byte. The PDF says when it was made, to the minute
(`report_export/classification.rs:11`). On GitHub the test ended at 15:12:01 after five seconds, so the minute changed between
the two. Here it passed six times out of six. It came in with `465bfcb3a` and will fail again now and then on every branch that has it. The
repair belongs into the test: hold the clock, or make both packages again when the minute has changed.
