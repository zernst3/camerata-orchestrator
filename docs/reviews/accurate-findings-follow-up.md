Cloud review (accurate findings, follow-up)
Head: 416e0f76f02aca4798e89ad4360ef7009a07b220
VERDICT: APPROVE

Read against its parent 0b02fbb89 only. The same throwaway tests ran on both builds, so every number
below compares the two.

## Must-fixes

None.

## The three questions

**1. Is a problem lost, shown twice or rated lower?** No.

- Four sets of 4,000 random reviews, 32,009 problems in all: one to three problems on one or several lines, four
  ways, rules with and without a floor, a text that names a fault or not, a limit on the severity,
  lines listed under two ways. Each went through the finder's run, the last merge and a ruling for
  either of two ways. No problem lost its title, stood twice, was rated lower or moved to another
  rule. In 24 reviews a problem that stood on the engine's row before now has a row of its own.
- 6,000 random sets of two to five rows went straight into the last merge: the engine's rows, rows of
  checks and tools, problems with and without the named-fault mark. Under a rule of no group, 1,066
  of 5,959 problems went into an engine row before, now none. No problem is rated lower than the
  finder rated it.
- 23 pairs of titles: `{}` and `[]`, `','` and `'.'`, `'('` and `')'`, `total - discount` and
  `total discount` are two problems now. Another full stop, other quote marks, capitals and a Chinese
  full stop still make one.

**2. Can the client read the same thing twice in one place?** Now and then something close to it, and
not for the first time.

- Three sets of 4,000 reviews gave 26, 34 and 21 new engine rows, 12 of them on another line than
  the problem's row. It takes two problems at one line, one of them cited to a second rule too.
- The rows say different things: the problem in the finder's words, and a short row such as "This
  place uses 'X'. Most of the code follows 'Y'."
- They come close where the problem itself was marked as "only another accepted way" (26 of these
  81). Such pairs stood in the package before: 36, 26 and 13 in the three sets, now 62, 50 and 31.
- A row too many that a reviewer can close is the better side to err on than a problem that goes with
  a ruling. It is no reason to hold the change (Later 2).

**3. Does a ruling still remove exactly the engine's rows?** Yes. `resolve` is unchanged and removes
only the engine's rows of that rule. No ruling removed a problem's row in any review. Engine rows that
no longer come back after a ruling (at most 9 in 4,000 reviews) are at places a problem's own row now
covers, in the examples I looked at. Under a rule of no group, the row of a check or a tool no longer
goes with a ruling either: 693 of 3,941 stood in an engine row before, now none.

## Later

1. **Between the rules of one group an engine row can still take in a problem**, through the row of a
   check: the engine's row under `ARCH-REPO-PER-AGGREGATE-1`, a check's row and a problem under
   `ARCH-SERVICE-DI-1`, all on one line. 6 of 3,066 problems in the random rows of that group (356
   before). `check_and_reviewer.rs` looks for the engine's note only among the rows of the same rule
   (`with_note`), and in `survivor_rank` the order of the group comes before "not the engine's row".
   I found no way to it today: the only check I found in these groups belongs to their first rule,
   and the engine's row can't speak before that one. It opens as soon as a later rule of a group gets
   a check. The sentences "never one row with a problem" in the docs are too strong until then.
2. Where the finder marked a problem as "only another accepted way" and it stands at the engine's
   place under the same rule, one of the two rows would do.
3. A dash between words now counts. By the code, `No owner check - orders can be read` and
   `No owner check: orders can be read` under two numbers are two rows; they were one. It costs a
   double row at most.
4. Two small conditions have no test that fails without them, and I saw no input where they matter:
   `!is_engine_departure(row)` in `is_the_finders_problem`, and carrying `with_own_check` on after a
   join (a row that has taken in one problem takes in no second one anyway).

## Tests

- Each new condition switched off by itself, 16 in all: 14 make a test of the branch fail, the other
  two are Later 4.
- Unit tests of `ai_audit`, `review_tree`, `conventions`, `onboard`, `decisions`, `one_speaker`,
  `follow_reviewers` and the overlay: 3,242 passed, 1 failed
  (`the_session_runs_in_isolation_with_the_room_as_its_folder`), which fails in this container on
  every head I tested. `cargo fmt --check` is clean.
- Not run: the integration tests, clippy, the other crates, any real model.
- The throwaway tests were not pushed.
