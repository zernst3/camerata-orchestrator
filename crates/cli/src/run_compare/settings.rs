//! The settings a run was made with, as far as it records them. Runs are a baseline only when these
//! are equal: what they differ in then comes from the answers and from nothing else.
//!
//! Below stands every field a run records, with what this command does with it.
//! `tests_settings.rs` reads this list and the named files: it fails when a field is added there
//! and not decided here.
//!
//! `RunRecord` in `server/src/run_store.rs`
//! - compared: `origin` (only a run of the command line records its options), `pin`, `models`,
//!   `args`, `reruns`, `raw_model_input`, `more_ends`, `text_per_place`
//! - refused before when it differs (`check`): `repos`, `status`, `plan`
//! - not compared, the same is compared from the report: `rules_fingerprint`, `ai_scan_key`
//! - not compared, it names the run or the place it is kept: `schema`, `run_id`, `created_at`,
//!   `updated_at`, `project_id`, `project_key`, `restarted_from`, `rescan`, `earlier`,
//!   `inspection_started_at`,
//!   `segments`, `nonce_seed`
//! - not compared, `pin` names the build: `engine_version`
//! - not compared, a result or what was done with it: `attempt`, `incomplete_reasons`, `notes`,
//!   `export_held`, `reopened_from`, `released_seal`
//! - not compared, a guess made before the run: `estimate_usd`
//!
//! `ModelsRecord` in `server/src/run_store.rs`
//! - compared: `audit`, `calibration`, `fix`, `backend`, `mode`, `group_review`, `finder`,
//!   `finder_model`, `finder_rule_index`, `compare_app_and_server`,
//!   `app_and_server_nothing_to_compare`, `compare_app_and_database`, `trace_open_questions`
//! - refused before when it differs (`check`): `scan_exclusions`
//! - not compared, it says how the names are written and an empty name is unknown: `resolved`
//!
//! `EnginePin` in `server/src/run_store/engine_pin.rs`
//! - compared: `clone_judge_model`, `rule_fit_model`, `parked_languages`
//! - refused before when it differs (`check`): `corpus_version`
//! - not compared, the report names the same build: `build`
//!
//! `InspectArgs` in `cli/src/inspect_cmd.rs`
//! - compared: `dup_check_model`, `escalation_rate`, `escalation_floor`, `consensus`, `finder`
//! - not compared, what came of it is: `backend`, `batch`, `realtime`, `model`,
//!   `calibration_model`, `fix_model`, `group_review_model`, `rule_fit_model`,
//!   `clone_judge_model`, `efficiency`, `client_engagement`, `run_client_tooling`
//! - refused before when it differs (`check`): `repo_names`, `exclude`
//! - not compared, a run that reused answers or was stopped by the limit is refused: `full`,
//!   `max_cost_usd`
//! - not compared, a place or a print setting: `repo`, `also_repos`, `export`, `verbose`, `client`
//!
//! `FinderArgs` in `cli/src/inspect_cmd/finder.rs`
//! - compared: `force_pieces`
//! - not compared, what came of it is: `finder`, `model`, `rule_index`
//! - not compared, a note written after the run: `compare_with`
//!
//! `ScanProvenance` in `server/src/onboard.rs`
//! - compared: `thorough`, `deep`, `scanned_with`, `osv_scanner_version`,
//!   `batch_highlight_budget_seconds`
//! - refused before when it differs (`check`): `rules_fingerprint`, `audited_rule_ids`
//! - not compared, the record names the same: `audited_refs`, `audit_model`, `calibration_model`,
//!   `group_review_model`, `clone_judge_model`, `mode`, `camerata_version`
//! - not compared, the lists change from day to day and their rows have a tier of their own:
//!   `vulnerability_data`
//! - not compared, it names the run: `started_at`, `finished_at`, `inspection_started_at`,
//!   `model_sessions`
//!
//! `ScanLedger` in `server/src/scan_ledger.rs`
//! - compared: `efficiency`, `rule_options`, `engagement` (whether it was for a client and whether
//!   the client's own tools ran)
//! - not compared, the record names the same: `ai_key`, `parked_rules`, `rerun`, `escalation`,
//!   `model_stages`
//! - not compared, a run that has it is refused: `cost_cap`, `outage`, `incremental`
//! - not compared, what the run read or found, or a count of it: `rules`, `merged`,
//!   `final_findings_under_rule`, `stages`, `deterministic_deselected`, `key_values`,
//!   `config_gated_pending`, `incomplete_scan_pending`, `advisory_unavailable_pending`,
//!   `advisory_partial_pending`, `not_applicable_pending`, `not_a_problem_pending`,
//!   `not_a_problem_notes`, `input`, `path_hygiene`, `evidence`, `content`, `discarded`,
//!   `fix_merge`, `place_merge`, `conventions`, `group_review`, `stage_telemetry`,
//!   `audited_dependency_files`, `left_out_for_time`, `client_suppressions_found`, `client_suppression_totals`,
//!   `client_suppression_places`, `preview_tools_ran`, `rule_scopes`, `runner_notes`,
//!   `finder_coverage`, `finder_rule_index`, `duplicate_checks`, `rule_fit`, `joined`
//!
//! `ScanReport` in `server/src/onboard.rs`
//! - compared: `provenance`, `ledger`
//! - refused before (`check`): `ai_blocked_reason`, `ai_error`, `repos_not_inspected`
//! - refused before when a part that finds problems failed: `failed_passes`
//! - not compared, the record names the same: `repos`, `run_id`
//! - not compared, what the run read or found, or was made from it: `stacks`, `files_scanned`,
//!   `test_file_count`, `files_excluded`, `excluded_noise_lines`, `code_chars`, `code_lines`,
//!   `code_lines_by_language`, `excluded_mechanical_rules`, `findings`, `proposed_rules`,
//!   `gated`, `blocked`, `message`, `actual_usage`, `deep`, `coverage_notes`, `recommendations`,
//!   `recommendations_by_repo`, `conventions`, `patterns_across_services`, `system_map`,
//!   `architecture_review`, `volume_by_repo`, `tree`, `discarded`, `ai_call_map`, `app_server`,
//!   `app_database`
//!
//! `EngagementRecord` in `server/src/client_lock.rs`
//! - compared: `client_engagement`, `client_tooling_allowed`
//! - not compared, the record names the same: `backend`, `provider`, `models`
//! - not compared, what came of it is: `client_tooling_opt_in`
//!
//! `ScanBuild` in `server/src/run_store/engine_pin.rs`
//! - compared: `version`, `commit`, `dirty`
//! - refused before when it differs (`check`): `corpus_version`
//!
//! `RerunRecord` in `server/src/run_store/engine_pin.rs`
//! - compared: `deterministic_build`
//! - not compared, the report names the same build: `model_build`
//! - not compared, when it was and what came of it: `at`, `recheck`, `version`
//!
//! `RepoRecord` in `server/src/run_store.rs`
//! - refused before when it differs (`check`): `name`, `commit`, `clean`, `tree_at_start`,
//!   `tree_at_end`
//! - not compared, a place: `dir`, `resolved`
//!
//! `AiScanKey` in `server/src/scan_cache.rs`
//! - not compared, the record or the report names the same: `audit_model`, `calibration_model`,
//!   `directives_fingerprint`
//! - not compared, it is part of the build: `prompt_schema_version`
//! - not compared, it is one of the efficiency measures: `terse_output`, `applies_to_routing`

use camerata_server::client_lock::EngagementRecord;
use camerata_server::run_options::RunOption;
use camerata_server::run_store::RunOrigin;
use serde_json::Value;

use super::load::LoadedRun;

/// What a run says about one setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    Is(String),
    /// Nothing, or not enough to compare it, with the reason.
    Unknown(&'static str),
}

const NOT_RECORDED: &str = "not recorded by";
const UNCOMMITTED: &str = "not known for";

fn word(value: &str) -> Recorded {
    if value.trim().is_empty() {
        Recorded::Unknown(NOT_RECORDED)
    } else {
        Recorded::Is(value.to_string())
    }
}

fn on(value: bool) -> Recorded {
    Recorded::Is(if value { "on" } else { "off" }.to_string())
}

fn yes(value: bool) -> Recorded {
    Recorded::Is(if value { "yes" } else { "no" }.to_string())
}

/// The words in one order, or `none` when there are none.
fn list(mut words: Vec<String>, none: &str) -> Recorded {
    words.sort_unstable();
    Recorded::Is(if words.is_empty() {
        none.to_string()
    } else {
        words.join(", ")
    })
}

/// The build that made the run: its version and commit. A build with uncommitted changes is
/// unknown, because two of them at one commit need not be the same.
pub fn build(run: &LoadedRun) -> Recorded {
    match &run.report.provenance.scanned_with {
        Some(b) if b.dirty => Recorded::Unknown(UNCOMMITTED),
        Some(b) if b.commit.is_some() => Recorded::Is(b.readme_label()),
        _ => Recorded::Unknown(NOT_RECORDED),
    }
}

/// The builds that ran the automatic checks again after the run, or `none`.
pub fn later_builds(run: &LoadedRun) -> Recorded {
    let builds: Vec<String> = run
        .record
        .reruns
        .iter()
        .map(|r| r.deterministic_build.short_commit().unwrap_or_default())
        .collect();
    if builds.iter().any(String::is_empty) {
        Recorded::Unknown(NOT_RECORDED)
    } else if run
        .record
        .reruns
        .iter()
        .any(|r| r.deterministic_build.dirty)
    {
        Recorded::Unknown(UNCOMMITTED)
    } else if builds.is_empty() {
        Recorded::Is("none".to_string())
    } else {
        Recorded::Is(builds.join(", "))
    }
}

/// Every setting, always in the same order. The rule library, the selected rules, their texts and
/// the inspected code are not here: [`super::check`] refuses runs that differ in them.
pub fn settings(run: &LoadedRun) -> Vec<(&'static str, Recorded)> {
    let (record, provenance) = (&run.record, &run.report.provenance);
    let (m, pin) = (&record.models, record.pin.as_ref());
    let pinned = |model: Option<&String>| model.map_or(word(""), |m| word(m));
    // An option of the command line. One that was not given is not in the record's arguments, or
    // empty there: the run used the default. A run started in the app keeps other arguments, which
    // do not say these.
    let given = |path: &str| {
        if record.origin != RunOrigin::Cli {
            return Recorded::Unknown(NOT_RECORDED);
        }
        let value = record.args.pointer(path).unwrap_or(&Value::Null);
        Recorded::Is(match value {
            Value::Null | Value::Bool(false) => "the default".to_string(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
    };
    let engagement = |of: fn(&EngagementRecord) -> bool| {
        let record = run.report.ledger.engagement();
        record.map_or(Recorded::Unknown(NOT_RECORDED), |e| yes(of(e)))
    };
    vec![
        ("backend", word(&m.backend)),
        ("mode", word(&m.mode)),
        ("finder", word(&m.finder)),
        (
            "finder model",
            if m.finder == "engine" {
                Recorded::Is("none".to_string())
            } else {
                word(&m.finder_model)
            },
        ),
        ("rule index", on(m.finder_rule_index)),
        (
            "app and server compared",
            match m.app_and_server_nothing_to_compare {
                true => Recorded::Is("nothing to compare".to_string()),
                false => on(m.compare_app_and_server),
            },
        ),
        ("app and database compared", on(m.compare_app_and_database)),
        ("open questions traced", on(m.trace_open_questions)),
        ("other comparisons", list(record.more_ends.names(), "none")),
        ("a text for each place", on(record.text_per_place)),
        ("audit model", word(&m.audit)),
        ("calibration model", word(&m.calibration)),
        ("fix model", word(&m.fix)),
        ("group review model", word(&m.group_review)),
        (
            "clone judge model",
            pinned(pin.map(|p| &p.clone_judge_model)),
        ),
        ("rule fit model", pinned(pin.map(|p| &p.rule_fit_model))),
        ("duplicate check model", given("/dup_check_model")),
        (
            "efficiency measures",
            run.report
                .ledger
                .efficiency()
                .map_or(Recorded::Unknown(NOT_RECORDED), |e| {
                    let off = e.disabled();
                    Recorded::Is(if off.is_empty() {
                        "all on".to_string()
                    } else {
                        format!("off: {}", off.join(", "))
                    })
                }),
        ),
        ("thorough", on(provenance.thorough)),
        ("deep", on(provenance.deep)),
        ("consensus", given("/consensus")),
        ("forced pieces", given("/finder/force_pieces")),
        ("escalation rate", given("/escalation_rate")),
        ("escalation floor", given("/escalation_floor")),
        ("client engagement", engagement(|e| e.client_engagement)),
        (
            "client's own tools run",
            engagement(|e| e.client_tooling_allowed),
        ),
        (
            "keys hidden from the model",
            record
                .raw_model_input
                .map_or(Recorded::Unknown(NOT_RECORDED), |raw| yes(!raw)),
        ),
        (
            "languages switched off",
            pin.map_or(Recorded::Unknown(NOT_RECORDED), |p| {
                list(p.parked_languages.clone(), "none")
            }),
        ),
        (
            "rule options",
            run.report
                .ledger
                .rule_options()
                .map_or(Recorded::Unknown(NOT_RECORDED), |options| {
                    let words =
                        |o: &RunOption| format!("{} {} in {}", o.rule_id, o.option_id, o.repo);
                    list(options.iter().map(words).collect(), "all default")
                }),
        ),
        (
            "vulnerability scanner",
            Recorded::Is(
                provenance
                    .osv_scanner_version
                    .clone()
                    .unwrap_or_else(|| "none".to_string()),
            ),
        ),
        (
            "time limit of the automatic checks per file",
            Recorded::Is(
                provenance
                    .batch_highlight_budget_seconds
                    .map_or_else(|| "none".to_string(), |s| format!("{s} seconds")),
            ),
        ),
        ("build", build(run)),
        ("build that ran the checks again", later_builds(run)),
    ]
}

/// Whether both runs were made by one build, checks run again included. `false` when either does
/// not say.
pub fn one_build(a: &LoadedRun, b: &LoadedRun) -> bool {
    let same =
        |x: Recorded, y: Recorded| matches!((x, y), (Recorded::Is(x), Recorded::Is(y)) if x == y);
    same(build(a), build(b)) && same(later_builds(a), later_builds(b))
}

/// The settings in which two runs differ, or that one of them does not record, one phrase each:
/// `backend (cli and api)`, `rule fit model (not recorded by run 2)`.
pub fn differences(a: &LoadedRun, b: &LoadedRun) -> Vec<String> {
    settings(a)
        .into_iter()
        .zip(settings(b))
        .filter_map(|((name, x), (_, y))| match (x, y) {
            (Recorded::Is(x), Recorded::Is(y)) if x == y => None,
            (Recorded::Is(x), Recorded::Is(y)) => Some(format!("{name} ({x} and {y})")),
            (x, y) => {
                let unknown: Vec<(&str, usize)> = [(x, a.number), (y, b.number)]
                    .into_iter()
                    .filter_map(|(value, run)| match value {
                        Recorded::Unknown(why) => Some((why, run)),
                        Recorded::Is(_) => None,
                    })
                    .collect();
                let runs: Vec<String> = unknown.iter().map(|(_, n)| format!("run {n}")).collect();
                let changed = unknown.iter().any(|(why, _)| *why == UNCOMMITTED);
                Some(format!(
                    "{name} ({} {}{})",
                    if changed { UNCOMMITTED } else { NOT_RECORDED },
                    runs.join(" and "),
                    if changed {
                        ": it had uncommitted changes"
                    } else {
                        ""
                    }
                ))
            }
        })
        .collect()
}
