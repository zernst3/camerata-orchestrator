Cloud review (more accurate findings)
Head: 37870c550ee28abf254f0acf1e2205712c6f712e
VERDICT: APPROVE

Third look, only at the commits since 7cee07d59. No must-fix is left. The must-fix of the second look is
fixed. One path that was there before the branch still puts a problem into the engine's own row; it is
number 1 under "Later", because the branch makes it rarer and no severity changes.

## 1. The must-fix of the second look

My input: fault A at lines 5 and 6, critical or high, under its own label or the rule's label; problem B
at line 6, cited to the choice rule and to `SEC-TWO-1`; the place at line 6 follows or departs; an
observed standard or a mix; with and without a chosen way. The rows go through the same last merge as in
an inspection, with the bookkeeping held aside and put back.

| Kind of rule | Inputs | 7cee07d59 | 37870c550 |
|---|---|---|---|
| `Decision` | 32 | medium without its title at an observed standard | all under the rule, own severity, own title |
| `DecisionWithFloor` | 32 | the same | the same as above |
| `DefaultWithExceptions` | 32 | medium without its title | medium, 16 with their title (see "Later" 1) |

Random reviews: 8,000 with 15,977 problems (15,993 in the last setting), run in five settings (one line; several lines; several lines
with the whole quote; the same and merged again; the same with lines listed under two ways). Each was
also taken through a reviewer's ruling for two ways.

| New head against | Lost | Lower | More rows for one problem | Higher |
|---|---|---|---|---|
| 7cee07d59, five settings | 0 | 0 | 0 | 1, 9, 14, 14, 3 |
| the base, five settings | 0 (see below) | 0 below both the base and the finder | 0 | 586, 693, 693, 693, 821 |

Against the base 1,788 to 1,806 problems have a row that had none. In two settings one problem that the
base showed is set aside: low, and the finder itself said that it is only another way. That is what the
branch wants. 414 to 432 problems are lower than on the base; none of them is below the severity
that the finder gave.

## 2. Can a "No convention" row or a way's row disappear that somebody needs?

No.

- The rows "No convention" and "follows" are the same in all 40,000 pairs of reviews, before and after a
  ruling: none gone, none new, no other text.
- An always wrong place that had a row at 7cee07d59 still has one, in every setting.
- Rows of the engine that are gone are of two sorts. The first says "uses A, most of the code follows A".
  The second (12 to 43 for each setting) made room for the problem itself, which now stands at that place
  with its title. No row went for another reason.

## 3. Can two different problems become one through the comparison of titles?

Only when their titles differ in nothing but a quoted sign, and line, rule and quote are the same. Of 23
pairs these still become one row:

- "Falls back to `{}` when the read fails" and "Falls back to `[]` when the read fails"
- "Splits the amount at ','" and "Splits the amount at '.'"
- "Accepts '(' in the path" and "Accepts ')' in the path", the same with `?` and `!`
- "Returns total - discount as the price" and "Returns total discount as the price"
- "Compares the id with ''" and "Compares the id with ' '"

The row that is left has the higher severity, but the text of the second problem is gone. The base makes
one row of all 23 pairs, so nothing got worse. Real finder titles that differ only so are hard to imagine.
Kept apart as they should be: `==` and `!=`, `!isOwner` and `isOwner`, `<=` and `<`, `-1` and `1`, `.env`
and `env`, `a.b` and `ab`, and titles that differ in one word after a dash or a colon.

## Later

1. **A problem without the mark of a named fault still goes into the engine's row, and a ruling then
   removes it.** Place: `is_note_beside_a_named_fault` in `finding_merge.rs` and `with_note` in
   `check_and_reviewer.rs` ask only for named faults. Input: the rule says nothing about faults; A at
   lines 4 to 5, high, label `SEC-TWO-1`, cited to the choice rule only; B at line 5, cited to both; line
   5 stands in no list. A ships as "This place does not follow ..." at line 5, medium, with its
   explanation but without its title. When a reviewer then sets a standard, `resolve` removes the
   engine's rows, and A with it. The base and 7cee07d59 do the same with this input. How many of the
   15,977 problems stand in an engine row (several lines, merged again): 125 on the base, 52 at
   7cee07d59, 17 now. Their severity is medium at most on all three heads, because they are
   deviations. One of the 17 (and one of 11 with lines listed twice) had its own row at 7cee07d59: a
   named fault at the same line used to take the note first. Four of the 17 had one on the base. The same
   holds for `DefaultWithExceptions` when the place departs (16 of my 32 inputs, all 32 on the base).
   Simplest fix: the engine's row is never one with any row of the finder that has a number of its own.
2. Titles: leave a word alone when nothing but signs is in it, before the quote marks are taken off. Then
   the pairs above stay two rows. A full stop in Chinese or Japanese (`。`) still makes two rows of one
   problem; that is only noise.
3. Two of the fifteen new conditions have no test that fails without them: `with_note.insert` after a join
   and `FINDER_NAMED_FAULT_CAPTURE` being carried onto a check's row (`carry_words`). Switched off, they
   also change nothing in 8,000 random reviews. The first can't matter, because `with_reviewer` already
   stops a second reviewer's row there.

## Tests

- 13 of the 15 new conditions, switched off one at a time, make a test of the repository fail (see "Later"
  3 for the other two).
- `camerata-server`, unit tests: 10,412 pass, 6 are ignored, 4 fail. The same four fail in this container
  on every head, the base included (sandbox, links and home directory of the container).
- `camerata`, unit tests: 561 pass.
- All 182 integration programs of the two crates pass.
- `cargo fmt --check` and `cargo clippy -p camerata-server --all-targets -- -D warnings` are clean.
