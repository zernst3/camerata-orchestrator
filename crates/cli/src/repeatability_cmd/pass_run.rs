//! The saved run each repeatability pass keeps on the Claude Code backend (#907).
//!
//! Every `claude -p` call persists its prompt, client source included, in a session file of
//! Claude Code's, and "Delete source" removes only the sessions a list names (#889). A list
//! belongs to a saved run, so each pass on the Claude Code backend is a saved run of its own: its
//! folder holds the list, each session goes on it before its call is made, and
//! `camerata run delete-source --run <id>` (or the project's "Delete source", which reaches every
//! run that covers the project's checkouts) removes them like any run's.
//!
//! A pass's run is a measurement, not an inspection: it is saved with the origin
//! [`RunOrigin::Repeatability`], which no resume, rerun, recheck or project list takes, and it
//! journals no model reply (every answer cache stays bypassed). Its record says why it has no
//! report ([`PASS_RUN_REASON`]).

use std::sync::Arc;

use camerata_server::run_store::{
    FinishOutcome, ModelsRecord, NewRun, RunOrigin, RunStore, RunStoreError,
};

/// The reason a pass's saved run gives for having no report.
pub const PASS_RUN_REASON: &str = "a repeatability pass: it measures drift and writes no \
    report, so it is never resumed; it is kept for the list of its Claude Code sessions, which \
    `camerata run delete-source --run <id>` removes";

/// What every pass's saved run records about the command.
pub struct PassRunInputs<'a> {
    pub repo: &'a std::path::Path,
    pub sources: &'a [(String, std::path::PathBuf)],
    pub selected: &'a [camerata_server::onboard::SelectedRule],
    pub model: Option<&'a str>,
    pub calibration_model: Option<&'a str>,
    pub controls: &'a camerata_server::cost_cap::RunControls,
    pub corpus: Option<&'a camerata_rules::RuleSet>,
    pub estimate_usd: Option<f64>,
    pub client_engagement: bool,
}

/// The key a pass's runs are saved under: the repo's, marked as repeatability's own, so the
/// passes never count against the saved inspections of the same repo when old runs are cleaned
/// up.
pub fn project_key(repo: &std::path::Path) -> String {
    format!(
        "repeatability-{}",
        camerata_server::scan_cache::state_dir::repo_state_key(repo)
    )
}

/// Why the command stops when a pass's run cannot be saved, in plain words, from the store's
/// error: a run folder that cannot be written has its own fix; any other refusal (a test clock
/// that cannot be read, rules that do not match the build) is given as the store said it.
pub fn creation_refusal(e: &RunStoreError) -> String {
    match e {
        RunStoreError::Io(_) => format!(
            "{} ({e})",
            camerata_server::session_lists::refusal_without_run_folder(
                true,
                false,
                false,
                "make the state folder writable, then start again",
            )
            .unwrap_or_default()
        ),
        other => format!(
            "This run cannot start: the saved run that keeps the list of its Claude Code \
             sessions was refused ({other}). Nothing was sent to the model."
        ),
    }
}

/// The saved run of one measurement on the Claude Code backend, a pass of `camerata repeatability`
/// or an inspection of `camerata prove-rule`: its folder holds the list of the sessions. `key` is
/// what it is kept under and `args` what it records about its command.
pub fn measuring_run(
    inputs: &PassRunInputs<'_>,
    key: &str,
    origin: RunOrigin,
    args: serde_json::Value,
) -> Result<Arc<RunStore>, RunStoreError> {
    let audit_model = camerata_server::ai_audit::resolve_audit_model(inputs.model);
    RunStore::create(NewRun {
        project_key: key.to_string(),
        repos: inputs.sources.to_vec(),
        models: ModelsRecord::from_picks(
            inputs.model,
            inputs.calibration_model,
            inputs.controls,
            "cli",
            "parallel",
        ),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(
            &audit_model,
            inputs.calibration_model,
            inputs.selected,
        ),
        args,
        estimate_usd: inputs.estimate_usd,
        include_alternatives: inputs.corpus.is_some(),
        origin,
        restarted_from: None,
        project_id: None,
        pin: camerata_server::run_store::engine_pin::EnginePin::for_run(
            inputs.corpus,
            inputs.controls,
        ),
        rules: inputs.corpus,
    })
}

/// One saved run per pass (`passes` of them), all made before the first pass starts, so a state
/// folder that cannot hold them refuses the command before any model call. `Err` is the refusal
/// ([`creation_refusal`]); a run made before the one that failed is finished as never started,
/// so it is not left looking interrupted.
pub fn create_pass_runs(
    inputs: &PassRunInputs<'_>,
    passes: usize,
) -> Result<Vec<Arc<RunStore>>, String> {
    let key = project_key(inputs.repo);
    let mut runs = Vec::with_capacity(passes);
    for pass in 1..=passes {
        let store = measuring_run(
            inputs,
            &key,
            RunOrigin::Repeatability,
            serde_json::json!({
                "command": "repeatability",
                "pass": pass,
                "of": passes,
                "repo": inputs.repo,
                "backend": "cli",
                "client_engagement": inputs.client_engagement,
            }),
        );
        match store {
            Ok(store) => runs.push(store),
            Err(e) => {
                for made in &runs {
                    made.finish(&outcome(false, vec![NOT_STARTED_REASON.to_string()]));
                }
                return Err(creation_refusal(&e));
            }
        }
    }
    Ok(runs)
}

/// The reason a pass's run gives when the command was refused before it started.
pub const NOT_STARTED_REASON: &str = "the repeatability command was refused before any model \
    call, so this pass never ran";

fn outcome(scan_reached_end: bool, incomplete_reasons: Vec<String>) -> FinishOutcome {
    FinishOutcome {
        failures: Vec::new(),
        not_run: Vec::new(),
        scan_reached_end,
        export_written: false,
        complete: false,
        incomplete_reasons,
        export_held: false,
    }
}

/// Record the end of a pass. No report was written, so the record says why
/// ([`PASS_RUN_REASON`]), then each failed pass of the audit (`notes`, as the report lists them).
/// Only a pass that `completed` marks its parts done. The session list stays in the folder.
pub fn finish_pass_run(store: &RunStore, completed: bool, notes: &[String]) {
    finish_measuring_run(store, completed, PASS_RUN_REASON, notes);
}

/// [`finish_pass_run`] with the reason another measuring command gives for having no report.
pub fn finish_measuring_run(store: &RunStore, completed: bool, reason: &str, notes: &[String]) {
    let mut reasons = vec![reason.to_string()];
    reasons.extend(notes.iter().cloned());
    store.finish(&outcome(completed, reasons));
}

#[cfg(test)]
mod tests {
    use super::super::{RepeatabilityOutcome, RunSummary};

    fn summary(run: usize, run_id: Option<&str>) -> RunSummary {
        RunSummary {
            run,
            run_id: run_id.map(str::to_string),
            findings: 0,
            cost_usd: None,
            complete: true,
            notes: Vec::new(),
        }
    }

    /// On the Claude Code backend the report names each pass's saved run and says how to remove
    /// its sessions; on the API backend (no saved run) it says neither.
    #[test]
    fn the_text_report_names_each_saved_run_and_how_to_remove_its_sessions() {
        let diff = camerata_server::repeatability::diff_runs(&[], &[]);
        let saved = RepeatabilityOutcome::new(
            vec![summary(1, Some("run-a")), summary(2, Some("run-b"))],
            String::new(),
            diff.clone(),
        )
        .render_text();
        assert!(saved.contains("  run 1: 0 findings"), "{saved}");
        assert!(saved.contains("    saved as run run-a\n"), "{saved}");
        assert!(saved.contains("    saved as run run-b\n"), "{saved}");
        assert!(
            saved.contains("Remove them with `camerata run delete-source --run <id>`"),
            "{saved}"
        );
        let json = RepeatabilityOutcome::new(
            vec![summary(1, Some("run-a")), summary(2, Some("run-b"))],
            String::new(),
            diff.clone(),
        )
        .render_json();
        assert!(json.contains("\"run_id\": \"run-a\""), "{json}");

        let unsaved = RepeatabilityOutcome::new(
            vec![summary(1, None), summary(2, None)],
            String::new(),
            diff,
        )
        .render_text();
        assert!(!unsaved.contains("saved as run"), "{unsaved}");
        assert!(!unsaved.contains("delete-source"), "{unsaved}");
    }

    /// The passes are kept under a key of their own, so they never take a slot of the repo's saved
    /// inspections when old runs are cleaned up.
    #[test]
    fn a_passes_runs_are_kept_under_a_key_of_their_own() {
        let repo = tempfile::tempdir().unwrap();
        let key = super::project_key(repo.path());
        assert_eq!(
            key,
            format!(
                "repeatability-{}",
                camerata_server::scan_cache::state_dir::repo_state_key(repo.path())
            )
        );
        assert_ne!(
            key,
            camerata_server::scan_cache::state_dir::repo_state_key(repo.path())
        );
    }

    /// A run folder that cannot be written says to make the state folder writable; any other
    /// refusal from the store is given as the store said it, never with that fix.
    #[test]
    fn the_refusal_names_the_fix_that_fits_the_error() {
        use camerata_server::run_store::RunStoreError;
        let io = super::creation_refusal(&RunStoreError::Io("permission denied".into()));
        assert!(
            io.contains("cannot start on the Claude Code backend"),
            "{io}"
        );
        assert!(io.contains("make the state folder writable"), "{io}");
        assert!(io.contains("Nothing was sent to the model"), "{io}");
        let clock = super::creation_refusal(&RunStoreError::Refused(
            "the test clock cannot be read".into(),
        ));
        assert!(clock.contains("the test clock cannot be read"), "{clock}");
        assert!(clock.contains("Nothing was sent to the model"), "{clock}");
        assert!(!clock.contains("state folder writable"), "{clock}");
    }

    /// A pass whose audit failed is recorded with the pass reason, then each failure, and its
    /// parts are not marked done; a pass that completed marks them done. Both stay incomplete:
    /// no report is written.
    #[test]
    #[serial_test::serial(process_env)]
    fn a_finished_pass_records_its_failures_and_only_a_complete_pass_marks_its_parts_done() {
        use camerata_server::run_store::{read_record, PartKind, PartStatus, RunStatus};
        let state = tempfile::tempdir().unwrap();
        let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
        let repo = tempfile::tempdir().unwrap();
        let sources = vec![("acme/app".to_string(), repo.path().to_path_buf())];
        let controls = camerata_server::cost_cap::RunControls::default();
        let runs = super::create_pass_runs(
            &super::PassRunInputs {
                repo: repo.path(),
                sources: &sources,
                selected: &[],
                model: None,
                calibration_model: None,
                controls: &controls,
                corpus: None,
                estimate_usd: None,
                client_engagement: false,
            },
            2,
        )
        .expect("both runs");
        let failure = "acme/app: scan: the model is unavailable".to_string();
        super::finish_pass_run(&runs[0], false, std::slice::from_ref(&failure));
        super::finish_pass_run(&runs[1], true, &[]);

        let failed = read_record(&runs[0].run_id()).unwrap();
        assert_eq!(failed.status, RunStatus::Incomplete);
        assert_eq!(
            failed.incomplete_reasons,
            [super::PASS_RUN_REASON.to_string(), failure]
        );
        let scan = |r: &camerata_server::run_store::RunRecord| {
            r.plan
                .iter()
                .find(|p| p.kind == PartKind::Scan)
                .map(|p| p.status)
        };
        assert_ne!(scan(&failed), Some(PartStatus::Done), "{:?}", failed.plan);
        let done = read_record(&runs[1].run_id()).unwrap();
        assert_eq!(done.status, RunStatus::Incomplete);
        assert_eq!(done.incomplete_reasons, [super::PASS_RUN_REASON]);
        assert_eq!(scan(&done), Some(PartStatus::Done), "{:?}", done.plan);
    }
}
