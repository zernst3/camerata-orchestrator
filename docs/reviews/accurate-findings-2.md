Cloud review (more accurate findings)
Head: 7cee07d5963b1a27dd215567b232512a014d94a9
VERDICT: CHANGES

Second look: only what changed since 68d621a63. Compared with `b25f94f3a` ("the base"). Every number
comes from throwaway tests that ran on the head and on the base; none of that code is pushed. Paths
are under `crates/server/src/`.

## Must-fix

One is left. It is small, and it is not one of the six points: it is a new way into an old join.

### 1. A named fault that covers the line of a second problem falls to medium and loses its title

Input: a `decision` rule with an observed standard (`services` at lines 1, 2, 4, 5 and 6, `components`
at line 3) whose text names a fault, and two problems next to each other:

| problem | lines | severity | cited to |
| --- | --- | --- | --- |
| A | 5 to 6 | high | the choice rule |
| B | 6 | medium | the choice rule and `SEC-TWO-1` |

- Base: A is a row of its own, high, a defect, with its own title.
- Head: A is gone as a row. The report has one row under the choice rule at line 6: medium, a deviation, titled
  `This place uses "services". Most of the code follows "services".` The explanation of A stands behind
  that sentence, its title is nowhere. B is right.

What happens:

1. B is keyed to `SEC-TWO-1`, so `departure_rows` writes an engine row for the choice rule at the
   place of B (`departure_row_at_finder`, `conventions.rs:293`). It does so although line 6 uses the
   standard, hence the sentence that contradicts itself. That is older than the branch.
2. A now stays under the choice rule, as it should (`mark_named_faults`). On the base it had an `AI-`
   id of its own.
3. `join_checks_and_reviewers` (`review_tree/check_and_reviewer.rs`) takes the engine row for the row
   of a check, because it has the same rule and stands on a line that A covers. The engine row
   survives, and as a deviation it stops at medium.

Three of 15,977 random problems fall this way from high to medium (cases 1833, 2370 and 5725), and eight in
the run where fewer problems cover several lines lose their title. The random files have six lines, so
the share says little; with the input above it happens every time.

Either of these is enough: write no engine row at the place of a finder row when that place uses the
standard, or leave the engine's own departure rows (`CONVENTION_PLACE_CAPTURE`) out of that join when the
other row is a named fault. The second also covers a place that really departs. Please add the input
above as a test.

## The questions

### 1. The six points

All of my own inputs of the first review, and the variants, now give the right result.

| point | input | now |
| --- | --- | --- |
| 1 | two faults on one line, same quote, own label or the rule's label | two rows, each with its own text and severity |
| 2 | cited to the choice rule and to the rule it breaks | stays with the rule it breaks |
| 3 | named fault at a place of another accepted way | defect, critical and high stay |
| 4 | quotes that join two routes, two calls, two tuples, two arrays, two verbs, two definitions, or leave out a `!`, `not`, `!=`, `else` | held |
| 5 | always-wrong place inside a wider row of another rule | has a row of its own |
| 6 | the untested guards of the first review | see "Tests" |

### 2. One fault, two rows

Yes, that happens now. The same problem told twice (by one part, or by a part and the joints), at one
line, with the same quote:

| second title | base | head |
| --- | --- | --- |
| the same words | 1 row | 1 row |
| one full stop more | 1 row | 2 rows |
| quotes or blanks different | 1 row | 2 rows |
| other words | 1 row | 2 rows |

It is so for a choice rule and for a plain rule. This is noise and not loss, so it is no must-fix. A
person still sees both rows side by side. The first two kinds are easy to avoid: compare the titles
without punctuation, quotes, blanks and case. For other words the program can't know, and two rows
are the safe side.

### 3. Rated too low, or a style rated too high

143 choice rules of the library have two accepted ways or more. With each I asked for one plain
difference in style, at four severities, with and without the finder's `only_another_way` (1,144 cases).

- With the flag nothing changed.
- Without the flag, 11 rules now ship such a row as high or critical where the base said medium, for example
  `ARCH-API-VERSIONING-1`, `ARCH-CURSOR-PAGINATION-1`, `ARCH-UTC-TIMESTAMPS-1` and
  `ARCH-WORKFLOW-ONE-PATH-1`. It needs a finder that rates a style as high and forgets the flag. That is
  the safe side.
- Too low: see must-fix 1. Besides it, 8,000 random reviews with 15,977 problems show 192 problems that stand
  lower than another cited rule would allow. The base has the same 192.

### 4. Correct quotes that are held now

Sample: 1,200 files (500 JavaScript, 400 TypeScript, 300 Python). Each quote is right and leaves out a
part of one line. The base held every one of these 11,721 quotes, so against the base nothing got worse.

| what is left out | quotes | held at 68d621a63 | held now |
| --- | ---: | ---: | ---: |
| arguments in the middle of one call | 1,807 | 624 | 624 |
| all that stands in the brackets of one call | 2,392 | 1,060 | 1,147 |
| the end of a call and the start of the next | 961 | 253 | 959 |
| the middle third of the line | 6,561 | 1,960 | 2,808 |

The third row is the point of the fix: such a quote joins two calls. In the second row 87 more correct
quotes are held (3.6 %). Most of them leave out a ternary, a `!` or a template `${ }` that ends inside
the brackets. The last row is a cut nobody makes on purpose. No quote passes now that was held at 68d621a63. A held
row waits for a person and is not lost.

### 5. Problems the base reports

None is lost in the 8,000 random reviews. 1,788 problems have a row again that had none on the base, and 586 stand
higher.
