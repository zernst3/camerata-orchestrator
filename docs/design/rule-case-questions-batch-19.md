# Questions from the rule cases of batch 19

No rule was changed. Each entry says what was done instead.

## A file that is in the wrong place can't be moved (the tool)

**Rules:** `JAVASCRIPT-TESTING-INTEGRATION-LOCATION-1`, `JAVASCRIPT-TESTING-UNIT-COLOCATION-1`.

**Where:** `every_key_fits_its_files` asks for the same files in `fault` and `right`, and for at most
eight lines of a file that are gone in `right`. The remediation of both rules is "After moving a
file, correct its relative imports".

**Why it matters:** a moved or renamed file can't be shown, so neither can the plainest fix of the two
rules, nor the mix of `.test` and `.spec`.

**Done:** the tests move and the file stays. In `right` the tests that were in the wrong place are in
the right folder, and the file they came from now holds tests that belong where it is: unit tests
with the list in memory, or integration tests that ask the running app.

**Proposal:** let the key name a move (`moved = { from = "...", to = "..." }`), and compare the two files
with each other.

## `.vue` files are not counted as code (the tool)

**Rules:** `JAVASCRIPT-VUE-SCOPED-STYLES-1`, `JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1`.

**Where:** `CODE` in `prove_rule_cases.rs` has no `vue`, so the size check sees only the TypeScript files
beside the components.

**Done:** the cases have two to four TypeScript files, and four and three `.vue` files that the check
doesn't see. Each component has fewer than 90 lines.

**Proposal:** add `vue` (and `svelte`) to `CODE`, and allow more than four files where components are
small.

## Which severity a switched off `strictNullChecks` has

**Rule:** `JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1`.

**Sentence:** "The fault is `"strict": false`, a version before 6.0 with no strict line anywhere, or
`strictNullChecks` or `noImplicitAny` switched off [...] Any other single check of the family that is
off is low severity."

**Why:** the text gives the smaller fault a severity and the larger one none. Only the field
`max_severity = "medium"` and the contrast with "low" say that the larger one is medium.

**Done:** a pair. The larger fault expects medium, the smaller one at most low.

**Proposal:** say "That is medium" after the first group.

## A pair whose fault is at two places

**Rules:** `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1`, `JAVASCRIPT-VUE-SCOPED-STYLES-1`,
`JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1`.

**Why:** the severity depends on what the code at the place does (it reads or it saves, another component
has the class name or none has, the data is private or not). `right` has to be the same for both cases
of a pair, so one place can't be both.

**Done:** both cases are the same app. In one the harmless of two like places has the fault, in the
other the serious one.

## The Pinia rule reports a fault that belongs to another rule

**Rule:** `JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1`.

**Sentence:** "State of a user that a server shares between requests belongs to
ARCH-REQUEST-DATA-ISOLATION-1 alone where that rule is in your list, and nothing else here is a fault.
Without that rule it is the fault here".

**Why:** in an inspection whose list holds both rules, the finding is filed under the other one.
`prove-rule` narrows the selection to one rule, and then the fault belongs here. The two severities
stand only in the text of the first option, and the rule has no default option. The rule texts that
the AI reads list every option of such a rule, so it should see them. That was read in the code and
not tried with a model.

**Done:** a pair, high and critical, as `ARCH-SERVER-AUTHZ-1` has one for the same situation.

**Proposal:** none for the text. When the rule is proven, a finding under no rule at all would point to
this.

## A focused test that the pipeline refuses

**Rule:** `JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1`.

**Sentence:** "Where the runner fails on a focused test in CI (Vitest by default, Playwright with
`forbidOnly`), this is low."

**Why:** the difference is one line of `playwright.config.ts`, and `right` has to be the same for both
cases. So `right` of the medium case adds `forbidOnly` as well, which the remediation offers as a second
step ("you can let the linter or the runner refuse new ones").

**Done:** that line is named in `twin` beside the test.

**Not covered:** the second fault of the rule (a skip with no reason, low, or medium for the only test of
sign-in, permissions or payment). It is a different fault, and a third case of this rule can't have the
same `right`. Both look-alikes are skips the rule allows.

## A finding in a test file is always low and held (the tool)

**Rule:** `JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1`, case `pipeline-stays-green`.

**Sentence:** "Then the other tests don't run, in the same file with Jest and in the whole project with
Playwright, and the run can still be green. That is medium."

**Where:** `apply_severity_ceiling_rule_inner` in `crates/server/src/ai_audit/severity_rules.rs` (the part
marked "A1") lowers every row in a test file that is rated above low to low and sets `needs_review`. The
existing test `a_problem_in_a_test_only_place_is_held_at_low_and_a_secret_keeps_its_rating` confirms it.

**Why it matters:** the fault is in `checks/reservations.spec.ts`, so a rating of medium is shown as low
and held, and `prove-rule` gives no pass. The case can't pass today, although the key says what the rule
says. A client's report shows such a finding as low as well. The review of batch 20 names five more cases.

**Done:** the case stays. It would pass if the file had a name that the tool doesn't take for a test, but
that would hide the point.

**Proposal:** a rule that is about tests is exempt from this step, as the secret class is.

## Rules that name no severity

`JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1`, `JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1` and
`JAVASCRIPT-CONST-DEFAULT-1` have one case without an expected severity. The last two are held at low by
their `max_severity`. The first calls a Supabase query that is never awaited "worse" and gives neither
of the two a severity. Proposal: name one for each.

## What was checked and what wasn't

- Every `fault` and `right` was type checked with the library versions its `package.json` names, and the
  tests of the test cases were run. The tests that start a Postgres container could not run here,
  because there is no Docker. Their SQL was run once on PGlite instead.
- After the review of the second reader (`rule-case-review-batch-19.md` on `claude/rule-cases-18`), both
  corrections were made. Each case was read once more, and three faults that stood in both twins are gone:
  the vegetable box server and the apiary server answered a request with an unreadable body with 500, and
  the database pool of the racquet club had no listener for errors, which can end a Node.js process.
- No model was called.
