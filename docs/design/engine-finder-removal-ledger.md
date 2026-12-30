# Engine finder removal ledger

Issue #523, the first story of #283 (remove the Engine finder), epic #282. For every Rust file under `crates/server/src/ai_audit/` outside the Agent finder's folder `agent_finder/` and for every caller of the Engine finder outside that folder, this ledger says what happens to it when the Engine finder goes: kept, moved or deleted, and why. The removal stories (#524, #525, #526, #527) work from it, and the review of the deletion branch is a comparison against it.

Measured on `feat/audit-report-export` at `0ffa4b77`, 2026-12-06. The issue's draft (2026-11-26) measured 69,147 lines and 1,074 test functions; the folder has grown since. The rows of `ai_audit/tests.rs` and of the files under `ai_audit/tests/` were counted again on 2026-12-27; every other figure and the totals are still those of 2026-12-06.

`crates/server/tests/engine_finder_removal_ledger.rs` fails when a `.rs` file under the folder (outside `agent_finder/`) has no row here, has two rows, carries a verdict other than keep, move or delete or is marked keep but no longer exists. It also fails when a file the caller sweep finds (see "How it was measured") has no caller row or two, when a row gives no reason, when a caller row's change is not edit, delete or none and when a file marked move or delete defines a `pub` item that code elsewhere uses and its row does not name that item. A row inside a fenced code block is not read. The test and this ledger are deleted together when #283 closes.

## Verdicts

- **keep**: the file stays. Any Engine-only lines inside it are named in the reason and go in the story named (marked "trim").
- **move**: the file or test goes from here, but the guarantee it carries is kept elsewhere first. The reason names the guarantee in one sentence and the story that moves it.
- **delete**: the file goes in #526 with nothing carried over except what the reason names.

A test file's verdict is the verdict of the file. A file whose tests split is kept, and its row gives the split (keep, move and delete counts) with the reason for each part. A test is counted once, under its own verdict, in the totals.

The stories: #524 moves the guarantees proven only through the Engine finder onto the Agent finder; #525 settles the features that work only on the Engine finder (rulings: an alternatives rescan becomes a full re-inspection, consensus is removed, the deep tier is kept and its scan-pass helpers move into its module, rescan of changes goes only after #425); #526 deletes; #527 leaves one finder (a paused Engine run is refused, the Engine choice goes from the settings, the CLI and the API).

## How it was measured

- **Lines**: `wc -l` of each file. **Tests**: the test functions in each file, matched one for one against `cargo nextest list -p camerata-server` (1,094 under the folder, outside `ai_audit::agent_finder::`).
- **Production lines** were split by reachability, not by name. Every item (function, type, constant, impl block) was put on a call graph built from the source with comments and strings removed. Roots: every use from outside the folder except the Engine entry `audit_repo`, the Agent finder's folder and the deep tier's entry. An item reached from those roots is kept; one reached only from the deep tier is "deep tier"; one reached only from `audit_repo` is "Engine-only"; one reached only from tests is "test support". The table gives the lines of each class per file.
- **Tests** were classed by the items they reach: a test that reaches an Engine-only item is Engine-only, then decided by reading it. Engine-only tests whose guarantee still matters are "move"; the rest are "delete". Judgement calls are marked in the row.
- **Workspace baseline**: `cargo nextest list --workspace` on the base, before this branch added its tests.
- **Callers** were found with a sweep, re-run in round 2 with the review's search terms added. A file is a caller when it holds any of these terms (case as written; the ones marked whole word do not match a longer identifier, so `audit_repo` does not find `audit_repos`):
  - the Engine entry and consensus: `audit_repo` (whole word), `run_audit_passes` (whole word), `consensus::`, `--consensus` (whole word);
  - the alternatives rescan: `rescan_alternatives`, `RescanAlternatives`, `rescan-alternatives` (all three also find longer names such as `rescan_alternatives_handler`);
  - the Engine prompts the run store reads: `audit_system_prompt_with`, `verify_system_prompt`, `alternatives_system_prompt`, `is_scan_reply`, `is_recommendations_reply` (all whole word);
  - the finder choice: `ProjectFinder::Engine`, `FinderChoice::Engine` (whole word), the wire word `"engine"` with its quotes, `--finder engine`, `Engine finder`, `engine finder`;
  - Engine-only settings and estimates: `resolve_calibration_model`, `representative_scan_sample`, `uses_prior_manifest`, `RULE_BATCH_SIZE` (all whole word).

  The sweep reads every `.rs` file under `crates/` (the folder's own files aside: they have file rows; the Agent finder's folder is swept), every file under `.config/` and the markdown files at the repository root and directly in `docs/`. Dated records under `docs/decisions/` and `docs/design/` are history and keep their text. Comments count: a comment that names a deleted item is stale. Files found by other means (a test that runs the Engine finder through default controls, `.config/nextest.toml`) have rows too. The check holds the same terms (`crates/server/tests/engine_finder_removal_ledger/source_scan.rs`, `SWEEP_TERMS`); keep the two lists in step.
- **Carry-over** of a file marked move or delete: every top-level `pub` item it defines that code in another `.rs` file under `crates/` uses (comments and string literals left out) is named in its row, either with where it moves or as going with the file. The check finds these items the same way.

## Baseline

| Measure | Today |
|---|---|
| Tests in the workspace (nextest, ignored ones included) | 16,016 |
| Tests in the workspace (nextest, default run) | 15,994 |
| Tests under the folder | 1,094 |
| Lines under the folder | 71,672 |
| Production lines (23 files) | 26,781 |
| Test lines (55 files) | 44,891 |

## Totals

By file verdict (every file once):

| Verdict | Production files | Production lines | Test files | Test lines | Lines |
|---|---|---|---|---|---|
| keep | 19 | 22,031 | 49 | 42,742 | 64,773 |
| move | 1 | 1,959 | 0 | 0 | 1,959 |
| delete | 3 | 2,791 | 6 | 2,149 | 4,940 |
| total | 23 | 26,781 | 55 | 44,891 | 71,672 |

By test verdict (every test once; a test inside a production file follows that file):

| Verdict | Tests |
|---|---|
| keep | 779 |
| move | 84 |
| delete | 231 |
| total | 1,094 |

Production lines by reachability (inside kept files too):

| Class | Lines |
|---|---|
| kept (reached from outside the Engine finder) | 15,922 |
| deep tier only (kept by the #525 ruling) | 4,036 |
| Engine-only (goes in #526) | 6,379 |
| test support | 444 |
| total | 26,781 |

The move line is `scan_passes.rs` counted whole, by its file verdict: 1,330 of its 1,959 lines are Engine-only and are deleted, and only the 393 kept, 158 deep tier and 78 test support lines move. The 84 moving tests sit in kept test files, so the move row has no test lines.

What leaves the folder, against the issue's first estimate (9,000 to 11,000 production lines, 22,000 to 28,000 test lines): 6,379 Engine-only production lines; 2,149 lines in the 6 deleted test files (36 tests); 193 deleted test functions inside kept test files and 2 inline in `candidate_passes.rs`; and the 84 test functions that move. This ledger counts tests by function, not by line, so it gives no line figure for the test functions inside kept files. The production figure is below the estimate because the estimate counted the detail regeneration as Engine-only: the deep tier calls it, so it stays with the repo map and the deep tier's own helpers (4,036 lines reached only from the deep tier). Most tests in the mixed files drive the shared stages and stay. If the deep tier is retired later its lines go too.

## Production files

Kept, deep tier, Engine-only and test support are the reachability classes above; they add up to the file's lines. Tests are the test functions inside the file.

| Path | Lines | Tests | Verdict | Kept | Deep tier | Engine-only | Test support | Reason | Story |
|---|---|---|---|---|---|---|---|---|---|
| `crates/server/src/ai_audit/agent_finder.rs` | 684 | 0 | keep | 667 | 0 | 0 | 17 | The Agent finder's own root (`FinderChoice`, `Piece`, `PieceAgent`). Only `FinderChoice::Engine` goes, in #527. | #527 |
| `crates/server/src/ai_audit/alternatives.rs` | 1,223 | 0 | delete | 17 | 0 | 1,178 | 28 | The alternatives stage; only `audit_repo` calls `recommend_alternatives_in`. The run journal's `alternatives_system_prompt` and `is_recommendations_reply` serve only the resume of an Engine run, which #527 refuses. Carry over: `finding_evidence_texts` (17 kept lines), which the fix stage uses, moves to `fix_stage.rs`. Goes with the file (only Engine code and Engine-only tests use these): `recommend_alternatives`, `recommend_alternatives_in`, `build_alternatives_block`, `parse_alternative_recommendations`, `normalize_requested_path` (used by `audit_run.rs`), `trimmed_evidence`, `alternatives_cache_breakpoints`, `alternatives_system_prompt`, `is_recommendations_reply` and `build_rules_block`, whose other callers are the scan prompt's Engine-only `plan_scan_inputs` (`digest_parse.rs`) and `scan_passes.rs`'s `representative_scan_sample`, which goes after the #527 preflight change. `RuleAlternatives` is defined in `ai_audit.rs`, not here, and stays (the Agent finder's conventions read it). | #526 |
| `crates/server/src/ai_audit/audit_run.rs` | 980 | 0 | delete | 4 | 0 | 976 | 0 | `audit_repo`, the Engine finder's entry. Callers: the Engine branch of `onboard.rs` (through `consensus::run_audit_passes`) and the `rescan-alternatives` route; #525 removes the route and consensus, #526 the branch. | #526 |
| `crates/server/src/ai_audit/batch_mode.rs` | 995 | 0 | keep | 643 | 0 | 345 | 7 | `BatchApi`, `BatchSeam`, `resolve_scan_mode`, `disclosable_error` and the poll loop serve the shared stage runner and the run store. Engine-only: the scan passes' own submission (`submit_round`, `submit_poll_fetch`, `BatchWork`, `ItemFailure`, `RoundOutcome`, `plan_sub_batches`). | #526 (trim) |
| `crates/server/src/ai_audit/calibration.rs` | 1,499 | 0 | keep | 456 | 0 | 1,043 | 0 | `apply_verdicts` (the Agent finder rates through it, `agent_finder/run/rating.rs`), `Real`, `stage1_of`, the stage 1 and outlier captures and `mentions_exploit_precondition` stay. Engine-only: the stage 1 call `verify_findings` with its items, prompt, caps and failure rows. #526 moves the kept part to a file named for it. | #526 (trim) |
| `crates/server/src/ai_audit/candidate_passes.rs` | 588 | 2 | delete | 49 | 0 | 476 | 63 | The candidate prefilter. Only the routed scan passes (`routing.rs`) and `audit_repo` call `plan_pass_sets` and `CandidateEnv`; the 49 kept lines are its module header. `LocateFn` is used only by `candidate_prefilter_tests.rs`, which goes. Its 2 inline tests go with it. | #526 |
| `crates/server/src/ai_audit/carried_severity.rs` | 189 | 0 | keep | 189 | 0 | 0 | 0 | Settles the severity of the rows a rescan keeps, with the floor and ceiling rules of today (#1839); a rescan runs with either finder. |  |
| `crates/server/src/ai_audit/deep_tier.rs` | 1,015 | 0 | keep | 41 | 974 | 0 | 0 | The deep review tier, called by `onboard.rs` after either finder; kept by the #525 ruling. It runs its own security passes and borrows Engine helpers (`chunk_files`, `PartialPassReply`, `parse_needs_files`, `total_backstop`, `malformed_reply_reason`, the detail regeneration); #525 moves those it needs out of `scan_passes.rs` so that file can go. | #525 |
| `crates/server/src/ai_audit/detail_regen.rs` | 2,089 | 0 | keep | 121 | 1,953 | 0 | 15 | Judgement call. The Engine finder's detail regeneration, but the deep tier also calls `regenerate_full_details`, so after #526 the deep tier is its only caller (1,953 lines are reached only through it). The fix stage uses `HELD_KEY`, `opaque_id` and `held_batches_sentence`; the stage telemetry uses `detail_rejections`. If the deep tier is retired, delete it except those. | #525 |
| `crates/server/src/ai_audit/digest_parse.rs` | 913 | 0 | keep | 664 | 24 | 225 | 0 | `build_digest`, `parse_ai_findings` (the Agent finder parses with it), `normalize_model_rule_label`, `extract_json_object`, `HEADLINE_SEP` and `AUDIT_PROMPT_SCHEMA_VERSION` stay. Engine-only: the scan system prompt (`audit_system_prompt_with`), `plan_scan_inputs`, `note_map_use` and `is_scan_reply`. | #526 (trim) |
| `crates/server/src/ai_audit/document_placeholder.rs` | 74 | 0 | keep | 74 | 0 | 0 | 0 | When a placeholder in a document is rated low; the merge that stays asks it. |  |
| `crates/server/src/ai_audit/failures.rs` | 351 | 0 | keep | 119 | 120 | 112 | 0 | `classify_pass_error` (the Agent finder and `onboard.rs` classify with it) and `StageTrail` stay; `PassFailure` and `PassesOut` stay for the deep tier. Engine-only: `failed_pass_rows`, the malformed-reply retry constants and the scan retry rules. | #526 (trim) |
| `crates/server/src/ai_audit/finding_merge.rs` | 1,808 | 1 | keep | 1,741 | 0 | 51 | 16 | The ranking, dedup and same-cause merge; the Agent finder, the review tree and the export use them. Engine-only: `mark_discarded_invented_rows` (51 lines), called only by `audit_repo`. | #526 (trim) |
| `crates/server/src/ai_audit/fix_stage.rs` | 2,084 | 0 | keep | 2,065 | 0 | 0 | 19 | The fix stage; `onboard.rs` calls `generate_fix_specifics_in` after either finder. |  |
| `crates/server/src/ai_audit/group_review.rs` | 2,665 | 0 | keep | 2,665 | 0 | 0 | 0 | Stage 2, the group reviewer; runs after either finder. |  |
| `crates/server/src/ai_audit/reply_schemas.rs` | 453 | 0 | keep | 162 | 19 | 113 | 159 | The group review, rule summary, fix and detail schemas stay, with the test validator `check`. Engine-only: the scan, alternatives and stage 1 schemas. | #526 (trim) |
| `crates/server/src/ai_audit/repo_map.rs` | 629 | 0 | keep | 47 | 582 | 0 | 0 | Judgement call. After #526 only the deep tier uses the repo map (582 lines are reached only through it); `CHARS_PER_TOKEN_ESTIMATE` is shared. If the deep tier is retired, delete it except that constant. | #525 |
| `crates/server/src/ai_audit/request_budget.rs` | 261 | 0 | keep | 84 | 177 | 0 | 0 | `ensure_request_fits` and the window figures serve every stage and the Agent finder (`context_window_tokens`); `fit_chunks` and the line-range split stay for the deep tier. |  |
| `crates/server/src/ai_audit/routing.rs` | 1,010 | 0 | keep | 561 | 0 | 427 | 22 | `runnable_units`, `routed_units`, `apply_alternative_decision`, the convention, no-convention and not-assessed rows and `apply_stack_exceptions` stay; the Agent finder calls them. Engine-only: `run_routed_passes`, `run_routed_passes_batch`, `batch_units`, `drop_skips_with_matches_in_full_set` and `assign_deviation_kinds`. | #526 (trim) |
| `crates/server/src/ai_audit/scan_passes.rs` | 1,959 | 0 | move | 393 | 158 | 1,330 | 78 | The scan passes. The file goes, but what kept code uses moves first, each item to the file named, so that no kept file imports from it. To the deep tier's module in #525 (the 158 deep tier lines): `parse_needs_files`, `total_backstop`, `complete_keyed_objects`, `malformed_reply_reason` and `scan_output_is_malformed`. In #526 (the 393 kept lines are these items, 389 lines with their doc comments, plus the file's 4 header and import lines): `ScanMode` with its `tuning` and the four constants `tuning` reads, `PARALLEL_CONCURRENCY`, `RULE_BATCH_SIZE`, `BATCH_RULE_BATCH_SIZE` and `LEGACY_BATCH_RULE_BATCH_SIZE` (the deep tier calls `tuning`), to `batch_mode.rs` beside `resolve_scan_mode`, from where `fix_stage.rs` and `detail_regen.rs` import `PARALLEL_CONCURRENCY`; `poll_batch_until_ended` and `MAX_CONSECUTIVE_POLL_FAILURES` to `batch_mode.rs`, whose `poll_and_fetch_inner` calls both (the shared stage runner polls through `poll_and_fetch`, `stage_batch.rs`); `chunk_files` to `routing.rs`, whose kept `runnable_units` sizes units with it (the deep tier imports it from there); `PartialPassReply` with the `salvage_complete_findings` and `cut_off_reply_reason` its `from_cut_off` calls, to `failures.rs`, whose `classify_pass_error` reads it (the deep tier builds one); `complete_array_objects` to `digest_parse.rs` beside `extract_json_object` (the detail regeneration and calibration read replies with it); `repo_map_line` with the `extract_public_symbols` it calls to `repo_map.rs` (the Agent finder's room, the repo map and the detail regeneration use it). Test support (78 lines): `build_repo_map` (19 lines, test only) moves to `repo_map.rs` beside `repo_map_line`, because kept tests in `repo_map_tests.rs` and `tests/poll_stack_batch.rs` compare against it; `build_pass_prompt` (59 lines) goes with the Engine-only tests that use it. Goes with the file (the 1,330 Engine-only lines; only Engine code and Engine-only tests use these): `run_passes`, `run_passes_batch`, `reassemble_batch_passes`, `audit_pass`, `send_audit_request`, `build_audit_request`, `retry_unusable_scan_reply`, `ScanReply`, `build_pass_prompt_with`, `pass_task_line`, `cache_breakpoints_for_pass`, `SPEND_LIMIT_BEFORE_RETRY` (read only by `failures.rs`'s `retry_blocked_cause`, which only the scan passes and the alternatives stage call) and `representative_scan_sample` with `ScanSample` and `sample_count_request`. `preflight.rs` builds its input estimate from `representative_scan_sample` until #527 takes it from the Agent finder's pieces, so the file is deleted only after that change. Guarantee: the deep tier and the shared stages keep working with no import from this file. | #525, #526 (after the #527 preflight change) |
| `crates/server/src/ai_audit/severity_rules.rs` | 1,047 | 0 | keep | 1,047 | 0 | 0 | 0 | The severity floor and ceiling rules; the Agent finder applies them (`agent_finder/run.rs`). |  |
| `crates/server/src/ai_audit/stage_batch.rs` | 2,928 | 0 | keep | 2,928 | 0 | 0 | 0 | The shared batch runner of every post-scan stage, the duplicate check and the rule fit judge. The alternatives, calibration and detail routes in it lose their callers in #526. |  |
| `crates/server/src/ai_audit/token_caps.rs` | 134 | 0 | keep | 103 | 0 | 31 | 0 | The output caps of the stages that stay. Engine-only: `scan_max_tokens`, `alternatives_max_tokens` and `ALTERNATIVES_BATCH_SIZE`. | #526 (trim) |
| `crates/server/src/ai_audit/usage_meter.rs` | 1,182 | 1 | keep | 1,061 | 29 | 72 | 20 | The meter, the spend limit and the stage names; every stage and the Agent finder use it. Engine-only: `admit_pass`, `batch_estimate_usd` and `warn_terse_needs_meter`. The scan and calibration model lookups and stage names lose their last users in #526 and #527. | #526 (trim), #527 |
| `crates/server/src/ai_audit/usage_meter/app_signals.rs` | 105 | 0 | keep | 105 | 0 | 0 | 0 | What the meter tells the app's scan job: activity for the stall warning (#195), the spend the cost panel shows and the calls the usage meter in the nav must hear of (#197). The Agent finder and every stage use it. |  |
| `crates/server/src/ai_audit/usage_meter/checkpoint.rs` | 284 | 0 | keep | 284 | 0 | 0 | 0 | The cost checkpoint; the Agent finder's piece tally lives here. |  |

## Test files

Keep, move and delete are the counts of the file's tests under each verdict.

| Path | Lines | Tests | Verdict | Keep | Move | Delete | Reason | Story |
|---|---|---|---|---|---|---|---|---|
| `crates/server/src/ai_audit/alternatives_cache_tests.rs` | 121 | 3 | delete | 0 | 0 | 3 | Tested that the alternatives stage put the file digest behind cache breakpoints across rule batches. The alternatives stage does not run under the Agent finder (its conventions come from the checklist), so the behavior goes with it. | #526 |
| `crates/server/src/ai_audit/applies_to_routing_tests.rs` | 757 | 16 | keep | 4 | 0 | 12 | The 12 Engine-only tests check which (chunk, rule) pairs the scan passes send with `applies_to` routing on and off, in real time and in batch. Scan passes go, so those pairs no longer exist. The 4 kept tests drive `routed_units` and `runnable_units`, which the Agent finder plans its units with. | #526 |
| `crates/server/src/ai_audit/batch_default_tests.rs` | 1,282 | 30 | keep | 6 | 0 | 24 | The 24 Engine-only tests drive the scan passes' own batch path (`run_passes_batch`): resubmission, truncation retry, outage stop and billed refusals of scan rows. That path goes with the scan passes; the same rules for every stage that stays are proven through the shared stage runner in `stage_batch_tests.rs` and `group_review_batch_tests.rs`. The 6 kept tests pin `resolve_scan_mode`, the cache TTL rule and the real-time notice, which every batched stage still uses. | #526 |
| `crates/server/src/ai_audit/batch_split_tests.rs` | 373 | 4 | keep | 1 | 0 | 3 | The 3 Engine-only tests split the scan's own batch submission (`submit_round`, `plan_sub_batches`) by body bytes. The stage runner splits with `plan_item_ranges`, which stays and is pinned by the kept test. | #526 |
| `crates/server/src/ai_audit/cache_layout_tests.rs` | 416 | 1 | keep | 1 | 0 | 0 | Pins where the stages of the default run mark the prompt cache; it drives the group review and the fix stage, which stay. |  |
| `crates/server/src/ai_audit/cache_schedule_tests.rs` | 413 | 7 | delete | 0 | 0 | 7 | Tested the scan passes' cache scheduling (warm the first pass of a prefix, then fan out) and the scan prompt layout. Both exist only in the scan passes, which go. | #526 |
| `crates/server/src/ai_audit/calibration_tests.rs` | 1,114 | 28 | keep | 8 | 0 | 20 | The 20 Engine-only tests drive the stage 1 calibration call (`verify_findings`): one call per site, the code window, the stage 1 schema, the thorough notice and the invented-row marks of `audit_repo`. The Agent finder rates its own rows and sends them through `apply_verdicts` (`agent_finder/run/rating.rs`), so no stage 1 call is made after #283. The 8 kept tests pin `apply_verdicts` and the capture keys, which stay. | #526 |
| `crates/server/src/ai_audit/candidate_prefilter_tests.rs` | 786 | 16 | delete | 0 | 0 | 16 | Tested the candidate prefilter, which narrows a scan pass prompt to the sites a rule's locator finds. Only the routed scan passes use it, so it goes with them; the one test that touches no Engine function pins the prefilter's efficiency switch in the run line, and that switch goes with the prefilter. | #526 |
| `crates/server/src/ai_audit/carried_severity_tests.rs` | 203 | 6 | keep | 6 | 0 | 0 | The severity of a kept row; stays. |  |
| `crates/server/src/ai_audit/check_prompt_tests.rs` | 157 | 3 | keep | 3 | 0 | 0 | Pins that the detail and fix prompts name what their checks require; the fix stage stays and the detail regeneration stays for the deep tier. |  |
| `crates/server/src/ai_audit/checkpoint_stage_tests.rs` | 392 | 13 | keep | 13 | 0 | 0 | The cost checkpoint at a stage boundary and on the job state; shared by every stage. |  |
| `crates/server/src/ai_audit/dash_tests.rs` | 145 | 6 | keep | 5 | 0 | 1 | The one Engine-only test rewrites dashes in an alternatives recommendation's evidence; the alternatives stage goes. The 5 kept tests cover the parsers that stay. | #526 |
| `crates/server/src/ai_audit/deep_failure_tests.rs` | 96 | 1 | keep | 1 | 0 | 0 | A lens of the deep tier that fails is a failed part of the inspection. The deep tier is kept (#525 ruling). |  |
| `crates/server/src/ai_audit/deep_tier_budget_tests.rs` | 148 | 2 | keep | 2 | 0 | 0 | The deep tier's requests go through the size check. The deep tier is kept (#525 ruling), and #525 requires these tests to pass unchanged. |  |
| `crates/server/src/ai_audit/detail_regen_tests.rs` | 3,758 | 102 | keep | 78 | 16 | 8 | Judgement call. The detail regeneration stays because the deep tier calls it, but 24 of these tests reach it through `audit_repo`. 8 of them test the terse scan prompt and the incremental scan, which go: delete. 16 test the regeneration itself (ids address the finding, cut-off and reordered replies, rejection counts, the spend limit leaves rows marked): move them to enter through `regenerate_full_details`, the door the deep tier uses. If the deep tier is retired these 16 are deleted instead. | #525 (move), #526 (delete) |
| `crates/server/src/ai_audit/document_placeholder_tests.rs` | 244 | 10 | keep | 10 | 0 | 0 | A placeholder in a document is rated low, and what looks like one but is not keeps its rating; stays with the merge. |  |
| `crates/server/src/ai_audit/document_severity_tests.rs` | 178 | 6 | keep | 6 | 0 | 0 | A row in a document keeps its severity; the severity rules stay. |  |
| `crates/server/src/ai_audit/drift_tests.rs` | 167 | 2 | delete | 0 | 0 | 2 | Tested that the scan and calibration passes ask for temperature 0 and that reordered files and rules give the same scan prompts. Both passes go, and the Agent finder sends no sampling parameters by design (`agent_finder/api_agent_tests.rs`, `the_request_has_the_six_tools_the_limit_and_no_forced_choice_or_sampling`), so the behavior does not exist after #283. | #526 |
| `crates/server/src/ai_audit/efficiency_cap_tests.rs` | 1,046 | 28 | keep | 13 | 6 | 9 | Move 6: the spend cap stops a run between parts within one part of the limit, and a run under the cap is complete; proven today only on scan passes, to be proven on the Agent finder's pieces (candidate: `agent_finder/run/tests/checkpoint.rs`). Delete 9: the warm schedule, the label position, the truncation-retry switch, the batch fallback estimate of scan passes and the calibration stop between batches, all of which exist only in the Engine stages. The 13 kept tests cover switches of stages that stay. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/fix_model_tests.rs` | 449 | 10 | keep | 10 | 0 | 0 | The fix stage's model and effort; the fix stage stays. |  |
| `crates/server/src/ai_audit/fix_stage_merged_tests.rs` | 360 | 8 | keep | 8 | 0 | 0 | The fix stage prompt and grounding cover rows of another rule merged into a finding, with the remediation of the option the project chose for that rule (#595), added after the measure above; the fix stage stays. |  |
| `crates/server/src/ai_audit/fix_stage_miss_tests.rs` | 42 | 1 | keep | 1 | 0 | 0 | Why a finding has no fix when its batch was never sent; the fix stage stays. |  |
| `crates/server/src/ai_audit/fn_batch_a_tests.rs` | 1,371 | 59 | keep | 46 | 0 | 13 | The 13 Engine-only tests are false-negative audit items of the scan passes and the alternatives stage: cut-off scan replies, the deferred judgment of `audit_repo` and rules judged not applicable by the alternatives pass. Those stages go. The 46 kept tests cover the merge, the severity rules and the captures, which stay. | #526 |
| `crates/server/src/ai_audit/gone_batch_resume_tests.rs` | 478 | 2 | keep | 2 | 0 | 0 | A gone batch no longer blocks a resume, through the shared stage runner; stays. |  |
| `crates/server/src/ai_audit/group_review_batch_tests.rs` | 1,033 | 19 | keep | 19 | 0 | 0 | The group reviewer on the batch path; the group review stays. |  |
| `crates/server/src/ai_audit/group_review_tests.rs` | 3,755 | 82 | keep | 82 | 0 | 0 | The group reviewer; stays. |  |
| `crates/server/src/ai_audit/group_review_tests/in_part.rs` | 226 | 6 | keep | 6 | 0 | 0 | The group reviewer, a malformed reply; stays. |  |
| `crates/server/src/ai_audit/injection_tests.rs` | 363 | 6 | keep | 2 | 4 | 0 | Move 4: every call that sends client content frames it under the run's random token and names the token in its system prompt, so a file cannot forge a frame boundary. Proven today through `audit_repo` and stage 1; to be proven on the Agent finder (candidates: the framing tests in `agent_finder/api_agent_tests.rs`). The 2 kept tests cover the fix stage and the deep tier. | #524 (move), #526 (delete the old tests) |
| `crates/server/src/ai_audit/loop_batch.rs` | 158 | 0 | keep | 0 | 0 | 0 | Test double (compiled for tests only): a batch API that answers with a real-time stub. Used by `detail_regen_tests.rs` and `tests/post_scan_batch.rs`, which stay. |  |
| `crates/server/src/ai_audit/malformed_reply_tests.rs` | 363 | 12 | keep | 2 | 2 | 8 | Move 2: a malformed reply is never read as zero findings, and a well-formed empty answer is (candidate: `agent_finder/reply_tests.rs`). Delete 8: the scan pass retry of a malformed reply, its note, its attempt count and its spend-limit checks, which exist only in the scan passes. The 2 kept tests drive the deep tier's own security passes. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/opaque_id_tests.rs` | 271 | 6 | keep | 6 | 0 | 0 | Ids the fix stage already knows are never echoed; stays. |  |
| `crates/server/src/ai_audit/output_caps_tests.rs` | 674 | 14 | keep | 7 | 2 | 5 | Move 2: every stage's output cap covers its text plus its thinking allowance. These two tables list the scan, alternatives and calibration stages beside the ones that stay; they are rewritten over the stages that stay. Delete 5: the scan truncation retry and the stage 1 re-ask, which go with their stages. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/redaction_tests.rs` | 597 | 17 | keep | 13 | 4 | 0 | Move 4: no secret value reaches any model prompt, the system prompts explain the redaction markers and turning redaction off sends raw text only with a warning. Proven today through `audit_repo`, the alternatives prompt and stage 1; to be proven on the Agent finder (candidates: `agent_finder/room_tests.rs` and the secret tests of `agent_finder/api_agent_tests.rs`). The 13 kept tests cover the stages that stay. | #524 (move), #526 (delete the old tests) |
| `crates/server/src/ai_audit/rejection_reason_tests.rs` | 465 | 7 | keep | 7 | 0 | 0 | Every rejected reply records why; drives the fix stage; stays. |  |
| `crates/server/src/ai_audit/repo_grounding_tests.rs` | 200 | 4 | keep | 4 | 0 | 0 | The fix checker grounds a name in the repository; stays. |  |
| `crates/server/src/ai_audit/repo_map_tests.rs` | 335 | 9 | keep | 7 | 0 | 2 | The 2 Engine-only tests check the repo map as the scan passes send it; the scan passes go. The map stays for the deep tier, and the 7 kept tests pin it. | #526 |
| `crates/server/src/ai_audit/request_budget_tests.rs` | 358 | 10 | keep | 7 | 0 | 3 | The 3 Engine-only tests check that the scan passes and the alternatives stage split a chunk for a small window; those stages go. The deep tier's requests are held to the same check by `deep_tier_budget_tests.rs`, and the 7 kept tests pin the size check itself. | #526 |
| `crates/server/src/ai_audit/resume_limit_tests.rs` | 869 | 11 | keep | 7 | 4 | 0 | Move 4: a resume replays everything the run stored whatever its spend, and the spend limit refuses only fresh sends. Proven today on stored scan passes and a calibration checkpoint; to be proven on the Agent finder's pieces (candidates: `agent_finder/run/tests/resume.rs`, `checkpoint.rs`). The 7 kept tests cover stages that stay. | #524 (move), #526 (delete the old tests) |
| `crates/server/src/ai_audit/resume_rejected_tests.rs` | 730 | 6 | keep | 6 | 0 | 0 | A resume of a fix or detail part that failed on content asks again; stays. |  |
| `crates/server/src/ai_audit/retry_tests.rs` | 390 | 11 | keep | 6 | 0 | 5 | The 5 Engine-only tests check the scan pass retry (`audit_pass`): retry only a cut-off reply, once, never worse than before. The scan pass goes. The 6 kept tests cover the fix stage's retries. | #526 |
| `crates/server/src/ai_audit/routing_evidence_tests.rs` | 50 | 1 | keep | 1 | 0 | 0 | Pins that a recommendation's evidence is redacted before its 200 character cap (#856). It drives `apply_alternative_decision` in `routing.rs`, which the Agent finder calls. |  |
| `crates/server/src/ai_audit/run_completion_tests.rs` | 400 | 15 | keep | 3 | 12 | 0 | Judgement call. Move 12: every failed part carries its failure class and both attempts, a transport failure gets one more try at the end of the run, three transport failures in a row stop the run and an auth failure stops it at once; content failures never count toward the stop. These hold for the Agent finder's pieces too, but are proven today only on scan passes. The 3 kept tests drive `classify_pass_error`, which stays. | #524 (move), #526 (delete the old tests) |
| `crates/server/src/ai_audit/runner_adoption_tests.rs` | 1,122 | 15 | keep | 4 | 6 | 5 | Move 6: a resumed stage submits nothing it already absorbed (the two 30,000-site tests, the slowest in the suite, as #524 names) and a stage refused by the spend limit or the outage stop is recorded as not run. They use stage 1 as the vehicle; the guarantee belongs to the shared stage runner and moves to a stage that stays. Delete 5: stage 1's own batch ranges, cache breakpoint and first window, which go with the stage; the runner's ranges are pinned in `stage_batch_tests.rs`. `.config/nextest.toml` names the two 30,000-site tests in a scheduling override that goes with them. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/scale_tests.rs` | 285 | 2 | delete | 0 | 0 | 2 | Tested the scan's prompt assembly for a 1,000 and a 5,000 file repository (`run_routed_passes`). The routed scan passes go; the Agent finder cuts pieces by its own limits and has its own tests for them. | #526 |
| `crates/server/src/ai_audit/scan_pass_credit_tests.rs` | 377 | 6 | delete | 0 | 0 | 6 | Tested a credit error on a batch row of the scan passes' own batch path. The path goes; the stage runner's credit-row stop stays and is proven in `group_review_batch_tests.rs`. | #526 |
| `crates/server/src/ai_audit/second_try_tests.rs` | 592 | 13 | keep | 5 | 0 | 8 | The 8 Engine-only tests give the calibration and alternatives calls their end-of-run second try; both stages go. The 5 kept tests cover the fix stage's second try. | #526 |
| `crates/server/src/ai_audit/severity_rules_tests.rs` | 102 | 2 | keep | 2 | 0 | 0 | The word "unauthenticated" raises every row of the Agent finder; stays with the severity rules. |  |
| `crates/server/src/ai_audit/smoke_findings_tests.rs` | 959 | 29 | keep | 17 | 0 | 12 | The 12 Engine-only tests are the smoke-run defects of the alternatives stage (cut-off replies, its output cap) and of the scan output cap; both stages go. The 17 kept tests cover the merge defect, which stays. | #526 |
| `crates/server/src/ai_audit/spend_limit_stages_tests.rs` | 762 | 11 | keep | 6 | 5 | 0 | Move 5: the spend limit is checked before every call of every stage, and a stage stopped by it is recorded as not run. The table lists the scan, alternatives and calibration stages beside the ones that stay; it is rewritten over the stages that stay plus the Agent finder. The 6 kept tests cover stages that stay. | #524 (move), #526 (delete the old tests) |
| `crates/server/src/ai_audit/stage_batch_tests.rs` | 3,586 | 71 | keep | 68 | 0 | 3 | The 3 Engine-only tests drive the scan's own batch submission (`submit_round`); it goes. The 68 kept tests are the shared stage runner, which stays. | #526 |
| `crates/server/src/ai_audit/stage_effort_kept_stages_tests.rs` | 129 | 4 | keep | 4 | 0 | 0 | The stage effort mechanism on Fix writing, a stage that stays: an unreadable saved effort refuses both inspection starts by name, the efforts hold only inside the run and the telemetry counts a call at the effort it was sent at. Moved here from `stage_effort_setting_tests.rs` (#524) so the mechanism keeps coverage after #526. | done in #673 |
| `crates/server/src/ai_audit/stage_effort_setting_tests.rs` | 155 | 1 | delete | 0 | 0 | 1 | The one test left here checks that a saved Scan passes effort reaches the scan requests and their token cap. The scan passes are the Engine finder's stage and go with it. The four tests of the stage effort mechanism itself moved to `stage_effort_kept_stages_tests.rs` (#524), which stays. | #526 |
| `crates/server/src/ai_audit/stage_telemetry_tests.rs` | 382 | 10 | keep | 5 | 0 | 5 | The 5 Engine-only tests record scan, calibration and alternatives usage under their own stage names; those stages go. The 5 kept tests cover stages that stay. | #526 |
| `crates/server/src/ai_audit/stored_replay_tests.rs` | 355 | 2 | keep | 2 | 0 | 0 | Replays stored fix replies against the fix checker; stays. |  |
| `crates/server/src/ai_audit/structured_output_tests.rs` | 694 | 12 | keep | 5 | 4 | 3 | Move 4: every reply schema respects the API's limits, a reply in a stage's shape parses, the schema is part of the stored request's key and the call entry records which path produced the reply. They use the scan schema as the vehicle and move to a schema that stays. Delete 3: the scan, alternatives and calibration requests carry their own schemas, which go with those stages. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/tests.rs` | 21 | 0 | keep | 0 | 0 | 0 | Test root for `tests/`; declares the ten modules there. None of them is deleted whole. |  |
| `crates/server/src/ai_audit/tests/audit_repo.rs` | 2,867 | 59 | keep | 17 | 18 | 24 | Move 18: the shared guarantees proven today through `audit_repo` hold on the Agent finder (a model failure or a total refusal is never a clean result; a finding outside the adopted rules is still returned; no path deletes a finding; a violated option is a finding the ledger never calls healthy; a deviation carries its numerator and denominator while an objective fault stays a defect; a rule gets exactly one no-convention, convention-observed or not-assessed row). Candidates: `agent_finder/run/tests/conventions.rs`, `convention_model.rs`, `no_convention.rs` and `ledger.rs`. Delete 24: the alternatives prompt block and reply parser (16), the operator-forced option of the targeted rescan (2, the rescan goes in #525), the scan passes' repo map prefix (2), the failed-pass rows of scan rounds and the resolution pass (3) and the stub-completer smoke test (1). The 17 kept tests cover the merge, captures and severity caps, which stay. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/tests/deep_routing_regressions.rs` | 946 | 32 | keep | 29 | 1 | 2 | Move 1: every model prompt that rates severity offers and defines critical; the test lists the scan and calibration prompts beside the ones that stay and is rewritten over the ones that stay. Delete 2: the scan prompt's cross-file mandate and the calibration prompt's backstop rule, which go with those prompts. The 29 kept tests cover the deep tier and the merge. | #524 (move), #526 (delete) |
| `crates/server/src/ai_audit/tests/fix_generation.rs` | 1,802 | 62 | keep | 61 | 0 | 1 | The one Engine-only test resumes the alternatives stage from its checkpoint; the stage goes. The 61 kept tests are the fix stage. | #526 |
| `crates/server/src/ai_audit/tests/library_ai_rules.rs` | 184 | 6 | keep | 6 | 0 | 0 | Rows of the library's own rules whose ids start with `AI-`: their family, place, severity steps and merge; they stay with the merge. |  |
| `crates/server/src/ai_audit/tests/merge.rs` | 1,830 | 60 | keep | 60 | 0 | 0 | The merge; stays. |  |
| `crates/server/src/ai_audit/tests/poll_stack_batch.rs` | 1,206 | 43 | keep | 38 | 0 | 5 | The 5 Engine-only tests pin the scan pass prompt's cache breakpoints, its repo map lead and `mark_discarded_invented_rows` of `audit_repo`; they go with the scan passes. The 37 kept tests cover polling, the stack exceptions and the parser, which stay. | #526 |
| `crates/server/src/ai_audit/tests/post_scan_batch.rs` | 498 | 12 | keep | 8 | 0 | 4 | The 4 Engine-only tests send the alternatives call as a batch; the stage goes. The 8 kept tests cover the fix stage's batch. | #526 |
| `crates/server/src/ai_audit/tests/quote_merges.rs` | 209 | 9 | keep | 9 | 0 | 0 | A finding that moves to the line its quote of several lines starts on, and the merge there; stays with the merge. |  |
| `crates/server/src/ai_audit/tests/severity_rule_cases.rs` | 1,540 | 75 | keep | 75 | 0 | 0 | The severity floor and ceiling rules; stay. |  |
| `crates/server/src/ai_audit/tests/verify_findings.rs` | 763 | 19 | keep | 10 | 0 | 9 | The 9 Engine-only tests drive the stage 1 call (`verify_findings`) and the alternatives streaming seam; both go. The 10 kept tests pin `apply_verdicts`, which the Agent finder uses. | #526 |
| `crates/server/src/ai_audit/usage_meter/app_signals_tests.rs` | 111 | 2 | keep | 2 | 0 | 0 | The meter's signals to the app's scan job on a real meter and job store: a billed finder refusal reaches the usage meter and the cost panel, and a late checkpoint never lowers the spent figure (#197). |  |
| `crates/server/src/ai_audit/why_fix_direction_tests.rs` | 232 | 6 | keep | 6 | 0 | 0 | The detail reply splits why from the fix direction; stays with the detail regeneration for the deep tier. |  |

## Callers outside the folder

The check does not read these rows. Change is what the file undergoes: edit, delete or none.

### Production

| Path | Lines | Tests | Change | What happens | Story |
|---|---|---|---|---|---|
| `crates/server/src/onboard.rs` | 9,777 | 126 | edit | The finder branch: with the Engine finder chosen it runs `consensus::run_audit_passes`, which calls `audit_repo`; with the Agent finder it calls `agent_finder::run::find_repo_for_run`. The branch becomes a direct Agent finder call. The deep tier, fix stage and group review calls after it stay. | #526 |
| `crates/server/src/routes/projects.rs` | 2,074 | 0 | edit | `rescan_alternatives_handler` and its body type, the `rescan-alternatives` route, call `audit_repo` to redo the alternatives stage alone. By the #525 ruling an alternatives rescan becomes a full re-inspection, so the route's Engine call goes; its clients and tests have rows below. | #525 |
| `crates/server/src/consensus.rs` | 187 | 0 | delete | `run_audit_passes` runs `audit_repo` several times and keeps what the runs agree on. Consensus is removed by the #525 ruling and `--consensus` is refused with a reason. | #525 |
| `crates/server/src/ai_audit.rs` | 459 | 0 | edit | The module root, just outside the folder. It declares every file of the folder and the Engine test modules (`mod` lines), re-exports `scan_passes::*`, `alternatives::*` and `audit_run::*` (lines 289 to 299), re-exports `verify_findings` and `verify_system_prompt` from `calibration.rs` (line 336) and defines `RuleAlternatives`, which `onboard.rs`, the `rescan-alternatives` route and the Agent finder's conventions build or read. Its doc comments describe `audit_repo` and the `rescan-alternatives` choice. Every removal story edits it: #525 the imports of the deep tier's moved helpers and the rescan wording, #526 the `mod`, `pub use` and test module lines of the files it deletes and the trimmed re-exports. `RuleAlternatives` stays. | #525, #526 |
| `crates/server/src/ai_audit/agent_finder/run.rs` | 1,715 | 0 | edit | The Agent finder's run. Its refusals tell the operator to pass `--finder engine` to use `--consensus` and to re-inspect only changed files (lines 207 to 216), `finder_setup_for_run` returns `None` on the Engine finder (line 1462) and its doc comments compare its return with `audit_repo`'s. The consensus advice goes in #525; the Engine advice, the `None` case and the comparisons go in #527. | #525, #527 |
| `crates/server/src/ai_audit/agent_finder/api_agent.rs` | 1,496 | 0 | edit | A doc comment compares a figure with the engine finder's (line 1240). Comment only. | #527 |
| `crates/server/src/scan_cache.rs` | 1,451 | 29 | edit | The incremental carry-forward (cached findings of unchanged files) serves only the Engine finder: `uses_prior_manifest` is false for the Agent finder. The carry-forward goes once #425 gives the Agent finder its own rescan of changes; the cache keys stay. | #525 (after #425) |
| `crates/server/src/feature_gate.rs` | 300 | 0 | edit | The route table names the `rescan-alternatives` address as version 1. The row for it goes with the route. | #525 |
| `crates/server/src/lib.rs` | 5,873 | 2 | edit | `uses_prior_manifest` and its 2 tests decide the carry-forward by finder, and the scan entry reads the project's finder. Both lose the Engine case. It also registers the `rescan-alternatives` route (line 1663), which goes with the route. | #525, #527 |
| `crates/server/src/run_store/journal.rs` | 1,998 | 1 | edit | Recognizes the scan, calibration and alternatives requests of a stored run (`is_scan_reply`, `alternatives_system_prompt`, `is_recommendations_reply`) so an Engine run can resume. `stage_prefixes` (lines 305 to 325) tells the part kinds apart by the head of each stage's system prompt: the scan prompt (`audit_system_prompt_with(false)` and `(true)`), the calibration prompt (`verify_system_prompt`) and the alternatives prompt. Once #527 refuses an Engine resume these part kinds and their prefixes are removed. | #526 (after #527) |
| `crates/server/src/run_store/resume_cost.rs` | 612 | 0 | edit | The resume estimate prices an Engine finder run from the run's recorded pre-flight estimate of the whole run (`record.estimate_usd.filter(\|_\| !agent_finder)`, lines 512 and 598; the comment at line 509). Once #527 refuses an Engine resume, that branch and its `agent_finder` test go and the part-by-part path stays. | #527 |
| `crates/server/src/run_store.rs` | 2,847 | 0 | edit | Records the finder a run started with (`agent` or `engine`; empty for a run saved before the field, which ran the Engine finder) so a resume keeps it. After #527 an `engine` or empty finder is refused on resume with a reason; the field stays readable. | #527 |
| `crates/server/src/run_store/engine_pin.rs` | 702 | 0 | none | Despite its name it pins the build a run started on, not the Engine finder. It reads `AUDIT_PROMPT_SCHEMA_VERSION`, which stays in `digest_parse.rs`. |  |
| `crates/server/src/preflight.rs` | 749 | 6 | edit | `representative_scan_sample` builds a sample scan pass prompt to estimate input tokens. With the scan passes gone the estimate is taken from the Agent finder's pieces instead. | #527 |
| `crates/server/src/preflight/wording.rs` | 1,175 | 24 | edit | The preflight wording multiplies the scan by `consensus::CONSENSUS_PASSES` and quotes `CONSENSUS_QUORUM` (lines 42 to 299); that goes with consensus. Its `build` is described as unchanged for the engine finder (line 359); that goes with the finder. | #525, #527 |
| `crates/server/src/routes/scan_plan.rs` | 199 | 0 | edit | Decides whether the plan is incremental with `uses_prior_manifest(req.incremental, controls.review.finder)` (line 94); it follows `lib.rs` when the carry-forward loses its Engine case. | #525 |
| `crates/server/src/onboard/audit.rs` | 1,385 | 25 | edit | `build_rule_alternatives` is shared with the `rescan-alternatives` endpoint (doc comment, line 572). The endpoint goes; the function stays for the inspection and the comment drops the endpoint. | #525 |
| `crates/server/src/onboard/count.rs` | 822 | 15 | edit | `COUNTED_LINE_DEFINITION` and its doc comment say the Engine finder's estimate is sized in characters instead (lines 22, 32). The clause goes with the finder; `README.md`, `docs/CLIENT_PACKAGE.md` and `docs/USER_GUIDE.md` copy the sentence and change with it. | #527 |
| `crates/server/src/report_export/classification.rs` | 1,536 | 0 | edit | `finder_of` reads a run with no coverage block as an Engine run, and `ai_tier_note_for` then describes the engine finder's two tiers (lines 1034 to 1046, 1142). A stored Engine run still exports, so the Engine case stays readable; its comments say it serves old runs. | #527 |
| `crates/server/src/report_export/citations_fixes.rs` | 1,032 | 0 | edit | A doc comment names the `rescan-alternatives` call as a source of the options a finding was judged against (line 584). Comment only. | #525 |
| `crates/server/src/rule_fit.rs` | 991 | 0 | none | Its `"engine"` is `FitBy::Engine` (line 888): a rule fit decided by the deterministic match with no model call, not the Engine finder. |  |
| `crates/server/src/evidence.rs` | 1,400 | 41 | edit | A doc comment names `audit_repo` as the AI advisory pass (line 736). Comment only. | #526 |
| `crates/server/src/prompt_frame.rs` | 419 | 14 | edit | The module header lists `audit_repo` among the entry points that draw a frame token (line 13); the Agent finder's entry takes its place. Comment only; the framing stays. | #526 |
| `crates/server/src/scan_ledger.rs` | 5,062 | 59 | edit | Doc comments name `ai_audit::audit_repo` as where the AI stages record into the ledger and as what records `ai-location-merge` and `ai-calibration` (lines 499, 3192, 4044, 4369, 4401). The comments are reworded; the stage names stay readable for stored runs. | #526 |
| `crates/server/src/scan_routing.rs` | 1,295 | 37 | edit | A doc comment says the routing metadata is passed through `audit_repo` (line 52). Comment only. | #526 |
| `crates/api-types/src/audit.rs` | 886 | 9 | edit | A doc comment names `camerata_server::ai_audit::audit_repo` as the producer (line 76). Comment only. | #526 |
| `crates/app-core/src/project.rs` | 1,801 | 29 | edit | A doc comment says an old project's defaults are its values "on the engine finder, as it ran" (line 500); reworded once such a project is read as Agent. Comment only. | #527 |
| `crates/llm/src/llm.rs` | 1,139 | 0 | edit | A doc comment says `audit_repo`'s batch branch downcasts the seam back to `&Llm` (line 149); the shared stage runner's branch takes its place. Comment only. | #526 |
| `crates/rules/src/lib.rs` | 7,174 | 118 | edit | Doc comments name `build_alternatives_block` and `parse_alternative_recommendations` as consumers (lines 341 to 342) and say the alternatives pass (`ai_audit::audit_repo`) must never rewrite a rule's options (line 948). Both consumers go in #526; the rule about options stays for the Agent finder's conventions. Comment only. | #526 |
| `crates/server/src/cost_cap.rs` | 1,119 | 14 | edit | Prices the scan and the stage 1 calibration model (`resolve_calibration_model`) and defaults its finder to Engine. Both go with those stages. | #527 |
| `crates/server/src/run_plan.rs` | 479 | 0 | edit | Shows the calibration model on the plan through `resolve_calibration_model`; the line goes with the stage. | #527 |
| `crates/server/src/project.rs` | 1,583 | 32 | edit | A project saved with the Engine finder stays Engine (`legacy_finder`). After #527 such a project is read as Agent. | #527 |
| `crates/server/src/client_lock.rs` | 420 | 10 | edit | A test of `rule_index_refusal` names `FinderChoice::Engine` to show that the rule index of an Engine run is not refused, since the index serves the Agent finder alone (line 400). The case goes with the Engine choice. | #527 |
| `crates/api-types/src/project.rs` | 771 | 12 | edit | `ProjectFinder::Engine` and its wire word `engine`. The word is still accepted when an old project is read and maps to Agent; it is no longer offered. | #527 |
| `crates/server/src/diagnostic_bundle/decisions.rs` | 679 | 0 | none | Lists the finder words a diagnostic bundle may carry. It reads old runs, so `engine` stays in the list. |  |
| `crates/checks/src/client_server/server/routers/audit.rs` | 415 | 0 | none | Its `"engine"` is the Express method `app.engine`, one of the router calls that add no address, not the Engine finder. |  |
| `crates/cli/src/main.rs` | 2,380 | 30 | edit | The `--finder`, `--consensus`, scan model and calibration model flags. `--finder engine` and `--consensus` are refused with a reason; the scan and calibration model flags go. | #525, #527 |
| `crates/cli/src/inspect_cmd.rs` | 4,797 | 68 | edit | Passes the finder choice and the Engine stage settings into the run. | #527 |
| `crates/cli/src/inspect_cmd/finder.rs` | 146 | 0 | edit | `FinderArgs`, whose `Default` is Engine (the flag's default is agent). The Engine choice goes; in-process tests built on `FinderArgs::default()` then run the Agent finder. | #527 |
| `crates/cli/src/prove_rule/estimate.rs` | 159 | 0 | edit | Prices the calibration model in the fallback estimate through `resolve_calibration_model`, as `camerata inspect` does; the field goes with the stage. | #527 |
| `crates/cli/src/prove_rule/tests_judge.rs` | 208 | 6 | none | Its `"engine"` says who decided which rule a row belongs to, not the Engine finder. |  |
| `crates/cli/src/run_compare/settings.rs` | 346 | 0 | none | Reads the finder of old runs, so `engine` stays: such a run has no finder model to compare. |  |
| `crates/cli/src/run_compare/tests_baseline.rs` | 676 | 18 | none | Compares an old run of the Engine finder with one of the Agent finder and expects that the difference is named. |  |
| `crates/cli/src/repeatability_cmd.rs` | 573 | 0 | edit | Pins the Engine finder so two runs can be compared. It is repointed at the Agent finder. | #527 |
| `crates/ui-core/src/inspection_settings.rs` | 503 | 0 | edit | The finder choice and the Scan and Calibration settings of the inspection settings. The choice and those two settings go. | #527 |
| `crates/ui-core/src/help/inspection.rs` | 317 | 7 | edit | Help text for the Engine finder and its settings. | #527 |
| `crates/ui-core/src/scan/inspection_run.rs` | 517 | 10 | edit | Names the Engine finder's stages in a running inspection. | #527 |
| `crates/ui-core/src/scan.rs` | 4,383 | 63 | edit | The UI cost estimate prices the Engine finder's stages: its scan passes (its own copies of `RULE_BATCH_SIZE`, the chunk size and the per-pass figures in `estimate_with_regeneration`, `run_findings` and `estimate_run_stages_with_regeneration`, lines 685 to 760, 1127 and 1351), calibration, the alternatives call and the resolution round. With the Engine finder gone the estimate prices the Agent finder's pieces and the stages that stay. | #527 |
| `crates/ui-core/src/test_support/review_fixtures/dataset.rs` | 2,303 | 0 | edit | The review fixture's stage models name `finder: "engine"` beside scan and calibration models (line 1914). It names the Agent finder. | #527 |
| `crates/ui/src/cockpit/inspection_settings.rs` | 506 | 0 | edit | Draws the finder choice and the Scan and Calibration settings. | #527 |
| `crates/ui/src/cockpit/scan/inspection_run.rs` | 537 | 0 | edit | Draws the Engine finder's stages in a running inspection. | #527 |
| `crates/ui/src/cockpit/scan/audit_calls.rs` | 1,272 | 0 | edit | `rescan_alternatives` and `RescanAlternativesResp`, the UI client of `POST /api/projects/:id/rescan-alternatives` (lines 99 to 170). The client goes with the route. | #525 |
| `crates/ui/src/cockpit/scan/rule_options.rs` | 737 | 0 | edit | The user-facing rerun with chosen options (moved here from `rescan.rs` by #800): its button calls `rescan_alternatives` (line 298). By the #525 ruling it starts a full re-inspection with the chosen options instead. | #525 |
| `crates/ui/src/cockpit/scan/wire.rs` | 1,109 | 0 | edit | A doc comment says an operator's explicit choice arrives through `rescan-alternatives` (line 398). Comment only. | #525 |
| `crates/ui/src/cockpit/scan/scan_results.rs` | 2,406 | 0 | edit | The scan screen: the Engine finder's prices, run mode and incremental default (lines 21, 1432 to 1456, 1614). The Engine branches go; only the Agent run is left. | #527 |
| `crates/ui/src/gallery.rs` | 394 | 0 | edit | The `inspection-settings` gallery page has an `engine` state (line 198), which goes with the Engine choice. The `engine` page at line 126 is the review queue's Engine Check lane, not the finder, and stays. | #527 |
| `crates/ui/src/review_source.rs` | 553 | 5 | edit | `set_stage_model` accepts `agent` or `engine` for the finder step and has the `audit` and `calibration` steps (lines 355 to 366). The `engine` word and the two Engine steps go. | #527 |
| `crates/ui/src/gallery/inspection_settings_states.rs` | 204 | 0 | edit | Gallery states with the Engine finder chosen. | #527 |
| `crates/ui/src/gallery/inspection_states.rs` | 176 | 2 | edit | Gallery states of an Engine run. | #527 |
| `.config/nextest.toml` | 55 | | edit | A priority override names the two 30,000-site tests of `runner_adoption_tests.rs`; it follows them when #524 moves them. | #524 |

### Tests

| Path | Lines | Tests | Change | What happens | Story |
|---|---|---|---|---|---|
| `crates/server/tests/config_gated_architectural_rule_semantic_coverage_e2e.rs` | 367 | 1 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/merged_site_redaction_e2e.rs` | 295 | 2 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/semantic_tier_covers_mechanical_no_detector_rule_e2e.rs` | 394 | 1 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/semantic_tier_cross_file_backstop_e2e.rs` | 373 | 1 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/stage1_reason_stays_inside_e2e.rs` | 277 | 1 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/terse_output_export_e2e.rs` | 312 | 2 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/w15_reclassified_rule_silence_e2e.rs` | 323 | 2 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/w16_emit_only_rules_e2e.rs` | 425 | 2 | edit | Calls `ai_audit::audit_repo` directly. Its guarantee is proven through the Agent finder (`find_repo_for_run`) with the same assertions. | #524 |
| `crates/server/tests/consensus_e2e.rs` | 214 | 2 | delete | Tests consensus over repeated `audit_repo` runs; consensus is removed. A test that `--consensus` is refused takes its place. | #525 |
| `crates/server/src/consensus/tests.rs` | 195 | 8 | delete | Drives `run_audit_passes` over scripted passes; goes with `consensus.rs`. The issue's 382 consensus lines were `consensus.rs` (187) and these 195. | #525 |
| `crates/server/src/diagnostic_bundle/tests.rs` | 1,343 | 31 | edit | `the_ledger_stage_list_holds_the_engines_stage_constants` reads `crate::consensus::CONSENSUS_STAGE` (line 1130). The constant goes with consensus; the stage word stays in the bundle's list for old runs (`decisions.rs` row), so the test names it as text. | #525 |
| `crates/server/src/tests/settings_projects.rs` | 2,461 | 60 | edit | Five tests post to `rescan-alternatives` (lines 695 to 916): invalid overrides are refused before any model call, an API project with no key and a repository with no local folder are refused, a CLI project proceeds and an unknown project reports an error. Each guarantee is kept on the full re-inspection with chosen options, or the test goes with the route where the inspection route already has it. | #525 |
| `crates/server/src/intel_refusal_tests.rs` | 229 | 5 | edit | `the_rerun_with_chosen_options_refuses_an_intel_mac_in_one_line_before_any_model_call` calls `rescan_alternatives_handler` with a `RescanAlternativesReq` (lines 157 to 169). It follows the rerun onto the full re-inspection. | #525 |
| `crates/server/src/client_source/exclusion_tests.rs` | 812 | 25 | edit | Two tests post to `rescan-alternatives`: a file over the limit is not refused (line 537) and an unusable list refuses the scan and rescan routes (line 719). The rescan cases go with the route; the scan route keeps its case. | #525 |
| `crates/server/src/client_source/readiness_tests.rs` | 329 | 11 | edit | The list of model routes a source that is not ready refuses includes `rescan-alternatives` (line 197); the entry goes with the route. | #525 |
| `crates/server/src/parked_rules_tests.rs` | 234 | 5 | edit | `another_option_of_a_parked_rule_is_not_tried` posts to `rescan-alternatives` (line 220); it goes with the route. | #525 |
| `crates/server/src/client_source/resolution.rs` | 301 | 3 | edit | Its unit test of `project_id_in_path` uses the `rescan-alternatives` path as the example of a project-scoped route (line 280); the example becomes a route that stays. | #525 |
| `crates/server/src/ai_audit/agent_finder/run/tests/setup.rs` | 404 | 14 | edit | One test asserts the engine finder builds no setup (line 311); it goes with the Engine choice. | #527 |
| `crates/server/src/ai_audit/agent_finder/run/tests/switch.rs` | 124 | 7 | edit | Asserts the default finder is `FinderChoice::Engine` (line 17) and that `--finder agent` with `--consensus` is refused (line 28). The default becomes Agent (#527) and `--consensus` is refused on its own (#525). | #525, #527 |
| `crates/server/src/ai_audit/agent_finder/settings_tests.rs` | 113 | 6 | edit | Asserts `FinderChoice::default()` is `FinderChoice::Engine` (lines 9 to 11); the default becomes Agent. | #527 |
| `crates/cli/tests/inspect_agent_finder_e2e.rs` | 767 | 9 | edit | One test checks that `--finder agent` with `--consensus` is refused (line 620). With consensus removed `--consensus` is refused on its own, and the test checks that reason. | #525 |
| `crates/rules/tests/w15_a57_reclassifications.rs` | 262 | 4 | edit | Its header says the guarantee is proven end to end against the real `audit_repo` in `w15_reclassified_rule_silence_e2e.rs` (line 38); it points at that test's Agent finder proof. Comment only. | #524 |
| `crates/server/tests/engine_missing_file_e2e.rs` | 176 | 2 | edit | Names the Engine finder: a file missing from the clone is reported, not read as clean. The same check is made on the Agent finder; the Engine case goes. | #524 |
| `crates/server/tests/ai_manifest_audit_e2e.rs` | 295 | 2 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/clone_advisory_e2e.rs` | 940 | 9 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/start_refuses_short_rule_library_e2e.rs` | 500 | 12 | edit | One test builds a plan with `FinderChoice::Engine` to show a start refused on a short rule library covers every finder (#816). When the Engine choice is removed the test uses the one finder left. | #527 |
| `crates/server/tests/counted_line_agreement_e2e.rs` | 212 | 2 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/efficiency_cap_e2e.rs` | 943 | 12 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/exclusion_by_agreement_e2e.rs` | 192 | 3 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/firebase_scan_e2e.rs` | 347 | 5 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/fix_stage_model_e2e.rs` | 454 | 8 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/fn_batch_b_intake_e2e.rs` | 568 | 7 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/model_source_e2e.rs` | 359 | 4 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/multirepo_scan_spine_e2e.rs` | 500 | 7 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/not_inspected_types_e2e.rs` | 243 | 3 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/not_inspected_types_round1_e2e.rs` | 273 | 8 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/server/tests/prompt_injection_e2e.rs` | 350 | 2 | edit | Runs `onboard::audit_repos_with_llm` with default controls, so it runs the Engine finder today. It sets the Agent finder (with a scripted agent) or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_admission_e2e.rs` | 284 | 2 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_client_lock.rs` | 364 | 5 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_cost_cap_e2e.rs` | 356 | 4 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_e2e.rs` | 511 | 3 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_exclusion_e2e.rs` | 469 | 12 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_group_review_e2e.rs` | 293 | 2 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_incomplete_e2e.rs` | 328 | 5 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_model_source.rs` | 275 | 2 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_multi_repo_e2e.rs` | 275 | 2 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_operator_stop_e2e.rs` | 487 | 2 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_outage_stop_e2e.rs` | 1,320 | 16 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_provisions_tools.rs` | 605 | 9 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_release_gate.rs` | 132 | 1 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_resume_e2e.rs` | 2,145 | 27 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_scan_mode_e2e.rs` | 317 | 3 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/plain_postgres_arch_rules_e2e.rs` | 253 | 2 | edit | Runs `inspect` in process with `FinderArgs::default()`, which is Engine. It sets the Agent finder with a scripted agent or shows it does not reach the finder. | #524 |
| `crates/cli/tests/inspect_clean_container_e2e.rs` | 297 | 1 | edit | Passes `--finder engine` to show a run in a clean container. It runs the Agent finder instead. | #524 |
| `crates/cli/tests/inspect_kill_resume_e2e.rs` | 639 | 3 | edit | Passes `--finder engine` to kill and resume a run. A killed Agent run resumes the same way; the Engine case goes. | #524 |
| `crates/cli/tests/inspect_session_list_e2e.rs` | 386 | 1 | edit | Passes `--finder engine` to show a killed and resumed run lists its sessions. It runs the Agent finder instead. | #524 |
| `crates/cli/tests/inspect_resume_estimate_e2e.rs` | 615 | 4 | edit | Two tests (lines 375, 435) run the first attempt with `FinderChoice::Engine`, so the run records the Engine pre-flight estimate the resume prices from. They are rewritten on the Agent finder (its pre-flight plan) or deleted with the Engine branch. | #524 |
| `crates/cli/tests/inspect_resume_batch_gate_e2e.rs` | 411 | 2 | edit | #926: both tests run the first attempt with `FinderChoice::Engine` (line 198), so the saved estimate covers the whole run and the resume's batch gate counts it less the spend. They are rewritten on the Agent finder, whose resume estimate prices its pieces still to run (`resume_cost::batch_hint` already holds that case in a unit test). | #524 |
| `crates/cli/tests/repeatability_e2e.rs` | 412 | 7 | edit | Runs the repeatability command, which pins the Engine finder. It follows the command onto the Agent finder. | #527 |
| `crates/cli/tests/inspect_plan_only.rs` | 728 | 9 | edit | The plan names the Engine finder's stages for an Engine run. The Engine plan case goes. | #527 |
| `crates/server/src/cockpit_resume_tests.rs` | 2,741 | 36 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/src/resume_batch_gate_tests.rs` | 390 | 3 | edit | #926: the app's batch gate tests run the engine finder over the synthetic e2e repository (lines 12, 212), whose saved estimate covers the whole run. They are rewritten on the Agent finder (its resume estimate prices its pieces still to run) or deleted with the Engine branch. | #524 |
| `crates/server/src/client_source/e2e_tests.rs` | 1,237 | 12 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. It also posts to `rescan-alternatives` among the source-gated routes (line 824); that entry goes with the route. | #525, #527 |
| `crates/server/src/client_source/stage2_sessions_tests.rs` | 326 | 2 | edit | Sets `ProjectFinder::Engine` because the cockpit stand-in plays the engine's scan passes (#831). Both tests are rewritten for the Agent finder with a scripted agent: the guarantee (stage 2's sessions are recorded on the inspection and deleted with the source) does not depend on the finder. | #524 |
| `crates/server/src/client_source/rescan_tests.rs` | 900 | 18 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/src/client_source/rescan_importers_tests.rs` | 400 | 4 | edit | Sets `ProjectFinder::Engine` because the rescan of changes runs only on the Engine finder today; its tests prove the setting to also read files that import a changed file (#791). The Engine setting goes when #425 gives the Agent finder its own rescan of changes, and the tests follow it. | #525 (after #425), #527 |
| `crates/server/src/tests/credentials_engagement.rs` | 1,573 | 37 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/src/tests/exports_context.rs` | 2,371 | 58 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/src/tests/old_project_defaults.rs` | 207 | 6 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/src/run_store/tests.rs` | 4,311 | 103 | edit | Names `FinderChoice::Engine` and the recorded finder words `engine` and empty (lines 3208, 3224): those cases are rewritten for a refused Engine resume (#527). It also builds scan, calibration and alternatives requests to drive the journal (`audit_system_prompt_with` and `verify_system_prompt` at lines 409, 2521, 2684 to 2685, 2814 and 2911; `alternatives_system_prompt` too); those cases go with the part kinds (#526, after #527), and the journal's tests use a stage that stays where they test something else. | #526, #527 |
| `crates/server/src/scan_cache/ai_key_tests.rs` | 237 | 13 | edit | `the_terse_prompts_are_pinned_to_the_prompt_schema_version` hashes the terse scan system prompt (`audit_system_prompt_with(true)`, line 189) beside the deep tier's and the detail prompts. The scan prompt goes with the scan passes, so the pin keeps the other two. (Round 1 said this file names the Engine finder choice; it does not.) | #526 |
| `crates/server/src/test_support/resume_refusal.rs` | 258 | 1 | edit | #892's seed of a cockpit run its spend limit stopped. It stores the run's one AI scan reply through the journal with the Engine scan system prompt (`audit_system_prompt_with(false)`, line 137). When the scan prompt goes, the seed stores that reply with the request the Agent finder sends; the refusal it seeds does not depend on which finder made the reply. | #526 |
| `crates/cli/src/inspect_cmd/finder_tests.rs` | 250 | 11 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/tests/review_settings_step_model.rs` | 291 | 7 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/server/src/app_preflight_plan_tests.rs` | 333 | 5 | edit | #635's app pre-flight plan tests. `the_command_line_and_the_app_build_one_plan_for_the_same_inputs` ends with a `FinderChoice::Engine` case (line 233): the engine finder has no checkpoint plan on either path and the app reads no repository for one. That case goes with the Engine choice; the agent finder cases stay. | #527 |
| `crates/ui-core/src/inspection_settings/tests.rs` | 393 | 18 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/ui/src/cockpit/inspection_settings/tests.rs` | 1,239 | 35 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/ui/src/gallery/tests.rs` | 381 | 12 | edit | Names `ProjectFinder::Engine` or `FinderChoice::Engine` (saved settings, resume, exports, the settings screens). The Engine cases are rewritten for an old project read as Agent or are deleted. | #527 |
| `crates/ui/src/cockpit/scan/tests.rs` | 1,802 | 75 | edit | Three tests of the `rescan_alternatives` client (lines 1629 to 1716): the overrides payload, an `ok: false` reply and a network failure. They go with the client; the re-inspection's client tests cover the button. | #525 |
| `crates/ui/src/cockpit/scan/inspection_screen_tests.rs` | 1,106 | 18 | edit | The Engine finder section (from line 521) stubs a project with the `engine` finder (lines 526 to 1063): its run mode, a free full inspection, its own estimate and the finder pick. The Engine cases go; the Agent cases stay. | #527 |
| `crates/ui/src/cockpit/scan/estimate_stage_tests.rs` | 131 | 4 | edit | Two of its tests stub a project with the `engine` finder (`a_raised_stage_effort_raises_the_engine_estimate_on_the_screen` and one pass of `a_saved_effort_that_cannot_be_read_shows_no_estimate`) to show the Engine figure follows each stage's effort (#866). The Engine cases go; the Agent cases stay. | #527 |
| `crates/ui/src/cockpit/scan/resume_button_tests.rs` | 738 | 12 | edit | Two tests put the project on the Engine finder (`"finder": "engine"`, lines 375 and 481) because run mode is its control. They follow run mode: deleted if it goes with the Engine finder, otherwise rewritten on an Agent project. | #527 |
| `crates/ui/src/cockpit/scan/preflight_start_tests.rs` | 407 | 10 | edit | `another_changed_choice_is_said_too` puts the project on the Engine finder because **Full inspection** can be changed only there; it follows that choice: rewritten on another choice of the run. | #527 |
| `crates/ui/src/cockpit/scan/held_rows_tests.rs` | 1,690 | 26 | edit | One test puts the project on the Engine finder for its run mode (line 1221); as for `resume_button_tests.rs`. | #527 |
| `crates/ui/src/cockpit/window_folder_tests.rs` | 539 | 10 | edit | `nothing_that_costs_money_starts_in_another_folder` checks that `rescan_alternatives` starts nothing in another data folder. That one check goes with the client. | #525 |
| `crates/ui/src/cockpit/scan/settings_overlay_tests.rs` | 785 | 16 | edit | Picks the `engine` finder as the changed setting that is on its way, stored late or refused (`every_change`, `change_and_back`), and two tests stub a project with it. Rewritten on another setting of the run; what they hold about a change on its way stays. | #527 |
| `crates/ui/tests/clickthrough/inspection_nav.rs` | 283 | 7 | edit | `a_finder_picked_just_before_back_is_not_lost` picks the `engine` finder and reads it back from the server. Rewritten on another setting of the run. | #527 |
| `crates/cli/tests/app_rehearsal_e2e.rs` | 1,409 | 6 | none | Runs the Agent finder (#745). No change. | |
| `crates/cli/tests/scan_rehearsal_e2e.rs` | 191 | 4 | none | Runs the Agent finder, including the App and CLI parity check of #280 (`tests/rehearsal/mod.rs`). No change. | |
| `crates/server/tests/self_measurement_parity_e2e.rs` | 896 | 10 | none | Runs with the AI review off, so it never reaches a finder. No change. | |

### Documents

| Path | Lines | Tests | Change | What happens | Story |
|---|---|---|---|---|---|
| `docs/TECHNICAL.md` | 10,379 | | edit | Section 6d describes the Engine finder and what the Agent finder skips. It is rewritten when the finder goes. | #526, #527 |
| `docs/USER_GUIDE.md` | 4,798 | | edit | 18 lines describe the Engine finder, `--finder engine`, `--consensus`, its Scan and Calibration models or the alternatives rescan (`grep -n -i -E 'engine finder\|rescan-alternatives\|consensus\|--finder engine' docs/USER_GUIDE.md`), among them the finder table (line 1575), the command line flags (lines 1594 to 1599, 3202 to 3206), the model settings table (lines 1751 to 1752) and the error table (line 4611). Each is rewritten for one finder or removed with its feature. | #525, #527 |
| `DATA_HANDLING.md` | 300 | | edit | The tools section ("The engine finder has no tools", line 62), the injection section (lines 264, 292) and the code pointers naming `rescan_alternatives_handler`, `audit_repo`, `recommend_alternatives` and `representative_scan_sample` (lines 19, 108, 268). Rewritten for the Agent finder; the pointers follow the code. | #525, #526, #527 |
| `PLATFORM.md` | 429 | | edit | Describes the engine finder as an opt-in alternative, its scan and calibration models and its tests (lines 102, 158, 226). | #527 |
| `README.md` | 155 | | edit | The counted line definition copies `COUNTED_LINE_DEFINITION` with its Engine finder clause (line 28). | #527 |
| `docs/CLIENT_PACKAGE.md` | 339 | | edit | The same counted line sentence (line 140). | #527 |
| `docs/OVERVIEW.md` | 166 | | edit | The pipeline sketch shows the engine finder as an opt-in alternative with its stages (lines 77, 81). | #527 |
| `docs/ARCHITECTURE.md` | 532 | | edit | Describes the AI pass as `audit_repo` and the `rescan-alternatives` endpoint (lines 29, 43). | #525, #526 |
| `docs/RULES_REFERENCE.md` | 2,128 | | edit | Cites `rescan_alternatives_handler` by line (lines 177, 2118); the citations go with the handler. | #525 |
| `docs/BACKLOG.md` | 368 | | edit | An open item names `ai_audit::audit_repo` as the call to record into the transcript store (line 278); it is repointed at the Agent finder or closed. | #526 |

## Tests that move

The guarantee of each file's moving tests is in its row above. Each moving test is rewritten to prove the same guarantee on the Agent finder (or, for the detail regeneration, through the deep tier's door) before the old test is deleted.

- `crates/server/src/ai_audit/detail_regen_tests.rs` (16, #525 (move), #526 (delete)):
  - `every_row_that_survives_the_collapse_is_regenerated`
  - `a_failed_regeneration_keeps_the_finding_marked_and_reports_a_failed_pass`
  - `a_partial_regeneration_repeats_for_what_was_left_out`
  - `the_spend_limit_stopping_the_step_leaves_every_finding_marked`
  - `a_reply_numbered_from_one_is_not_written_onto_its_neighbours`
  - `a_reordered_reply_lands_each_text_on_its_own_finding`
  - `a_dropped_id_leaves_only_that_finding_unwritten`
  - `an_echoed_path_or_line_is_ignored_the_id_alone_addresses_the_finding`
  - `the_request_does_not_ask_the_model_to_echo_the_path_or_line`
  - `an_invented_exploit_precondition_keeps_the_short_statement`
  - `a_reply_cut_off_mid_entry_keeps_its_complete_entries_and_only_the_rest_is_repeated`
  - `a_cut_off_reply_with_no_complete_entry_is_repeated_whole`
  - `rejection_counts_by_reason_reach_the_operator_telemetry`
  - `a_reply_that_echoes_dot_slash_paths_is_written`
  - `a_cut_off_reply_is_still_counted_as_waste_though_its_complete_entries_are_kept`
  - `a_detail_reply_that_left_a_finding_out_says_so_and_the_clean_reply_stays_done`
- `crates/server/src/ai_audit/efficiency_cap_tests.rs` (6, #524 (move), #526 (delete)):
  - `a_capped_run_stops_between_passes_within_one_pass_of_the_cap`
  - `with_no_cap_every_pass_runs_and_nothing_is_recorded`
  - `a_cap_that_is_never_reached_leaves_the_run_complete`
  - `with_a_cap_and_warm_schedule_off_only_one_pass_is_in_flight_until_a_cost_is_known`
  - `the_overshoot_bound_holds_with_warm_schedule_off_too`
  - `a_run_whose_first_calls_all_refuse_still_stops_at_the_cap`
- `crates/server/src/ai_audit/injection_tests.rs` (4, #524 (move), #526 (delete the old tests)):
  - `audit_repo_frames_every_file_and_the_repo_map_under_one_token_its_system_prompt_names`
  - `two_runs_draw_two_tokens`
  - `calibration_frames_each_findings_evidence`
  - `every_audit_verify_calibration_fix_and_regeneration_call_carries_the_shared_clause`
- `crates/server/src/ai_audit/malformed_reply_tests.rs` (2, #524 (move), #526 (delete)):
  - `a_malformed_reply_that_never_recovers_is_a_failed_pass_not_zero_findings`
  - `a_well_formed_empty_answer_is_zero_findings_and_is_not_retried`
- `crates/server/src/ai_audit/output_caps_tests.rs` (2, #524 (move), #526 (delete)):
  - `every_stage_cap_covers_its_text_plus_the_thinking_allowance`
  - `a_cap_is_the_work_with_headroom_plus_thinking_within_the_runaway_ceiling`
- `crates/server/src/ai_audit/redaction_tests.rs` (4, #524 (move), #526 (delete the old tests)):
  - `audit_repo_passes_alternatives_and_calibration_prompts_contain_no_secret_value`
  - `verify_findings_prompt_contains_only_redacted_snippets`
  - `model_prompt_redaction_flag_off_sends_raw_and_warns`
  - `every_system_prompt_explains_the_redaction_markers`
- `crates/server/src/ai_audit/resume_limit_tests.rs` (4, #524 (move), #526 (delete the old tests)):
  - `a_resume_past_the_limit_replays_every_stored_scan_pass_and_sends_nothing_fresh`
  - `a_resume_under_the_limit_sends_fresh_calls_until_it_reaches_it`
  - `the_tutorly_shape_sends_no_fresh_scan_pass_when_the_whole_stored_spend_is_past_the_limit`
  - `a_calibration_checkpoint_replays_past_the_limit_and_starts_its_stage`
- `crates/server/src/ai_audit/run_completion_tests.rs` (12, #524 (move), #526 (delete the old tests)):
  - `a_pass_that_failed_on_the_transport_carries_the_transport_class_and_its_trail`
  - `auth_content_and_malformed_failures_each_get_their_own_class`
  - `the_spend_limit_stopping_a_retry_is_a_spend_limit_failure_not_a_billing_one`
  - `a_retry_refused_by_the_outage_stop_is_an_outage_stop_not_a_spend_limit`
  - `a_transport_failure_is_retried_once_after_the_other_passes_and_recovers`
  - `a_pass_that_fails_both_tries_records_both_attempts_with_times`
  - `a_content_failure_is_not_sent_again_unchanged_at_the_end`
  - `an_auth_failure_is_not_retried_at_the_end`
  - `three_transport_failures_in_a_row_stop_the_run_and_mark_the_rest_outage_stop`
  - `an_auth_failure_stops_the_run_after_the_first_call`
  - `a_malformed_reply_on_one_part_does_not_stop_the_run`
  - `content_failures_never_count_toward_the_stop`
- `crates/server/src/ai_audit/runner_adoption_tests.rs` (6, #524 (move), #526 (delete)):
  - `stage1_resume_asks_only_the_sites_that_have_no_result_and_reports_the_usage_of_all`
  - `a_resumed_30k_site_calibration_resubmits_nothing_already_absorbed`
  - `a_resumed_30k_site_calibration_with_a_warm_call_resubmits_nothing_already_absorbed`
  - `stage1_batch_refused_by_the_spend_limit_is_a_failed_pass_and_an_incomplete_run`
  - `stage1_batch_refused_by_an_outage_stop_is_recorded_as_not_run`
  - `stage1_in_real_time_refused_by_an_outage_stop_is_recorded_as_not_run`
- `crates/server/src/ai_audit/spend_limit_stages_tests.rs` (5, #524 (move), #526 (delete the old tests)):
  - `a_run_that_starts_past_the_limit_sends_no_call_in_any_stage`
  - `the_same_stages_do_send_when_the_limit_is_not_reached`
  - `a_judge_stopped_by_the_limit_is_recorded_not_run`
  - `every_stage_entry_adds_its_cost_to_the_limit_total_and_the_stage_table`
  - `once_earlier_stages_have_spent_the_limit_every_later_stage_sends_nothing`
- `crates/server/src/ai_audit/structured_output_tests.rs` (4, #524 (move), #526 (delete)):
  - `every_reply_schema_respects_the_apis_limits`
  - `replies_in_each_stages_shape_satisfy_its_schema_and_parse`
  - `the_schema_is_part_of_the_request_key`
  - `the_call_entry_records_which_path_produced_the_reply`
- `crates/server/src/ai_audit/tests/audit_repo.rs` (18, #524 (move), #526 (delete)):
  - `audit_repo_with_no_adopted_rule_still_returns_the_models_own_security_finding`
  - `audit_repo_surfaces_ai_failure_not_silent_clean`
  - `audit_repo_surfaces_ai_failure_streaming`
  - `audit_repo_treats_a_total_refusal_as_failure_not_a_clean_scan`
  - `audit_repo_discloses_a_single_refused_pass_as_a_failed_pass`
  - `audit_repo_tags_findings_with_the_recommended_option_for_a_multi_option_rule`
  - `audit_repo_emits_no_findings_for_a_not_applicable_rule`
  - `audit_repo_e2e_two_multi_option_rules_one_with_default_one_without`
  - `req_a5_4_audit_repo_emits_a_finding_for_a_violates_option_and_ledger_never_calls_it_healthy`
  - `req_a5_6_deviation_carries_numerator_and_denominator`
  - `req_a5_2_deviation_denominator_below_numerator_is_raised_to_the_numerator`
  - `req_a5_6_violates_option_rows_stay_defect_never_deviation`
  - `a1_objective_authorization_fault_stays_defect_but_still_counts_as_a_departure`
  - `a1_other_users_phrase_marks_a_hygiene_rule_row_a_defect`
  - `req_a5_3_audit_repo_no_convention_yields_one_informational_row_never_n`
  - `no_engine_path_deletes_a_finding`
  - `req_a5_5_audit_repo_ships_convention_observed_for_a_clean_decided_rule`
  - `req_a5_6_audit_repo_emits_not_assessed_for_armed_rule_with_no_matching_files`
- `crates/server/src/ai_audit/tests/deep_routing_regressions.rs` (1, #524 (move), #526 (delete)):
  - `every_ai_tier_prompt_offers_and_defines_critical_severity`
