Cloud review (Missing tests recent)
Head: d4eb605c6b54213c04d1c3f3fa08e2e23dab6fa7
VERDICT: CHANGES

**The tests are good and both repairs are right. One thing has to change: the page says which newer code no test held, and
does not say that it left out large parts of the newer code.** In one of those parts, the checks of a Supabase database, a
change that turns a critical fault into a question passes every test I ran. A sentence on the page is enough; no code has
to change.

Read: the page, the 17 commit messages, every change outside the tests, and the new test files of `checks`, `secrets` and
`server`. Of the `ui` tests I read the main ones. Paths are in `crates/` unless they start with `docs`. The examples are
short and made-up code. No model was run.

## Must fix

**1. The page claims more than was looked at** (`docs/reviews/missing-tests-recent.md`, lines 1 to 6 and "Still open").

- *What it says.* "What landed since December 22 (`1ea24c73f` to `436a2a49b`) and no test held", with one exception, the
  comparisons. "Still open" then lists what is left, also only for the parts that the page names.
- *What is so.* Much of what landed in that time is named nowhere on the page, neither as looked at nor as left out, and
  got no new test. For example: `checks/src/supabase`, `checks/src/ai_app`, `query_grammar_injection_checker`,
  `weak_randomness_checker`; in `server/src` `ai_audit/agent_finder`, `app_server` (named only as a caller of
  `two_ends`), `reinspection`, `release_gate`, `rule_fit`, `conventions`, `onboard`, `export_recheck`, `client_wording`
  and `scan_tools`; `ui-core`; and `prove_rule` and `run_compare` in `cli`.
- *The scenario.* Somebody reads the page to decide where tests are still missing. They take the Supabase checks for held.
  I tried it: in `checks/src/supabase/rls_checker.rs`, line 778, I took out `&& !has_another_way(state, timeline)`. All
  4,839 tests of `checks` still pass, and so do the tests of `server` about Supabase, databases and the first
  inspection.
  With this SQL and a PostgREST service in `docker-compose.yml`

  ```sql
  create table public.notes (id uuid primary key);
  alter table public.notes enable row level security;
  alter table public.notes disable row level security;
  revoke all on public.notes from anon, authenticated;
  grant select on public.notes to anon;
  grant insert, update on public.notes to app_writer;
  ```

  the row goes from a critical fault to a question for the reviewer.
- *The fix.* Say in the first paragraph and under "Still open" which parts of the newer code were not looked at, by name,
  or that the page speaks only of the parts it names. If the brief left them out, one sentence with that reason does it.
  If the tool did run over them and found nothing, say that instead.

## Later

- **The repair of the getter is one spelling short** (`checks/src/text_fit/exec_receiver.rs`, line 504). The name of the
  method is compared as it is written. `const N = { a: /x/, get 'a'() { return cp; } }`, `get ['a']() { ... }` and
  `'a'() { ... }` still count as the regular expression, so the row of `N.a.exec(command)` is still dropped. For a pair
  the same function already gives up on any key that is not a plain name. The same rule for a method closes it. Nobody
  writes this by accident, so it can wait. Fields and getters of a class are right already.
- **Changes in the parts the page leaves out that no test noticed**, beside the one above:
  - `supabase/caller_check.rs`, line 288, without `callees.known.contains(*name)`: for a function that no file defines the
    reader is told that "the body of that one shows none".
  - `supabase/caller_flow.rs`, line 209, without `|| !self.names_a_parameter(&part)`: a check that also has a harmless
    second condition is no longer a check. This makes a false alarm and hides nothing.
  - `server/src/export_recheck.rs`, line 294, without the rule about runtimes that are out of support: such a row counts as
    written by the model when the ledger does not have the rule.
  - `server/src/client_wording.rs`, line 347, without `is_quoted`: "problem 3" inside a text that the row quotes is
    replaced by a place.
- **Screens.** Seven changes of my own, two noticed (why a run has no result, and an export while a decision is on its
  way). These five were noticed by none of the 2,457 quick tests of `ui`:
  - `scan/audit_jobs.rs`, line 229, without the refusal of a second start while one is on its way. The buttons ask first,
    so this is the second lock.
  - `inspection_history.rs`, line 250: "Open" can be pressed on a row that cannot be opened.
  - `scan/decision_desk.rs`, line 354 without `|| was_away` and line 460 without `out.told`: the table is not read again
    after the server was away, or after a decision was taken back elsewhere. The page says in general that such changes
    in this file are not noticed.
  - `scan/queue_reread.rs`, line 78, without `*reading.peek()`: one reading more, nothing wrong is shown.
- **Tests that find a button by its number** (`send_nth("click", 3, ...)`, `listening("input") - 2` in
  `ui/src/cockpit/governed_buttons_tests.rs`, `export_words_tests.rs` and `tree/one_table_tests/answers.rs`). A new button
  in front of the others makes them press another one. Most would fail then and say little about why. A mark on those few
  buttons would be steadier.

## For the owner

Nothing new. The two advice texts that lose their meaning when they are cut are described rightly on the page, and it is
right that they were left for you.

## How this was checked

**Both repairs.** I put the old line back in each: `a_comprehension_does_not_see_the_names_of_its_class` and
`a_name_that_only_partly_stands_for_a_search_answers_nothing` fail, and no other test does. A real Python agrees with the
first one in five forms (value, condition, a function in it, a second loop and the first list). Nothing catches less: the
first repair follows a name to the right place, the second one only keeps more rows. The other changes outside the tests are
two functions that a test may now call, a counter in a test and the entry for this folder in the chat's list.

**Parts that the page names, without the screens: 17 changes of my own, 16 noticed.**

| Where | Noticed |
| --- | --- |
| `text_fit`: where a loader's data comes from, a value that starts like a secret, one side of a joined SQL value, a pasted loader | all four |
| `extract` and `exec_receiver`: the two repairs | both |
| `secrets/own_name`: an entry that is not closed, a model name with no number | both |
| `xlsx_export/subgroups`: an escalated row that is joined, the number of escalated rows | both |
| `report_export`: the notes of a group that is split, rules that our own check covers too, advice for a language that is not used | all three |
| `report_export/overlay/raised`: a ruling of another repository | no, but it changes no result: it only picks the rows to work out |
| `two_ends/spelling`: places that were not read and have no name | yes |
| `dep_audit`: a fixed version that another range still affects | yes |
| `scan_ledger/carried`: judgments of two inspections | yes |

**Parts that the page does not name: 19 changes, 14 noticed.** `supabase` 2 of 5, `weak_randomness_checker` and
`one_import_path_checker` both, `export_recheck` 1 of 2, `report_export/heading_fix` 2 of 2 (by tests in `release_gate`),
`reinspection` 4 of 4, `scan_tools/semgrep_gaps` 1 of 1, `client_wording` 0 of 1, and 2 of 2 in older code beside them.

All changes stand in one build, with a switch for each. Without any of them on, the tests pass: 4,839 of `checks`, 343 of
`secrets`, 1,840 of `ui` (the cockpit) and 2,703 of `server` (the workbook, the report, the ledger, the
dependencies, `two_ends`, `reinspection` and the release gate). Most changes that the near tests did not notice ran
against a wider set too. One test there fails on this machine with and without a change
(`the_session_runs_in_isolation_with_the_room_as_its_folder`). I read the expected results of the new tests against the
rules and found none that holds a wrong answer as right. Several new `ui` tests give the page a fixed 50 to 300
milliseconds. They passed here in six runs on a busy machine.

**Not run:** the click-throughs, Semgrep's live tests, everything with a model, and the slow tests of `client_source`
against these changes. On GitHub all checks that ran for this commit are green, with the tests of the changed crates.
