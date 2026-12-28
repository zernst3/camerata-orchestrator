Cloud review (rescan)
Head: 1f1925e4580b24d55e287572b258635157066ed0
VERDICT: CHANGES

**My must-fix is solved: evidence goes with every file that it names.** Four things around ways that are always wrong still have to change. I tried the four fixes together: after that, the sheet "Rules checked" was the same as after a full inspection in all 14 rescans of my seven examples. Fix 2 needs a bit more than I tried.

Read: `4c7fca88`, `2735def0`, `ba75f5a3` and what the merge `5528f288` changed by hand. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code, a scripted reviewer and the rule `ARCH-TYPED-PATH-PARAMS-1`. "Wrong" is a place with its way that is always wrong, "right" one with its default.

## Must fix

### 1. A wrong place is shown twice when a file is half mended (`onboard/one_way/wrong_ways.rs:63`)

The app does it the wrong way, so one row speaks for the whole app. A changed or new file that holds a wrong and a right place doesn't follow the wrong way on its own, so its wrong place comes with a row too. Nothing takes that row away.

| Three files with two wrong places each. One place in `src/c.ts` is mended | "Rules checked" |
|---|---|
| Before | Found 1 place |
| **After the rescan** | **Found 2 places** |
| Full inspection of the same code | Found 1 place |

So mending a place adds a problem. It stays in the next rescans.

**Fix:** after `one_row_for_the_app`, when a row for the app is there, drop the engine's place rows of that way. I dropped them from `rows.fresh`. Do it for the kept rows too: of 163 cases in my random runs (rules with a default, every place listed), 2 needed that.

### 2. A rescan after mending says "no clear majority" and the package is refused (`onboard/one_way.rs:314`)

| Four files with one wrong place each | Rescan | Full inspection |
|---|---|---|
| All four are mended | "the codebase is inconsistent with no clear majority". **Untrue:** all four do it right. The next rescan says "consistently follows" | "consistently follows" |
| Two are mended | "No convention has been adopted". **The package is refused** until somebody chooses between the rule's default and a way that is always wrong | The two wrong places, judged by the rule's default. The package goes out |

This isn't new. It is open point 4 of the design page, and I had it under "Later" in my first review. I hadn't seen then what it does here:

- A full inspection never says "no convention" of a rule that isn't a pure decision (`run/conventions.rs:195`).
- 380 of the 383 library rules that have such a wrong way are of that kind and have a default. So this is what happens when a client mends the problems and you rescan.

**Fix,** in two parts, before `has_no_standard`:

1. When every place is known and one way is left, take it: `counts::one_way_is_left(&mut all)`, as is done two steps above for a rule that already had no single way.
2. When the rule isn't a pure decision, its standard is the project's choice or else the rule's default, with the same source as in `conventions_from_answers`.

The test `a_way_that_lost_its_majority_becomes_no_single_way` expects the old behaviour in its second half and has to change. **Still missing in what I tried:** places in unchanged files with another accepted way depart from the default then, and a full inspection gives them rows. In my random runs 88 such places had none, so the rescan has to make them, as `a_row_for_each_place` does for a wrong way.

### 3. The row for the whole app stays after everything is mended or deleted (`onboard/one_way/wrong_ways.rs:59` and `onboard/one_way.rs:299`)

The row has no file when the reviewer named a line that isn't in the file. No change of a file takes it away then:

- `src/a.ts` has the only wrong place, and the line named is not in the file. The file is mended or deleted.
- **Every rescan after that:** "This codebase was judged to follow ... 1 of the 1 places checked", and "Found 1 place". Mended, the sheet even gives the right way beside it from the second rescan on.
- **Full inspection:** no problem.

This is rarer than the first two. **Fix:** drop the row (`drop_rows_for_the_app`) for each way that has no place any more, also in the early return at line 299, where every counted place is gone.

### 4. A wrong place in a test file is too severe (`onboard/one_way/wrong_ways.rs:207`)

A full inspection lowers such a place to low and marks it as test code. The rows that a rescan makes itself skip that step.

- Three files with wrong places, one of them `src/c.test.ts`. The app leaves the wrong way.
- **Rescan:** `src/c.test.ts` is medium and not marked as test code, also in the next rescan. **Full inspection:** low, and marked.

**Fix:** send the new rows, the held ones too, through `apply_severity_calibration_rules` and `apply_severity_ceiling_rules`, as `run.rs:1728` does. By reading: `make_wrong` at line 52 sets a kept row's severity again and needs the same.

## Your questions

### 1. Evidence

**Yes.** The author's test covers the five forms, for a deleted and a changed file, in the package and in the next rescan. It passes here. I tried 45 more forms that name a missing file or folder, and 34 go. The 11 that stay are rare, see Later 2. Ordinary code words such as `console.log`, `v1.2.3` or `application/json` don't take the evidence away.

### 2. Lost or shown twice

- **Lost: yes, in one case, which comes from the full inspection.** The app takes the wrong way, and the reviewer filed a problem about **another** way under the same rule. Then no row says that the app takes the wrong way, and its places have none either. See Later 1. In all other cases of my random runs with every place listed, each wrong place had a row or a problem that tells of it. With more places than the list holds, 26 wrong places of rules with a default had none where a full inspection has one: 20 for the same reason, since the rescan keeps the wrong way as the way of the app. The other six were gone with my fixes.
- **Twice: yes,** see must-fix 1. No place had two rows of its own.

### 3. Claims that nobody checked

Two are left: "no clear majority" (must-fix 2) and the row for the whole app (must-fix 3). Apart from the latter, the counts in the rows and on the sheet were right in my random runs wherever they were given as today's.

## Later

1. **A wrong place without a row, mostly in a full inspection too** (`conventions/wrong_ways.rs:170`). Any problem of the reviewer under the rule takes the row for the whole app away, also one about another way. In a rescan, rows that were there can go like that: files with the right way are deleted, the wrong way becomes the way of the app, and its places are not in the report any more. It is under "Later" only because it came with the other branch and isn't the rescan's own. I would do it soon: let only a problem that tells of this way take the row away (`tells_of`). Not tried.
2. **Evidence that still stays:** a path in curly quotes, `gone.ts->1.ts`, `src/gone.ts@4`, a folder, a path without an ending, and names without a line whose ending isn't known when no folder stands before them (`gone.cshtml`, `go.mod`, `Gemfile`). Curly quotes as separators in `named_files.rs:12` would solve two forms.
3. The row for the whole app stays without a file when a place is known by now. It could move there.

## How this was checked

- 140 tests of the ways, the evidence and "Rescan changes" pass on the head. The whole suite, the app's screens and anything a model would do were not run.
- With the fixes, 139 of them pass. The other one is the test named in must-fix 2.
- About 27,000 random rescans, a third for each kind of rule, compared with a full inspection of the same code: files changed, added and deleted, up to four rescans in a row, two wrong ways. In half of them every place was listed.
- Seven examples from the inspection to the package, 14 rescans, each compared with a full inspection.
