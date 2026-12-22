# Joining the version 1 rule library with the app

Branch `integrate/v1-rules-app-tests`, made from `integrate/v1-rules` at `cb2df3df8`. Remove this file
when merging.

## Result

Draft: the last full test run and clippy are still running. The lists below come from the runs before it.

## Test counts for each crate

To be filled in when the last full run is finished.

## The tests that are still red, and why

None of these was bent to pass. Each needs a change in a file this branch may not touch, or an owner
decision.

### A rule text lost a fact (app tests)

| Test | What the rule text lost |
|---|---|
| `camerata-server` `ai_audit::agent_finder::run::tests::conventions::a_small_app_without_a_layer_is_described_once_and_not_faulted` | `ARCH-REPO-PER-AGGREGATE-1`: the option for a small app no longer holds the owner's sentences "Pages and handlers call the database directly. That is fine for a small app. As it grows, a change to a table touches more places." The report now only says that handlers call the database directly, and no longer that this is fine. |
| `camerata-server` `privileged_no_authz_executor_e2e` `privileged_no_authz_finding_reaches_curated_findings_high_and_grounded` | `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1`: the source OWASP ASVS 5.0, chapter V8 Authorization, is gone from the sources. |
| `camerata-server` `report_export::tests::citations_fixes::w4_golden_vendor_token_headline_has_no_doubled_article` | `SEC-NO-VENDOR-TOKEN-1`: the headline says `contains a <secret-kind>.`, which prints "contains a AWS access key." `<a:secret-kind>` in place of `a <secret-kind>` prints "an AWS access key". |

### The proof list of the architecture rules (owner decision)

`camerata` `arch_proof_apps` `every_architecture_rule_of_the_library_is_proven_or_on_the_frozen_list`.
Six architecture rules have no planted case and are not on the frozen list `crates/cli/tests/fixtures/arch-proof/unproven.txt`:
`ARCH-APP-DATABASE-AGREE-1`, `ARCH-APP-SERVER-AGREE-1`, `ARCH-DESTRUCTIVE-MIGRATION-1`,
`ARCH-FAILED-CALL-HANDLED-1`, `ARCH-NO-BLOCKING-IN-ASYNC-1`, `ARCH-WORKFLOW-ONE-PATH-1`. A planted case
needs three real runs with a model, which cost money, and the list may only shrink. So I neither
added them nor raised the limit. I took the two merged ids off the list and lowered its limit from
47 to 45.

### Tests of the rule library that belong to other sessions

40 tests in `crates/rules/tests`, in files this branch may not touch. They compare rule texts with
sentences that were rewritten; whether a fact was lost is for the owner of each file to say.

| File | Red |
|---|---|
| `corpus_fixes_supabase_firebase.rs` | 15 |
| `cascade_and_webhook_rule_texts.rs` | 5 |
| `correct_code_is_not_a_fault.rs` | 5 |
| `waiting_rules.rs` | 4 |
| `javascript_2027_q1_corrections.rs` | 3 |
| `corpus_fix_python_ci.rs` | 2 |
| `data_kept_together_rules.rs` | 2 |
| `supabase_function_rule_texts.rs` | 2 |
| `corpus_fix_architecture.rs` | 1 |
| `python_ci_2027_q1_code_cases.rs` | 1 |

## The seven proofs

Each change was switched off by itself in the same build, the tests were run, and the change was put
back. The switches were never committed. "Red" lists only the tests that were green with
everything on.

| # | Switched off | Red |
|---|---|---|
| 1 | `MERGED` leads nowhere (`current_id` returns the id it was given) | 13 tests. Saved choices: `project::tests::a_saved_choice_of_a_merged_rule_becomes_the_rule_that_covers_it`, `upserting_a_merged_rule_stores_the_rule_that_covers_it`, `a_merged_choice_for_every_repo_is_not_narrowed`, `a_project_that_switched_on_the_integration_gate_keeps_it` (`camerata-app-core`). Suppressions: `suppression::tests::a_waiver_and_a_baseline_entry_under_a_merged_id_still_hold`. Repeat runs: `repeatability::tests::a_row_under_a_merged_rule_id_pairs_with_the_rule_that_covers_it`, `remediation::tests::retest_verdict_knows_a_finding_whose_rule_was_merged_since`, `scan_ledger::tests::an_id_from_before_a_merge_finds_the_rule_that_covers_it`. Gateway: `tests::a_waiver_under_a_merged_rule_id_still_holds`. Also `scan_tools::tests_routing::no_linter_check_of_a_merged_rule_was_lost`, `onboard::propose::rule_reach_tests::a_stack_that_had_a_merged_rule_is_offered_the_rule_that_covers_it` and two tests of `merged_ids` itself |
| 2 | `one_finding_per_table` | 12 tests of `supabase::rls_checker::tests` (`camerata-checks`), first of all `a_table_with_policies_that_was_switched_off_gives_one_finding` |
| 3 | a) the security words `SIGNIN` and `ROUTE-PLACEMENT` | `ai_audit::tests::merge::p1_finding_class_real_security_rules_still_classify_security`, `a_sign_in_fault_under_an_id_the_model_made_up_is_security` (new) |
| 3 | b) `ROUTE-PLACEMENT` in the same group as the server authorization rule | `ai_audit::tests::merge::next_route_placement_shares_the_category_of_server_authorization`, `one_unguarded_page_under_two_rules_is_one_cluster` (new) |
| 4 | a) `tools_for_rule` gives the first tool only | `scan_tools::tests_routing::the_merged_sql_rule_goes_to_semgrep_everywhere_and_to_ruff_in_python` (Semgrep is lost, so SQL injection in JavaScript and TypeScript is no longer checked by a tool) |
| 4 | b) linters beside the review (`LINTERS_RUN_BESIDE_THE_REVIEW`, read by `group_by_tool`) | `scan_tools::tests_routing::no_linter_check_of_a_merged_rule_was_lost` |
| 4 | c) each tool gets only its own checks (`rule_selectors_for_tool`) | nothing went red, so I wrote `scan_tools::tests_routing::a_tool_is_never_handed_the_check_of_another_tool`; that it goes red with the change switched off is still to be confirmed |
| 5 | the exception for `defect` rules in `is_informational` | `report_export::tests::healthy_pdf_marking::an_absence_type_finding_of_a_defect_rule_stays_an_action_item` |
| 6 | a) `resolved_option` for an option id the rule no longer has | `report_export::tests::citations_fixes::an_option_id_the_rule_no_longer_has_reads_as_its_default` |
| 6 | b) the marked fault in `resolve_fix_inner` | `report_export::tests::citations_fixes::a_defect_of_a_rule_without_a_default_gets_the_fix_of_its_marked_fault` |
| 7 | `extra_domains` of `ARCH-EXACT-DECIMALS-1` and `SUPABASE-RLS-ENABLED-1`, in a copy of the library | `onboard::propose::rule_reach_tests::a_stack_that_had_a_merged_rule_is_offered_the_rule_that_covers_it` |

Point 7 found no gap, so this branch changes no rule file: no version, lock or settings change.

## Engine faults fixed

Each has a test that was red without the fix.

1. **A saved project lost its choice of the integration gate.** The gate between the parts of a system
   is switched on by ids that start with `INTEGRATION-`, and three of them were merged. Loading an
   old project turned them into the covering rules, which do not switch the gate on. The choice is
   now kept beside the covering rule (`crates/app-core/src/project.rs`).
2. **A retest called a fault fixed that is still there** when its rule had been merged since the first
   inspection (`crates/server/src/remediation.rs`).
3. **The record of an inspection had no answer for an old rule id** (`crates/server/src/scan_ledger.rs`).
4. **The release gate refused every export** that cites `ORCH-PREREVIEW-1`. The package prints the
   source titles of a rule as one citation, and the title of a DORA page holds the word "approval"
   beside the name of an OWASP framework. The published title is now on the list of allowed names,
   and the test of the library reads the joined citation too, so the next such title fails there and
   not at an export (`crates/rules/src/frameworks/wording.rs`).
5. **One call was listed twice.** Since the two layering rules became one, a call that both the check
   and the model reported gave two rows, one for each source. They are one row now
   (`crates/server/src/review_tree/collapse.rs`).

Checked and not a fault: a reviewer's decision under a merged rule. The key of a row holds the rule id,
so the row gets a new key. The earlier decision is shown beside it for the reviewer to confirm and is
never applied silently, which is how every moved row works. New test:
`decisions::tests::a_decision_under_a_merged_rule_is_shown_on_the_row_of_the_rule_that_covers_it`.

## Rule texts to look at (no red test, or a weaker text)

- `ARCH-PARALLEL-INDEPENDENT-1`: the directive no longer says that a loop with a limit on parallel calls
  is right.
- `SEC-NO-HARDCODED-SECRETS-1`: the numbered steps of the fix run into the sentence before them.
- `SEC-NO-QUERY-GRAMMAR-INJECTION-1`: the fix puts a JavaScript template inside a code span. The report
  prints it whole, but as plain text and not as code.
- Several citations now lead to files on `raw.githubusercontent.com` instead of a page a client can read
  comfortably.

## Detectors that look wrong (not changed)

- `handler_no_db_checker` and `strict_layering_call_checker` both report `ARCH-STRICT-LAYERING-1` for the
  same call, so `camerata-check` lists it twice. The app joins the two.
- A policy on a table in a schema that is neither known nor managed gives a critical Row Level Security
  finding with an empty file name and line 0.
- `one_finding_per_table` knows only the severities critical, medium and info when it picks the row to
  keep.

## Decisions I took

- The integration gate keeps its own check ids (`INTEGRATION-*`). A project made today can't switch on
  its checks for sign-in and event wiring, because those ids are no longer offered. Whether it should
  is open for the owner.
- Tests of tables with Row Level Security switched off now use the severity and floor of
  `SUPABASE-RLS-ENABLED-1`.
- Two limits of tests on the length of rule texts rose, from 7,500 to 7,600 characters and from 300 to 320 tokens,
  because longer directives are intended.
- The sample report still shows 22 rules. The place of the merged rule went to
  `SUPABASE-STORAGE-SIGNED-URL-1`.
- The checklist breaks a line of more than 2,000 characters, and a few directives are longer now. The
  tests of the waiting rules read across that break; the model still gets every word.
- One text of the rule library is now on the list of texts that today's parser prints differently from
  its first version (the template named above); the test pins that the code is printed whole.
- Three golden files were written again: `count_surfaces/sample_inspection.json`,
  `count_surfaces/before.json` and `framework_citations/before.json`. Before that, I ran this branch's
  engine with the library of the day before: it matched both old snapshots exactly, so nothing in the
  engine moved them. With the new library no `counts` object moved. What moved in the entries:

  | Input | Surface | Entries before | Now | What changed |
  |---|---|---|---|---|
  | sample | PDF data | 360 | 417 | sources and labels of citations, 2 fix texts, 1 rule title |
  | sample | inspection | 388 | 390 | labels and links of citations, 2 fix texts |
  | sample | workbook | 667 | 679 | the same texts in cells |
  | rehearsal | PDF data | 1,111 | 1,155 | citations, 18 fix texts, 1 summary line, and the number of rules in 7 scorecard rows, because merged rules sit in the group of the rule that covers them |
  | rehearsal | inspection | 3,321 | 3,335 | citations, 59 fix texts, 42 details, 1 summary line, and 6 estimates (2 to 4 hours became 1 to 2 days), which are the authored `effort` of the options |
  | rehearsal | workbook | 3,614 | 3,647 | the same texts in cells |

- Docs brought up to date: `docs/RULES_REFERENCE.md`, `docs/TECHNICAL.md`, `docs/ENFORCEMENT.md` and point
  9 of "Field interactions" in `docs/RULE_AUTHORING.md`.
