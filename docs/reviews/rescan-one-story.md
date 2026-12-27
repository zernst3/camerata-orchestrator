Cloud review (rescan tells one story)
Head: 220ac3322c3dc452828c1eeb27a5534431317b49
VERDICT: CHANGES

**No problem gets lost, doubled or renumbered by a rescan, and a full inspection is the same as before.** What still goes wrong is the sentence about the way the code follows, in six cases. All are small.

- Reviewed: the branch's own work, which is everything after `7cee07d5` (the merged `claude/accurate-findings`). The head has the same files as `b497955df`, which I ran.
- Paths are in `crates/server/src/` unless they start with another folder.
- Every example is a run of mine with made-up code and a scripted reviewer. A and B are two ways of one rule.

## Must fix

### 1. A commit that only deletes files: the row about the way is thrown away (`onboard.rs:4097`)

When no file has to be read again, `ways.join` gets `fresh: &mut Vec::new()`. Every row it makes goes into that list, and nobody reads the list.

| Input | Rescan | Full inspection |
|---|---|---|
| Six files follow A. The file that was the example is deleted | No row. The package says "Nothing to report, not counted as clean" and "the inspection of commit X did not count the rule as clean". It did: it said "consistently follows A" | "consistently follows A", 5 of 5 |
| Six follow A and one does it as B. The file with B is deleted | The same | "consistently follows A" |
| Four A and two B. Three files with A are deleted | The two rows say "The code has no single way for this." The row "No convention" is missing. The package is refused, because the rule "is split between options and has no decision" | "mostly follows B" |

With one unrelated changed file in the same commit the third row has its "No convention" row.

**Fix:** pass a named list, give its rows the "semantic" mark the other branch gives (`PRODUCED_TIER_CAPTURE`) and add them to `ai_for_repo` before `earlier.keep`. I tried it: the first two then say "consistently follows A", and the third has its row.

### 2. "Zero violations" stays beside a new problem of the same rule (`onboard/one_way.rs:162` and `194`)

This happens when the earlier inspection saved no counts: every older one, and every one of the Engine finder.

- **Input:** the older inspection says "The codebase consistently follows A". A changed file now has a problem of that rule, and the reviewer names no way.
- **Result:** both rows stay: "The codebase consistently follows A for ... Zero violations were observed in this inspection." and the new problem at `src/changed.ts:1`. The package says "Found 1 place" for the same rule.
- The page's own choice 3 forbids it ("No "consistently" or "zero violations" beside a row of the same rule"). With counts it is right.

**Fix, two lines:** at 162 take the rules from the kept rows too (`rows.earlier().chain(rows.fresh.iter())`). At 194, before `return None`: `if rows.show_a_place_of(rule) { rows.drop_ways(rule, |f| !is_no_single_way(f)); }`. Tried, it works.

### 3. The second rescan of an older inspection speaks for the whole repository (`onboard/one_way.rs:193`)

- **Input:** an older inspection without counts and without a row about the way. The first rescan reads two places of A and one of B. It says, rightly: "Most of the code **read again** follows A." The second rescan reads six places of B.
- **Result:** "This place uses B. Most of the **code** follows A." for all six. What is known is two A and seven B.
- With two more places of A in the second rescan it is the same: one row says "the code read again" and the next one "the code".

`from_rows` takes A from the departure row of the first rescan. That row was only about the files read then.

**Fix:** a way that comes from a row which says "read again" is not the way of the repository. Leave such rows out in `from_rows`, so that `first_seen` handles the rule and adds "read again" to the new rows. Not tried.

### 4. Counts that may be too high are stated as facts (`onboard/one_way/counts.rs:23`)

The record keeps at most ten places of each way. A place beyond the ten stays counted when its file changes. The design page knows this, but the report doesn't say it.

| Input | Rescan | Full inspection |
|---|---|---|
| 20 files follow A, ten of them listed. The ten others change to B | "Most of the code follows A", 20 to 10, "30 places checked" in a repository with 20. Ten departures, and the package goes out | 10 to 10: no single way, and the package waits for a decision |
| 40 A and 13 B. All 13 are mended, in two rescans | "3 more places follow B", and the package says "Found 1 place" | "consistently follows A", 53 of 53, no problem |

The first row matters more: the report picks a way that the code no longer has.

**Fix:** when a file changed and the record has more places than it lists, say whose number it is: "Most of the code followed A in the earlier inspection" and "3 more places followed B in the earlier inspection. This rescan did not look for them." Give no "n of m" there. Taking off everything that isn't listed would be wrong the other way: it would call many repositories split.

### 5. "No single way" keeps old counts, and stays when no place is left (`onboard/one_way.rs:202` and `223`)

| Input | Rescan | Full inspection |
|---|---|---|
| Two A and two B, all four listed. Both files with B are mended | "A (2 sites) / B (2 sites)" and "the codebase is inconsistent". The record beside it says 4 to 0 | "consistently follows A" |
| The same, and all four files are deleted | The same row stays: 2 sites and 2 sites in no file | Clean |

The page says that "no single way" stays until a full inspection. That is a careful choice where places are not listed. Here every place is known, so the row states something the program knows to be untrue.

**Fix:** at 202 drop the row before returning: `rows.drop_ways(rule, |_| true);`. Tried, it works. At 223 drop it too when every counted place is listed and one way is left. Where it stays, add "Counted in the inspection of commit X" to the text. Don't change the snippet with the counts, because it is part of the key a decision hangs on.

### 6. A kept row can be lower than in the inspection it comes from (`ai_audit/carried_severity.rs:214`)

- **Input:** two problems on one line, both held for a decision. `ARCH-STRICT-LAYERING-1` was lowered from medium to low by its wording ("likely intentional, confirm"). `ARCH-REPO-PER-AGGREGATE-1` is high. They are joined, and the row becomes high: "a row collapsed into this one at the same place was rated higher".
- **Result:** the inspection says **high**, the kept row says **low**. Only the lowering by words is done again, not the raise by the other row, which isn't there any more.
- It needs two rules of one group on one line. Rows of one rule keep the higher value.

**Fix:** in `settled`, return `None` when the last kept note ends with "rated higher", no wording note was taken back and the new severity is lower. Tried, it works.

I tried fixes 1, 2, 5 (line 202) and 6 together in a copy. The 404 unit tests of the touched areas and the 19 tests of the whole way (`rescan_one_story`, `rescan_judgment`) pass.

## Your seven questions

### 1. Can a problem get lost, show up twice or change its number or its decision?

**No.** I tried files that were changed, moved, deleted, renamed and renamed back, and two rescans in a row. Every problem was there once, with its number and its decision. Only the rows about the way go wrong, see must-fixes 1 to 5.

### 2. Is a kept row's severity ever lower than in a full inspection?

**Yes, in one case:** must-fix 6. It is rare. I found no other.

### 3. Does the report say something about the whole repository that is only known for a part?

**Yes, in three cases:** must-fixes 2, 3 and 4. In must-fix 5 the sentence is about the whole repository and out of date.

### 4. Do older saved inspections open and rescan as before?

**They open and rescan, and no problem is lost.** Must-fixes 2 and 3 are the two untrue sentences that only they get.

### 5. Is a full inspection the same as before this work?

**Yes.** I ran the same made-up inspections on `7cee07d5` and here:

- what the reviewer is given, stores and returns: 24,353 lines, all the same
- whole inspections, with the Engine finder too: 4,227 lines, the same apart from times
- a client package: 5,070 lines. Only the new entry in the Glossary differs, and the hashes that follow from it

A limit: the first of the three never reached the call between the parts of a repository.

### 6. Does every point have a test that fails without its fix?

**The main points do, many details don't.** I broke the new code in 113 places, one at a time, on the head before the last merge (`5b9cd0cc`). The unit tests of the touched areas missed about 75. In `one_way.rs`, which its author hadn't tried that way, they notice the main steps: 22 of 38.

I then took 15 of the missed ones to the present head and ran the tests of the whole way too. Three were noticed. **These 12 weren't noticed by any of them:**

| Place | What was broken |
|---|---|
| `onboard/one_way.rs:331` | **The rows held for a decision are thrown away** |
| `onboard.rs:4658` | Which row took in which isn't saved. The next rescan then reads those files again |
| `onboard.rs:4567` | The counts aren't saved with the inspection |
| `onboard.rs:4093` | The join is skipped when no file is read again |
| `onboard.rs:4061` | The rows that name no file don't get today's severity |
| `onboard/one_way.rs:201` | "No single way" is made again although it was there |
| `onboard/one_way.rs:279` | "No single way" is dropped as well |
| `onboard/one_way.rs:328` | A row that only differs from the default of a choice is kept |
| `onboard/one_way/counts.rs:92` | Exactly two thirds counts as "no single way" |
| `onboard/one_way/counts.rs:58` | A way without a name stays among the ways |
| `client_source/rescan.rs:273` | What the check's row says hides a rule |
| `client_source/rescan.rs:286` | Counts that weren't carried on are used as if they were |

By reading, the code does these things, and must-fix 1 is about the fourth. **Write a test for the one in bold first:** it is the only one of the 12 that loses a place somebody has to decide on. I didn't try the other 60 or so against the slow tests.

### 7. Is each choice made for now the careful one?

1. **Below two thirds "no single way", never a new way:** careful. Keep it.
2. **The rows of the places stay under "no single way":** careful, because it shows more.
3. **Counted places that no row lists stay counted:** not careful. See must-fix 4.
4. **An Engine row takes today's severity only where the words don't matter:** careful.
5. **A kept problem that was capped is now rated as a fault:** careful, since in doubt it is higher. It can be higher than in a full inspection: high instead of medium. Saving what the reviewer said would solve it.
6. **Notes that the AI review set aside aren't carried on:** nothing a client reads as a problem is lost. The rescan should say in its notes that they are missing.
7. **The first rescan of an older inspection has no counts and may read files again:** careful. The sentences are must-fixes 2 and 3.

## Later

1. **After a rescan of a commit that only deletes files, the next rescan reads the whole repository again** and doesn't say why. It costs a full inspection. The code is older than this branch.
2. **A text the owner edited can become out of date.** An edited summary on the group of a "no single way" stays when the way changes, because `is_decided` looks only at decisions.
3. **The Engine finder can leave places out.** When only the changed files are split, that row is set aside, and its places are named nowhere but in "1 more place follows B".
4. **"Did not count the rule as clean" isn't always true.** The package says it of the earlier inspection also when that one said "consistently follows". Must-fix 1 removes the case I found.
5. **More decisions than a full inspection asks for.** A rescan can keep "no single way" where a full inspection says "mostly follows B". The page says so, and it is careful.

## How this was checked

- Run: the examples above, before and after the fixes I tried, 113 breaks on purpose and the three comparisons.
- Not run: the whole test suite, clippy and anything a model would do. The 31 tests that need an ordinary user I take from the author's own report.
- Nothing in the author's branch was changed.
