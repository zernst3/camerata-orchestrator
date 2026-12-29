//! The shipped decision table (design section 2): one entry per key path of the three saved
//! types. Every decision the design left open is marked `(open)` with the reason.

use super::{enums, DecisionTable, KeyClass, Node, ValueClass};

/// The table's entries.
pub(super) fn build_standard() -> DecisionTable {
    use enums as e;
    use ValueClass::*;
    let mut t = DecisionTable::empty();

    // ── RunRecord ──
    t.leaves(
        "run",
        &[
            ("schema", Number),
            ("attempt", Number),
            ("estimate_usd", Number),
            ("created_at", Timestamp),
            ("updated_at", Timestamp),
            ("status", Enum(e::RUN_STATUS)),
            ("origin", Enum(e::RUN_ORIGIN)),
            ("engine_version", Allowed),
            ("rules_fingerprint", Allowed),
            ("run_id", Drop),
            ("project_id", Drop),
            ("project_key", Drop),
            ("nonce_seed", Drop),
            ("text_per_place", Bool),
            // A run id, like `run_id`.
            ("restarted_from", Drop),
            // The delivered inspection it continues from: ids, repository names and commits.
            ("earlier", Drop),
        ],
    );
    // The build, rule library and clone judge a run started on, and its wall-clock segments.
    t.leaves(
        "run.pin.build",
        &[
            ("version", Version),
            ("commit", Hex),
            ("dirty", Bool),
            ("prompt_schema", Number),
            ("clone_prompt_schema", Number),
            // A local folder (the operator's home path): never in a bundle.
            ("built_from", Drop),
        ],
    );
    t.leaves(
        "run.pin",
        &[
            ("corpus_version", Version),
            ("clone_judge_model", ModelId),
            // #616: the rule fit judge's pinned model.
            ("rule_fit_model", ModelId),
        ],
    );
    t.insert("run.pin.parked_languages[]", Node::Leaf(Text));
    t.leaves(
        "run.segments[]",
        &[
            ("started_unix_ms", Number),
            ("finished_unix_ms", Number),
            ("elapsed_ms", Number),
        ],
    );
    ai_scan_key(&mut t, "run.ai_scan_key");
    t.leaves(
        "run.models",
        &[
            ("audit", ModelId),
            ("calibration", ModelId),
            ("fix", ModelId),
            ("group_review", ModelId),
            ("finder_model", ModelId),
            ("backend", Enum(e::BACKEND)),
            ("mode", Enum(e::SCAN_MODE)),
            // (open) Not named by the design: a bool and an enum of two engine words.
            ("resolved", Bool),
            ("finder", Enum(e::FINDER)),
            // #787: whether the agent finder ran with the rule index.
            ("finder_rule_index", Bool),
            // #1776: whether the app was compared with its server.
            ("compare_app_and_server", Bool),
            ("app_and_server_nothing_to_compare", Bool),
            ("compare_app_and_database", Bool),
            ("trace_open_questions", Bool),
        ],
    );
    // What a rescan was computed from: ids and commits of the inspected repository.
    t.leaves(
        "run.rescan",
        &[
            ("base_inspection_id", Drop),
            ("from_sha", Drop),
            ("to_sha", Drop),
            ("importers_read", Number),
        ],
    );
    // #1808: which of the other comparisons of two ends ran.
    t.leaves(
        "run.more_ends",
        &[
            ("messages", Bool),
            ("settings", Bool),
            ("schedules", Bool),
            ("ai_tools", Bool),
            ("stored_data", Bool),
        ],
    );
    // (open) `models.*` is ModelId in the design, but the exclusion list holds the client's
    // own glob patterns, and a bare folder name can pass the model id pattern: dropped.
    t.insert("run.models.scan_exclusions[]", Node::Leaf(Drop));
    t.leaves(
        "run.repos[]",
        &[
            ("name", Drop),
            ("dir", Drop),
            ("commit", Drop),
            ("tree_at_start", Drop),
            ("tree_at_end", Drop),
            // #897: the folder the repo's path led to at the start, a path of this machine.
            ("resolved", Drop),
            ("clean", Bool),
        ],
    );
    t.insert("run.args", Node::Args);
    t.leaves(
        "run.plan[]",
        &[
            ("id", PartId),
            ("repo", Repo),
            ("kind", Enum(e::PART_KIND)),
            ("status", Enum(e::PART_STATUS)),
            ("calls_done", Number),
            ("calls_not_done", Number),
            ("updated_at", Timestamp),
            ("note", Text),
        ],
    );
    t.insert("run.incomplete_reasons[]", Node::Leaf(Text));
    t.insert("run.notes[]", Node::Leaf(Text));
    t.insert("run.rescan.notes[]", Node::Leaf(Text));

    // ── ScanLedger ──
    t.leaves(
        "ledger.rules[]",
        &[
            ("rule_id", RuleId),
            ("repo", Repo),
            ("tier", Enum(e::RULE_TIER)),
            ("ran", Bool),
            ("skip_reason", Text),
            ("files_evaluated", Number),
            ("findings_emitted", Number),
            ("coverage_note", Text),
            ("not_applicable", Bool),
            ("judged_not_a_problem", Bool),
            ("model_took_part", Bool),
            ("partial_reason", Text),
            // #1776: counts in fixed words, no path and no name.
            ("app_server_open", Text),
            // It names files of the repo, which the skeleton hides.
            ("unfinished_check", Text),
            ("not_run_reason", Text),
            ("repo_level", Bool),
        ],
    );
    t.insert("ledger.rules[].repos_not_run[]", Node::Leaf(Repo));
    t.leaves(
        "ledger.rules[].pass_not_run",
        &[
            // (open) The pass as the client reads it, an engine phrase.
            ("pass", Text),
            ("why", Enum(e::PASS_NOT_RUN_WHY)),
        ],
    );
    t.leaves(
        "ledger.rules[].carried",
        &[("from", Drop), ("open", Enum(e::CARRIED_OPEN))],
    );
    t.leaves(
        "ledger.rules[].scope_coverage",
        &[
            ("checked", Number),
            ("of", Number),
            // (open) An engine word (`files`, `sites`): the skeleton keeps it.
            ("kind", Text),
            ("changed_files_only", Bool),
        ],
    );
    t.leaves(
        "ledger.stages[]",
        &[
            ("stage", Enum(e::LEDGER_STAGE)),
            ("repo", Repo),
            ("rows_in", Number),
            ("rows_out", Number),
            ("routed_held", Number),
            ("routed_informational", Number),
            ("deduped", Number),
            ("unaccounted", Number),
            ("model", ModelId),
        ],
    );
    merged_rows(&mut t, "ledger.stages[].merged_into[]");
    for list in ["other", "added"] {
        t.insert(&format!("ledger.stages[].{list}[][0]"), Node::Leaf(Text));
        t.insert(&format!("ledger.stages[].{list}[][1]"), Node::Leaf(Number));
    }
    // #924: the key values the secret search found, as keyed digests. The run's digest key, the
    // digests and where each value was found never go in a bundle; the state, the form and the
    // kind of key say what was recorded.
    t.leaves(
        "ledger.key_values",
        &[("state", Enum(e::KEY_VALUES_STATE)), ("reason", Text)],
    );
    t.insert("ledger.key_values.set.key", Node::Leaf(Drop));
    t.leaves(
        "ledger.key_values.set.windows[]",
        &[
            ("digest", Drop),
            ("form", Enum(e::KEY_VALUE_FORM)),
            ("kind", Text),
            ("source", Drop),
        ],
    );
    // #1772: whether the run's settings turned the deterministic checks off.
    t.insert("ledger.deterministic_deselected", Node::Leaf(Bool));
    t.insert("ledger.not_a_problem_notes[]", Node::Leaf(Text));
    t.leaves(
        "ledger.input",
        &[
            ("files_scanned", Number),
            ("files_excluded", Number),
            ("code_chars", Number),
            ("engine_artifacts_admitted", Number),
            ("skipped_beyond_cap_total", Number),
            ("audit_model", ModelId),
        ],
    );
    t.leaves(
        "ledger.input.skipped_files[]",
        &[
            ("repo", Repo),
            ("path", Path),
            ("reason", Enum(e::SKIP_REASON)),
            ("bytes", Number),
        ],
    );
    t.leaves(
        "ledger.input.skipped_totals",
        &[
            ("oversize", Number),
            ("beyond_file_cap", Number),
            ("not_text", Number),
            ("excluded_by_agreement", Number),
            ("long_line", Number),
            ("too_deeply_nested", Number),
            ("excluded_never_read", Number),
            ("generated", Number),
            ("generated_unsearched", Number),
            ("not_inspected_type", Number),
            ("not_inspected_versions_only", Number),
            ("symlink", Number),
            ("submodule", Number),
            ("name_not_text", Number),
            ("smart_contract", Number),
            ("unrecognized_type", Number),
            ("binary_file", Number),
            ("compiled_build", Number),
            ("secret_over_budget", Number),
            ("secret_search_ran", Bool),
            ("secret_searched", Number),
            ("secret_over_ceiling", Number),
            ("secret_oversize_not_text", Number),
        ],
    );
    // Counts of build output, vendored code and lockfiles the secret search met and opened (#619).
    t.leaves(
        "ledger.input.skipped_totals.secret_only",
        &[("ran", Bool), ("reference_files", Number)],
    );
    for class in ["generated", "vendored", "lockfile"] {
        t.leaves(
            &format!("ledger.input.skipped_totals.secret_only.{class}"),
            &[("files", Number), ("searched", Number)],
        );
    }
    t.leaves(
        "ledger.input.file_cap_hits[]",
        &[("repo", Repo), ("not_scanned", Number), ("limit", Number)],
    );
    t.leaves(
        "ledger.input.unrecognized_types[]",
        &[
            ("repo", Repo),
            ("extension", Text),
            ("files", Number),
            ("binary", Bool),
            ("compiled", Bool),
        ],
    );
    t.leaves(
        "ledger.path_hygiene",
        &[
            ("rows_total", Number),
            ("absolute", Number),
            ("backslash", Number),
            ("prose", Number),
            ("offending_rows", Number),
            // (open) Not named by the design: an example row's path, so the skeleton (which
            // hashes the path) rather than the raw value.
            ("worst_example", Text),
        ],
    );
    t.leaves(
        "ledger.evidence",
        &[
            ("checked", Number),
            ("verified", Number),
            ("unverified", Number),
            ("exempt", Number),
            ("site_checked", Number),
            ("site_exempt", Number),
            ("site_verified", Number),
            ("site_unverified", Number),
        ],
    );
    t.leaves(
        "ledger.content",
        &[
            ("rows_seen", Number),
            ("held", Number),
            ("wording_flags", Number),
        ],
    );
    t.insert("ledger.discarded.by_reason", Node::Keys(KeyClass::Text));
    t.insert("ledger.discarded.by_reason.*", Node::Leaf(Number));
    t.leaves(
        "ledger.escalation",
        &[
            ("model", ModelId),
            ("rate_per_kloc", Number),
            ("floor", Number),
            ("counted_lines", Number),
            ("budget", Number),
            ("candidates", Number),
            ("escalated", Number),
            ("candidate_rows", Number),
            ("escalated_rows", Number),
            ("over_budget", Number),
            ("total_sites", Number),
            ("share_escalated", Number),
            ("over_budget_set_recorded", Bool),
            ("rules_reviewed", Number),
            ("rules_failed", Number),
        ],
    );
    for map in ["by_reason", "over_budget_by_reason", "over_budget_held"] {
        t.insert(
            &format!("ledger.escalation.{map}"),
            Node::Keys(KeyClass::Text),
        );
        t.insert(&format!("ledger.escalation.{map}.*"), Node::Leaf(Number));
    }
    t.insert("ledger.escalation.over_budget_reasons[]", Node::Leaf(Text));
    t.insert("ledger.escalation.unplaced[]", Node::Leaf(Text));
    t.leaves(
        "ledger.fix_merge",
        &[
            ("stage", Enum(e::LEDGER_STAGE)),
            ("sub_groups_in", Number),
            ("fixes_out", Number),
            ("split_extra", Number),
        ],
    );
    // (open) Pairs of fix and member ids: the design keeps only the counts, so dropped (the
    // array's length still shows how many were folded).
    t.insert("ledger.fix_merge.folded[][]", Node::Leaf(Drop));
    t.leaves(
        "ledger.place_merge",
        &[
            ("stage", Enum(e::LEDGER_STAGE)),
            ("rows_in", Number),
            ("places_out", Number),
            ("carried", Number),
        ],
    );
    t.leaves(
        "ledger.conventions.rules[]",
        &[
            ("repo", Repo),
            ("rule_id", RuleId),
            ("finder_rows", Number),
            ("departures", Number),
            ("conforming", Number),
            ("unknown", Number),
            ("recorded_places", Number),
            ("departure_rows", Number),
        ],
    );
    t.insert("ledger.conventions.lost_finder_rows", Node::Leaf(Number));
    // The options the rules ran with. An option of a rule a client wrote is their text.
    t.leaves(
        "ledger.rule_options[]",
        &[("repo", Repo), ("rule_id", RuleId), ("option_id", Text)],
    );
    // #1787: the languages whose rules were off, and the selected rules left out for it.
    t.insert("ledger.parked_rules.languages[]", Node::Leaf(Text));
    t.leaves(
        "ledger.parked_rules.not_run[]",
        &[("rule_id", RuleId), ("language", Text)],
    );
    t.insert("ledger.parked_rules.not_run[].repos[]", Node::Leaf(Repo));
    t.leaves(
        "ledger.group_review",
        &[
            ("stage1_sites", Number),
            ("sites", Number),
            ("groups", Number),
            ("rules_in_play", Number),
            ("files", Number),
        ],
    );
    stage_telemetry(&mut t, "ledger.stage_telemetry");
    ai_scan_key(&mut t, "ledger.ai_key");
    efficiency(&mut t, "ledger.efficiency");
    t.leaves(
        "ledger.cost_cap",
        &[
            ("cap_usd", Number),
            ("spent_usd", Number),
            ("cost_unknown", Bool),
        ],
    );
    not_run(&mut t, "ledger.cost_cap");
    t.insert("ledger.cost_cap.notes[]", Node::Leaf(Text));
    t.leaves(
        "ledger.cost_cap.checkpoint",
        &[
            ("approved_usd", Number),
            ("spent_usd", Number),
            ("projected_usd", Number),
            ("pieces_done", Number),
            ("pieces_left", Number),
            ("stopped", Bool),
            ("new_estimate_usd", Number),
            ("difference_usd", Number),
            ("reserve_usd", Number),
            // (open) An engine sentence naming the piece the run stopped before.
            ("stopped_before", Text),
        ],
    );
    t.leaves(
        "ledger.outage.trigger",
        &[
            ("class", Enum(e::FAILURE_CLASS)),
            ("at", Timestamp),
            // (open) The outage's own sentence: the skeleton.
            ("detail", Text),
        ],
    );
    not_run(&mut t, "ledger.outage");
    t.leaves(
        "ledger.engagement",
        &[
            ("client_engagement", Bool),
            ("backend", Allowed),
            ("provider", Allowed),
            ("client_tooling_opt_in", Bool),
            ("client_tooling_allowed", Bool),
        ],
    );
    t.leaves(
        "ledger.engagement.models[]",
        &[("role", Allowed), ("model", ModelId)],
    );
    t.leaves(
        "ledger.incremental",
        &[
            ("changed", Number),
            ("carried_files", Number),
            ("carried_findings", Number),
            ("prior_sha", Drop),
            ("importers_read", Number),
            ("judgments_carried", Bool),
            ("conventions_carried", Bool),
        ],
    );
    t.leaves(
        "ledger.left_out_for_time[]",
        &[("repo", Repo), ("path", Path)],
    );
    t.insert("ledger.client_suppressions_found", Node::Leaf(Number));
    t.leaves(
        "ledger.client_suppression_places[]",
        &[
            ("repo", Repo),
            ("path", Path),
            ("line", Number),
            ("kind", Allowed),
            ("entries", Number),
        ],
    );
    t.leaves(
        "ledger.client_suppression_totals[]",
        &[
            ("repo", Repo),
            ("kind", Allowed),
            ("entries", Number),
            ("places", Number),
        ],
    );
    t.leaves(
        "ledger.preview_tools_ran[]",
        &[("repo", Repo), ("tool", Allowed)],
    );
    // (open) The design calls the values globs; the type holds the repos each rule is bound
    // to, so they get repo labels, and the keys (rule ids) the rule id class.
    t.insert("ledger.rule_scopes", Node::Keys(KeyClass::RuleId));
    t.insert("ledger.rule_scopes.*[]", Node::Leaf(Repo));
    t.insert("ledger.runner_notes[]", Node::Leaf(Text));
    t.insert("ledger.finder_coverage[].repo", Node::Leaf(Repo));
    t.leaves(
        "ledger.finder_coverage[].pieces[]",
        &[
            ("piece", Piece),
            ("files_owed", Number),
            ("read_in_full", Number),
            ("read_in_part", Number),
            ("sent_again", Number),
            ("not_reviewed", Number),
            ("context_files_read", Number),
            ("agent_list_matched", Bool),
        ],
    );
    t.insert(
        "ledger.finder_coverage[].pieces[].not_reviewed_files[]",
        Node::Leaf(Path),
    );
    t.insert(
        "ledger.finder_coverage[].pieces[].files[]",
        Node::Leaf(Path),
    );
    t.insert(
        "ledger.finder_coverage[].pieces[].clean_rules[]",
        Node::Leaf(RuleId),
    );
    t.insert("ledger.finder_rule_index[].repo", Node::Leaf(Repo));
    t.leaves(
        "ledger.finder_rule_index[]",
        &[
            ("rules_asked", Number),
            ("not_applicable", Number),
            ("not_applicable_from_index", Number),
            ("rules_text_not_given", Number),
        ],
    );
    t.leaves(
        "ledger.duplicate_checks.pairs[]",
        &[
            ("verdict", Enum(e::VERDICT)),
            ("model", ModelId),
            // (open) The model's reason about the client's code: the skeleton.
            ("reason", Text),
            // (open) Site keys and fix ids (repo, path and line inside): dropped.
            ("key_a", Drop),
            ("key_b", Drop),
            ("fix_a", Drop),
            ("fix_b", Drop),
        ],
    );
    t.insert("ledger.duplicate_checks.not_run", Node::Leaf(Text));
    // #616: the rule fit decisions.
    t.leaves(
        "ledger.rule_fit.decisions[]",
        &[
            ("outcome", Enum(e::FIT_OUTCOME)),
            ("rule_id", RuleId),
            ("proposed", RuleId),
            ("by", Enum(e::FIT_BY)),
            ("model", ModelId),
            ("effort", Text),
            // (open) The engine's or the model's reason about the client's findings: the skeleton.
            ("reason", Text),
            // (open) The name the finder made up for the client's code: dropped.
            ("invented_id", Drop),
        ],
    );
    t.leaves(
        "ledger.rule_fit",
        &[
            ("calls", Number),
            ("model", ModelId),
            ("effort", Text),
            ("app_run", Bool),
        ],
    );

    // ── FailureReport ──
    t.insert("failures.generated_at", Node::Leaf(Timestamp));
    t.leaves(
        "failures.entries[]",
        &[
            ("repo", Repo),
            ("part", Text),
            ("class", Enum(e::FAILURE_CLASS)),
            ("first_at", Timestamp),
            ("last_at", Timestamp),
            ("resolved_at", Timestamp),
            ("message", Text),
        ],
    );
    t.insert("failures.entries[].files[]", Node::Leaf(Path));
    // `origin` and `cause_origin` (the error pointer, build step 2) are deliberately absent:
    // until step 2 decides them, they are dropped and listed under `undecided`.
    t.leaves(
        "failures.entries[].attempts[]",
        &[
            ("at", Timestamp),
            ("backend", Allowed),
            ("model", ModelId),
            ("http_status", Number),
            ("retry_after_secs", Number),
            ("wait_secs", Number),
            ("exit_code", Number),
            ("error_type", ErrorType),
            ("message", Text),
            ("stderr_tail", Text),
            ("request_id", Drop),
            // (open) Not named by the design: a bool and the checks' reasons.
            ("second_try", Bool),
        ],
    );
    t.insert(
        "failures.entries[].attempts[].rejections[]",
        Node::Leaf(Text),
    );
    for list in ["standard_fixes", "detail_fallbacks"] {
        t.leaves(
            &format!("failures.{list}[]"),
            &[
                ("repo", Repo),
                ("path", Path),
                ("line", Number),
                ("rule_id", RuleId),
                ("reasons", Text),
            ],
        );
    }
    t.insert("failures.runner_notes[]", Node::Leaf(Text));
    // (open) Not named by the design; the same notes as the ledger's `not_a_problem_notes`.
    t.insert("failures.judged_not_a_problem[]", Node::Leaf(Text));
    t
}

fn ai_scan_key(t: &mut DecisionTable, base: &str) {
    use ValueClass::*;
    // `ai_scan_key.*` is ALLOWED: each field is typed as what it holds.
    t.leaves(
        base,
        &[
            ("audit_model", ModelId),
            ("calibration_model", ModelId),
            ("prompt_schema_version", Number),
            ("directives_fingerprint", Allowed),
            ("terse_output", Bool),
            ("applies_to_routing", Bool),
        ],
    );
}

fn efficiency(t: &mut DecisionTable, base: &str) {
    let names: Vec<(&str, ValueClass)> = crate::efficiency::EfficiencyConfig::MEASURES
        .iter()
        .map(|(name, _)| (*name, ValueClass::Bool))
        .collect();
    t.leaves(base, &names);
}

fn merged_rows(t: &mut DecisionTable, base: &str) {
    t.leaves(
        base,
        &[
            ("rule_id", ValueClass::RuleId),
            ("target_rule_id", ValueClass::RuleId),
        ],
    );
}

fn not_run(t: &mut DecisionTable, base: &str) {
    use enums as e;
    use ValueClass::*;
    t.leaves(
        &format!("{base}.not_run_passes[]"),
        &[
            ("repo", Repo),
            ("group", Text),
            ("chunk", Number),
            ("n_chunks", Number),
            ("rule_batch", Number),
            ("n_rule_batches", Number),
            ("class", Enum(e::FAILURE_CLASS)),
        ],
    );
    t.insert(
        &format!("{base}.not_run_passes[].rule_ids[]"),
        Node::Leaf(RuleId),
    );
    t.insert(
        &format!("{base}.not_run_passes[].files[]"),
        Node::Leaf(Path),
    );
    t.leaves(
        &format!("{base}.not_run_stages[]"),
        &[
            ("repo", Repo),
            // (open) An engine stage name (`fix-specific generation`): the skeleton.
            ("stage", Text),
            ("partial", Bool),
            ("class", Enum(e::FAILURE_CLASS)),
        ],
    );
    t.insert(&format!("{base}.repos_not_finished[]"), Node::Leaf(Repo));
}

fn stage_telemetry(t: &mut DecisionTable, base: &str) {
    use ValueClass::*;
    t.insert(&format!("{base}.counted_lines"), Node::Leaf(Number));
    t.insert(
        &format!("{base}.stages[].stage"),
        Node::Leaf(Enum(enums::STAGE)),
    );
    t.leaves(
        &format!("{base}.stages[].usage"),
        &[
            ("calls", Number),
            ("input_tokens", Number),
            ("output_tokens", Number),
            ("cache_read_input_tokens", Number),
            ("cache_creation_input_tokens", Number),
            ("cost_usd", Number),
            ("cost_reported_calls", Number),
            ("wasted_calls", Number),
            ("wasted_input_tokens", Number),
            ("wasted_output_tokens", Number),
            ("wasted_cost_usd", Number),
            ("busy_ms", Number),
            ("wasted_busy_ms", Number),
            ("first_call_unix_ms", Number),
            ("last_call_unix_ms", Number),
            ("batch_wait_ms", Number),
            ("failed_busy_ms", Number),
            ("cache_miss_turns", Number),
        ],
    );
    t.insert(
        &format!("{base}.stages[].usage.models"),
        Node::Keys(KeyClass::ModelId),
    );
    t.insert(
        &format!("{base}.stages[].usage.models.*"),
        Node::Leaf(Number),
    );
    efficiency(t, &format!("{base}.efficiency"));
    t.leaves(
        &format!("{base}.fix_outcome"),
        &[
            ("sent_to_model", Number),
            ("answered", Number),
            ("gave_up", Number),
            ("cap_stopped", Number),
            ("transport_failed", Number),
            ("authored_without_model", Number),
        ],
    );
    t.leaves(
        &format!("{base}.routing"),
        &[("pairs_total", Number), ("pairs_skipped", Number)],
    );
    t.insert(
        &format!("{base}.candidates.rules"),
        Node::Keys(KeyClass::RuleId),
    );
    t.leaves(
        &format!("{base}.candidates.rules.*"),
        &[
            ("locator", Text),
            ("chunks_narrowed", Number),
            ("chunks_without_sites", Number),
            ("chunks_not_narrowed", Number),
            ("chunks_fallback", Number),
            ("digest_bytes_whole", Number),
            ("digest_bytes_sent", Number),
        ],
    );
    t.leaves(
        &format!("{base}.candidates.fallbacks[]"),
        &[
            ("repo", Repo),
            ("group", Text),
            ("chunk", Number),
            ("locator", Text),
            ("reason", Text),
        ],
    );
    t.leaves(
        &format!("{base}.detail_rejections"),
        &[
            ("mismatch", Number),
            ("drops_named_token", Number),
            ("invented_precondition", Number),
            ("missing_id", Number),
            ("truncated", Number),
            ("left_out", Number),
        ],
    );
    t.leaves(
        &format!("{base}.review_flags"),
        &[("detail", Number), ("fix", Number)],
    );
    t.insert(
        &format!("{base}.review_flags.by_kind"),
        Node::Keys(KeyClass::EngineKey),
    );
    t.insert(
        &format!("{base}.review_flags.by_kind.*"),
        Node::Leaf(Number),
    );
    t.leaves(
        &format!("{base}.repo_maps.calls[]"),
        &[
            ("repo", Repo),
            // (open) The chunk's group (a folder of the client's): the skeleton.
            ("group", Text),
            ("chunk", Number),
            ("files_in_map", Number),
            ("files_with_symbols", Number),
            ("outlined_files", Number),
        ],
    );
    t.leaves(
        &format!("{base}.repo_maps.fallbacks[]"),
        &[
            ("repo", Repo),
            ("files", Number),
            ("tree_tokens", Number),
            ("budget", Number),
        ],
    );
    t.leaves(
        &format!("{base}.repo_maps.splits"),
        &[
            ("chunks_split", Number),
            ("parts_added", Number),
            ("files_split_by_lines", Number),
        ],
    );
}
