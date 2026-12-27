Cloud review (inspection after the fixes)
Head: 60224ba45f88bd75310571544b2b5583f9455ecb
VERDICT: CHANGES

**Both must-fixes are solved for every input I gave last time.** The new cases you asked for show three gaps where a problem still reads "Fixed" while a doubt is open. Each fix is a few lines. The join lost nothing, and with both switches off nothing changes.

Only what is new since `49132ecd` was read. Paths are in `crates/server/src/reinspection/after_fixes/`. Every example is a run of mine with made-up rows. "Settled" means that the owner set the problem to "Fixed" and confirmed it.

## Must fix

### 1. A second new problem at the same place isn't noticed (`statuses/verify.rs:506` to `512`)

A new problem of the same rule is kept as a reason with its file and line only. Two at one place are one reason, and another one at that place is the same reason. So the mark stays the same and the owner's "Fixed" stands.

| The owner settled a critical problem beside | Found again | Result |
|---|---|---|
| A medium new problem at `src/n.ts:1` | The same, and a **critical** one of the same rule on that line | "Fixed", still confirmed |
| A medium new problem at `src/n.ts:1` | A critical one there instead | The same |
| A medium new problem that names no file | The same, and a critical one that names no file | The same |
| A medium new problem for all of `src/n.ts` (no line) | The same, and a critical one for all of it | The same |

In all four the checks let the report through with "every critical and high problem in the original report is fixed". The new problem is listed below it, but the owner was never asked whether it is the old one.

**Fix:** keep the new problems themselves with the place, as `reported` does for the matched ones: a list on `PlaceStatus` of every new report of the rule that counts as a doubt, made with `new_problem`. The mark covers it, and the owner sees both. I tried it: all four wait for the owner.

### 2. "Still open" from the owner disappears when a doubt comes and goes (`review.rs:161`)

1. The owner settles a critical problem.
2. A second doubt comes. The owner reads the code again and says **"Still open"**.
3. The statuses are found again, and the second doubt is gone.

**Result:** "Fixed" and confirmed. Nothing waits, and the report says "every critical and high problem in the original report is fixed". The owner's last word was "Still open". A medium problem does the same.

The first correction and its confirmation fit the evidence again. The later one lapses, and `lapsed` is set, but `waits` asks only whether there is a confirmation, and the old one is still there. Question 10 of the design says that this can't happen.

**Fix, one line:** `problem.confirmed = None;` beside `problem.lapsed = true;`. Tried: the problem waits for the owner in both cases.

### 3. The reviewer's mark is lost when a tool's answer comes first (`statuses/verify.rs`, `old_code`)

- **Input:** a problem a tool found, with two answers. The tool ran again and says "gone". The reviewer says "gone" too, with `old_code_unchanged` empty or "yes".
- **Result:** with the reviewer's answer first it is "Not confirmed". With the tool's answer first it is "Fixed", and no doubt is shown. A medium one then goes out without anybody looking.

`answer` does take the mark over from the reviewer. `old_code` then throws it away, because the first answer is the tool's.

**Fix:** in `answer`, start a tool's answer with `Some(false)` before the marks are taken over, and let `old_code` return `answer.old_code_unchanged` for both kinds. Tried: both orders give the doubt, and a tool's answer alone still gives "Fixed".

This is the smallest of the three. Nothing calls it with two kinds of answers yet.

With the three fixes together the 321 tests of the reinspection pass.

## What you asked

### 1. The two must-fixes

**Every doubt is shown.** The copy at `src/a.ts:40` and the new problem at `src/n.ts:1` are both named now. So are two new problems in two files and the doubts of two places, each with file and line. The page prints three and says how many more there are.

| Case | Result |
|---|---|
| Another doubt comes instead of the settled one | Waits for the owner, a medium one too |
| A second doubt comes beside the settled one | The same |
| A second doubt of the same kind, on another line or a second copy | The same |
| A second doubt of the same kind at the same place | **"Fixed": must-fix 1** |
| The doubt goes and the settled evidence is back | "Fixed" again. Right, because it is exactly what the owner had read |
| The same, but the owner said "Still open" in between | **"Fixed": must-fix 2** |
| The program itself said "Fixed", the owner confirmed it, then a doubt comes | Waits for the owner |
| A doubt comes after the report was made | The next report is refused until the owner has decided. For the one already handed out see "Later" |

### 2. The join

**The promises of both halves hold,** apart from must-fix 3.

- **"Not looked at" never becomes "fixed".** A problem in a file nobody chose reads "The file was not read at the final commit", also when the reviewer said "gone" about it. The owner can't set it to "Fixed". A question without an answer reads "This place was not checked directly".
- **The monthly inspection gives no status at all.** `verify` refuses it: "This inspection reads changed code only. It does not check the fixes."
- **An empty `old_code_unchanged` is a doubt** the owner settles. An answer saved without the field reads as empty and not as "no".
- **A file that was only renamed** counts as read only when it was read.
- **Nothing got lost.** Apart from the three conflicts the join is what Git makes of the two branches. The conflicts keep both sides, and the guide has one row for each switch.

### 3. Both switches off

**Nothing changes** against `8a91e998`, the head of feat it was joined with:

- **The recorded output:** what a full inspection is given, stores and returns, in 145 runs. 257,905 lines, all the same apart from times.
- **The saved run and the packages:** 5,064 lines, the same apart from the build's commit and the hashes that follow from it. The new fields aren't written.
- **The routes:** the three routes are in the table of switched off parts, and its tests pass.

## Later

1. **A report that was handed out isn't remembered.** When a doubt comes afterwards, the app refuses the next report, but it can't say that the last one is out of date. Settle it before the first real delivery.
2. **The order of the new problems counts.** The same two in another order make the owner decide again. Safe, but needless: sort the reasons before the mark is made.
3. **`inspection_after_fixes` alone isn't enough.** `run_scoped` asks for `inspect_changed_code` for every caller, so an inspection after the fixes would be refused as switched off. Whoever connects the two needs to know.

## How this was checked

- Run: my earlier examples, 22 pairs of "settled, then found again", 17 cases for the join, the two comparisons and 892 tests of the touched areas. 889 pass. The other three are about files that can't be written and need an ordinary user, and they aren't part of this work.
- Not run: the whole test suite and anything a model would do. Nothing in the author's branch was changed.
