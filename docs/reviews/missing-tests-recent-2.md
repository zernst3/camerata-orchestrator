Cloud review (Missing tests recent)
Head: 329c6da6ee9f59010a4f147266d764aba10b5e83
VERDICT: APPROVE

**The must-fix of the first review is repaired.** The page now begins by saying that it speaks only of the parts it names,
and a section of its own, "Not looked at", names the rest. It says plainly that nobody knows whether a test would notice a
mistake there. The getter behind a regular expression is repaired for the other spellings too, and seven of the changes
that I had found unnoticed are now noticed.

Read: the difference from `d4eb605c6` to this commit (three commits, ten files), the whole page again and my own points of
the first round. Paths are in `crates/`. The examples are short and made-up code. No model was run.

## Must fix

None.

## Later

- **Two parts of `checks` are missing in the list "Not looked at"**: `test_assertion_checker`, whose code changed in that
  time too, and the small `python_testing`. For `server` the list ends with "every other module that no list here names";
  the same words for `checks` would close it, and for the small crates (`app-core`, `ai-detect`, `camerata-check`) as well.
  The first sentence of the page already covers them, so nobody is misled.
- **Still open from the first round, and named on the page:** the further readings of the table in `scan/decision_desk`
  and `scan/queue_reread`, and the tests that find a button by its number.

## For the owner

Nothing new. The two advice texts that lose their meaning when they are cut to the project still wait for you on the page.

## How this was checked

**The list of what was not looked at.** I compared it with the files outside the tests that changed between `1ea24c73f` and
`436a2a49b`. Every larger part is in one of the page's lists, except the one under "Later".

**The seven changes, each switched on again, one at a time:**

| Change | Now noticed by |
| --- | --- |
| `supabase/rls_checker`: a role of the project's own no longer counts, so a critical fault becomes a question | `a_plain_postgresql_project_needs_an_api_on_top_for_a_fault` |
| `supabase/caller_check`: "the body of that one shows none" about a function that no file defines | `a_check_that_no_file_defines_is_not_called_empty` |
| `supabase/caller_flow`: a harmless second condition beside a check | `a_function_that_only_names_the_caller_itself_is_not_quiet` |
| `export_recheck`: a row of a dependency or a runtime, each of the three rules by itself | `a_row_of_a_dependency_or_a_runtime_is_no_text_of_a_model` |
| `client_wording`: "problem 4" within a quoted text | `a_problem_number_in_a_quoted_text_is_left_alone` |
| `scan/audit_jobs`: a second start while the first one is sent | `a_second_start_of_a_project_is_not_sent_while_the_first_waits` |
| `inspection_history`: "Open" on a row that cannot be opened | `the_list_shows_every_inspection_with_its_count_and_why_one_cannot_be_opened` |

**The getter.** `get 'a'()`, `get ['a']()` and `'a'()` behind `a: /x/` now leave the row standing. I tried three changes of
that condition: without the new half, without the old half and with every method counted. The test fails each time, so it
also holds the other side: a getter with another plain name still leaves the call a search. Nothing catches less, for the
change only keeps more rows. It is the only change outside the tests.

**The new tests** expect what the rules say. The one about visitors who may only read holds both sides: without a role of
the project's own it stays a question.

**Runs.** All changes stand in one build, with a switch for each. With none of them on, the tests pass: all 4,840 of
`checks`, 1,554 of `server` (the wording, the check before an export, the workbook, the report, the ledger, the
dependencies and `two_ends`) and 1,841 of `ui` (the cockpit). The new test about the second start passed in all eight
runs without its change on.

**Not run:** the other tests of `server`, the click-throughs, Semgrep's live tests and everything with a model.

**On GitHub** the format, Clippy and the other gates of this commit are green. "Changed crate tests" ended at 03:42 UTC with
one failure: 23,093 of 23,094 tests passed. Failed: `live_semgrep_leaves_nothing_out_without_a_word` in
`server/src/release_gate/semgrep_skips_tests.rs`, line 163.

- *Why.* The real Semgrep ran out of time on `src/between.js`, the file of about a megabyte that the test writes, for two
  checks. The row of that file was missing, and the inspection said so in its notes, as it should.
- *Not from this piece.* Nothing here touches Semgrep, its rules or the release gate, and the same test passed on GitHub for
  the commit of the first round. There it took 29 seconds, this time 51. So the approval stands.
- *What it needs.* The job counts as failed, and its doctests were skipped because of that. Somebody who may do so has to
  start it again before this lands. I started nothing.
- *Later, for another piece.* That test depends on how fast the machine is, so it will fail again now and then. It could give
  Semgrep more time for that one file. Switching it off would lose what it holds.
