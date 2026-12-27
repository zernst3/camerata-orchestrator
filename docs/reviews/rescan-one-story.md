Cloud review (rescan tells one story)
Head: b497955df330b2c05c6a8820c1aeca5edfe22651
VERDICT: CHANGES

**No problem gets lost, doubled or renumbered by a rescan, and a full inspection is the same as before.** What still goes wrong is the sentence about the way the code follows, in six cases. All are small.

- Reviewed: the branch's own work, which is everything after `7cee07d5` (the merged `claude/accurate-findings`).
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

I tried fixes 1, 2, 5 (line 202) and 6 together in a copy. The 404 unit tests of the touched areas pass.

