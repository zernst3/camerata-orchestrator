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

use camerata_server::run_store::{FinishOutcome, ModelsRecord, NewRun, RunOrigin, RunStore};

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

/// One saved run per pass (`passes` of them), all made before the first pass starts, so a state
/// folder that cannot hold them refuses the command before any model call. `Err` is the reason
/// a run folder could not be made.
pub fn create_pass_runs(
    inputs: &PassRunInputs<'_>,
    passes: usize,
) -> Result<Vec<Arc<RunStore>>, String> {
    let audit_model = camerata_server::ai_audit::resolve_audit_model(inputs.model);
    let ai_scan_key = camerata_server::scan_cache::AiScanKey::new(
        &audit_model,
        inputs.calibration_model,
        inputs.selected,
    );
    let models = ModelsRecord::from_picks(
        inputs.model,
        inputs.calibration_model,
        inputs.controls,
        "cli",
        "parallel",
    );
    let pin =
        camerata_server::run_store::engine_pin::EnginePin::for_run(inputs.corpus, inputs.controls);
    let key = project_key(inputs.repo);
    let mut runs = Vec::with_capacity(passes);
    for pass in 1..=passes {
        let store = RunStore::create(NewRun {
            project_key: key.clone(),
            repos: inputs.sources.to_vec(),
            models: models.clone(),
            ai_scan_key: ai_scan_key.clone(),
            args: serde_json::json!({
                "command": "repeatability",
                "pass": pass,
                "of": passes,
                "repo": inputs.repo,
                "backend": "cli",
                "client_engagement": inputs.client_engagement,
            }),
            estimate_usd: inputs.estimate_usd,
            include_alternatives: inputs.corpus.is_some(),
            origin: RunOrigin::Repeatability,
            restarted_from: None,
            project_id: None,
            pin: pin.clone(),
            rules: inputs.corpus,
        })
        .map_err(|e| e.to_string())?;
        runs.push(store);
    }
    Ok(runs)
}

/// Record the end of a pass: the scan reached its end and no report was written; the record says
/// why ([`PASS_RUN_REASON`]). The session list stays in the folder.
pub fn finish_pass_run(store: &RunStore) {
    store.finish(&FinishOutcome {
        failures: Vec::new(),
        not_run: Vec::new(),
        scan_reached_end: true,
        export_written: false,
        complete: false,
        incomplete_reasons: vec![PASS_RUN_REASON.to_string()],
        export_held: false,
    });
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
}
