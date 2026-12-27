Cloud review (more accurate findings)
Head: 7cee07d5963b1a27dd215567b232512a014d94a9
VERDICT: CHANGES

Second look: only what changed since 68d621a63. Compared with `b25f94f3a` ("the base"). Every number
comes from throwaway tests that ran on the head and on the base; none of that code is pushed. Paths
are under `crates/server/src/`.

## Must-fix

One is left. It is small, and it is not one of the six points: it is a new way into an old join.

### 1. A named fault next to a second problem falls to medium and loses its title

Input: a `decision` or `decision_with_floor` rule whose text names a fault, an observed standard
(`services` at lines 1, 2, 4, 5 and 6, `components` at line 3) and two problems next to each other:

| problem | lines | severity | title | cited to |
| --- | --- | --- | --- | --- |
| A | 5 to 6 | critical | The request returns the orders of every customer | the choice rule |
| B | 6 | medium | The log shows the address of the customer | the choice rule and `SEC-TWO-1` |

- Base: A has a row of its own (`AI-` id of its label), a defect, at the severity of the finder.
- Head: A has no row of its own. There is one row under the choice rule: medium, a deviation, titled
  `This place uses "services". Most of the code follows "services".` The explanation of A stands behind
  that sentence, its title is nowhere. B is right.

It happens every time: with critical and with high, with the rule's label and with a label of its own,
with and without a way chosen by the project (16 of 16 cases). When line 6 is a place that departs it
happens as well (16 of 16); the base said medium there too, but point 3 of the first review was meant
to end that. With a mix that has no observed standard A stays right (32 of 32).

What happens:

1. B is keyed to `SEC-TWO-1`, so `departure_rows` writes an engine row for the choice rule at the
   place of B (`departure_row_at_finder`, `conventions.rs:293`). It does so also when that place uses the
   standard, hence the sentence that contradicts itself. That is older than the branch.
2. A now stays under the choice rule, as it should (`mark_named_faults`, `ai_audit/agent_finder/run.rs`).
   On the base it had an `AI-` id.
3. `join_checks_and_reviewers` (`review_tree/check_and_reviewer.rs`) takes the engine row for the row
   of a check, because it has the same rule and stands on a line that A covers. The engine row
   survives, and as a deviation it stops at medium.

In 8,000 random reviews it hits 3 of 15,977 problems when every problem may cover several lines.

Fix: leave the engine's own departure rows (they carry `CONVENTION_PLACE_CAPTURE`) out of that join when the
other row is a named fault. Not writing an engine row where the place uses the standard is right as
well, but it doesn't cover the place that departs. Please add the input above as a test.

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

## Not from this branch

- A rule with one right way and exceptions (`default_with_exceptions`, 134 rules) still turns a fault that
  the finder rates critical or high into a deviation, medium at most unless the rule raises its
  ceiling (21 rules do). Same input as in point 3, with that kind: medium on the base and on the head. None of
  the fixes is meant for this kind, but it is the largest group left in which a serious fault can
  read as medium. Only a security rule or certain words in the text lift it.
- When an always-wrong way holds two thirds of the places, there is no standard, and its listed places
  get no row (128 of 4,406 such places in the random reviews, the same on the base).
- An engine row that says a place uses the standard and departs from it, as above: 512 in 8,000 random
  reviews.

## Later

- **Two rows for one fault told twice**: see question 2.
- **Quotes that still pass although they say something else**: a left-out `<>` (SQL), `~=` (Lua) or the words
  "never" and "cannot" in prose; and flat pairs, where the start of one and the end of another are
  joined: object keys (`{ visitor: ... deleteEverything }`), match arms, and assignments on one line.
- **Correct quotes that are held**, worth a look because people and models write them often: `fetch(url, { ... body })`,
  `.select('*') ... orderId)`, a JSX tag with an attribute at its end (`<div ... onClick={x} />`), a
  function's head cut before its return type. 7 of my 20 typical quotes were held.
- **A named fault at a place that uses the standard, cited also to a rule with a lower maximum**, moves there
  without the comparison of severities that a departing place gets (`if !departs { break; }` in
  `mark_named_faults`). 192 of 15,977; the base has the same.

## Tests

Does every fix have a test that fails without it? For the six points yes. I switched off 54 single
conditions of the changed code, one at a time, against the 699 tests nearest to it. 36 make a test
fail. 18 go unnoticed. In the random reviews none of the 18 loses a problem, and most change nothing at all. Those
worth a test:

| place | condition | without it |
| --- | --- | --- |
| `mark_named_faults`, `f.also_matches.push(rule)` | a moved row still names the choice rule | the name is gone (609 rows) |
| `mark_named_faults`, `if !departs { break; }` | see "Later" | 219 rows change |
| `mark_named_faults`, `rank_under(f, rule, of_another_rule, ..)` | the comparison counts the row as a deviation | 33 rows change their rule or kind |
| `evidence_check/gap.rs:42` | a gap between two tags | no test |
| `evidence_check/gap.rs:100` and `:104` | `and`/`or` end a negation; a left-out `unless` | no test |
| `evidence_check/gap.rs:124` | a left-out `!=` | no test |
| `conventions.rs:597` | the count of places not listed | the number in the workbook is wrong |

### The repository's own tests at 7cee07d59

| what | result |
| --- | --- |
| unit tests of the server crate | 10,409 pass, 4 fail, 6 are ignored by the repository |
| unit tests of the command line crate | 561 passed |
| integration tests of both crates, 182 programs | all pass (926 tests) |
| rules, secrets, api-types and ui-core (not touched) | all pass (2,644 tests) |
| `cargo fmt --check` | clean |

The four that fail here also fail at the base in the same container: they need another home directory than `/root`, a
checkout outside `/tmp`, or a process table without a second process 1. They don't come from the branch:
`the_session_runs_in_isolation_with_the_room_as_its_folder`, two in `client_source/delete_tests.rs` and
`the_gate_refuses_the_operators_home_directory_on_every_surface`.
