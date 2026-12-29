//! A saved cockpit run that its own spend limit stopped, and whose resume is refused (#576, #892).
//!
//! [`seed_unpriced_run`] writes the run the way a cockpit inspection leaves one, through the run
//! store's own code: [`RunStore::create`] with the cockpit as its origin and the project it was
//! started in, its one AI scan reply stored by the run's journal ([`JournalLlm`]) from a stand-in
//! model, its spend limit saved ([`RunStore::save_spend_limit`]) and the attempt finished as one
//! the spend limit stopped ([`RunStore::finish_checked`]). Nothing reaches a network.
//!
//! The stored reply recorded no cost, and its model ([`UNPRICED_MODEL`], made up) has no list
//! price to price its tokens from. So the spend limit cannot count what the run already spent, and
//! a resume under it is refused before anything is sent: in the cockpit's preview
//! ([`crate::run_store::preview_resume`]), in its resume job and on the command line. The whole-app
//! click-through of #892 and the cockpit's component test both start from this run, so the two
//! read the same refusal.
//!
//! The run is written under the process's state folder (`CAMERATA_STATE_DIR`), which every caller
//! points at a temporary folder of its own; never a real data folder.

use std::path::Path;

use crate::llm::{LlmPort, LlmRequest, LlmResponse};
use crate::run_store::journal::JournalLlm;
use crate::run_store::{
    engine_pin::EnginePin, FinishNotRun, FinishOutcome, ModelsRecord, NewRun, PartKind, PartStatus,
    RunOrigin, RunStore,
};
use crate::scan_cache::AiScanKey;

/// The spend limit the run was saved with, in US dollars.
pub const LIMIT_USD: f64 = 5.0;

/// The made-up model the run's stored reply came from. It has no list price.
pub const UNPRICED_MODEL: &str = "vendor/unpriced";

/// The passes the spend limit stopped before they ran, as a finished attempt names them.
const NOT_RUN: [&str; 4] = [
    "calibration",
    "finding detail",
    "fix-specific generation",
    "group review",
];

/// The model the run's one AI scan call went to: it answers with no findings, reports no dollar
/// figure and names [`UNPRICED_MODEL`].
struct UnpricedModel;

#[async_trait::async_trait]
impl LlmPort for UnpricedModel {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        Ok(LlmResponse {
            text: r#"{"findings":[],"proposed_rules":[],"needs_files":[]}"#.to_string(),
            model: UNPRICED_MODEL.to_string(),
            backend: "api".to_string(),
            cost_usd: None,
            input_tokens: Some(12_000),
            output_tokens: Some(400),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
        })
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Write the run: started in the cockpit project `project_id` on the repository `repo`, whose
/// clone is the folder `dir`. Returns the run's id.
///
/// # Errors
/// What the run store or the journal said, when the run could not be written as described. The
/// seed fails closed: a caller never starts from a run it did not get.
pub async fn seed_unpriced_run(project_id: &str, repo: &str, dir: &Path) -> Result<String, String> {
    let models = ModelsRecord {
        audit: UNPRICED_MODEL.to_string(),
        calibration: UNPRICED_MODEL.to_string(),
        fix: UNPRICED_MODEL.to_string(),
        backend: "api".to_string(),
        mode: "parallel".to_string(),
        resolved: true,
        group_review: String::new(),
        finder: String::new(),
        finder_model: String::new(),
        scan_exclusions: Vec::new(),
        finder_rule_index: false,
        compare_app_and_server: false,
        app_and_server_nothing_to_compare: false,
        compare_app_and_database: false,
        trace_open_questions: false,
    };
    let ai_scan_key = AiScanKey {
        audit_model: UNPRICED_MODEL.to_string(),
        calibration_model: String::new(),
        prompt_schema_version: crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
        directives_fingerprint: "resume-refusal-seed".to_string(),
        terse_output: false,
        applies_to_routing: true,
    };
    let store = RunStore::create(NewRun {
        project_key: crate::scan_cache::state_dir::repo_state_key(dir),
        repos: vec![(repo.to_string(), dir.to_path_buf())],
        models,
        ai_scan_key,
        // The cockpit's scan request, as the app saves it; the limit is added below, the way a
        // run's limit is saved.
        args: serde_json::json!({ "repos": [repo] }),
        estimate_usd: None,
        include_alternatives: false,
        origin: RunOrigin::Cockpit,
        project_id: Some(project_id.to_string()),
        pin: EnginePin::for_run(None, &crate::cost_cap::RunControls::default()),
        rules: None,
        restarted_from: None,
    })
    .map_err(|e| format!("the run could not be created: {e}"))?;
    store
        .save_spend_limit(Some(LIMIT_USD))
        .map_err(|e| format!("the spend limit could not be saved: {e}"))?;

    // The deterministic tools ran, then the AI scan's one call, stored by the run's journal.
    store.set_part(repo, PartKind::Tools, PartStatus::Done, None);
    store.set_part(repo, PartKind::Scan, PartStatus::Running, None);
    let mut ask = LlmRequest::new(format!(
        "Repository: {repo}\nCheck the files below against the selected rules."
    ))
    .with_system(crate::ai_audit::audit_system_prompt_with(false));
    ask.model = UNPRICED_MODEL.to_string();
    let model = UnpricedModel;
    crate::prompt_frame::with_seed(
        Some(store.nonce_seed()),
        JournalLlm::new(&model, store.clone()).complete(ask),
    )
    .await
    .map_err(|e| format!("the AI scan reply could not be stored: {e}"))?;
    store.set_part(repo, PartKind::Scan, PartStatus::Done, None);

    // Then the spend limit stopped the run before the other passes.
    let outcome = FinishOutcome {
        failures: Vec::new(),
        not_run: NOT_RUN
            .iter()
            .map(|pass| FinishNotRun {
                repo: repo.to_string(),
                pass: (*pass).to_string(),
            })
            .collect(),
        scan_reached_end: false,
        export_written: false,
        complete: false,
        incomplete_reasons: vec![format!(
            "the spend limit stopped the run; {} parts did not run and were never checked",
            NOT_RUN.len()
        )],
        export_held: false,
    };
    store
        .finish_checked(&outcome)
        .map_err(|e| format!("the run could not be finished: {e}"))?;
    let run_id = store.run_id();
    // The process is done with it: the lock goes, as it does when a cockpit job ends.
    drop(store);
    Ok(run_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_store::{liveness_of, preview_resume, read_record, runs_dir, RunState};

    fn git_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(dir.path())
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .env("GIT_AUTHOR_NAME", "Acme developer")
                .env("GIT_AUTHOR_EMAIL", "developer@example.com")
                .env("GIT_COMMITTER_NAME", "Acme developer")
                .env("GIT_COMMITTER_EMAIL", "developer@example.com")
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.path().join("app.py"), "print('hello')\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "one"]);
        dir
    }

    /// The seeded run is what the cockpit offers to finish: a cockpit run of the project, stopped
    /// by its spend limit, its request one the app can read back. Its preview is refused for the
    /// stored reply that cannot be priced and for nothing else, in these exact words.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn the_seeded_run_is_offered_and_its_resume_is_refused_for_its_unpriced_reply() {
        let state = tempfile::tempdir().unwrap();
        let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
        let repo = git_repo();

        let id = seed_unpriced_run("project-1", "acme/portal", repo.path())
            .await
            .expect("the seed");

        let record = read_record(&id).unwrap();
        assert_eq!(record.origin, RunOrigin::Cockpit);
        assert_eq!(record.project_id.as_deref(), Some("project-1"));
        assert_eq!(
            record.state(liveness_of(&runs_dir().join(&id))),
            RunState::Incomplete
        );
        assert_eq!(
            record.incomplete_reasons,
            ["the spend limit stopped the run; 4 parts did not run and were never checked"]
        );
        assert_eq!(record.args["max_cost_usd"].as_f64(), Some(LIMIT_USD));
        assert_eq!(record.args["repos"], serde_json::json!(["acme/portal"]));

        let preview = preview_resume(&id).unwrap();
        assert_eq!(
            preview.refusal.as_deref(),
            Some(
                format!(
                    "Run {id} cannot be resumed under its spend limit of $5.00: 1 stored reply \
                     recorded no cost, and vendor/unpriced has no list price to price its tokens \
                     from, so the limit cannot count what the run already spent. Nothing was sent \
                     to a model. Start the inspection again to run it under a limit."
                )
                .as_str()
            )
        );
        assert!(
            preview
                .text
                .contains("- acme/portal: calibration and estimates"),
            "what the limit stopped remains: {}",
            preview.text
        );
        assert!(
            !preview.text.contains("- acme/portal: AI scan"),
            "the stored scan is not run again: {}",
            preview.text
        );
    }
}
