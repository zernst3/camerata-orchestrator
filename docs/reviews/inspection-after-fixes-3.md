Cloud review (inspection after the fixes, third look)
Head: 49132ecd00204be93ef3eb33a638fee39c97c699
VERDICT: CHANGES

**My seven must-fixes are solved, and the merge lost nothing.** Two points are left, both about your decision on doubts: only the first doubt is shown, and an earlier "Fixed" by the owner can outlive a doubt that came later.

Paths are in `crates/server/src/reinspection/after_fixes/`. Every example is a run of mine with made-up rows. Only the changes since `47f5f1fd` were read.

## Must fix

### 1. Only the first doubt is shown (`statuses/verify.rs`, `doubt` and `moved_unreported`)

You decided that every place that gives a doubt is shown. The code stops at the first one it finds.

| Input | What the owner reads | What is left out |
|---|---|---|
| The old line is at `src/a.ts:40` now, and the inspection reports a new **critical** problem of the same rule at `src/n.ts:1` | "The same code is in src/a.ts:40." | That the new critical problem can be the old one |
| Two new medium problems of the same rule, in `src/m.ts` and `src/n.ts` | "The inspection reported a new problem of the same rule in src/m.ts." | `src/n.ts` and both lines. The report only says "2 new medium and low problems" |
| One problem with two places, and a doubt at each | On the page: "The same code is in src/a.ts:40." | The second place. The route's answer does have it |

In the first case the owner looks at line 40, sees a harmless copy and says "Fixed". The report then says "every critical and high problem in the original report is fixed". Nothing told the owner about `src/n.ts` as a doubt.

**Fix:** let `PlaceOutcome::NotConfirmed` hold a list of reasons, and let `moved_unreported` give all of them: each copy of the code, each moved line and each new report of the rule, with path **and line**. `ProblemStatus::why` (`statuses.rs:351`) then gives all of them for all places. When the page has no room, it can print the first three and "and 2 more". It changes what is saved in `after_fixes`, so it is cheapest now, while nothing is saved yet.

### 2. "Fixed" stays after a new doubt came (`review.rs`, `Reviewed::of`)

A correction holds as long as the evidence may still be called fixed. It isn't tied to the doubt the owner settled.

- **Example 1:** the owner sets a **medium** problem to "Fixed", after reading the copy at `src/a.ts:40`. The statuses are found again. The copy is gone, and the doubt is now a new critical problem of the same rule in `src/n.ts`. **Result:** "Fixed", in the counts and in the report. A medium or low status needs no confirmation, so nobody is asked.
- **Example 2:** a **critical** problem, set to "Fixed" and confirmed. The statuses are found again, with the same copy and the new report beside it. **Result:** still confirmed. The mark (`mark`) holds only the first reason, so it didn't change. The report goes out with "every critical and high problem in the original report is fixed".

A critical problem whose first reason changes does wait for a new confirmation. That part works.

**Fix:** give `Action::Correct` the mark the owner was shown, as `Confirm` has it, and skip a correction whose mark isn't the one of today's evidence. With point 1 the mark then holds every doubt, which solves example 2.

Nothing in the product finds statuses again yet. The code plans for it: "Evidence that changed since then may no longer carry it."

## My seven must-fixes

I ran every example of my second look again.

| Example | Now |
|---|---|
| 1. The lockfile was removed and the direct check still finds the advisory | "Not confirmed": "The file was removed, but the direct check says that the problem is still there." It can't be set to "Fixed" |
| 2. Two problems of one rule, and the inspection reports only one again | Both "Not confirmed", each with its own reason |
| 3. Only a comment nearby changed | "Not confirmed": "The code at this place did not change, but the direct check says that the problem is gone." |
| 4. The code moved to a new file under another name | "Not confirmed": "The inspection reported a new problem of the same rule in src/n.ts." |
| 5. A short line, `eval(input)`, moved down in its file | "Not confirmed": "The same code is in src/a.ts:40." |
| 6. The second rule of a row was switched off | "Not confirmed", and the rule is named |
| 7. Dependency advisories | Counted apart, as in the package. The claim names them, and the sentence "every critical and high problem" is gone while one is open |

Each of the seven has a test that fails without its fix. I broke the new code in 20 places, and the tests noticed 19. The one they missed is under "Later".

## The first two points of my "Later"

- **1. One line of three moved, or a formatter split the line:** both are found: "One line of this code is in src/a.ts:73 now." and "The same code is in src/a.ts:71."
- **2. Rows held against the package:** a package whose number of advisories differs from its rows is refused, and the text says which number it is.

## Your decision on doubts

**While the first doubt is open, nothing reads "Fixed".** It isn't in the counts, the claim, the page or the list of what remains. Only the owner can settle it. The gaps are the two must-fixes above: the doubts after the first aren't shown, and "Fixed" stays when a new one comes.

## The merge

**Nothing got lost.** No conflict in the code had to be solved by hand, and nothing of feat is changed beside this branch's own work.

**The same with the switch off.** I ran one test file here and on `8a91e998`, the merged head of feat:

- What a full inspection is given, stores and returns, in 145 runs: 257,905 lines, all the same apart from times.
- A client package, an internal one and the saved inspection: 5,064 lines, the same apart from the build's commit and the hashes that follow from it.

## Later

1. **A new problem of the same rule without a file gives no doubt.** The original problem reads "Fixed" and the new one is listed below it. The report does show it, so nothing is hidden, but the owner isn't asked.
2. **A doubt the owner can't settle:** the file was removed and the same code is in another file (`The same code is in src/n.ts:1.`). "Fixed" is refused there, even after the owner has read `src/n.ts` and found it harmless. With a new report of the rule instead of the same code it is allowed. Safe, but it doesn't follow your decision.
3. **A formatter that changes the quote signs** (`'` to `"`) hides code that moved: the problem reads "Fixed" when the direct check says "gone". The same goes for renamed variables. A critical or high one still needs the owner's confirmation.
4. **A test is missing** for a quote with a secret in it: the direct check's quote is masked before it is compared (`statuses/verify.rs`, `quotes_the_old_code`), and no test notices when it isn't.

## Joining it with `claude/inspect-changed-code`

The answer is in `inspect-changed-code-3.md`. In one line: keep both sides, but don't merge `changed_files` (counts a renamed file) with `changed_paths` (doesn't), keep one row per switch in the guide and read an empty `old_code_unchanged` as a doubt, never as "no".

## How this was checked

- Run: the seven examples, the cases with doubts named above, 20 breaks on purpose and the two comparisons. I also joined both branches in a copy and ran the tests of both areas: 459 of 460 pass, and the last one needs an ordinary user.
- Not run: the whole test suite and anything a model would do. Nothing in the author's branch was changed.
