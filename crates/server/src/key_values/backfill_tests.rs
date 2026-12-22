//! The key-value check of a saved inspection (#1005): it writes the record a run writes, where a
//! run writes it, with no model call, and refuses (writing nothing) whenever a repository is not
//! the code the inspection read. Every value is made up at runtime by `camerata_secrets::fixtures`;
//! a failing assertion never prints text that may hold one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use camerata_secrets::fixtures::{recovery_phrase, wallet_hex_key};
use http_body_util::BodyExt;

use crate::inspections::{InspectionEntry, InspectionKind};
use crate::key_values::KeyValueRecord;
use crate::onboard::{AuditedRef, ScanReport};
use crate::AppState;

pub(super) const REPO: &str = "acme/chain-donations";

/// Run git in `dir` with no user or system configuration and a fixed identity and date.
pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_COUNT", "0")
        .env("GIT_AUTHOR_NAME", "Acme tester")
        .env("GIT_AUTHOR_EMAIL", "tester@example.com")
        .env("GIT_COMMITTER_NAME", "Acme tester")
        .env("GIT_COMMITTER_EMAIL", "tester@example.com")
        .env("GIT_AUTHOR_DATE", "2026-11-02T10:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-11-02T10:00:00Z")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub(super) fn write(root: &Path, rel: &str, content: impl AsRef<[u8]>) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
    std::fs::write(path, content).expect("write");
}

/// A data folder with one project, its repository a git checkout of `files` at one commit, and
/// one saved inspection of that commit made by a build before #924 (no key-value record).
pub(super) struct Saved {
    pub(super) _data: tempfile::TempDir,
    pub(super) checkout: PathBuf,
    pub(super) state: AppState,
    pub(super) project_id: String,
    pub(super) sha: String,
}

impl Saved {
    pub(super) fn new(files: &[(&str, String)]) -> Self {
        Self::with_state(files, AppState::from_data_dir)
    }

    pub(super) fn with_state(
        files: &[(&str, String)],
        make: impl FnOnce(&Path) -> AppState,
    ) -> Self {
        let data = tempfile::tempdir().expect("tempdir");
        let checkout = data.path().join("clones").join("acme-chain-donations");
        std::fs::create_dir_all(&checkout).expect("checkout dir");
        git(&checkout, &["init", "-q", "-b", "main"]);
        for (rel, text) in files {
            write(&checkout, rel, text);
        }
        git(&checkout, &["add", "-A"]);
        git(
            &checkout,
            &["commit", "-q", "-m", "The code the inspection read"],
        );
        let sha = git(&checkout, &["rev-parse", "HEAD"]);
        let state = make(&data.path().join("camerata"));
        let project = state
            .projects
            .create("Acme", vec![REPO.to_string()])
            .expect("project created");
        state
            .settings
            .set_repo_path(REPO, Some(checkout.to_string_lossy().into_owned()));
        let saved = Self {
            _data: data,
            checkout,
            state,
            project_id: project.id,
            sha,
        };
        saved.save_inspection(Vec::new());
        saved
    }

    /// Save a pre-#924 inspection of the checkout's commit, its rows `findings`.
    pub(super) fn save_inspection(&self, findings: Vec<crate::onboard::Finding>) {
        let mut report = ScanReport::gated(&[REPO.to_string()]);
        report.gated = false;
        report.findings = findings;
        report.provenance.started_at = "2026-11-02T10:05:00Z".to_string();
        report.provenance.finished_at = "2026-11-02T10:09:00Z".to_string();
        report.provenance.audited_refs = vec![AuditedRef {
            repo: REPO.to_string(),
            sha: Some(self.sha.clone()),
            branch: Some("main".to_string()),
            dirty: false,
            ..Default::default()
        }];
        // Saved by a build that kept no record: the field is not in the file.
        let mut saved = serde_json::to_value(&report).expect("report json");
        saved["ledger"]
            .as_object_mut()
            .expect("ledger")
            .remove("key_values");
        let report: ScanReport = serde_json::from_value(saved).expect("loads");
        assert_eq!(
            report.ledger.key_values(),
            &KeyValueRecord::SavedBeforeRecording
        );
        let entry = InspectionEntry::from_report(&self.project_id, report, InspectionKind::Full);
        self.state.inspections.append(entry).expect("saved");
        self.state
            .inspections
            .attach_rule_snapshot(&self.project_id, &camerata_rules::RuleSet::default())
            .expect("rules kept");
    }

    /// Post the check, returning the status and the body text.
    pub(super) async fn check(&self) -> (StatusCode, String) {
        let resp = super::super::check_route::check_key_values(
            axum::extract::State(self.state.clone()),
            axum::extract::Path(self.project_id.clone()),
            axum::extract::Query(Default::default()),
        )
        .await;
        body_of(resp).await
    }

    /// Post the check of the saved inspection with the id `inspection`.
    pub(super) async fn check_of(&self, inspection: &str) -> (StatusCode, String) {
        let resp = super::super::check_route::check_key_values(
            axum::extract::State(self.state.clone()),
            axum::extract::Path(self.project_id.clone()),
            axum::extract::Query(crate::served_inspection::InspectionQuery {
                inspection: Some(inspection.to_string()),
            }),
        )
        .await;
        body_of(resp).await
    }

    /// Download the triage log, an export every record state refuses or passes the same way.
    pub(super) async fn triage_log(&self) -> (StatusCode, String) {
        let resp = crate::export_triage_log(
            axum::extract::State(self.state.clone()),
            axum::extract::Path(self.project_id.clone()),
            axum::extract::Query(Default::default()),
        )
        .await;
        body_of(resp).await
    }

    /// The record every export of the project reads now.
    pub(super) fn record(&self) -> KeyValueRecord {
        self.state
            .get_last_scan(&self.project_id)
            .expect("an inspection")
            .ledger
            .key_values()
            .clone()
    }

    /// The record the store has on disk, read by a fresh store.
    pub(super) fn record_on_disk(&self) -> KeyValueRecord {
        let dir = self
            .state
            .inspections
            .dir()
            .expect("a file store")
            .to_path_buf();
        crate::inspections::InspectionStore::at(dir)
            .latest(&self.project_id)
            .expect("an entry on disk")
            .report
            .ledger
            .key_values()
            .clone()
    }
}

pub(super) async fn body_of(resp: axum::response::Response) -> (StatusCode, String) {
    let status = resp.status();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// The files of a clean repository with one key in a file no export quotes.
pub(super) fn files_with_a_key(key: &str) -> Vec<(&'static str, String)> {
    vec![
        ("package.json", "{\"name\":\"acme-chain-donations\"}\n".to_string()),
        (
            "src/payout/signer.ts",
            format!(
                "import {{ Wallet }} from \"ethers\";\nconst signer = new Wallet(\n  \"{key}\",\n);\n"
            ),
        ),
    ]
}

/// Where each recorded value was found (`kind at source`), never the value.
pub(super) fn origins(record: &KeyValueRecord) -> Vec<String> {
    match record {
        KeyValueRecord::Recorded { set, .. } => set
            .origins()
            .into_iter()
            .map(|o| format!("{} at {}", o.kind, o.source))
            .collect(),
        other => panic!("not recorded: {}", state_of(other)),
    }
}

/// The record's state, never its contents.
pub(super) fn state_of(record: &KeyValueRecord) -> &'static str {
    match record {
        KeyValueRecord::NotSearched => "not searched",
        KeyValueRecord::Recorded { .. } => "recorded",
        KeyValueRecord::SavedBeforeRecording => "saved before recording",
        KeyValueRecord::Unreadable { .. } => "unreadable",
    }
}

// ── Item 1: the check writes the record a run writes, and the export then passes ──────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_check_writes_the_record_and_the_export_then_passes() {
    let key = wallet_hex_key(21);
    let saved = Saved::new(&files_with_a_key(&key));
    // Before: every export refuses, naming the missing record.
    let (status, _) = saved.triage_log().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "refused before");

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");

    // The record a run writes, where a run writes it: the saved report's ledger, in memory and
    // in the inspection's file.
    let expected = "wallet private key at acme/chain-donations: src/payout/signer.ts, line 3";
    assert!(
        origins(&saved.record()).iter().any(|o| o == expected),
        "the check did not record the key: {:?}",
        origins(&saved.record())
    );
    assert!(
        origins(&saved.record_on_disk())
            .iter()
            .any(|o| o == expected),
        "the record is not in the saved file"
    );
    // The same record a fresh run of the same code makes.
    let run = a_model_free_run(&saved).await;
    let mut from_run = origins(run.ledger.key_values());
    let mut from_check = origins(&saved.record());
    from_run.sort();
    from_check.sort();
    assert_eq!(
        from_check, from_run,
        "the check found other values than a run"
    );

    // After: the export passes.
    let (status, _) = saved.triage_log().await;
    assert_eq!(status, StatusCode::OK, "the triage log is still refused");
}

/// A fresh run of the checkout with the deterministic pass on and no model: AI review off, no
/// key in the credential store.
pub(super) async fn a_model_free_run(saved: &Saved) -> crate::onboard::ScanReport {
    a_model_free_run_excluding(saved, &[]).await
}

/// [`a_model_free_run`] with `patterns` on the run's exclusion list.
pub(super) async fn a_model_free_run_excluding(
    saved: &Saved,
    patterns: &[&str],
) -> crate::onboard::ScanReport {
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_string()).collect();
    let controls = crate::cost_cap::RunControls {
        scope: crate::onboard::scope::ScanScope::from_patterns(&patterns).expect("the list"),
        ..Default::default()
    };
    let sources = vec![(REPO.to_string(), saved.checkout.clone())];
    let (run, _) = crate::onboard::audit_repos_controlled(
        &crate::credentials::MemoryCredentialStore::new(),
        &sources,
        &[],
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        true,
        None,
        crate::llm::BackendResolution::Api,
        None,
        &HashMap::new(),
        controls,
    )
    .await;
    run
}

/// A row of the saved report whose invented rule name quotes `phrase`: the triage log lists it.
fn a_row_quoting(phrase: &str) -> crate::onboard::Finding {
    let mut row = crate::release_gate::tests::scan_report().findings[0].clone();
    row.repo = REPO.to_string();
    row.rule_id = format!("AI-{}", phrase.to_uppercase().replace(' ', "-"));
    row.confidence = Some("high".to_string());
    row
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_value_the_check_finds_still_refuses_an_export_that_would_ship_it() {
    let phrase = recovery_phrase(12, 22);
    let saved = Saved::new(&[(
        "config/wallet.yaml",
        format!("wallet:\n  mnemonic: {phrase}\n"),
    )]);
    saved.save_inspection(vec![a_row_quoting(&phrase)]);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert!(
        !body.contains(&phrase),
        "the check's answer holds the phrase"
    );

    let (status, body) = saved.triage_log().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the triage log shipped a value the check found"
    );
    assert!(
        body.contains("\"gate\":\"key_values\""),
        "not refused by the sweep"
    );
    assert!(
        body.contains("wallet recovery phrase"),
        "the refusal does not name the kind of key"
    );
    assert!(!body.contains(&phrase), "the refusal holds the phrase");
}

/// A credential store that fails the test the moment anything asks it for a key: every model
/// client on the API backend is built from a key read here.
struct NoModelClient;

impl camerata_llm::credentials::CredentialStore for NoModelClient {
    fn set(&self, name: &str, _: &str) -> Result<(), camerata_llm::credentials::CredentialError> {
        panic!("the key-value check saved the credential {name}: a model client was being set up")
    }
    fn get(
        &self,
        name: &str,
    ) -> Result<Option<String>, camerata_llm::credentials::CredentialError> {
        panic!("the key-value check read the credential {name}: a model client was being built")
    }
    fn delete(&self, name: &str) -> Result<(), camerata_llm::credentials::CredentialError> {
        panic!("the key-value check deleted the credential {name}")
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_check_builds_no_model_client_and_makes_no_model_call() {
    let key = wallet_hex_key(23);
    let saved = Saved::with_state(&files_with_a_key(&key), |dir| {
        let mut state = AppState::from_data_dir(dir);
        state.credential_store = std::sync::Arc::new(NoModelClient);
        state
    });
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert!(matches!(saved.record(), KeyValueRecord::Recorded { .. }));
    let usage = saved.state.usage_ledger.snapshot();
    assert_eq!(usage.calls, 0, "a model was called");
    assert_eq!(usage.input_tokens, 0, "tokens were spent");
}

// ── Item 2: fail closed. A repository that is not the code the inspection read refuses the whole
// check, naming the repository and the problem; nothing is written; the export stays refused. ──

/// The check refused: 422, the repository and `problem` named, nothing written, and the export
/// still refused. Returns the sentence.
pub(super) async fn assert_refused_and_nothing_written(saved: &Saved, problem: &str) -> String {
    let message = assert_refused_for_the_repo_and_nothing_written(saved, problem).await;
    assert!(
        message.contains(REPO),
        "the sentence does not name the repository: {message}"
    );
    message
}

/// [`assert_refused_and_nothing_written`] for a sentence that need not name the repository (the
/// product owner's whole sentences): the answer's `repo` still does.
pub(super) async fn assert_refused_for_the_repo_and_nothing_written(
    saved: &Saved,
    problem: &str,
) -> String {
    let (status, body) = saved.check().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the check answered: {body}"
    );
    let answer: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(
        answer["repo"], REPO,
        "the refusal does not name the repository"
    );
    let message = answer["message"].as_str().expect("a message");
    assert!(
        message.contains(problem),
        "the sentence does not say `{problem}`: {message}"
    );
    assert_eq!(
        state_of(&saved.record()),
        "saved before recording",
        "a record was written"
    );
    assert_eq!(
        state_of(&saved.record_on_disk()),
        "saved before recording",
        "a record was saved to the file"
    );
    let message = message.to_string();
    let (status, _) = saved.triage_log().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the export passed"
    );
    message
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repository_that_moved_on_is_checked_at_the_inspections_commit() {
    let key = wallet_hex_key(31);
    let saved = Saved::new(&files_with_a_key(&key));
    // The client's code moved on after the inspection, and the key left it.
    git(&saved.checkout, &["rm", "-q", "src/payout/signer.ts"]);
    write(&saved.checkout, "src/later.ts", "export const later = 1;\n");
    git(&saved.checkout, &["add", "-A"]);
    git(&saved.checkout, &["commit", "-q", "-m", "Later work"]);
    let now = git(&saved.checkout, &["rev-parse", "HEAD"]);

    let (status, body) = saved.check().await;

    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    let origins = origins(&saved.record_on_disk());
    assert!(
        origins.iter().any(|o| o.contains("src/payout/signer.ts")),
        "the key of the inspection's commit is not recorded: {origins:?}"
    );
    // Read from git objects: the folder stands where it stood.
    assert_eq!(git(&saved.checkout, &["rev-parse", "HEAD"]), now);
    assert_eq!(git(&saved.checkout, &["status", "--porcelain"]), "");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repository_with_uncommitted_changes_is_checked_at_the_inspections_commit() {
    let (key, later) = (wallet_hex_key(32), wallet_hex_key(37));
    let saved = Saved::new(&files_with_a_key(&key));
    // The key is taken out of the file and another is written, neither committed.
    let changed = format!("export const signer = \"{later}\";\n");
    write(&saved.checkout, "src/payout/signer.ts", &changed);

    let (status, body) = saved.check().await;

    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    let KeyValueRecord::Recorded { set, .. } = saved.record_on_disk() else {
        panic!("not recorded");
    };
    assert!(
        !set.find_in(&key).is_empty(),
        "the committed key is not recorded"
    );
    assert!(
        set.find_in(&later).is_empty(),
        "a change that was never committed was recorded"
    );
    assert_eq!(
        std::fs::read_to_string(saved.checkout.join("src/payout/signer.ts")).expect("read"),
        changed,
        "the check changed the folder"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_missing_repository_folder_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(33)));
    std::fs::remove_dir_all(&saved.checkout).expect("removed");
    assert_refused_and_nothing_written(&saved, "is not on this machine").await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unreadable_repository_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(34)));
    // The folder is there but its git data cannot be read.
    std::fs::write(saved.checkout.join(".git").join("HEAD"), "not a ref\n").expect("write");
    assert_refused_and_nothing_written(&saved, "cannot be read").await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_that_saved_no_commit_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(35)));
    // An inspection of a folder with no commit stamp: what it read cannot be told apart.
    let mut report = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("report");
    report.provenance.audited_refs[0].sha = None;
    saved
        .state
        .inspections
        .update_latest_report(&saved.project_id, report)
        .expect("saved");
    let message = assert_refused_and_nothing_written(&saved, "saved no commit").await;
    // The product owner's sentence, word for word (PR 1017 PO ruling): the one case where a new
    // inspection is the true way out, and it says that it costs model calls.
    assert_eq!(
        message,
        "This inspection cannot be checked for key values: it saved no commit for \
         acme/chain-donations, so Camerata cannot prove the code here is the code it read. A new \
         inspection of acme/chain-donations is the only way to make the record, and it costs \
         model calls."
    );
}

/// All repositories' records or none: the second repository refuses, and the first one's values,
/// already read, are not written.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn one_bad_repository_of_two_writes_nothing_for_either() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(36)));
    let other = "acme/chain-ledger";
    let mut report = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("report");
    report.provenance.audited_refs.push(AuditedRef {
        repo: other.to_string(),
        sha: Some(saved.sha.clone()),
        ..Default::default()
    });
    saved
        .state
        .inspections
        .update_latest_report(&saved.project_id, report)
        .expect("saved");
    // `other` resolves to no folder on this machine.
    let (status, body) = saved.check().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the check answered: {body}"
    );
    assert!(
        body.contains(other),
        "the refusal does not name {other}: {body}"
    );
    assert_eq!(
        state_of(&saved.record()),
        "saved before recording",
        "a record was written"
    );
    assert_eq!(
        state_of(&saved.record_on_disk()),
        "saved before recording",
        "a record was saved to the file"
    );
}

// ── Item 4: the record says it came from the check, and when, so an audit tells it from a run ──

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_record_says_it_came_from_the_check_and_when() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(41)));
    let before = chrono::Utc::now() - chrono::Duration::seconds(1);
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    let after = chrono::Utc::now() + chrono::Duration::seconds(1);
    for record in [saved.record(), saved.record_on_disk()] {
        let KeyValueRecord::Recorded { backfill, .. } = record else {
            panic!("not recorded: {}", state_of(&record))
        };
        let backfill = backfill.expect("the record does not say it came from the check");
        let at = chrono::DateTime::parse_from_rfc3339(&backfill.at).expect("an RFC3339 time");
        assert!(
            at >= before && at <= after,
            "the time is not when the check ran: {}",
            backfill.at
        );
        assert_eq!(
            backfill.commits,
            vec![super::BackfillCommit {
                repo: REPO.to_string(),
                sha: saved.sha.clone(),
            }],
            "the record does not name the commit it read"
        );
    }
    // A run's own record says nothing of the kind, and saves exactly as before #1005.
    let mut run = crate::key_values::RunKeyValues::start();
    run.record_files(
        REPO,
        &[("a.ts".to_string(), "export const a = 1;\n".to_string())],
    );
    let json = serde_json::to_value(run.into_record()).expect("json");
    assert!(
        json.get("backfill").is_none(),
        "a run's record names a backfill: {json}"
    );
}

// ── Item 3: every export refusal for a missing record offers the check ───────────────────────

/// The offer a refusal for a missing record carries: the action's words and its route.
fn assert_offers_the_check(body: &str, project_id: &str, what: &str) {
    let answer: serde_json::Value = serde_json::from_str(body).expect("json");
    assert_eq!(
        answer["gate"], "key_values",
        "{what}: not the key value gate: {body}"
    );
    assert_eq!(
        answer["key_value_check"]["label"],
        super::ACTION_LABEL,
        "{what}: the refusal offers no check: {body}"
    );
    assert_eq!(
        answer["key_value_check"]["route"],
        format!("/api/projects/{project_id}/key-value-check"),
        "{what}: the offer names another route: {body}"
    );
    let message = answer["message"].as_str().expect("a message");
    assert!(
        message.contains(super::ACTION_LABEL),
        "{what}: the sentence does not name the action: {message}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn every_export_refused_for_a_missing_record_offers_the_check() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(51)));
    let (status, body) = saved.triage_log().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_offers_the_check(&body, &saved.project_id, "the triage log");

    for route in ["product-export", "audit-report"] {
        let req: crate::AuditReportReq =
            serde_json::from_value(serde_json::json!({})).expect("an empty request");
        let resp = if route == "product-export" {
            crate::export_product(
                axum::extract::State(saved.state.clone()),
                axum::extract::Path(saved.project_id.clone()),
                axum::extract::Query(Default::default()),
                axum::Json(req),
            )
            .await
        } else {
            crate::export_audit_report(
                axum::extract::State(saved.state.clone()),
                axum::extract::Path(saved.project_id.clone()),
                axum::extract::Query(Default::default()),
                axum::Json(req),
            )
            .await
        };
        let (status, body) = body_of(resp).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{route}: {body}");
        assert_offers_the_check(&body, &saved.project_id, route);
    }

    // The deep report reads its job's copy of the inspection.
    let mut report = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("report");
    report.deep = Some(crate::ai_audit::DeepReport {
        lenses: Vec::new(),
        advisory: true,
        disclaimer: "d".to_string(),
    });
    let job = saved
        .state
        .jobs
        .create("audit", Some(saved.project_id.clone()));
    saved.state.jobs.finish(&job, report);
    let resp = crate::export_deep_report(
        axum::extract::State(saved.state.clone()),
        axum::extract::Path(saved.project_id.clone()),
        axum::extract::Query(Default::default()),
    )
    .await;
    let (status, body) = body_of(resp).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the deep report: {body}"
    );
    assert_offers_the_check(&body, &saved.project_id, "the deep report");

    // After the check, the deep report passes too: its job took the record.
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    let resp = crate::export_deep_report(
        axum::extract::State(saved.state.clone()),
        axum::extract::Path(saved.project_id.clone()),
        axum::extract::Query(Default::default()),
    )
    .await;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "the deep report is still refused"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_for_a_value_that_would_ship_offers_no_check() {
    let phrase = recovery_phrase(12, 52);
    let saved = Saved::new(&[(
        "config/wallet.yaml",
        format!("wallet:\n  mnemonic: {phrase}\n"),
    )]);
    saved.save_inspection(vec![a_row_quoting(&phrase)]);
    let (status, _) = saved.check().await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = saved.triage_log().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        !body.contains("key_value_check"),
        "the check cannot help a file that holds a found value"
    );
}

// ── Item 5: a found value is never printed or logged ─────────────────────────────────────────

/// A log writer the test reads back.
#[derive(Clone, Default)]
struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log").extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Every form of the made-up values a check of `saved` could leak: the key with and without its
/// prefix, its halves, and the phrase.
fn forms(key: &str, phrase: &str) -> Vec<String> {
    let bare = key.trim_start_matches("0x").to_string();
    let (a, b) = bare.split_at(32);
    vec![
        bare.clone(),
        a.to_string(),
        b.to_string(),
        phrase.to_string(),
    ]
}

fn assert_holds_none(what: &str, text: &str, forms: &[String]) {
    for (i, form) in forms.iter().enumerate() {
        // Never print `text`: it is what may hold the value.
        assert!(
            !text.contains(form.as_str()),
            "{what} holds found value form {i}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn no_found_value_is_printed_or_logged_by_the_check_or_its_refusals() {
    let key = wallet_hex_key(61);
    let phrase = recovery_phrase(12, 61);
    let forms = forms(&key, &phrase);
    let mut files = files_with_a_key(&key);
    files.push((
        "config/wallet.yaml",
        format!("wallet:\n  mnemonic: {phrase}\n"),
    ));
    let saved = Saved::new(&files);
    saved.save_inspection(vec![a_row_quoting(&phrase)]);

    let log = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    // Another test's thread may have met the check's log lines first, with no subscriber, and
    // cached them as never wanted: ask every log line again now that this one listens. Every
    // test that runs the check is serial (`process_env`), so none runs it while this listens.
    tracing::callsite::rebuild_interest_cache();

    // The export's refusal before the check, the check, and the sweep's refusal after it.
    let (_, before) = saved.triage_log().await;
    let (status, checked) = saved.check().await;
    assert_eq!(status, StatusCode::OK);
    let (status, after) = saved.triage_log().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // The checkout moved on: read from history this time.
    write(&saved.checkout, "src/later.ts", "export const later = 1;\n");
    git(&saved.checkout, &["add", "-A"]);
    git(&saved.checkout, &["commit", "-q", "-m", "Later work"]);
    let (status, from_history) = saved.check().await;
    assert_eq!(status, StatusCode::OK);
    // A refused check: the history was rewritten.
    std::fs::remove_dir_all(saved.checkout.join(".git")).expect("removed");
    git(&saved.checkout, &["init", "-q", "-b", "main"]);
    git(&saved.checkout, &["add", "-A"]);
    git(&saved.checkout, &["commit", "-q", "-m", "A new history"]);
    let (status, refused) = saved.check().await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    assert_holds_none("the export's refusal before the check", &before, &forms);
    assert_holds_none("the check's answer", &checked, &forms);
    assert_holds_none("the check's answer from history", &from_history, &forms);
    assert_holds_none("the sweep's refusal after the check", &after, &forms);
    assert_holds_none("the refused check's answer", &refused, &forms);
    let logged = String::from_utf8_lossy(&log.0.lock().expect("log")).into_owned();
    assert!(
        logged.contains("key-value check"),
        "the check logged nothing, so the log proves nothing"
    );
    assert_holds_none("the log", &logged, &forms);
    let record = saved.record();
    assert_holds_none("the record's debug form", &format!("{record:?}"), &forms);
    let file = std::fs::read_to_string(
        saved
            .state
            .inspections
            .file_for(&saved.project_id)
            .expect("a file store"),
    )
    .expect("the saved file");
    // The fixture's own row quotes the phrase in the saved report (as a model row would before
    // the export sweep refuses it); the key is only in the client's file, so the file must not
    // hold it: the record the check saved beside the report holds digests only.
    assert_holds_none("the saved inspection file", &file, &forms[..3]);
}
