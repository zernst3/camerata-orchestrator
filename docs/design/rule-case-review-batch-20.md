# Review of the rule cases of batch 20

Read on `origin/claude/rule-cases-20`, with the text of each rule beside its cases. 16 cases of 12
rules: **14 are right, 2 need a correction.** One fault of the tool touches five cases. All paths begin
with `crates/cli/tests/fixtures/prove-rule/cases/`.

## To correct

### 1. `TESTING-ARRANGE-ACT-ASSERT-1/total-only-when-accepted`: the key is stricter than the text

**Where:** `key.toml`, line 16, `lowest_severity = "medium"`, and the comment in lines 8 to 10.

**What is wrong:** the directive says "This third form is medium **at most**, the other two are low." That
sets an upper limit and no lower one, so a rating of low doesn't contradict the text. The questions file
says so itself ("'At most' leaves open when the third form is low"). The key counts low as wrong. Its
reason, "medium is the lowest that tells this one apart", is not in the rule.

With today's tool the case can't pass at all: its only place is in a test file, where every finding is
shown as low (see "A fault of the tool" below).

**Correction:** delete line 16. The comment becomes:

```toml
# The rule's text: "This third form is medium at most, the other two are low." This is the third form:
# "a condition on what the code returned decides whether a check runs, such as `if result.ok: assert
# result.total == 5`". The text names no lowest severity.
```

`highest_severity = "medium"`, the code and the other case of the pair stay.

### 2. `TESTING-PYRAMID-1/end-of-a-walk`: a place of the fault is missing in the key

**Where:** `key.toml`, lines 17 to 21, and
`fault/highfell-walks/tests/test_api.py`, lines 78 and 79.

**What is wrong:** two tests call `call_off_walk` directly and so go around the check of the warden:
`test_a_walk_is_called_off_once` and `test_nobody_books_a_walk_that_is_called_off` (line 79,
`call_off_walk(7, walks)`). The key names only the first. The rule says "Name the check and the tests",
and the finder is told to list every place. The judge makes one row of each place
(`rows_of` in `crates/cli/src/prove_rule/judge.rs`), and a row outside the key's places is a wrong report.
Line 79 is 7 lines above the first planted line of that file, and the slack is 3. So a complete and
correct finding fails the case. The key of `children-on-the-walk` does name this test for its own fault.

**Correction,** in two steps, because the look-alike `test_children_need_enough_adults` (lines 70 to 75)
is too close to line 78 (it has to be more than 6 lines away):

1. Move `test_children_need_enough_adults`, unchanged, to just before `test_a_booking_takes_places`, in
   `end-of-a-walk/fault`, `end-of-a-walk/right` and `children-on-the-walk/right`.
   `children-on-the-walk/fault` doesn't have this test and stays.
2. Add to `places` in `end-of-a-walk/key.toml`:

```toml
    { file = "highfell-walks/tests/test_api.py", marker = "def test_nobody_books_a_walk_that_is_called_off(walks):", span = 6 },
```

**Tried,** both corrections together in a temporary copy: the tests of all four sides of the pair pass, and
so do 11 of the 12 tests of `prove_rule_cases.rs`. The twelfth, which checks that an inspection selects
the rule, was not run again after the change.

## A fault of the tool: a finding in a test file is always low and held

`apply_severity_ceiling_rule_inner` in `crates/server/src/ai_audit/severity_rules.rs` (the part marked
"A1") lowers every row in a test file that is rated above low to low, and sets `needs_review`. The test
`a_problem_in_a_test_only_place_is_held_at_low_and_a_secret_keeps_its_rating` confirms it. `prove-rule`
runs this step, and a fault whose rows are all held gets the verdict `FoundButHeld`, which is no pass. For
rules about tests this has these effects:

- `TESTING-ARRANGE-ACT-ASSERT-1/total-only-when-accepted`, `TESTING-DETERMINISTIC-1` and
  `TESTING-MEANINGFUL-ASSERTION-1`: all places are in test files. When the AI rates the fault medium,
  which the rules allow, the case doesn't pass. It passes only when the AI itself says low.
- `TESTING-FILES-FOUND-1/members-at-the-door` and `TESTING-PYRAMID-1/end-of-a-walk`: they need medium and
  can pass only through a row in `package.json` or in `walks/api.py`. A finding that names only the test
  file is shown as low and held.

The last four of these keys follow the text of their rules, so I would not bend them to the tool. The
questions file should name this point. Proposal: a rule that is about tests is exempt from this step, as
the secret class is. A real client report has the same effect today: a medium finding of these rules in a
test file is shown as low and waits for a decision. Outside this batch,
`JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1/pipeline-stays-green` of batch 19 (at least medium, only in a
test file) can't pass either.

## Right

- `JAVASCRIPT-NO-VAR-1`: three `var` in one function; the `var` in `declare global` is needed there.
- `JAVASCRIPT-STRICT-EQUALITY-1/reading-on-the-bill`: with an empty reading the `fault` charged the berth €9.00, and `right` listed it as open; medium by "charge something".
- `JAVASCRIPT-STRICT-EQUALITY-1/socket-in-the-overview`: only a word in the overview is wrong, so low.
- `TESTING-ARRANGE-ACT-ASSERT-1/one-test-for-the-counter`: three behaviors that have nothing to do with each other; low by the text.
- `TESTING-AS-DOCUMENTATION-1`: one title twice in one block; the look-alike has it in two blocks, which the text allows.
- `TESTING-BEHAVIOR-NOT-IMPLEMENTATION-1`: with the private field renamed, only the test of `fault` fails.
- `TESTING-DETERMINISTIC-1`: with the clock in October 2028 one test of `fault` fails and all of `right` pass.
- `TESTING-DOC-EXAMPLES-RUN-1`: the example of `fault` ends in an error, every other docstring example works.
- `TESTING-FAILED-CHECK-SHOWS-VALUES-1`: eight places, more than the "about five" of the text; both look-alikes are named in it.
- `TESTING-FAST-UNIT-TESTS-1`: the test of `fault` takes 3.00 seconds; in `right` the whole suite takes 0.2.
- `TESTING-FILES-FOUND-1/members-at-the-door`: Jest runs 5 of the 10 tests, without those for signing in; medium by the text.
- `TESTING-FILES-FOUND-1/names-on-badges`: Jest runs 5 of the 10 tests, without those for the badges; low by the text.
- `TESTING-MEANINGFUL-ASSERTION-1`: with the line that stores the answer taken out of the code, `fault` stays green and `right` fails.
- `TESTING-PYRAMID-1/children-on-the-walk`: with the check taken off the route, `fault` stays green and `right` fails; low, because it checks the input.

## The questions file

Every question is a real one. Three things to correct or add:

- **`TESTING-DETERMINISTIC-1` and `TESTING-MEANINGFUL-ASSERTION-1`:** "only in a comment that the reviewer
  may not see" is not right. Both rules have the field `max_severity = "medium"`, and `rule_block` in
  `crates/server/src/ai_audit/agent_finder/checklist.rs` shows it to the AI as "Severity: at most medium".
  What is true: nothing says when such a fault is low. The proposal stays right.
- **`TESTING-FILES-FOUND-1`:** the proposal to name one place is right, and the place should be the setting
  and not the test file, as long as the tool lowers every row in a test file.
- **`TESTING-FAST-UNIT-TESTS-1`:** the sentence applies only "where that rule is in your list". `prove-rule`
  selects one rule alone, so the case is safe either way. The question matters for a real inspection.

The point about `TEXT_ROUTES` is right: `TESTING-DOC-EXAMPLES-RUN-1` is not in that table.

## What was run

- The versions named for the libraries exist and were installed. Every TypeScript side passes its type
  check, and the rowing app builds. Node.js was version 22 here, and the cases ask for 24.
- The tests of every side that has tests pass, in `fault` too. The bills ran with a small CSV file.
- All 12 tests of `prove_rule_cases.rs` pass with the cases as they are on the branch.
- No model was called.
