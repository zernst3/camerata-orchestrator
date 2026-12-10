# Mutation testing

Mutation testing changes the code in small ways (a `>` becomes `>=`, a function returns an empty
list) and checks that some test fails. A change no test notices is a "survivor": a place where the
tests would not catch a real bug.

## Runs so far

| Crate | Date | Result | What was done |
|---|---|---|---|
| camerata-checks | 2026-10-22 to 23 | 6,380 mutants: 2,062 caught, 44 missed, 93 timeouts, 4,181 unviable; catch rate 97.9% (caught / caught + missed, timeouts left out) | the figure the README quotes; cargo-mutants 27.1.0, about six hours, the crate's own tests only. The 44 misses were ledgered for follow-up (26 in client-facing checkers, 18 minor) |
| camerata-rules | 2026-10-28 | 64 survivors | `crates/rules/tests/mutation_kills.rs` kills the real ones |
| camerata-secrets | 2026-10-28 | survivors in `detect.rs` and `firebase.rs` (count not recorded) | `crates/secrets/src/tests/` detector_edges.rs, firebase_spans.rs, twin_boundaries.rs and json_walk.rs |
| governed-run push guard (#415) | 2026-12-04 | `governed_push.rs` plus the two run push steps (`publish_implementation`, `publish_resolution`): 4 caught, 2 unviable, 0 missed | cargo-mutants 27.1.0 generates only whole-function mutants here; the two engagement checks inside `governed_run_push` were removed by hand for the failing-first run, and nine tests failed. The run's name filter also matched two `DriverControls` field mutants in `execute_dev_implement_run` that this change does not touch; the filtered tests do not cover them |
| Fix states (#404) | 2026-12-06 | `crates/app-core/src/fix_state.rs`: 56 mutants, 50 caught, 0 missed, 0 timeouts, 6 unviable; catch rate 100%. The first run, before review round 1, was 47 mutants, 42 caught, 0 missed, 5 unviable | cargo-mutants 27.1.0, nextest as the test tool, about 6 minutes. No survivor: the rule table and the exhaustive sweep over the evidence enums in `fix_state_tests.rs` and `fix_state_sweep_tests.rs` caught every mutant. The unviable ones replace a return value with a default the type does not have |
| inspection schedule record and store (#491) | 2026-12-06 | `crates/app-core/src/inspection_schedule.rs`: 44 mutants, 38 caught, 6 unviable, 0 missed. `crates/server/src/schedules.rs`: 30 mutants, 18 caught, 12 unviable, 0 missed | cargo-mutants 27.1.0, `--in-place`. The app-core run used the crate's own tests (85 seconds); the server run filtered to `--lib schedules::` (51 minutes), since the whole server suite per mutant would take hours. Every unviable mutant replaces a return value with `Default::default()` on a type that has no `Default` |
| schedule command line and live facts (#491) | 2026-12-09 | `crates/cli/src/schedule_cmd/record.rs`: 24 mutants, 21 caught, 3 unviable, 0 missed. `crates/api-types/src/limits.rs`, the scheduled spend limit (`--re` on its key and accessor): 4 mutants, 3 caught, 1 missed; the miss deletes the Agent turns row's `retired_consts` field, which the name filter matched and this change does not touch. `crates/server/src/schedule_facts.rs` and the store's lock (`os_lock`, `lock_file`, `ScheduleStore::change`): 17 mutants, 9 caught, 7 unviable, 1 missed; the miss was the no-keychain seam's value check inside `live_key_check`, now `no_keychain_seam` with `the_no_keychain_seam_is_on_only_for_the_value_one`. Its rerun (`--re` on `no_keychain_seam` and `live_key_check`): 4 mutants, 3 caught, 1 unviable, 0 missed. Nothing left missed in this change. | cargo-mutants 27.1.0, `--in-place`; the CLI run filtered to `--lib schedule_cmd` (19 minutes), the limits run to `--lib limits`, the server run to `--lib schedule` (74 minutes). Every unviable mutant replaces a return value with `Default::default()` on a type that has no `Default`. `live_key_check` itself runs the real key reader or credential store, so only its seam decision is unit tested; its store path is covered end to end by `crates/cli/tests/schedule_record_cli.rs` |
| rule corpus fail closed (#628) | 2026-12-06 | scoped to the changed functions (`unloaded_rule_files`, `load_corpus_for_scan`, `refuse_unloaded_rules`, `join_plain`, `InspectionStore::refuse_unloaded_rules_for_run`, `export_rules::rules_for_run`, `build_product_package_with_stem`, `SnapshotRefusal::code` and its `Display`): 25 mutants, 19 caught, 3 missed, 3 unviable on the first run. The 3 misses were the two halves of the ledger test in `unloaded_rule_files` (`\|\|` to `&&` and each `==` to `!=`); `either_ledger_mark_refuses_and_another_skip_does_not` kills them, and the rerun of that function caught 9 of 9. Final: 22 caught, 0 missed, 3 unviable (each a `Default::default()` for a type with no default) | cargo-mutants 27.1.0, `--in-place` with incremental builds, the build and the tests limited to `crates/server/tests/corpus_fail_closed_e2e.rs` (`--cargo-arg=--test=corpus_fail_closed_e2e`), about 21 minutes for both runs. Not mutated: the `SnapshotRefusal` arm added to `gated_release` in `lib.rs` (a whole-function mutant of that route would rebuild far more than this change), which no app route reaches today because each reads its rules through `rules_for_run` first; the command line's own check in `inspect_cmd.rs` is held by `crates/cli/tests/inspect_corpus_fail_closed_e2e.rs` |
| rule corpus fail closed, round 2 (#628) | 2026-12-07 | scoped to the functions round 2 changed (`load_corpus_for_scan`, `corpus_folder_failure`, `review_corpus_with_problem`, `CorpusProblem::into_message`, `load_review_corpus_checked`, `load_review_corpus_strict`): 24 mutants, 19 caught, 0 missed, 5 unviable (each a `Default::default()` for a type with no default). The empty folder check (`&&` to `||`), the walk failure named as the folder (`==` to `!=`) and the deleted `NotLoaded` arm that keeps the refusal unwrapped are each caught | cargo-mutants 27.1.0, `--in-place --cap-lints false` (the default lint cap rebuilds the whole workspace under new flags), tests limited to `corpus_fail_closed_e2e`, `fix_decision_export_critical_e2e` and `corpus_load_failure_e2e`, in two runs (the first stopped at a time limit after 13 mutants, the second tested the rest). The filter also took four field deletions in `set_escalation_budget` and `set_sample_size` (the same file, settings code this change does not touch and these tests do not drive); they were missed and are outside this scope |
| run store lock order (#644) | 2026-12-06 | `run_store.rs`, the changed functions only (`--re` on `liveness_of`, `lock_file_is_empty`, `RunLock`, `lock_saved_run`, `load_record`, `load_record_bytes`, `no_saved_run`, `dir_of`, `RunStore::open_with`, `open_locked`, `restore_run_json_as_opened_on_drop`, `record_as_opened`, `record_release_from_app`, `check_resume_as`, `open_for_resume`, `open_for_rerun`, `prune_runs_in`): 52 mutants, 32 caught, 2 missed, 0 timeouts, 18 unviable. After the fix for the two misses, a rerun of `liveness_of` and the new `liveness_from_content`: 8 mutants, 4 caught, 0 missed, 4 unviable. Nothing left missed | cargo-mutants 27.1.0, `--in-place --test-tool nextest --cargo-arg=--lib`, the run store, run import and cockpit resume tests of `camerata-server`, about 90 minutes. Both misses were in the fallback for a lock that cannot be probed (heartbeat age and process check), which no test reached; it is now `liveness_from_content` and `run_store/tests/lock_order.rs` kills both. Unviable: a `Default::default()` for a type with none and `+` or `/` between two times |
| run store lock order, review round 2 (#644) | 2026-12-07 | `run_store.rs` and `run_store/recheck.rs`, the functions round 2 changed (`--re` on `RunLock::acquire`, `RunLock::take`, `lock_saved_run`, `restore_run_json_as_opened_on_drop`, `open_for_resume`, `open_for_rerun`, `prune_runs_in`, `opened_as_checked`): 28 mutants, 19 caught, 2 missed, 7 unviable. After two new tests, a rerun of `lock_saved_run` and `prune_runs_in`: 17 mutants, 16 caught, 0 missed, 1 unviable. Nothing left missed | cargo-mutants 27.1.0, `--in-place --test-tool nextest --cargo-arg=--lib`, the run store, run import and resume tests of `camerata-server` less the two 30k-site calibration tests (about 25 minutes each in a debug build, and no run store code of theirs changed) and the two root-only recheck tests, about 85 minutes in all. The recheck's comparison is now `opened_as_checked`, and all four of its mutants are caught (review nit 7). The name filter also matched two mutants outside these functions, neither in code this PR changes: a field of `ReportVersion` in `recheck_saved_run` (caught) and the `cost_complete` field of `ActualUsage` in `add_spend` (missed). Unviable: `Default::default()` for types with none |
| wallet key material (#856 story 3: `crates/secrets/src/key_material.rs`) | 2026-12-07 | 89 mutants: 72 caught, 16 missed, 1 timeout, 0 unviable. Rerun of the 16 after the kill tests (`--iterate`): 17 mutants, 14 caught, 2 missed, 1 timeout. Both left are ledgered as equivalent below (86 caught over 88 caught and missed, 97.7%) | cargo-mutants 27.1.0, nextest, the crate's own tests, about 20 minutes and 5 minutes. The timeout is `-=` becoming `/=` in `floor_boundary`, which loops forever. `crates/secrets/src/tests/key_material.rs` kills the other 14. Round 3 (2026-12-09), on the code after review round 3: `key_material.rs` whole file, 114 mutants: 96 caught, 6 missed, 5 timeouts, 7 unviable. Two new tests (`a_key_on_a_line_after_a_long_line_is_not_hidden_by_a_public_name_on_the_line_above`, `a_fragment_after_a_long_line_masks_a_key_the_public_name_above_does_not_describe`) killed the two `fragment_hex_runs` misses at the first `+` of its line start (`--iterate`); 4 equivalents remain, ledgered below (98 caught over 102 caught and missed, 96.1%). The 5 timeouts are the same hang in `floor_boundary` (four mutants) and `value.end * VOCABULARY_AFTER` in `is_wallet_key`, which makes `floor_boundary` loop; a hang is the catch. `redact.rs` (`redact_fragment`, `redact_fragment_for_client`, `mask_fragment_hex`): 12 mutants, 8 caught, 4 missed, all four on `redact_fragment_for_client` returning a constant, killed by `the_client_fragment_keeps_the_text_around_the_masked_key`; rerun 4 of 4 caught. Gateway `key_material_refusal`: 2 mutants, 2 caught. Not run: `joints::unresolved_findings` (the server crate; its red test fails without the whole-file redaction) |
| long network wait test keys (#830) | 2026-12-08 | one hand-made mutant, the long network wait removed (`NETWORK_WAIT_STEPS[..0]` in `NetworkWait::run`, so a dropped call ends at once as if its wait ran out): the three test sleepers keyed on the wait's one minute step all fail (`the_cockpit_stop_during_a_network_wait_sends_nothing_more`, `the_synchronous_route_waits_out_a_brief_drop_and_finishes_like_an_uninterrupted_run`, `a_stop_during_the_synchronous_routes_network_wait_sends_nothing_more`). The base's job path test, keyed on the 30 second step, passed under the same mutant. Round 2, two more hand-made mutants. The Stop never reaching a waiting call (`self.wait.stop()` deleted in `RunControl::stop`, `operator_stop.rs`): `the_cockpit_stop_during_a_network_wait_sends_nothing_more` fails, 31 calls sent against 15 at the Stop (16 resends of the dropped fix call); its round 1 sleeper, which held the one minute step for only a yield, passed under it. The agent finder's network steps removed (`NETWORK_WAIT_STEPS[..0].len()` in `send_with_retry`, `api_agent.rs`): `the_cockpit_stop_during_the_agent_finders_network_wait_sends_nothing_more`, now keyed on the one minute step, fails (no finder request waited out the network) | by hand, not cargo-mutants: each mutant is one line, applied, the named `camerata-server` tests run, then reverted. The waits the first mutant run recorded were 2, 8 and 30 seconds: the transport's quick retries pass through the same test sleeper, which is why a sleeper keyed on 30 seconds proves nothing about the long wait. The job path sleeper now holds the one minute step past the count taken at the Stop and asserts the Stop woke it, so a resend after the Stop lands after the count |
| due decision and slot claim (#492) | 2026-12-07 | Round 1: app-core `schedule_due.rs`: 53 mutants, 34 caught, 8 timeouts, 9 unviable, 2 missed. The 8 timeouts each make the month walk loop forever (a month that never moves, or a slot time that never counts), so the hang is the catch. The misses: the `Debug` form of `DueFacts` (`the_facts_print_what_they_hold_but_the_liveness_function` kills it) and one equivalent, ledgered below. Server, the claim and the locked write (`for_due`, `ClaimError`, `claim`, `claim_text`, `locked_append`, `append_text`): 8 mutants, 3 caught, 5 unviable, 0 missed. Round 2 (review fixes): app-core `DueFacts`, `Due::lines`, `Due::missed_lines`: 5 mutants, 3 caught, 2 unviable, 0 missed; server `claim_text` (the superseded month): 6 mutants, 4 caught, 1 unviable, 1 missed, equivalent and ledgered below. Review round 2 (the all-or-nothing claim, torn lines anywhere, the stopped run): server `check_one_decision`, `month_of`, `claim_text`, `is_cut_off`, `parse_history`, `append`, `claim` and the two error `Display` forms: 31 mutants, 27 caught, 3 unviable, 1 missed (the superseded check again, equivalent and ledgered below); app-core `stopped_run`, `standing`, `slot_states`: 13 mutants, 10 caught, 3 unviable, 0 missed. A hand mutant cargo-mutants does not make, the `file.lock()` call taken out, fails six claim tests (the three thread races, the two-process race and both held-lock tests) | cargo-mutants 27.1.0, `--in-place`, nextest; app-core with the crate's own tests (7 minutes; review round 2 under 2 minutes), the server with `--cargo-arg=--lib` and the library tests named `schedule_history` (about 10 and 8 minutes; review round 2 about 50 minutes over two runs, the second with `--iterate`). Every unviable mutant is a `Default::default()` for a type with none |
| Fix work counts (#412) | 2026-12-07 to 08 | `crates/server/src/fix_work_counts.rs`, the whole file on the round 3 code: 192 mutants, 185 caught, 2 missed, 0 timeouts, 5 unviable; catch rate 98.9% (185 caught over 187 caught and missed). The 2 missed were `StateCounts::fixed` with `-` turned to `+` in `delivered - delivered_not_verified` and in `merged - merged_not_verified`: `check` still refused the tampered counts, but by a later check, not as more fixed findings than findings in a fixed state. `a_delivered_or_merged_not_verified_finding_marked_fixed_is_more_than_the_fixed_states` kills both, and the rerun of `StateCounts::fixed` caught 10 of 10. Nothing left missed | cargo-mutants 27.1.0, `--in-place --cap-lints false --cargo-arg=--lib`, nextest with `-E 'test(/fix_work_counts/)'` (the library tests only, as before), one job, about 3 hours 20 minutes (about 65 seconds a mutant). This replaces the partial round 2 run (30 of 148) and the round 1 run (98 mutants, 0 missed). The unviable ones replace a return value with a default the type does not have (`WorkState::of`, `fix_work_counts`, `finish`, `sealed_by_key` and `holding_of`) |
| release gate PDF guard (#281, PR 846 round 2) | 2026-12-07 to 08 | `crates/server/src/release_gate.rs`, the whole file: 50 mutants. First run: 44 tested (27 caught, 3 missed, 14 unviable) before its two hour limit; the 3 misses were the no-tree README sentence's insert point (`+` to `-` and `+` to `*`) and `ReleasedZip::package_record` returning a default. Rerun with `--iterate` after the new test (the 3 misses and the 6 untested): 7 caught, 1 missed, 1 unviable. Final: 34 caught, 15 unviable, 1 missed, 0 timeouts; the one missed is killed by an existing test outside the run's filter (below) | cargo-mutants 27.1.0, `--in-place --cap-lints false --test-tool nextest --cargo-arg=--lib`, the server's `release_gate::` tests plus `report_export::tests::whole_file` and `report_export::addition_tests` (which compile through the test wrapper), less the root-only `operator_path_tests::the_gate_refuses_the_operators_home_directory_on_every_surface` (it fails in the baseline when the tests run as root); the rerun added `client_source::e2e_tests::export_product_works_after_restart_and_records_package`. About 2 hours and 35 minutes. Every unviable mutant is a `Default::default()` for a type with no default |
| inspection date fixed at run start (#780) | 2026-12-07 | scoped to the changed functions (`--re` on `scan_instant`, `require_inspection_date`, `stamp_inspection_date`, the run clock and the two refusal types' `Display`, in `run_clock.rs`, `run_store/inspection_date.rs`, `report_export/classification.rs` and `release_gate.rs`): 31 mutants, 14 caught, 1 missed, 16 unviable. The miss was `honoured -> true`, which the crate's own unit tests cannot see (they always honour the fixed clock); `crates/server/tests/run_clock_offline_gate.rs` links the library as the binary does and kills it, and a rerun of `honoured` caught 3 of 3. Final: 15 caught, 0 missed, 16 unviable | cargo-mutants 27.1.0, `--in-place --cap-lints false --test-tool nextest --cargo-arg=--lib`, tests filtered to the inspection date, run clock, scan instant, report version, marking, scorecard and export context tests, 42 minutes; the rerun used `--cargo-arg=--test=run_clock_offline_gate`. The file filter also took 11 field deletions in `apply_zero_finding_evidence_check` (the same file, code this change does not touch and these tests do not drive); all 11 were missed and are outside this scope. Not mutated: the stamping calls in `inspect_cmd.rs` and `lib.rs` and the field set in `RunStore::create`, which the kill and resume tests, the cockpit "Run what remains" test and `the_run_record_saves_the_start_and_a_resume_after_midnight_keeps_it` hold. Unviable: a `DateTime` built from a default the type does not have |
| run start, stop and resume (#622, #634, #851, #852) | 2026-12-09 | Server, the changed functions (`cancel_each`, `new_run_preflight`, `new_run_estimate`, `plan_refusal`, `never_resumed`, `resolve_run_to_resume`, the restart's `spend_checks` field in `run_restart_start`): 36 mutants. First run: 26 tested before its two hour limit (20 caught, 5 missed, 1 unviable). The 5 misses: `!=` to `==` in the canceling list cleanup of `cancel_each` (one batch's answer dropped a still hanging cancel from the list, so a forced exit never asked for it again), the `at` stamp of the report in `RunControl::stop` and in `cancel_reachable` and the two blank model filters in `new_run_estimate` (a picked model was ignored). `a_cancel_that_answers_leaves_a_hanging_cancel_for_the_forced_exit_to_ask_again` and `an_app_inspection_on_picked_models_saves_the_estimate_for_those_models` kill them. Rerun with `--iterate` (the 5 misses and the 10 untested): 10 caught, 5 missed. Final: 30 caught, 5 missed, 1 unviable, 0 timeouts; every mutant in a function this change touches is caught; the 5 missed are outside it (below). CLI, `StopSignal` and `Signals` in `operator_stop.rs` and `listener.rs`: 8 mutants, 6 caught, 2 unviable, 0 missed | cargo-mutants 27.1.0, `--in-place`, nextest. Server: `--lib` with the tests named `operator_stop`, `preflight`, `resume_latest`, `restart_spend` and `app_preflight_plan`, about 71 minutes for the rerun. The name filter also took 5 field deletions in `run_resume_start`, `onboard_audit_start` and `AuditReq::run_controls` (`resume_run`, `spend_checks`, `scope`, `clone_judge_model`, `fix_model`): code this change does not touch, held by tests outside the filter; all 5 were missed here and are outside this scope. CLI: `--lib` and `--test inspect_stop_signal_e2e` (real signals to a child process), 7 minutes. The `SIGHUP` arm of the listener's select and the catch of a panicking cancel are not mutants cargo-mutants makes; the red run of this change (the base code, without either) is that hand mutant: the new tests fail on it. The restart's `spend_checks` field deletion is a cargo-mutants mutant and is caught. Unviable: `Default::default()` for a type with none. Round 2 (2026-12-09, the nohup check and the closed terminal): `operator_stop/hangup.rs` and `Signals` in `listener.rs`: 31 mutants, 22 caught, 7 missed, 2 unviable on the first run. The one missed on Linux, `&&` to `||` in `Signals::next` (any first signal moved the terminal to `/dev/null`), is killed by `a_sigterm_leaves_the_terminal_where_it_was`; its rerun caught it. Final: 23 caught, 6 missed, 2 unviable. The 6 left missed are the `ps` reader and the non-unix stub, code compiled only off Linux: a Linux build never runs them. Their parser, `ps_mask`, is unit tested. Tests: `--lib` and `--test` `inspect_stop_signal_e2e` and `inspect_hangup_e2e` (`--cargo-arg`, so each mutant builds only those), 14 minutes. Round 3 (2026-12-10, the `sigaction` read): `crates/sighup-probe` (`-p camerata-sighup-probe`, its own tests): 7 mutants, 5 caught, 2 missed, under a minute; the 2 missed are the non-unix stub's `Some(true)` and `Some(false)`, code a Linux build does not compile. `ignored_at_start` and `ignored` in `operator_stop/hangup.rs` (`--lib` and `--test inspect_hangup_e2e`): 5 mutants, 5 caught, 4 minutes. The `ps` reader and its 6 misses are gone with it |
| rule index follow-ups (#885) | 2026-12-08 | six hand-made mutants, all caught. Three are the code before the change, run as the red tests: the model fix appended to every refusal (`a_cockpit_resume_refused_for_the_rule_index_shows_only_that_refusals_fix`, `a_rule_index_refusal_on_resume_carries_only_its_own_fix`), the rule index note on an engine run (`an_engine_run_holds_the_rule_index_without_a_note`) and the figures written to the runner notes (`a_not_applicable_answer_from_the_index_alone_needs_no_follow_up`). Three more on the new code: the model fix dropped from `RunModelsRefusal::worded` (named `with_model_fix` in round 1), the rule index checked before the models in `refusal_for_run_models` (both killed by `a_refused_model_is_a_model_refusal_and_takes_the_model_fix`) and the per repository replace removed from `ScanLedger::record_finder_rule_index` (killed by `the_rule_index_figures_are_kept_once_for_each_repository`). Round 2: the round 1 wording of a resume refused for the rule index (the fresh start's `RULE_INDEX_REFUSAL`) was the red run of the two resume tests, and the two fixes passed to `worded` swapped is killed by `a_resume_on_a_client_engagement_with_the_rule_index_kept_on_is_refused` | cargo-mutants was not run: the change is three small branches and a setter, and each mutant was made by hand and run against the module's tests (`--lib -- client_lock::` and `-- scan_ledger::finder_rule_index_tests`) |
| client engagement run hold (#913) | 2026-12-09 | twelve hand-made mutants, all caught or held by a second check. The code before the change is the red run: 10 of the 12 new `client_run_hold` server tests and 4 of the 10 UI tests failed. In `RunEngagement::refuse` and `RunEngagement::active`: the repository loop removed (killed by `a_client_repository_under_an_internal_project_is_refused`, `an_internal_project_listing_a_client_repository_is_refused` and `the_decision_reads_the_project_and_the_repositories`), an unreadable store read as no active project (`a_project_store_that_cannot_be_read_refuses_every_start_route`), an unknown project id let through, a unit repository that is not a plain owner/repo let through and a repository no project lists let through (each killed by `the_decision_reads_the_project_and_the_repositories`) and the project's own Client engagement setting ignored (round 1 caught only by `a_client_engagement_refuses_the_cli_only_runs`, because the rig's client project also lists a client repository; a client project that lists none was added to `the_decision_reads_the_project_and_the_repositories`, which then fails too). At the entry points: the route check off (the five refusing route tests fail on their 409), the PR resolve, update branch, investigation start and investigation resume checks each off (killed by `the_pr_resolve_run_refuses_at_its_start`, `the_update_branch_run_refuses_before_any_git_write`, `the_investigation_run_refuses_at_its_start` and `the_investigation_resume_refuses_before_the_driver`). Held by a second check: the check in `spawn_investigation_agent_run` taken out, the run still reaches `execute_investigation_run`, which refuses it with the same notice before the live mode check; the route tests refuse before either. Round 2 (EM ruling on PR 938): the route read the repository with `UowStore::get` only, so a client repository story not stored yet passed the route check; that code was the red run of `a_client_repository_story_not_stored_yet_is_refused_before_anything_starts` (`/pr/resolve` answered 400, not 409). Round 3 (EM ruling round 2): the code before the change read neither the project that made the unit nor its Intake scope; it is the red run of `a_unit_made_under_a_client_engagement_is_refused_under_an_internal_project` (`/pr/resolve` answered 400, not 409) and `the_decision_reads_the_unit_project_and_its_scope` (a unit of a deleted project passed). Each of the three new branches (the making project a client engagement, the making project gone, the scope repositories) fails one of the two | by hand, not cargo-mutants: each mutant is one line, applied, the `camerata-server` tests named `client_run_hold`, `credentials_engagement::a_client_engagement_refuses_the_cli_only_runs`, the investigation route tests in `runs_feedback` and the run modules' own tests run, then reverted |
| session ids for deletion follow-ups (#890, #902, #923) | 2026-12-09 | five hand-made mutants, all caught. Three are the code before the change, run as the red tests: the session snapshot after stage 1 only in `camerata inspect` (`a_finished_command_line_run_records_its_stage_two_sessions_on_the_report`), no project list on `llm_for_project` (both `dev_console_sessions_tests`), and the id fallback for a retried file with a real path in `carry_forward` (`a_new_file_of_a_recorded_id_that_the_retry_cannot_remove_keeps_the_record_failed`, `a_recorded_file_still_on_disk_is_never_settled_by_another_file_of_its_id`). Two more: the walked-past settle removed (caught by `a_recorded_file_removed_by_hand_settles_when_the_retry_clears_its_id_elsewhere`) and `gone_from_disk` always true (caught by `a_recorded_file_still_on_disk_is_never_settled_by_another_file_of_its_id`). The unsorted session walk is not caught every time: the acceptance test needs the new file to be walked first. Round 2 (EM ruling): two more, the code before the change, both caught: the pattern branch with no `gone_from_disk` check (`a_pattern_item_never_settles_a_recorded_file_still_on_disk_behind_a_link`, `a_pattern_item_never_settles_a_recorded_file_when_the_claude_folder_cannot_be_read`) and a list removed without being read again (`a_session_listed_after_the_plan_keeps_the_projects_list_until_it_is_removed`) | by hand, one mutant at a time; `client_source::session_id_fallback_tests` and `session_list_round2_tests` (26 tests) per mutant |
| a test never touches the real state folders (#632) | 2026-12-10 | six hand-made mutants, all caught. The binary a test started redirected like a test binary (the base's code, the red run) fails `a_binary_started_by_the_test_harness_never_moves_a_home_folder_outside_temp`, `a_binary_started_through_the_offline_helper_without_a_state_folder_refuses`, `a_binary_a_test_started_refuses_one_real_folder_serving_as_both_defaults` and the unit test `the_test_guard_redirects_a_test_binary_and_refuses_a_binary_a_test_started`. The helper's mark not read by the resolver fails the helper test; the mark not set by `offline_command` fails it too, with `the_spawn_helper_marks_the_command_as_started_by_a_test`. The temp folder exemption dropped fails the unit test. The refusal exiting 1 instead of its own code fails the three spawn tests. The guard asked after the one folder shortcut in `settled` fails `a_binary_a_test_started_refuses_one_real_folder_serving_as_both_defaults` | cargo-mutants was not run: each mutant is one line, applied by hand, the `camerata-api-types` `state_dir` tests, the `camerata-test-env` library tests and `crates/cli/tests/spawned_binary_gets_a_temp_state_dir.rs` run, then reverted |
| report truth after a provisioning stop and for a rule with findings from another check (#910, #911) | 2026-12-09 | six hand-made mutants, all caught. The stop path returning without `finish_preview_pass` (the base's code, the #910 red run) fails `a_provisioning_stop_returns_a_report_with_no_ran_row_for_a_tool_that_never_ran`. The shared row text never used in `reconcile_external_tool_ledger` fails four `other_check_row_text` tests (ledger row and disclosure, PDF, workbook, failed tool). The failed tool's per rule line dropped fails `a_failed_tool_keeps_its_failed_part_and_the_rule_gets_its_own_line`. The leading "Not reviewed: " kept in the cell state fails `the_ledger_row_and_the_disclosure_say_the_findings_came_from_another_check` (the cell label read it twice). The integrity gate's check removed fails `the_integrity_gate_reads_the_text_as_a_tool_that_did_not_run` (the text read as `Unrecognised`). The PDF line's own form removed fails `the_pdf_prints_the_text` | cargo-mutants was not run: each mutant is one line, applied by hand, the server tests named `provisioning_stop_tool_rows`, `other_check_row_text` and `outage_tool_rows` run, then reverted. The builder's singular and plural forms are held by its own tests in `camerata-api-types` (`not_checked.rs`). Round 2, three more, all caught: the project row not explained by the stop (`PreviewStopped::explains`) and the stopped repository left out of the unfinished list each fail `the_reason_names_the_stop_on_every_row_it_left_unchecked`; the merged count taken as the largest repository's instead of the sum fails `the_merged_row_counts_the_findings_of_every_repository` (the (1, 1) case) |
| one lock per session list (#940) | 2026-12-10 | five hand-made mutants, all caught. Two are the code before the change, run as the red tests: no lock taken at all (every test in `client_source::list_lock_race_tests`, `run_store::tests::prune_sessions::cleanup_keeps_a_run_whose_list_names_a_session_written_while_it_was_removed` and `session_sink::list_lock::tests::a_second_writer_waits_while_the_first_appends`) and a taker that keeps a lock whose file was removed under it (`a_writer_waiting_on_a_removed_lock_file_takes_the_new_one`). Three more: the writer takes no lock while the deletes do, the deletes take none while the writer does (each caught by all five race tests) and the lock file left behind after the list is removed (caught by the two `keeps_it_and_reads_failed` / `keeps_it_and_the_project` retries). Round 1 (EM ruling): the code before the change, a run's list created its folder, run as the red tests (`a_write_to_a_removed_runs_list_is_refused_and_never_brings_the_folder_back`, `writers_to_a_runs_list_during_and_after_the_project_delete_are_refused`) | by hand, one mutant at a time; the five race tests per mutant, and `--lib -- session_sink::list_lock` for the llm crate |
| Not reviewed text chosen from the final rows (#937) and a repeatability pass refused by name (#939) | 2026-12-10 | hand-made mutants, all caught. The code before the change, run as the red tests: no restate at the seal or in the overlay (the four `other_check_row_text_final` tests of the seal and the export fail), no restate on the app engine paths (`settle_for_the_app` without it: `the_report_both_app_engine_paths_save_reads_from_the_final_rows` fails; the job path's three settle calls back in `lib.rs` in place of the shared function: `both_app_engine_paths_end_with_the_one_settle_function` fails; the four others pass in both), no dedupe of a restated line (`a_carried_line_for_the_same_rule_is_listed_once`), no count assertion in the builder (`the_builder_refuses_a_count_of_zero`) and no repeatability check (the three `inspect_repeatability_pass_refused` tests read the old "did not save the arguments" sentence) | cargo-mutants was not run: each mutant is the base's code for one function, applied by hand and the named tests run, then reverted |
| report export | not yet run | | open item in the repo hardening work order |
| one place grouping and one class (#285) | 2026-12-07 | 41 mutants: 34 caught, 0 missed, 0 timeouts, 7 unviable; catch rate 100% (caught over caught and missed) | cargo-mutants 27.1.0, `--in-place`, about three hours over two sittings (the first stopped after 24 mutants and `--iterate` ran the other 17). Targeted with `--file` on `review_tree/places.rs` and `report_export/marking.rs` and `--re` on the grouping and the class mapping (`group_by_place`, `places_of`, `merge_places_where`, `PlaceMergeBlock::of`, `place_key`, `class_of_bucket`, `place_precedence`, `class_of_place`, `class_of_fix`, `FixClass::is_for_action`, `fix_order_word`), the server's library tests filtered to `review_tree report_export xlsx_export`. No survivor, so no new test; the seven unviable mutants do not compile (a `Decision` built without its `revoked_at` field, and default values for types that have none: `PlaceNode`, `Place` and a generic row) |
| integrity gate | not yet run | | open item in the repo hardening work order |
| child process reaping (#82) | 2026-12-07 | `sweep_leftover_empty_cwds_in` and `sweep_leftover_empty_cwds`: 10 mutants, 10 caught (3 missed before the symlink and start-up tests). `cargo_check_command`: 3 mutants, all unviable. `server_process.rs` not run | see "Child process reaping" below |
| camerata-ai-detect (AI detection, #370 and #723) | 2026-12-04 | 237 mutants: 201 caught, 2 missed, 18 timeouts, 16 unviable; catch rate 99.0% (caught over caught and missed: the 18 timeouts and 16 unviable are left out). 2026-12-05 rerun of `string_literals` after the escaped character literal fix: 45 mutants, 37 caught, 0 missed, 8 timeouts. 2026-12-06 rerun after the `'\''` fix: the same 45, 37 caught, 0 missed, 8 timeouts. One survivor is left, ledgered as equivalent below | cargo-mutants 27.1.0, about 18 minutes, the crate's own tests only. The first run (240 mutants) missed 13; `crates/ai-detect/src/tests/edge.rs` kills 11 of them and `find_bytes` lost a guard no caller can reach. Every timeout is a mutant that makes the lexer loop forever |
| camerata-checks `model_calls` (model call sites, #458) | 2026-12-07 | Round 2 run over every file of the module: 774 mutants: 527 caught, 55 missed, 0 timeouts, 192 unviable in the first run. After `model_calls/tests/mutation_kills_round2.rs` and the new review tests, reruns of the misses caught 41 of the 55. Final: 568 caught, 14 missed, 192 unviable; catch rate 97.6% (caught over caught and missed). The 14 are ledgered as equivalent below. Round 1 (2026-12-06, six files): 526 mutants, final 388 caught, 9 missed, 129 unviable | cargo-mutants 27.1.0 on all eleven files, `mod.rs` and `table.rs` included, in two shards of about 41 and 34 minutes, then reruns of the misses of 8 and 9 minutes. In `table.rs` the rows are mutated too: each row fills its fields over `sdk(...)` defaults, so a mutant can delete a field, and a test reads every row by a call. Round 3 (2026-12-07: scope of a reassigned client, duplicate keys and spreads, the other cloud clients, the shared-variable reason, class-body and wildcard writes) has not been mutation-run yet; the counts above are round 2's. #872 (2026-12-10) adds pinning tests for the three branches round 3 added without one (the parameter arm and the nested-function skip of `function_declares`, the exact-module arm of `from_listed_sdk`), each checked by applying the mutant by hand: `model_calls/tests/silent_drops.rs`, `pin_*` |
| agent finder rule index (#787) | 2026-12-07 | 43 mutants: 41 caught, 1 missed, 1 timeout; catch rate 97.6% (caught over caught and missed, the timeout left out). Rerun of the missed one after the fix: caught | cargo-mutants 27.1.0 with `--in-diff` on the change, narrowed to the read check and the rule files (`check_with_shown`, `rule_file_paths`, `rule_file_stem`, `Checklist::rule_files`, `is_rule_file_path`, `is_engine_text_path`, `rules_message`), the agent finder's own tests only (`--lib -- agent_finder::`). About 68 minutes with two jobs. The miss was the guard that renames an id of only dots (`.` or `..`) to `rule_...`; `an_id_of_only_dots_gets_a_named_file_never_a_dot_file` now kills it. The timeout is `delete !` in `rule_file_paths`, which makes the loop that keeps file names unique never end. The run used `TMPDIR` outside `/tmp`, because a CLI agent test refuses a room folder under `/tmp` and cargo-mutants otherwise copies the tree there |
| schedule history (#493) | 2026-12-06, round 2 2026-12-07 | Round 1: app-core `schedule_history.rs`: 84 mutants, 65 caught, 0 missed, 19 unviable. Server `schedule_history.rs` (the run mapping and the store): 38 mutants, 31 caught, 0 missed, 7 unviable. Round 2 (the #271 transitions, the folder sync): app-core `schedule_history.rs` again: 82 mutants, 63 caught, 0 missed, 19 unviable. Server, the changed store functions (`append_text`, `open_to_append`, `missing_folders`, `folders_to_sync`): 25 mutants, 19 caught, 4 missed, 2 unviable; the 4 were in the untested branch for a file created by another writer between two opens, so `open_to_append` now tries `create_new` first and opens the existing file only on AlreadyExists. Its rerun: 5 mutants, 2 caught, 1 missed, 2 unviable. The one left is ledgered as equivalent below | cargo-mutants 27.1.0, `--in-place`, nextest; the app-core runs used the crate's own tests, the server runs the server library tests named `schedule_history` (round 1 about 68 minutes; round 2 55 and 9 minutes). The run mapping did not change in round 2 (docs only), so its round 1 result stands. The first app-core run missed 6 (Display forms and two accessors); `the_plain_forms_are_the_values_themselves` kills them |
| AI pattern rules (#371: `crates/checks/src/ai_app/patterns/`) | 2026-12-06 | 230 mutants: 141 caught, 53 missed, 36 unviable, 0 timeouts. Rerun of the 53 after the kill tests: 49 caught, 4 missed, all four ledgered as equivalent below (190 caught over 194 caught and missed, 97.9%) 2026-12-06 rerun after the round 2 and 3 changes (server data bodies, the call destination, the `apiKey` value, the runtime fact): 386 mutants in `browser_provider.rs`, `code.rs` and `runtime.rs`, each tested. 11 missed, all ledgered as equivalent below; 5 timeouts, each a mutant that makes a scan loop forever; the rest caught or unviable (that run's caught and unviable counts were not recorded). 2026-12-10 rerun after #839 and #945 (the destination read from top-level keys, the manifests and HTML entries asked for), on `browser_provider.rs` and `runtime/packages.rs`: 329 mutants; 308 tested before the two hour limit: 197 caught, 19 missed, 91 unviable, 1 timeout (`i *= 1` in `function_body_after`, which loops forever). Of the 19, 8 are the equivalents ledgered below, 8 were in `is_identifier` (removed: `initializer_of` only finds a declared name, so no input could reach them), and 3 were in the new destination code. Rerun of the changed functions and the 21 untested `runtime/packages.rs` mutants: 46 mutants, 44 caught, 2 missed; the `object_of` miss is killed by `bound_options_that_open_on_the_next_line_are_read` (checked by hand: the mutant fails it) and the other is equivalent. Final, on the code as merged: 218 caught, 9 missed (all ledgered as equivalent below), 91 unviable, 1 timeout; catch rate 96.0% (218 over 227 caught and missed) | cargo-mutants 27.1.0, about 22 minutes, `--in-place` on `runtime.rs`, `browser_provider.rs`, `code.rs` and `mod.rs`, the `ai_app::patterns` tests only. Every `runtime.rs` mutant was caught in the first run. The rerun took about three hours on a loaded machine in three passes (a first run stopped before its deadline, then two `--iterate` runs that test only what is missed or untested). Every `runtime.rs` mutant was caught again |
| Browser rule, Gemini case (#810: `crates/checks/src/ai_app/patterns/browser_provider/gemini.rs`) | 2026-12-07 | 125 mutants: 90 caught, 24 missed, 11 unviable, 0 timeouts. Rerun of the 24 after the kill tests: 22 caught, 2 missed, both ledgered as equivalent below (112 caught over 114 caught and missed, 98.2%) | cargo-mutants 27.1.0, `--in-place` on `gemini.rs`, the `ai_app::patterns` tests only, about 16 minutes, then `--iterate` for the rerun, about 3 minutes |
| Browser rule, Gemini case, rounds 2 and 3 (#810) | 2026-12-08 | `gemini.rs`, the functions rounds 2 and 3 added or changed (`--re` on `options_key`, `has_computed_key`, `binding_is_settled`, `unbound_receiver_class`, `foreign_names`, `read_then_callback`, `strip_word`, `read_pattern_entries`, `clients`, `import_bindings`, `read_binding_target`): 132 mutants, 112 caught, 18 missed, 2 unviable on the first run. After two new tests, a rerun of the 91 mutants in the functions that had misses: 85 caught, 6 missed. Review round 3 found 3 of the 6 survivors not equivalent; round 4 killed them and reran the changed functions (73 mutants: 71 caught, 1 missed, 1 unviable). Round 5 (only inline header and options literals count as shown) reran the changed functions with `--iterate`: 21 mutants tested, 19 caught, 1 missed, 1 unviable, with 72 earlier caught or unviable ones skipped. Round 6 (the whole-literal shape check `is_plain_object`, `options_key`): 36 mutants, 32 caught, 3 missed, 1 unviable; one new test on the bare shape check killed all 3 (`--iterate`: 3 tested, 3 caught). Final: the one survivor is equivalent and ledgered below | cargo-mutants 27.1.0, `--in-place --cap-lints false` with incremental builds, `--lib` tests of `camerata-checks` filtered to `browser_provider::gemini`, about 24 and 18 minutes for round 3's two runs, about 3 for round 5, about 6 and 1 for round 6. Unviable: `Default::default()` for a type with none |
| cross-run pairing (#534) | 2026-12-07 | `repeatability::pair_runs` and the agent finder note's `run_diff::diff_runs`: 18 mutants, 18 caught, 0 missed, 0 timeouts, 0 unviable | cargo-mutants 27.1.0 with `--file` on `repeatability.rs` and `run_diff.rs`, `-F 'pair_runs|run_diff.rs.*diff_runs'` and the server lib tests filtered to `run_diff`, `repeatability` and `match_runs`. Finding identity is the risk class: every operator of the site pass (same repo, path and rule, the window bound) and the note's pair bookkeeping is killed by a named test |
| repo folders a run saves (#592) | 2026-12-08, round 2 2026-12-08 | `crates/cli/src/inspect_cmd/repo_folders.rs` (`pinned`, `joined_to_current_folder`, `absolute_in`, `saved_args`, `check_saved_folders`): 7 mutants, 5 caught, 0 missed, 0 timeouts, 2 unviable (each an `Ok(Default::default())` for `InspectArgs`, which has no default). Round 2 adds `typed_as_dot` and `with_rename_advice` (the rewrite advice for an old `repo/...` pattern): the whole file again, 20 mutants, 18 caught, 0 missed, 0 timeouts, 2 unviable (the same two) | cargo-mutants 27.1.0, `--in-place --test-tool nextest --cargo-arg=--lib`, the `camerata` lib tests filtered to `repo_folders`, about one minute. The release gate's operator paths check is the risk class: the folders this module saves are the clone folders that check looks for. Both refusals (a relative saved folder, a saved folder that is gone), the join and the rewrite advice are killed by named tests in `repo_folders_tests.rs`. Round 2: `-f` on the file and `--cargo-test-arg=--lib`, about 13 minutes |
| container check runner (#671) | 2026-12-08 | `crates/checks/src/container_runner.rs` and `container_runner/{command,copy,policy,process,record,settings,stop}.rs`: 205 mutants, 165 caught, 21 missed, 2 timeouts, 17 unviable. After kill tests, an `--iterate` rerun of the 21 misses, the 2 timeouts and the mutants of the new code: 35 mutants, 29 caught, 2 missed, 3 timeouts, 1 unviable. The 2 left are equivalent: replacing `WorktreeCopy::close` with `Ok(())` still deletes the copy when it is dropped, and only the logged error is lost. Round 3 and 4 code (`stop.rs` guards, the engine probe, the secret-file rules) is not yet mutation tested. Each timeout is a mutant that makes a loop run forever | cargo-mutants 27.1.0, nextest as the test tool, the `container_runner` tests only, `-j 2`, 25 minutes then 9 minutes. The kill tests: exact boundaries of the output cap and the memory minimum, the second-mount count and mount source shape, `--pull` values, the UTF-8 cut in `TailBuffer` and `combine`, an image-less option list, a zero timeout and a container command with arguments in the readiness probe |
| re-inspection diff map (#427: `crates/server/src/reinspection/diff_map`) | 2026-12-08 | The hunk arithmetic and the readers: `map_line`, `place_changed`, `check_hunks`, `Reader::hunk`, `hunk_header`, `from_git_text`, `expected_blocks`, `parse_numstat_z` and `Counts::plus`. 138 mutants: 133 caught, 0 missed, 0 timeouts, 5 unviable. The first pass missed 6: five in the hunk order check (an insertion's place on the doubled line, the end of a deleted run) and one in the list of files a line count error names. The second missed 3: the guards that refuse `A`, `D` and `T` with digits after them. Tests in `diff_map_cut_tests.rs` and `raw.rs` kill all nine | cargo-mutants 27.1.0, `--in-place`, `--file` on `diff_map.rs` and its three readers, the server lib tests named `reinspection::` only. About 4 hours in three passes (two stopped at the two hour limit, then `--iterate` runs that test only what is missed or untested); each mutant costs a two minute build |
| AI map runtime fact (#786 part 1: `patterns/runtime.rs`, `runtime/packages.rs`, `runtime/worker.rs`, `extractors/call_context.rs`, `inventory/context.rs`) | 2026-12-09 | 142 mutants: 111 caught, 9 missed, 22 unviable, 0 timeouts. Kill tests then caught 5 of the 9; 3 were in a redundant identifier check in `constructs`, which was removed; 1 is ledgered as equivalent below. Rerun of `worker.rs` after the change: 44 mutants, 43 caught, 1 missed (the equivalent one). Round 2 (2026-12-09: the HTML entry, workspace packages, Brython) over `runtime.rs`, `packages.rs` and `worker.rs`: 145 mutants, 120 caught, 4 missed, 21 unviable; the kill tests caught 3 of the 4, and the fourth is the same equivalent one | cargo-mutants 27.1.0, `--in-place` on the five files, the `ai_app` tests only, about 15 minutes; `--iterate` for the misses, then `worker.rs` again in about 6 minutes |
| test rig's dead API address (#887) | 2026-12-08 | seven hand-made mutants, 6 caught, 1 equivalent. `dead::in_force` always false: 3 of the 4 `api_base` tests fail. The guard's drop left counting: `a_guard_points_every_url_at_a_local_address_until_it_is_dropped` fails. The offline switch ignored: `a_test_build_started_offline_uses_the_dead_address` fails. The listener answering `503` with `overloaded_error`: `a_model_call_under_the_guard_fails_at_once_naming_the_call` fails at its 5 second bound (the transport retries). The address made a port nothing listens on (`127.0.0.1:1`): the same test fails at 5 seconds, which is why the address is a listener that refuses and not a closed port. `test_support_feature_guard`'s manifest check made to allow `[dependencies]`: `the_feature_on_a_normal_dependency_is_caught` fails. Equivalent: the listener answering `503` with the body still typed `permission_error`; `classify_http` reads the error type first, so the answer is final either way. Not held by a test: the stderr line naming the call (the PR's hand regression shows it in the failing test's output) | by hand, not cargo-mutants: each mutant is one or two lines in `crates/llm/src/api_base.rs` or `crates/llm/tests/test_support_feature_guard.rs`, applied, the `camerata-llm` tests named `api_base` (or that test binary) run, then reverted |
| click-through no-model-call proof for the dead address (#887, round 3) | 2026-12-09 | two hand-made mutants, both caught. The listener's record left empty (`push` removed): `a_call_to_the_dead_address_after_the_stack_opened_is_reported_as_a_model_call` fails. `provider_connections` not reading the dead record: the same test fails. | by hand, not cargo-mutants: each mutant is one line in the click-through support code, applied, the test run, then reverted |
| framework mappings and registry (#479, #480) | 2026-12-09, round 2 2026-12-09 | `crates/rules/src/frameworks.rs` (the whole file: the reference form parser and matcher, the registry checks, the url host check and both gates) and `canon_framework` in `lock.rs`: 106 mutants, 87 caught, 13 missed, 6 unviable on the first run. Eleven of the misses were real: a `+` sign that `u64::from_str` accepts at either end of a range, an unpadded range with ends of different widths, a padded range below ten, a range of one value, a backwards range, a registry id in upper case and a port that is empty or not a number. Four tests at the end of `crates/rules/tests/framework_registry.rs` kill them, and the rerun of `number_token`, `FrameworkRegistry::parse` and `https_host` caught 46 of 50 (2 unviable). Final: 98 caught, 2 missed, 6 unviable; the 2 are equivalent (in `number_token`, `>` to `>=` on `low.len() > 1` and on `high.len() > 1`: they differ only for an end that is the single digit `0`, which is refused as a zero start or a backwards range either way). Six hand mutants on lines cargo-mutants does not mutate, each applied and reverted: the loader line set to `Vec::new()`, the `[[frameworks]]` gate walk checked against the rule level list, `frameworks` dropped from the rule level keys, the hash key renamed, the hash list emptied and `skip_serializing_if` removed. All six caught; the key rename only after `a_mappings_canonical_bytes_match_the_independent_oracle` (`corpus_lock.rs`) pinned a mapping's canonical bytes against Python's `json.dumps`. Round 2 (registry `confirmed` and the retired edition message): `FrameworkRegistry::parse` and `mapping_problems`, 30 mutants, 29 caught, 1 unviable; two hand mutants (the `confirmed` date check set to `false`, the parsed `confirmed` dropped) both caught by `a_registry_confirmed_date_must_be_a_real_date` | cargo-mutants 27.1.0, `--in-place`, the tests limited to `framework_registry`, `framework_mappings`, `corpus_lock` and `w14_corpus_schema_gates` (`--cargo-arg=--test=...`), 8 minutes and then 4 minutes for the rerun; the hand mutants ran the same targets plus `rule_serde_round_trip`. Unviable: a `Default::default()` for a type with none |
| framework due soon report (#921) | 2026-12-10 | `crates/rules/src/frameworks/due.rs` (the whole file: the ageing, the three groups, their order, the formatter and `civil_from_days`): 104 mutants, 100 caught, 2 missed, 2 unviable on the first run. Both misses were real: `-` to `+` and to `/` in the `z < 0` branch of `civil_from_days`, which only a date before year 0 reaches; three such dates in `civil_from_days_inverts_days_from_civil` kill both (each applied by hand and reverted). Final: 102 caught, 0 missed, 2 unviable. Four hand mutants on `render_framework_due` in `crates/cli/src/corpus_cmd.rs`: the report groups dropped, the nothing due line printed with groups, the nothing due line printed only with groups and the incomplete check moved from `> 0` to `> 1`. The first three were caught at once; the last survived until `framework_section_never_says_nothing_is_due_when_rule_files_did_not_load` was moved to one unloaded file, then caught | cargo-mutants 27.1.0, `--in-place`, `-p camerata-rules`, the tests limited to `framework_due_report` and the rules lib unit tests (`-- --test framework_due_report --lib`), 17 minutes; the hand mutants ran the `framework_section` tests of the `camerata` lib. Unviable: a `Default::default()` for a type with none |
| dependency note names its repo (#591) | 2026-12-08 | `dep_audit::client_note_text` and its three callers (the PDF and `json/inspection.json` dependency notes, the coverage gaps, the workbook): 13 hand mutants. 12 caught on the first run; the one missed dropped the text after the fixed sentence, and `text_after_the_fixed_wording_stays_after_the_repo` kills it on the rerun. Final: 13 caught, 0 missed | by hand, not cargo-mutants: each mutant applied, the `dep_audit::operator_path_tests` and `release_gate::dep_note_repo_tests` server lib tests run, the file restored. Mutants: the several repos guard (`>` to `>=`, `> 1` to `> 2`), the blank repo check dropped, each of the two rewrite branches removed, the trailing text and the engine reason dropped, each caller reverted to `client_note_message` and each caller given a repo count of 1 |
| other osv-scanner notes and the scan coverage panel name their repo (#893, #894) | 2026-12-10 | `dep_audit::client_note_text` (the "In <repo>: " branch) and `opens_without_its_repo`, and the panel's `CoverageNoteView::repo` and `named_repo`: 11 hand mutants, 11 caught, 0 missed. Server (8): the several repos guard (`> 1` to `>= 1` and to `> 2`), the branch removed, each of the three openings dropped, the not-copied phrase matched anywhere in the note, the repo left out of the prefix. UI (3): the blank repo filter dropped, the wire field renamed, the repo span removed (the click-through and the component tests both fail) | by hand, not cargo-mutants: each mutant applied, `release_gate::other_osv_note_repo_tests`, `release_gate::dep_note_repo_tests` and `dep_audit::operator_path_tests` (server lib) or `cockpit::scan::coverage_note_repo_tests` (UI binary) run, the file restored. The span removal also ran the click-through `coverage_note_repos` in the cloud |
| value-aware seal sweep (#924) | 2026-12-10, round 2 2026-12-10 | 17 hand-made one-line mutants: 16 caught, 1 equivalent. Round 2 (PR 969 must-fix 1, the extra word windows): the skip-one windows dropped (killed by "a list word prefix on each wrapped line") and the stride-2 window dropped (killed by "word N: before every word"), both in `a_recovery_phrase_is_found_with_any_separator`. Round 1: In `crates/secrets/src/key_values.rs` (11): invisible characters kept, no gap in a hex run, `0x` and `\x` not skipped, hex not lowercased, no camel case split, every word kept (not only list words), a byte run ended at any gap, one hit per line dropped, `merge` ignoring the key, a hex window one shorter, and the `counts_as_finding_in` filter dropped. The first run missed three: two were real and are killed by the cases added to `a_recovery_phrase_is_found_with_any_separator` (a zero-width character inside every word, a prefix with letters on each wrapped line); the filter is equivalent today, because key material never has a twin, and stays as a guard. In the server (4): member names not read and a name that holds a value repeated in the location (`a_found_value_in_a_text_member_a_member_name_or_the_pdf_text_is_refused`), a ledger saved before recording treated as having nothing to check (`a_report_saved_before_the_values_were_recorded_is_refused` and two more) and the triage log not swept (`the_triage_log_is_refused_when_it_holds_a_found_value`): all caught. | by hand, not cargo-mutants: each mutant one line, run with `cargo test -p camerata-secrets --lib key_values` or `cargo test -p camerata-server --lib key_values` |
| model capability bands (#469: `crates/rules/src/model_bands.rs`) | 2026-12-09 | Round 2 (the routing label check of EM must-fix 1 and the rename to bands): 81 mutants, 74 caught, 0 missed, 0 timeouts, 7 unviable; catch rate 100% (caught over caught and missed). The 8 mutants of `without_routing_label` and the new `is_label` are all caught, by `an_id_with_a_dot_in_its_version_is_not_mistaken_for_a_routing_prefix` and `a_routing_prefix_before_a_namespaced_id_resolves_to_it`. Round 1 (as `model_tiers.rs`): 79 mutants, 72 caught, 0 missed, 7 unviable; its first run missed the enum's `Display`, which `a_band_prints_as_the_word_the_table_uses` now kills | cargo-mutants 27.1.0, `--in-place --test-tool nextest`, the whole file, the `model_bands` integration tests only, about 10 minutes a run. Every unviable mutant replaces a return value with a default the type does not have |
| one retry policy and loop (#284: `crates/llm/src/retry/policy.rs`) | 2026-12-09 | 19 hand-made one-line mutants of `RetryPolicy::next_wait` and `run`, 19 caught, 0 missed: the wait-out deadline (`>` to `>=`), the one second floor, the jitter centre, the `retry-after` spread and cap, the paced exemption and the budget clip, the counted and network steps not taken, `long_wait` ignored, 429 not waited out, 503 not overloaded, the stall schedule, the stop before and after a wait, the `retry-after` and wait not recorded, the waited sum. Each is caught by the module's own tests (`retry/policy_tests.rs`) except the counted step left at zero, caught by the engine's `a_network_error_that_outlasts_the_retries_is_a_typed_transport_failure` | by hand, not cargo-mutants (not installed in the session that ran it): each mutant applied, the `camerata-llm` library tests for `retry` run, then reverted. Spend and billing is a risk class, so the scope is every branch of the decision and every check of the loop |
| client text and counts, bug cluster D (#703, #828, #395, #184) | 2026-12-09 | Hand mutants. The code before the change, run as the red tests: the shell with no Task counts (`the_shell_tasks_equal_the_report_task_counts`, `shell_strip_states_the_tasks_the_report_states`), the override row keeping the package upgrade (`an_override_row_names_the_override_on_every_surface`, `a_saved_override_row_states_the_override_with_no_folder`), the three rules saying "rescanning" (`client_read_rule_text_says_inspection_and_never_rescan`) and the convention doubt on a defect row (`a_defect_of_a_rule_that_is_not_a_security_rule_is_not_a_convention_doubt`). Four more on the new code: `preview_tool` dropped from `fix_counts_key` (killed by `the_cache_key_changes_with_the_tool_that_found_a_row`); the override Fix text skipped in `subgroups` (`all_override` always false, killed by `an_override_row_names_the_override_on_every_surface`); `tasks_text` counting Tasks as the Fixes they cover (killed by `the_tasks_text_is_plain_and_absent_when_no_task_is_to_do` and `shell_strip_states_the_tasks_the_report_states`); and the check that a stored override names the row's own package removed from `OverrideUpgrade::of`, missed at first and killed by the new `a_row_whose_stored_override_names_another_package_never_states_that_override`. Round 2: the all-override worked example taking its first row's version again (killed by `the_override_worked_example_names_the_highest_version_when_a_lower_row_comes_first`) and the convention reason's old sentence (killed by `the_convention_reason_says_it_is_a_model_judged_departure`). Round 3: the deterministic-row guard dropped from `convention_rule_at_medium_or_higher` (killed by `a_deterministic_row_under_a_rule_with_options_never_carries_the_convention_doubt`) and the engine departure exception dropped from it (killed by `an_engine_departure_row_still_carries_the_convention_doubt`). Final: 14 caught, 0 missed | by hand, not cargo-mutants: each mutant is one line, applied, the named tests run (server lib tests filtered to `dependency_override_fix`, `dep_upgrade`, `review_view::` and `possible_false_positive`, the `camerata-ui` shell gallery tests), then reverted |
| release gate grid grouping (#850) | 2026-12-10 | `release_gate/grid_places.rs` and the grid check in `consistency::pdf_count_reconciliation_problems`: 9 hand-made mutants, 8 caught, 1 missed. The miss kept a dependency advisory's package in the gate's key; the export keeps advisories out of the problem places, so the line that dropped the package was unreachable and is removed (an advisory place now matches no grid tag and is refused). Final: 8 caught, 0 missed | by hand, not cargo-mutants: each mutant applied, the server's `release_gate::` lib tests run (less the root-only `operator_path_tests::the_gate_refuses_the_operators_home_directory_on_every_surface` and the `pdf_` modules), the file restored. Mutants: the class test `< 3` to `<= 3`, the worst severity `min` to `max`, the whole-file rule left off a grid tag's key, the package kept in the key, the kinds filter dropped, the left out filter negated, the member check's zero entries kept, the member check removed and the grid tags added instead of taken away. The planted grouping test alone kills the removed member check |
| OpenRouter and OpenAI on the dead API address (#914) | 2026-12-10 | four hand-made mutants, 4 caught. `openrouter_url` built from the production host (the dead address ignored): `a_guard_points_openrouter_and_openai_urls_at_the_dead_address_too`, `a_made_up_openrouter_keys_call_fails_at_once_against_the_dead_address_and_is_counted` and `the_registrys_openrouter_lookups_under_the_guard_go_to_the_dead_address_and_are_counted` fail. Every refused call named Anthropic (`provider_of` mapping both prefixes to Anthropic): the two OpenRouter call tests and `the_dead_address_names_the_provider_from_the_prefix` fail. The completer's chat call back on its literal `https://openrouter.ai` URL: `no_production_source_names_a_model_api_url_past_the_builders` fails, naming the line. The base itself: the two OpenRouter call tests fail, the calls going to the real host | by hand, not cargo-mutants: each mutant is one line in `crates/llm/src/api_base.rs` or `crates/llm/src/llm/openrouter.rs`, applied, the `camerata-llm` tests named `api_base` run, then reverted |
| one scripted platform per UI test binary (#922) | 2026-12-10 | one hand-made mutant, caught. The import test back on its own `platform::install` (the base's `project_home_tests.rs`): `click_harness::tests::only_the_harness_and_liveview_install_a_platform` fails, naming `src/cockpit/project_home_tests.rs:209`, and plain `cargo test -p camerata-ui --bin camerata-ui cockpit::` fails 12 `repo_picker_tests` with "another platform was installed before the scripted dialog". On the fix, the same run passes twice (1219 passed each) | by hand, not cargo-mutants: the file reverted to the base, the guard and the plain `cargo test` run, then restored |
| agent finder Stop test asserts the wake (#901) | 2026-12-10 | one hand-made mutant, caught. The Stop never waking a waiting call (`self.wait.stop()` deleted in `RunControl::stop`, `operator_stop.rs`): `the_cockpit_stop_during_the_agent_finders_network_wait_sends_nothing_more` fails (the step ended `Released`, not `WokenByTheStop`). The base's version of the test, which held the step for 1.5 seconds, passed under the same mutant | by hand, not cargo-mutants: the line deleted, the named `camerata-server` test run, then restored |
| load-proof timing tests (#704, #629: `cli_agent.rs` wall-clock bound, `review_view/work_meter.rs`) | 2026-12-10 | 7 hand-made mutants, 6 caught, 1 discarded as too weak. The bound never passing (the deadline branch replaced by a future that never completes): both #704 tests fail (`the call was waited out, not stopped at its bound`; the paused-clock test gets the wrong stop). The trace dropped on a bound pass: `the work done is kept`. The usage dropped on a bound pass: `usage comes from the trace`. The production timer at twice the bound: the paused-clock test fails (14 s passed, not 7). An N+1 in the tree build (each node scans every row): 1,039 reference units over the budget of 750; the old test fails on the same mutant at 2.83 s over 2 s. The Fix counts walk done three times (still one counted walk): 24,862 units over 23,000; the old 60 s bound would also have failed at 66 s. Discarded: four copies of the report in the tree build cost too little for the old 2 s bound or the new budget to notice (8.5 s test, both pass), so it says nothing about either | by hand, not cargo-mutants: each mutant applied to the new code with a script, the named `camerata-server` lib test run, then reverted. The old tests were also run under induced load (16 busy loops on 4 cores, the test at `nice` 10 or 19): #704 old 3 of 3 red, new 3 of 3 green; tree view old 2 of 2 red (33.9 s), new 2 of 2 green (318 and 324 units, quiet 315); Fix counts old red (435 s), new green (12,201 units, quiet 10,300) |
| Run limits in a project export (#877) | 2026-12-10 | `crates/api-types/src/limits/travel.rs`: 18 mutants, 17 caught, 1 unviable, 0 missed (round 2, with `CheckedImport::overwrite_summary`; round 1 was 15, 14 caught) | cargo-mutants 27.1.0, nextest, the crate's own `--lib` tests (7 minutes). The unviable mutant replaces `LimitKey::travel` with `Default::default()` on `Travel`, which has no `Default`. The server side (`check_import_limits`, the store's merge and the limits it hands back before an overwrite) is covered by `routes::project_limits::tests::travel` and was not mutated: each server mutant rebuilds the whole crate |

The raw cargo-mutants output (`mutants.out/`) is not kept in the repository. The camerata-checks
totals above are the ones recorded from that run's summary when it finished; they cannot be
re-derived without running it again. The camerata-secrets count and the caught, timeout and
unviable totals for both 2026-10-28 runs were not recorded. The next run should copy its totals
into this table.

## camerata-rules

Most of the 64 survivors were corpus build gates (a high or critical rule needs a citation and a
fix, a SEC rule needs a CWE, CWE codes must be well formed, severity bounds are declared). Every
test ran those gates over the clean shipped corpus and asserted an empty offender list, which a
gate replaced by "return nothing" also passes. `mutation_kills.rs` hands each gate a planted
offender beside a twin that must not be flagged and asserts the exact offender list. It also covers
the remaining survivors: `RuleKind` display, `is_defect_kind`, `Filter::And`, role derivation, the
canonical form's control-character escaping, the freshness date math and the watermark editor.

## camerata-secrets

Several `detect.rs` survivors changed only where a PEM match ends (whether the footer is part of
it), never the redacted text, so the redaction tests could not see them. `detector_edges.rs` pins
those spans, the 16-character first-line floor, the redaction-marker rescan, the JWT payload decode
cap and `first_secret`.

The `firebase.rs` survivors led to a real fix: a Google key in its own object followed by a
Firebase config was misread as the public Firebase web key, left readable in client artifacts and
dropped from the findings. It is now reported. `firebase_spans.rs` holds the failing-first cases and
tests for the bracket matcher's comment, string, division and nesting handling.

`twin_boundaries.rs` kills the `twins.rs` survivors (word and identifier boundaries of the
public-twin rules, each negative case paired with a positive control) and `json_walk.rs` kills the
`json.rs` survivors (redacted key counts and the JSON path format).

## Run store lock order (#644)

The first run missed two mutants, both in `liveness_of`'s fallback for a lock the operating system
cannot probe: `<=` becoming `>` on the heartbeat age, and `&&` becoming `||` between "the
heartbeat is fresh" and "the process exists". Every test machine can probe the lock, so no test
reached the fallback. It is now `liveness_from_content`, which takes the time to judge at, and
`the_unprobed_fallback_judges_the_heartbeat_age_and_the_process` checks a heartbeat exactly at the
limit (live), one second past it (stale), an unreadable one (stale) and a fresh heartbeat from a
process that is gone (stale). The rerun misses nothing.

Review round 2 moved the recheck's comparison of the record it checked with the record it opened
into `opened_as_checked`, a match with no unexercised arm (round 1's `is_none() ||` could not be
reached by any test), and mutated it with the other functions round 2 changed. That run missed two
mutants. The `NotFound` guard in `lock_saved_run` replaced with `true` (every failure to open the
lock file read as no saved run) survived because no test opened a lock file that fails for another
reason; `a_lock_file_that_cannot_be_opened_is_a_disk_error_not_a_missing_run` puts a folder at
`lock.json` and expects a disk error. And `&&` becoming `||` before the cleanup's delete survived
because, once the listed record rules a run out without its lock, a run reaches the locked check
only when its listing allows it, and no test changed the record in between;
`the_cleanup_keeps_a_run_whose_record_changed_before_its_lock` has another worker leave the run
incomplete just before the cleanup's lock. The rerun of both functions misses nothing.

Two existing recheck tests (`a_held_run_whose_final_write_failed_stays_held` and
`an_export_refusal_is_written_with_the_run_record_in_one_write_and_a_failed_write_is_reported`)
were left out of the run's test filter: they make the run folder read-only to force a failed
write, which a root user (the container the run was made in) is not refused, so they fail there
on the base branch too and cargo-mutants refuses a failing baseline.

## Release gate PDF guard (#281)

The run on `release_gate.rs` (PR 846, review round 2) missed three mutants at first. Two were the
place of the README's sentence for a report with no review tree: `at + len` becoming `at - len`
or `at * len` in `assemble_package`. No test reached the branch, because sealing a report always
builds its tree, so the sentence is written only for a report whose tree was taken away after
sealing. `a_report_with_no_review_tree_adds_its_sentence_right_after_the_tickets_paragraph`
(`release_gate/readme_tests.rs`) does that and checks the sentence follows the tickets paragraph
directly; both mutants now fail it. The third, `ReleasedZip::package_record` returning a default
record, is held by `client_source::e2e_tests::export_product_works_after_restart_and_records_package`
(the delivered zip's SHA-256 and manifest), which the first run's filter left out; the rerun
included it and caught it.

One mutant is left missed in the run's own terms: `cover_version_problems` returning no problems.
It is killed by `report_export::report_version_tests::the_version_check_refuses_when_the_manifest_cannot_be_read`,
which the filter did not include; applied by hand, that test fails and the other eight version
tests pass.

## How to run

```
cargo install cargo-mutants
cargo mutants -p camerata-rules
cargo mutants -p camerata-secrets
```

The AI detection code is its own crate so that its run rebuilds only that crate (about two
seconds per mutant instead of about four minutes for a mutant inside `camerata-server`).
`--in-place` reuses the checkout's build folder and runs one mutant at a time; incremental builds
are on for this run only.

```
CARGO_INCREMENTAL=1 cargo mutants -p camerata-ai-detect --in-place
```

The model call-site extractor (#458) is a module of `camerata-checks`, so its run is limited to its
files and to its own tests by name; `--iterate` then retests only the mutants the last run missed.

```
CARGO_INCREMENTAL=1 cargo mutants -p camerata-checks --in-place \
  -f crates/checks/src/model_calls/ecma.rs -f crates/checks/src/model_calls/ecma_values.rs \
  -f crates/checks/src/model_calls/ecma_writes.rs -f crates/checks/src/model_calls/python.rs \
  -f crates/checks/src/model_calls/python_values.rs \
  -f crates/checks/src/model_calls/python_writes.rs -f crates/checks/src/model_calls/receiver.rs \
  -f crates/checks/src/model_calls/resolve.rs -f crates/checks/src/model_calls/scoped.rs \
  -f crates/checks/src/model_calls/mod.rs -f crates/checks/src/model_calls/table.rs \
  -- --lib -- model_calls
```

Since round 2 of its review the run covers every file of the module: `mod.rs` (which files are read,
and what a stopped reader reports) and the functions in `table.rs` (`hints`, a prefilter, and
`methods_named`) can drop a call too. The table's rows are mutated as well: each row sets its
fields over the defaults of `sdk(...)`, and cargo-mutants deletes one field at a time, so a row
no call reads shows up as a survivor. `mutation_kills_round2.rs` reads each such row by a call.

The new branch in the server that sets the `AI app` label (`detect_frameworks` and
`detect_stack_with_ai_manifests` in `onboard/propose.rs`) is not mutated, since each mutant would
rebuild the server. A test per branch outcome covers it instead (`ai_signal_tests.rs`: a file with a
signal adds the label and one without does not; an unread dependency file adds the label and its
signal only when it names an AI library).

Survivors judged equivalent (a change that cannot alter behaviour) should be listed here with the
reason, so the next run does not chase them again.

## camerata-ai-detect

The first run missed 13 mutants, all in the comment and string lexer. The "round 3" tests in
`edge.rs` kill 11: a comment is removed exactly from its opener to its closer (XML and Gradle), code
right after a block comment is read from its first byte, a lone Rust lifetime does not open a
string, scanning resumes right after an escaped character literal, an escape skips exactly one
character and a file cut off inside a string or character literal is still read. `find_bytes` now
uses `bytes.get(from..)?`, which drops a bounds guard no caller could reach.

One survivor is equivalent and is ledgered here:

- `worth_lexing` returning `true`. It is a speed filter only: it skips lexing a file that holds no
  provider host and no specifier scheme or CDN, and with no such word in the file no literal can
  match either, so lexing every file gives the same signals.

The first run's other survivor, `< i + 10` becoming `<= i + 10` in the escaped character literal
of `string_literals`, was not equivalent: the mutant was the correct code. `'\u{FFFFF}'` closes 10
bytes on, so the old bound read it byte by byte and a `'"'` after it opened a string that hid the
next host. The bound is now `<= i + 11` (Rust's `'\u{10FFFF}'` and C's `'\U0001F600'` are the
longest escaped literals), and `edge.rs` has a five-digit, a six-digit and a C case, each failing
before the fix. The rerun of `string_literals` misses nothing.

cargo-mutants does not change the `+ 3` where the search for an escaped literal's closing quote
starts, so a review found that bug by hand: starting at `+ 2` let `'\''` close on the quote it
escapes, and a `'"'` after it then hid the next host. `edge.rs` has a Rust and a C case for it,
each failing before the fix.

## camerata-checks `model_calls`

The first run missed 111 mutants. `model_calls/tests/mutation_kills.rs` kills 102 of them: renamed
and member `require` bindings, which constructions are SDK clients, where a client stored on `this`
or `self` is visible, options objects held in constants or spread, shorthand options, the Vercel AI
SDK model value through constants, the constant-hop limit on every path in both languages, shadowing
by parameters and locals, scopes through objects, assignments, fields and lambdas, Python import
aliases, dict entries, class attributes and `os.environ`. They also pin the exact length and key-shape limits.
Writing them settled one behaviour: a chain of constants is named by the constant that holds the
value in the code (`C0` in `const C1 = C0`), which is where a reader would change it.

Nine survivors of the first run were equivalent and all nine survived the round 2 run too. Eight
are ledgered here; round 3 deleted the Python `record_assignment` that held the ninth (a guard
on `expr.kind() == "assignment"`), so that survivor no longer exists (#872):

- `worth_parsing` returning `true`. It is a speed filter only: a file with none of the table's
  names has no import, client or call the extractor could match, so parsing it gives nothing.
- The guard `v.kind() == "identifier"` in `Imports::add_require` returning `true`. The other value
  kinds of a `{ key: value }` pattern (a nested pattern or a default) insert a key no code looks up,
  so the names the file uses are bound the same way.
- The three guards in the JavaScript `assigned_key` (`is("value")` twice and `is("right")`)
  returning `true`, and the guard on `right` in the Python `assigned_key`. A construction can only be
  the value of a declarator or field, and a construction on the left of an assignment has a member
  or subscript as its parent, never the assignment, so the guard never sees a false case.
- The guard `object.kind() == "object"` in `option` returning `true`. The only extra case it lets
  through is a constant that aliases another constant object (`const A = B`), which it then reads
  correctly; every other kind still ends as "built outside".
- `&&` becoming `||` in `shared_operation`. The shape rule matches method paths of two segments or
  more, and every such path in the table has one known operation, so the shapes never disagree and
  never lack one. `every_method_path_the_shape_rule_can_match_has_one_known_operation` fails if a
  table change ever breaks that.

Round 2 (2026-12-07) ran every file of the module, and new tests kill 41 of its 55 misses. In
`review_values.rs`: the JavaScript write tracking (`++`, `delete`, a write to another key and a loop
with no declaration). In `mutation_kills_round2.rs`: each Python member write on its own, an aliased
import, a walrus in a lambda, a `global` in a nested function, the table rows no other test read
(the Vercel factories and provider functions, the LangChain and LlamaIndex wrappers and Google's
`GenerativeModel`), which rows cite a second page and the shape rule across the three Anthropic
packages. Nine of the 14 left were the first run's survivors (eight still in the ledger above);
five more are equivalent:

- `at + 1` becoming `at * 1` in `option`, the start of the spread check after the matched key.
  `members[at]` is the matched pair or shorthand, never a spread, so starting one member earlier
  finds the same spreads.
- Deleting the arm `"identifier" => Vec::new()` in Python `member_targets`. The default arm returns
  the targets among an identifier's named children, and it has none.
- Deleting `provider` from the `@anthropic-ai/bedrock-sdk` and `@anthropic-ai/vertex-sdk` rows.
  Every client in those rows is hosted, so a call through one always takes the hosted reason, and a
  call the shape rule finds takes the "made in another file" reason. The row's provider is never
  read; it states the model maker for a reader.
- `hints` returning `vec![""]`. Every file contains the empty string, so every file is parsed: the
  same as `worth_parsing` returning `true` above, a speed filter only.

## Schedule history (#493)

One survivor is equivalent and is ledgered here:

- In `open_to_append` (`crates/server/src/schedule_history.rs`), the guard `e.kind() ==
  ErrorKind::AlreadyExists` replaced with `true`. The file is created with `create_new` first;
  any other error from that create (a missing folder, no permission to create) means the file is
  not there, so the mutant's open of an existing file fails too and the append still returns an
  error. Only the error's wording can differ, and no caller reads it beyond showing it.

## AI map runtime fact (#786, part 1)

The first run missed 9 mutants. `extractors/call_context/tests.rs` kills the `enrich` mutant with
a map built without the entry point's own fill, and `runtime/tests.rs` kills the rest: a file of
an app router package outside `src/components/` keeps the general reason, a file with one importer
settled and one open is not "imported from both sides" (on either side), and a file that imports
Celery or Dramatiq but defines no task is server code. Three mutants were in a check in
`constructs` that refused a longer class name (`WorkerHost`, `Worker_2`). That check could never
change the answer, because a longer name leaves an identifier character where the next line needs
a `(` or a `<`, so it was removed. One survivor is equivalent:

- `||` becoming `&&` in the first line of `starts_js_queue_worker`. That line only skips the parse
  of a file that cannot be a worker. With the mutant such a file is parsed, and the parsed checks
  (a `bullmq` string and `new Worker`) still give the same answer.

Round 2 missed four. `a_dependency_of_an_app_router_package_reads_only_its_components_with_that_reason`
kills `&&` becoming `||` in the dependency reason (a file outside `src/components/` keeps the
general reason), and `a_queue_library_named_only_in_a_comment_does_not_make_a_task` kills
`imports_module` and `names_module` returning `true`: the older twins never reached the parse,
because the file named no queue library at all. The fourth is the equivalent survivor above.

## Browser rule, Gemini case (#810)

The first run missed 24 mutants, most in the import reading: a client class is matched by its own
name even with no import in view, so a named import that binds nothing, or a namespace bound from
any package, still read as the class. `browser_provider/gemini/tests.rs` adds kill tests: a
namespace of another package (and of `@google/genai-acme` and `acme/@google/genai`), namespaces
and option bindings named with `$` and `_`, an aliased `await import()`, a constructor cut off
before its closing parenthesis that names its options binding, and exact tests for
`is_gemini_specifier`, `is_identifier`, `ends_with_word`, `import_clause` and
`read_import_clause` (a type-only import, a re-export, brackets out of order). Two survivors are
equivalent:

- `export > import` becoming `>=` in `import_clause`. The two offsets are where two different
  keywords start, so they are never equal.
- `open < close` becoming `<=` in `read_import_clause`. The two offsets are a `{` and a `}`, so
  they are never equal.

## Browser rule, Gemini case, rounds 2 and 3 (#810)

The first run missed 18 mutants. Eleven were the `_` and `$` branches of the identifier tests (a
namespace, a `function` name, a whole-module `require`, an import of another package and a
parameter that starts with `async`), and one was the `names_a_package` guard.
`names_with_underscores_and_dollars_are_read_whole` and
`an_unbound_receiver_is_read_only_in_a_file_naming_a_package_and_for_a_gemini_class` kill them.
Six survivors were ledgered as equivalent, and review round 3 showed that three of them were not:
`==` to `!=` on the namespace test in `unbound_receiver_class` (true whenever the file holds any
Gemini namespace), `-` to `+` in `foreign_names` (adds the word `from` as a foreign name, and
`from` is a valid receiver name) and `+` to `-` in its whole-module branch (adds the last letter
of the keyword before the name). `an_unbound_receiver_is_not_assessed_beside_other_bindings`
kills all three. Round 4 also moved the three name cuts to character widths (a no-break space is
two bytes, and the old `i + 1` panicked on it), killing the `+` to `*` mutants there; the
rerun over `options_key`, `binding_is_settled`, `unbound_receiver_class`, `foreign_names`,
`read_binding_target`, `name_start` and `has_computed_key` was 73 mutants: 71 caught, 1 missed and
1 unviable (`Default::default()` for `Key`). Round 5 changed `options_key` again (only inline
literals count as shown) and reran with `--iterate`: 21 mutants tested, 19 caught, 1 missed and
1 unviable, with 72 earlier results skipped. `only_inline_header_and_options_literals_count_as_shown`
and `header_values_the_file_does_not_show_are_not_assessed` hold the new reading. The one survivor
is equivalent:

- `<` becoming `<=` in `binding_is_settled`. For the two to differ the callee's path would have to
  start at its end, and then the text before the path ends in a non-path character, never in the
  word `new`.
## Wallet key material (#856 story 3)

The first run missed 16 mutants in `key_material.rs`. The kill tests in
`crates/secrets/src/tests/key_material.rs` pin `floor_boundary` on a multi-byte character, public
names split by underscore, `$` and case (`tx_hash`, `TXHash`, `blockHash`, `SIGNER_PUBLIC`,
`v2Hash`), a text that opens with a newline, both ends of the window after the value and a keystore
bounded by its own `crypto` object (its span end and the 4096-byte cap).

Four survivors are equivalent and are ledgered here (round 3 restated them against the current code):

- `i + 1` becoming `i * 1` where `is_wallet_key` finds the start of the value's line. The line
  prefix then starts on the newline before it, and no identifier, wallet word or `pk` boundary
  reads a newline differently from the start of a line.
- The second `+` in `open + offset + 1` in `object_end` becoming `*` (`offset * 1`). That is the
  same number. The first `+` becoming `*` is caught.
- The same two edits to the line start in `fragment_hex_runs` (`key_material.rs`, `reach + i + 1`):
  the second `+` becoming `*` starts the prefix on the newline, as above; becoming `-` it starts
  one character earlier, on the last character of the line above, which reads as a one-letter
  name, and no one-letter name is public. The first `+` becoming `-` or `*` is caught by the two
  round 3 tests (a line start far enough into the text that the back scan is capped).

Round 5 added `fragment_phrase_runs` (twelve or more BIP-39 words in a fragment). Of its 40 mutants
22 were caught, 7 unviable and 6 timed out (a mutated loop step that never ends, which counts as
caught). Five survived the first run. Three were killed by
`a_fragment_phrase_word_glued_to_a_name_character_is_not_a_list_word`. The other two, `||` becoming
`&&` in the end-of-run condition `j == i || j >= bytes.len() || !bytes[j].is_ascii_alphabetic()`, are
not equivalent: they read past the end of the text when a list word is followed by whitespace that
runs to the end. Round 5's test did not reach the rule (the whole-line pattern masks that phrase first).
`the_phrase_run_ends_at_the_last_word_when_whitespace_runs_to_the_end_of_the_text` calls the rule
directly and fails (an index panic) with the first `||` changed by hand. No survivor of this function is left.

## Child process reaping

The first run over the new empty working folder sweep (`api-types/src/claude_cli.rs`) missed
three mutants. Two replaced the start-up entry point's result with `0` or `1`, which no test
called: `the_start_up_sweep_reads_the_system_temp_folder` now plants a gone process's folder in the
system temp folder and checks it is removed. The third turned `!is_dir || pid == own` into
`!is_dir && pid == own`, which only a link can tell apart (removing a plain file as a folder fails
anyway): the sweep test now plants a link with a gone process's name and checks it is left alone.

cargo-mutants does not delete a method call, so it never drops `.kill_on_drop(true)` from
`cargo_check_command` (`preview/src/verify.rs`); its three mutants replace a return value with
`Default::default()`, which does not compile for those types. The flag is covered by
`a_dropped_cargo_check_future_kills_the_child`, which fails without it.

`ServerGuard`'s drop, `reap_watchdog` and the ownership change in `ensure_server_running`
(`ui/src/server_process.rs`) were not mutated: each mutant rebuilds the desktop binary. Their tests
are `spawns_real_server_waits_healthy_and_kills_on_drop` and
`a_start_given_up_on_during_the_health_wait_leaves_no_child`, each shown failing before the change.

## Due decision and slot claim (#492)

Two survivors are equivalent and are ledgered here:

- In `next_slot_time` (`crates/app-core/src/schedule_due.rs`), `at > now` replaced with `at >=
  now`. The function is called only when no slot is pending. A month whose slot time is at or
  before `now` and that counts would be pending, so every month that counts there already has its
  slot time after `now`, and the two comparisons give the same answer. The check stays so the
  function is right on its own.
- In `claim_text` (`crates/server/src/schedule_history.rs`), `newest > month` replaced with
  `newest >= month` in the superseded check. A decision with a line for the newest month has
  already returned "already claimed" earlier in the function, so no line of that month reaches
  the comparison. (Round 1 wrote the check as `m > month` per line; the same reasoning held.)

## AI pattern rules (#371)

The first run missed 53 mutants. The checker's rule ids and interest globs were never asked for:
`planted_tests.rs` now gathers findings the way an inspection does (a checker runs only when a
selected rule is one of its ids and one of its globs matches a file), and the registry test asserts
the list is not empty. `browser_provider/tests.rs` adds three cases: the `= true` assignment form, a
constructor or fetch cut off before its closing parenthesis and a binding passed as a call's last
argument. `code.rs` adds exact tests for `enclosing_paren`, `identifiers_in`, `initializer_of`,
`statement_end` and `unquote`, which the checker tests had only reached through `contains`.

Four survivors of the first run were ledgered as equivalent; three remain (the first below is
killed since round 2):

- `worth_reading` returning `true`. It is a speed filter only: a file without the switch's name
  and without a provider host cannot hold either case, so reading every file gave the same
  findings. No longer a survivor since round 2: an unreadable file worth reading is now a
  `NotAssessed` row, so the filter decides which unreadable files get one, and the
  unreadable-file test catches it.
- The `*next != b'='` guard in `set_to_true` replaced with `true`. Without it `== true` leaves
  `= true` after the first `=`, which does not start with `true`, so the answer is the same.
- `close + 1` becoming `close * 1` in `enclosing_call` and in `call_arguments`. The range then
  ends before the closing parenthesis instead of after it, and a parenthesis holds no identifier
  and starts no string.

The rerun added kill tests for the rest: a `getServerSideProps` with a space or type parameters
before its parameters and a declaration cut off at the end of the file, a server data function
name outside `pages/`, an `apiKey` value with brackets and commas in it and one that ends before a
later public variable, a constructor left open that names its key binding, an inline axios config
object with a provider URL in its body, and `initializer_of` on `==`, a `;` after an annotation, a
default type parameter and an annotation cut off at the end of the file. Guards in
`binding_equals` that no input could change were removed instead of ledgered. Eight more
survivors are equivalent:

- `at + 1` becoming `at - 1` or `at * 1` in `option_values`, twice on the line (the value's start
  and where its end is looked for). The value then starts on the `:` or the character before it,
  which holds no identifier and starts no string, and the end found is the same.
- The `is_bare` guard in `option_values` replaced with `true`. A quoted name followed by `,` or `}`
  is not an option (`{ "apiKey" }` is not valid code), and the string's own range holds no
  identifier and no public name, so the answer is the same.
- `r.start > at` becoming `>=` in `server_data_bodies`. An initializer starts after its `=`, so it
  never starts at the name.
- `close + 1` becoming `close - 1` or `close * 1` in `function_body_after`. The body range then
  ends before its closing brace, and no call starts there.

The 2026-12-10 rerun (#839, #945) found the eight above still surviving, as one `at + 1` on the
`option_values` line (`- 1` and `* 1`) plus the `is_bare` guard, `set_to_true`, `enclosing_call`,
`server_data_bodies` and the two in `function_body_after`. One new survivor is equivalent:

- `start < last` becoming `<=` in `arguments`. The extra pass reads the empty range at the closing
  parenthesis (after a trailing comma, or for `()`), which is neither an object literal nor an
  identifier, so no options object is added.

PR 950 round 1 (2026-12-10) added `bound_name` (cast options bindings) and `reached_without_links`
(no link on the way to a named file). A scoped run on those two and `add_named_files` in
`crates/checks/src/arch_check_runner.rs` made 18 mutants: 17 caught, 1 missed. The miss
(`||` becoming `&&` before the already-collected test in `add_named_files`) is killed by
`a_named_file_the_walk_already_holds_is_not_added_twice`, checked by hand with the mutant applied.
