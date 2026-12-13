# #1136: the tests commit ffe63905a removed

Commit ffe63905a replaced the `LAYER n` prompt (every doc, the whole catalog and every project
section in one system prompt) with the chat router. It removed 41 tests from
`crates/ui/src/chat/tests_prompt.rs`. This table gives, for each, what it asserted and what
covers the same intent now. New tests live in `crates/ui/src/chat/tests_removed_intents.rs` (RI)
and `crates/ui/src/chat/tests_router.rs` (TR).

Counts: 41 removed. Covered by an existing test: 2. Covered by a test added here: 32.
Dropped, behavior gone: 7 (six layer-order tests and the generic layer 3d header).

| Old test | What it asserted | Now |
|---|---|---|
| technical_doc_constant_is_non_empty_and_contains_known_content | the baked TECHNICAL.md is not empty | TR every_file_in_docs_is_registered_or_excluded_with_a_reason (asserts every `include_str!` doc is non-empty) |
| user_guide_constant_is_non_empty_and_contains_known_content | same for USER_GUIDE.md | same test |
| unified_prompt_contains_technical_reference_layer | the doc is in the prompt | RI a_picked_doc_section_reaches_the_prompt_verbatim (added) |
| unified_prompt_contains_user_guide_layer | same | same test (added) |
| unified_prompt_includes_rules_catalog_when_present | the catalog is in the prompt | RI the_rules_catalog_reaches_the_prompt_when_loaded_and_is_absent_when_empty (added) |
| unified_prompt_omits_rules_catalog_when_empty | no catalog section when empty | same test (added) |
| unified_prompt_omits_rules_catalog_for_whitespace_only_input | same for blank | same test (added) |
| unified_prompt_contains_layer3_dev_state_header | the dev-state section always present | dropped in part: the section is now present only when stories exist (an empty source has no directory entry). Covered by RI an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means and RI no_project_open_lists_no_project_source (added) |
| unified_prompt_layer3_header_names_active_project_when_present | the header names the project | RI the_fixed_instructions_name_the_open_project_or_say_none_is_open (added) |
| unified_prompt_layer3_header_generic_when_no_project_name | generic wording without a project | same test (added) |
| unified_prompt_layer3d_header_names_active_project_when_present | the selected-rules header names the project | RI inspection_selected_rules_and_ruleset_ride_verbatim_when_picked (panel label names the project, added) |
| unified_prompt_layer3d_header_generic_when_no_project_name | generic header | dropped: the source label always names the project, and a source exists only with a project open |
| unified_prompt_contains_not_covered_phrase | the exact refusal phrase is in the prompt | RI the_not_covered_guardrail_leads_every_prompt_and_survives_every_piece (added) |
| unified_prompt_not_covered_phrase_survives_catalog_and_uow | the phrase survives extra content | same test (added) |
| unified_prompt_not_covered_phrase_marked_critical | the guardrail says CRITICAL | same test (added) |
| unified_prompt_not_covered_phrase_appears_before_first_layer | the phrase precedes all grounding data | same test (added: before the directory and every piece) |
| layer3_appears_after_layers_1_and_2 | order of layers | dropped: there are no layers; pieces ride in the order picked |
| unified_prompt_with_finding_includes_focused_finding_section | the finding's rule, severity, path, detail reach the model | RI the_focused_finding_piece_carries_its_facts_and_only_when_asked_about (added); chat_focus_tests also covers the focused context |
| unified_prompt_without_finding_has_no_layer4 | no finding, no section | same RI test (added) |
| unified_prompt_with_empty_finding_has_no_layer4 | an empty finding is dropped | same RI test, through `ChatContext::assemble` (added) |
| unified_prompt_with_finding_retains_not_covered_guardrail | the guardrail stays with a finding | same RI test (added) |
| layer4_appears_after_layer3 | order of layers | dropped: no layers; the focused piece always rides first so it is never the piece the budget drops |
| unified_prompt_layer3b_present_when_pulled_issues_supplied | pulled issues verbatim | RI pulled_issues_ride_verbatim_when_picked_and_a_blank_section_is_not_a_source (added) |
| unified_prompt_layer3b_absent_when_none | no issues, no section | same test; also chat_ui_tests (`=== issues:` presence by project) |
| unified_prompt_layer3b_absent_when_whitespace_only | blank issues, no section | same test (added); registry now also refuses a blank issues source |
| layer3b_appears_after_layer3_and_before_layer4 | order of layers | dropped: no layers |
| unified_prompt_layer3c_present_when_scan_results_supplied | inspection text verbatim | RI inspection_selected_rules_and_ruleset_ride_verbatim_when_picked (added); TR a_question_about_one_rule_fetches_the_piece_that_holds_its_findings |
| unified_prompt_layer3c_renders_none_marker_when_none | an explicit NONE so the model never invents findings | RI an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means (added): an absent source is not listed and the fixed instructions say that is empty |
| unified_prompt_layer3c_renders_none_marker_when_whitespace_only | blank counts as none | RI a_whitespace_only_section_is_not_a_source_and_has_no_panel_row (added, red first: the registry listed a blank inspection, selection and ruleset as sources; fixed in registry_build.rs) |
| layer3c_appears_after_layer3b_and_before_layer4 | order of layers | dropped: no layers |
| unified_prompt_preamble_mentions_scan_findings | the model is told it can answer about scan findings | RI an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means (fixed instructions name "inspection results", added) |
| unified_prompt_layer3d_present_when_selected_rules_supplied | selected rules verbatim | RI inspection_selected_rules_and_ruleset_ride_verbatim_when_picked (added) |
| unified_prompt_layer3d_renders_none_marker_when_none | an explicit ZERO so the model never counts the catalog as a selection | RI an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means (added) |
| unified_prompt_layer3d_renders_none_marker_when_whitespace_only | blank counts as none | RI a_whitespace_only_section_is_not_a_source_and_has_no_panel_row (added, red first) |
| unified_prompt_layer3e_present_when_ruleset_supplied | ruleset verbatim | RI inspection_selected_rules_and_ruleset_ride_verbatim_when_picked (added) |
| unified_prompt_layer3e_renders_none_marker_when_none | NONE so the model never infers the ruleset from the catalog | RI an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means (added) |
| unified_prompt_layer3e_renders_none_marker_when_whitespace_only | blank counts as none | RI a_whitespace_only_section_is_not_a_source_and_has_no_panel_row (added, red first) |
| layer3e_appears_after_layer3d | order of layers | dropped: no layers |
| unified_prompt_preamble_treats_changed_values_as_live_not_mistakes | the model treats a changed value as a live update | RI an_absent_source_is_not_in_the_directory_and_the_instructions_say_what_that_means (asserts "normal live update", added) |
| unified_prompt_preamble_forbids_inferring_selections_from_catalog | the catalog lists rules that exist, not selected | same test (added) |
| layer3d_appears_after_layer3c | order of layers | dropped: no layers |

Not removed but worth saying: the removed tests never covered "client material is withheld by
the backend rule"; that is covered by TR client_material_is_not_listed_or_fetched_when_the_chat_may_not_send_it
and ui-core `a_client_piece_is_neither_listed_nor_fetched_when_the_chat_may_not_send_it`.

Dropped rows, why: the six `LAYER n` order tests asserted where one fixed section sat relative to
another in a single long prompt. The router has no fixed sections: the fixed instructions and
directory come first, then only the picked pieces, so there is no order to keep.

## Red-first proof for the budget

The first-question budget test must fail on the old shape of prompt (every registered piece, no
cap). Temporary local edit, not committed, then restored: `ChatContext::routed_prompt` pushed
every piece id of every source and called `assemble` with `u64::MAX`.

Command:

    cargo nextest run -p camerata-ui -E 'test(a_first_question_on_todays_docs) | test(a_big_inspection_cannot)'

Result (red):

    FAIL chat::tests_router::a_first_question_on_todays_docs_stays_under_the_budget_and_gets_an_answer
      claude-sonnet-5-5: 692464 tokens over the 60000 budget
    FAIL chat::tests_router::a_big_inspection_cannot_push_the_question_past_the_budget

With the edit reverted both pass (135 chat tests pass). The old prompt in production measured about
505,000 tokens (the issue's number); the 692,464 here is the same shape on the seeded project with
its 3,000-rule catalog and 10,000-finding inspection.

## The 413 wording

When the server refuses a question as too large (413) and the question alone is under the "Chat
context budget", the chat now shows: "This is a Camerata bug: the assistant's context grew past
its limit. Please report it." followed by the setting's name and value and the server's own text.
The issue gives no exact wording, so this is the fallback sentence from the task. A question that
is itself over the budget keeps the server's text. Tests: `tests_refusal.rs` (red first: the
bug-wording test failed before `blame_for_refusal` existed).

## Learnings red-first proof

The learnings source is registered in `registry_build.rs` (`learnings_source(...)` inside
`ChatContext::registry`). To prove the learnings tests bite, that registration was switched off in
a temporary local edit (the `Some(src)` was filtered to `None`), then:

    cargo nextest run -p camerata-ui -E 'test(learning)'

Result (red), 8 tests run, 3 passed, 5 failed:

    FAIL chat::tests_learnings::a_learning_shows_up_in_the_directory_and_the_panel
    FAIL chat::tests_learnings::a_fetched_learning_reaches_the_prompt
    FAIL chat::tests_learnings::naming_the_learnings_source_fetches_the_best_match
    FAIL chat::tests_learnings::two_hundred_learnings_keep_the_first_question_under_the_budget
    FAIL chat::tests_learnings::client_project_learnings_are_withheld_when_the_backend_forbids_sending

The three that stay green are the ones that hold with no learnings registered:
`only_approved_learnings_are_read_from_the_active_project` (reads the wire, not the registry),
`with_no_learnings_there_is_no_source_and_no_panel_row` and
`add_chat_learning_resolves_active_then_posts_the_reply` (the write path). With the edit reverted
all eight pass. The edit was never committed.

## Turn summaries red-first proof

Before the implementation, `tests_history_budget.rs` was wired into the module tree and run:

    cargo nextest run -p camerata-ui -E 'test(fifty_turn)'

Result (red): `a_fifty_turn_chat_keeps_the_next_request_under_the_default_budget` failed with "the
request carried about 126083 tokens, over the 60000 budget".

The new `tests_turn_summary.rs` was then run against a skeleton whose `summary_for` never called the
model, `store_summary` did nothing and `routed_turn` still sent the history whole:

    cargo nextest run -p camerata-ui -E 'test(turn_summary) | test(fifty_turn)'

Result (red), 9 tests run, 1 passed, 8 failed: the budget test above and
`a_summary_is_requested_once_per_finished_turn_and_stored`,
`a_stored_summary_is_reused_with_no_second_call`,
`earlier_turns_go_in_as_summaries_and_the_last_two_ride_whole`,
`the_router_can_fetch_a_full_earlier_turn`,
`the_fallback_is_used_and_labelled_when_the_summary_call_fails`,
`client_turns_on_a_forbidden_backend_make_no_summary_call` and
`a_missing_summary_in_the_history_falls_back_without_a_call`. The one pass,
`the_fallback_keeps_the_first_sixty_words`, only checks the word count, which the skeleton also met;
its text check (the first words, labelled) is covered by the failing fallback test. With the
implementation all nine pass.
