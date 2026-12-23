//! Saved runs for the tests, written as the run store writes them and read back through the
//! command's own reader.

use serde_json::{json, Value};
use tempfile::TempDir;

use super::load::{load, LoadedRun};
use super::verdict::Margin;
use super::{compare_loaded, Against, CompareError, Comparison};

pub const REPO: &str = "acme-shop";
/// The commit of the build every run names.
pub const BUILD: &str = "3333333333333333333333333333333333333333";

/// An empty ledger that says which efficiency measures were on, as every inspection's does.
pub fn ledger() -> Value {
    let mut ledger = camerata_server::scan_ledger::ScanLedger::default();
    ledger.record_efficiency(camerata_server::efficiency::EfficiencyConfig::default());
    ledger.record_rule_options(Vec::new());
    let mut ledger = serde_json::to_value(ledger).expect("a ledger");
    ledger["engagement"] = json!({
        "client_engagement": false, "backend": "cli", "provider": "acme", "models": [],
        "client_tooling_opt_in": false, "client_tooling_allowed": false,
    });
    ledger
}

/// A saved run to write.
#[derive(Clone)]
pub struct SavedRun {
    pub report: Value,
    pub record: Value,
}

/// A row of the model's tier.
pub fn ai(rule: &str, path: &str, line: usize, severity: &str, snippet: &str) -> Value {
    let mut row = floor(rule, path, line, severity, snippet);
    row["confidence"] = json!("high");
    row
}

/// A row of the deterministic tier.
pub fn floor(rule: &str, path: &str, line: usize, severity: &str, snippet: &str) -> Value {
    json!({
        "repo": REPO, "path": path, "line": line, "rule_id": rule,
        "severity": severity, "snippet": snippet, "detail": "Made up for the test.",
        "status": "active", "kind": "defect",
    })
}

/// A part that failed.
pub fn failed(pass: &str, files: &[&str], class: &str) -> Value {
    json!({
        "repo": REPO, "pass": pass, "reason": "no answer came back",
        "files_not_reviewed": files.len(), "class": class, "files": files,
    })
}

/// A complete run with this id and these rows.
pub fn run(id: &str, rows: Vec<Value>) -> SavedRun {
    let commit = "1111111111111111111111111111111111111111";
    SavedRun {
        report: json!({
            "repos": [REPO], "files_scanned": 2, "findings": rows, "proposed_rules": [],
            "gated": false, "message": null, "run_id": id,
            "provenance": {
                "audited_refs": [{"repo": REPO, "sha": commit, "branch": null}],
                "audit_model": "model-a", "calibration_model": "model-b",
                "mode": "parallel", "thorough": false, "deep": false,
                "rules_fingerprint": "rules-1",
                "audited_rule_ids": ["ACME-ONE-1", "ACME-TWO-1"],
                "camerata_version": "0.0.0", "osv_scanner_version": null,
                "started_at": "2026-12-01T10:00:00Z", "finished_at": "2026-12-01T10:30:00Z",
                "scanned_with": {
                    "version": "0.0.0", "commit": BUILD, "dirty": false,
                    "corpus_version": "library-1",
                },
            },
            "ledger": ledger(),
        }),
        record: json!({
            "schema": 1, "run_id": id, "created_at": "2026-12-01T10:00:00Z",
            "updated_at": "2026-12-01T10:30:00Z", "status": "complete", "origin": "cli",
            "attempt": 1, "engine_version": "0.0.0", "project_key": "acme",
            "repos": [{
                "name": REPO, "dir": "/acme/shop", "commit": commit, "clean": true,
                "tree_at_start": "tree-1",
            }],
            "models": {
                "audit": "model-a", "calibration": "model-b", "fix": "model-c",
                "backend": "cli", "mode": "parallel", "finder": "agent",
                "group_review": "model-g", "finder_model": "model-f",
            },
            "pin": {
                "build": {
                    "version": "0.0.0", "commit": BUILD, "dirty": false,
                    "prompt_schema": 1, "clone_prompt_schema": 1,
                },
                "corpus_version": "library-1", "clone_judge_model": "model-j",
                "rule_fit_model": "model-r",
            },
            "rules_fingerprint": "rules-1",
            "ai_scan_key": {
                "audit_model": "model-a", "calibration_model": "model-b",
                "prompt_schema_version": 1, "directives_fingerprint": "directives-1",
            },
            "nonce_seed": "00", "args": {}, "raw_model_input": false,
            "plan": [
                {"id": "scan", "repo": REPO, "kind": "scan", "status": "done"},
                {"id": "export", "kind": "export", "status": "done"},
            ],
        }),
    }
}

impl SavedRun {
    /// Write the run folder, named by the run's id, and return its path.
    pub fn save(&self, root: &TempDir) -> String {
        let dir = root
            .path()
            .join(self.record["run_id"].as_str().expect("a run id"));
        std::fs::create_dir_all(&dir).expect("a run folder");
        for (name, value) in [("report.json", &self.report), ("run.json", &self.record)] {
            std::fs::write(dir.join(name), value.to_string()).expect("a run file");
        }
        dir.display().to_string()
    }
}

/// The runs, saved and read back.
pub fn loaded(runs: &[SavedRun]) -> Vec<LoadedRun> {
    let root = TempDir::new().expect("a folder");
    runs.iter()
        .enumerate()
        .map(|(n, r)| load(n + 1, &r.save(&root)).expect("the run reads"))
        .collect()
}

/// With `baseline`: the first two runs are the baseline, with the margin a user gets.
pub fn compared(runs: &[SavedRun], baseline: bool) -> Result<Comparison, CompareError> {
    let against = baseline.then_some(Against {
        runs: 2,
        margin: Margin::DEFAULT,
    });
    compare_loaded(&loaded(runs), against)
}
