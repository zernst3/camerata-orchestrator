//! Tests for the import of a command line run into the app's store (#562). Every run folder and
//! data folder is a temporary one; every secret is built at runtime by
//! `camerata_secrets::fixtures`.

use std::collections::BTreeMap;
use std::path::Path;

use camerata_secrets::fixtures::{planted, Planted};
use camerata_secrets::SecretShape;

use super::*;
use crate::onboard::{AuditedRef, CoverageNote, Finding, ScanReport};

mod app_import;
mod parity;
mod raw_model_input;
mod real_run;

pub(super) const RUN: &str = "run-acme-20261126-0001";
pub(super) const REPO: &str = "acme/app";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// The two rules of the fixture's library a scan assesses, the ones its rows are of.
const RULE_IDS: [&str; 2] = ["SEC-NO-RAW-SQL-CONCAT-1", "SEC-NO-VENDOR-TOKEN-1"];

/// The fixture library's rules a scan never assesses (`inspectable = false`), each one the
/// curated selection picks for the fixture's Rust repo: one every stack selects (universal), one
/// every stack selects (agentic) and one only a Rust stack selects. `camerata inspect` starts with
/// them and the scan drops them, as the bundled library's process rules are.
pub(super) const NEVER_SCANNED_IDS: [&str; 3] = [
    "ACME-PROCESS-UNIVERSAL-1",
    "ACME-PROCESS-AGENTIC-1",
    "ACME-PROCESS-RUST-1",
];

/// A rule of the fixture's library a scan never assesses, grounded so the curated selection picks
/// it when its domain fits.
pub(super) fn never_scanned_rule(id: &str, domain: &str) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, domain);
    rule.verification = camerata_rules::Verification::Grounded;
    rule.inspectable = Some(false);
    rule
}

/// A rule of the fixture's library: grounded and universal, so `camerata inspect` selects it,
/// with two options when `options` (the second is the default).
pub(super) fn library_rule(id: &str, options: bool) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, "universal");
    rule.verification = camerata_rules::Verification::Grounded;
    if options {
        rule.options = ["first", "second"]
            .into_iter()
            .map(|o| camerata_rules::RuleOption {
                id: o.to_string(),
                label: o.to_string(),
                directive: format!("Check {id} the {o} way."),
                why: String::new(),
                remediation: None,
                finding_headline: None,
                finding_detail: None,
                escalation: None,
                effort: None,
                violates: false,
            })
            .collect();
        rule.default_option = Some("second".to_string());
    }
    rule
}

/// The rule library the fixture run was pinned to.
pub(super) fn fixture_rules() -> &'static camerata_rules::RuleSet {
    static RULES: std::sync::LazyLock<camerata_rules::RuleSet> = std::sync::LazyLock::new(|| {
        let mut set = camerata_rules::RuleSet::default();
        set.push(library_rule(RULE_IDS[0], true));
        set.push(library_rule(RULE_IDS[1], false));
        set.push(never_scanned_rule(NEVER_SCANNED_IDS[0], "universal"));
        set.push(never_scanned_rule(NEVER_SCANNED_IDS[1], "agentic"));
        set.push(never_scanned_rule(NEVER_SCANNED_IDS[2], "rust"));
        set
    });
    &RULES
}

/// The digest of [`fixture_rules`], the run's pinned rule library.
pub(super) fn digest() -> String {
    camerata_rules::corpus_version(fixture_rules())
}

/// The stack the scan detects for the fixture's repo: Rust.
pub(super) fn fixture_stack() -> crate::onboard::RepoStack {
    crate::onboard::RepoStack {
        repo: REPO.to_string(),
        languages: vec!["Rust".to_string()],
        frameworks: Vec::new(),
        ai_signals: Vec::new(),
        chain_libraries: Vec::new(),
    }
}

/// The rule selection `camerata inspect` starts with from `rules` for the fixture's repo:
/// proposed from the library for the repo's stack and curated, through the functions the command
/// line uses. It holds the rules a scan never assesses as well.
pub(super) fn selection_from(rules: &camerata_rules::RuleSet) -> Vec<crate::onboard::SelectedRule> {
    let proposed = crate::onboard::propose_rules_from_library(
        rules,
        &[(
            REPO.to_string(),
            crate::onboard::propose::domains_for_stack(&fixture_stack()),
        )],
    );
    crate::onboard::curated_rule_selection(&proposed)
}

/// [`selection_from`] the fixture's library.
pub(super) fn fixture_selection() -> Vec<crate::onboard::SelectedRule> {
    selection_from(fixture_rules())
}

/// The rule selection fingerprint the run's record keeps: its scan key's
/// ([`crate::scan_cache::AiScanKey::new`]).
pub(super) fn record_fingerprint(selected: &[crate::onboard::SelectedRule]) -> String {
    crate::scan_cache::AiScanKey::new("claude-sonnet-5-5", None, selected).directives_fingerprint
}

/// Stamp `report` with the run started with the rule selection `selected` the way `audit_repos`
/// does: the scan drops the rules it cannot assess ([`crate::onboard::inspectable_rules_for_scan`])
/// and stamps the ids it audited and the scan cache's fingerprint of them with each rule's
/// content. The stacks are the fixture repo's.
pub(super) fn stamp_selection(report: &mut ScanReport, selected: &[crate::onboard::SelectedRule]) {
    let scanned = crate::onboard::inspectable_rules_for_scan(selected, Some(fixture_rules()));
    report.stacks = vec![fixture_stack()];
    report.provenance.audited_rule_ids = scanned.iter().map(|r| r.id.clone()).collect();
    report.provenance.rules_fingerprint =
        crate::scan_cache::rules_fingerprint_with_content(scanned.iter().map(|r| {
            (
                r.id.as_str(),
                r.repos.as_slice(),
                fixture_rules()
                    .get_by_id(&r.id)
                    .map(camerata_rules::Rule::content_hash),
            )
        }));
}

fn secret() -> Planted {
    planted(SecretShape::StripeLiveSecretKey)
}

fn row(rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("run(\"{rule}\", {line})"),
        detail: format!("Title of {rule} at {line}. The call trusts the caller here."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

/// The report a command line run of the acme fixture makes: rows of two rules, one of them
/// carrying a secret no producer redacted, a coverage note and the run's usage.
pub(super) fn fixture_report() -> ScanReport {
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report.gated = false;
    report.message = None;
    report.run_id = Some(RUN.to_string());
    report.files_scanned = 12;
    report.code_lines = 4_000;
    report.provenance.started_at = "2026-11-26T20:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-26T20:40:00Z".to_string();
    report.provenance.camerata_version = env!("CARGO_PKG_VERSION").to_string();
    stamp_selection(&mut report, &fixture_selection());
    report.provenance.audit_model = Some("claude-sonnet-5-5".to_string());
    report.provenance.audited_refs = vec![AuditedRef {
        repo: REPO.to_string(),
        sha: Some(COMMIT.to_string()),
        ..AuditedRef::default()
    }];
    for i in 0..4 {
        report.findings.push(row(
            "SEC-NO-RAW-SQL-CONCAT-1",
            &format!("src/q{i}.rs"),
            10 + i,
            "high",
        ));
    }
    let mut leaky = row("SEC-NO-VENDOR-TOKEN-1", ".env", 3, "critical");
    leaky.snippet = secret().text;
    leaky.detail = format!("The line `{}` holds a credential.", secret().text);
    report.findings.push(leaky);
    report.coverage_notes.push(CoverageNote {
        tool: "eslint".to_string(),
        message: "eslint is not installed, so its rules were not run.".to_string(),
        repo: Some(REPO.to_string()),
        tool_failed: false,
    });
    report.actual_usage = Some(crate::ai_audit::ActualUsage {
        input_tokens: 120_000,
        output_tokens: 9_000,
        cost_usd: 1.25,
        calls: 14,
        cost_complete: true,
        ..Default::default()
    });
    report
}

/// The run record `camerata inspect` saves for a complete run of the fixture.
pub(super) fn run_record_json(run_id: &str) -> serde_json::Value {
    serde_json::json!({
        "schema": crate::run_store::STORE_SCHEMA_VERSION,
        "run_id": run_id,
        "created_at": "2026-11-26T20:00:00Z",
        "updated_at": "2026-11-26T20:40:00Z",
        "status": "complete",
        "origin": "cli",
        "attempt": 1,
        "engine_version": crate::run_store::engine_version(),
        "pin": {
            "build": {
                "version": env!("CARGO_PKG_VERSION"),
                "commit": "b".repeat(40),
                "dirty": false,
                "prompt_schema": crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
                "clone_prompt_schema": crate::onboard::clone_advisory::cache::PROMPT_SCHEMA_VERSION
            },
            "corpus_version": digest(),
            "clone_judge_model": "claude-haiku-5-5"
        },
        "project_key": "acme-app-1234abcd",
        "repos": [{
            "name": REPO,
            "dir": "/Users/auditor/clients/acme-app",
            "commit": COMMIT,
            "clean": true,
            "tree_at_start": "tree-digest"
        }],
        "models": {
            "audit": "claude-sonnet-5-5",
            "calibration": "claude-sonnet-5-5",
            "fix": "claude-haiku-5-5",
            "backend": "api",
            "mode": "parallel",
            "resolved": true
        },
        "rules_fingerprint": record_fingerprint(&fixture_selection()),
        "ai_scan_key": {
            "audit_model": "claude-sonnet-5-5",
            "calibration_model": "",
            "prompt_schema_version": crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
            "directives_fingerprint": record_fingerprint(&fixture_selection())
        },
        "nonce_seed": "00",
        "args": {},
        "plan": [{
            "id": "merge",
            "kind": "merge",
            "status": "done"
        }]
    })
}

/// A run folder as `camerata inspect` leaves it, holding `report` as its saved report: the
/// record, the rules the run ran with, the saved report, a stored reply and a file of the run's
/// export. Returns the runs root
/// and the run folder.
pub(super) struct RunFolder {
    pub _root: tempfile::TempDir,
    pub dir: PathBuf,
}

pub(super) fn run_folder_with(
    record: &serde_json::Value,
    report_bytes: Option<&[u8]>,
) -> RunFolder {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("runs").join(RUN);
    std::fs::create_dir_all(dir.join("calls")).unwrap();
    std::fs::write(
        dir.join("run.json"),
        serde_json::to_vec_pretty(record).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("calls").join("k1.json"), br#"{"replies":[]}"#).unwrap();
    std::fs::write(dir.join("ledger.json"), br#"{"stages":[]}"#).unwrap();
    // The rules the run ran with, kept the way `RunStore::create` keeps them.
    crate::run_store::rule_snapshot::write_in(&dir, fixture_rules()).unwrap();
    if let Some(bytes) = report_bytes {
        std::fs::write(dir.join(REPORT_FILE), bytes).unwrap();
    }
    RunFolder { _root: root, dir }
}

/// The fixture's run folder with its report saved the way the command line saves it (sealed,
/// then [`crate::run_store::write_report`]).
pub(super) fn saved_run(report: ScanReport) -> RunFolder {
    let folder = run_folder_with(&run_record_json(RUN), None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &report.seal()).unwrap();
    folder
}

/// The app's data folder with one project holding the fixture's repo.
pub(super) struct App {
    pub _dir: tempfile::TempDir,
    pub state: AppState,
    pub project_id: String,
}

pub(super) fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::from_data_dir(dir.path());
    let project = state
        .projects()
        .create("Acme", vec![REPO.to_string()])
        .expect("project");
    App {
        _dir: dir,
        state,
        project_id: project.id,
    }
}

fn request(dir: &Path) -> ImportRequest<'_> {
    ImportRequest {
        run_dir: dir,
        project_id: None,
        rules: Some(fixture_rules()),
    }
}

/// Every file under `dir` with its bytes and its modification time.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let meta = std::fs::metadata(&p).unwrap();
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    (std::fs::read(&p).unwrap(), meta.modified().unwrap()),
                );
            }
        }
    }
    out
}

/// The refusal of an import that must not happen, and proof that it wrote nothing.
fn refused(app: &App, req: &ImportRequest<'_>) -> ImportRefusal {
    let got = import_cli_run(&app.state, req);
    let refusal = match got {
        Err(r) => r,
        Ok(done) => panic!("the import should be refused, it did: {done:?}"),
    };
    assert!(
        app.state.inspections.list(&app.project_id).is_empty(),
        "a refused import writes nothing to the store ({})",
        refusal.code()
    );
    let text = refusal.to_string();
    for dash in ['\u{2014}', '\u{2013}'] {
        assert!(!text.contains(dash), "no dashes in operator text: {text}");
    }
    refusal
}

// ── The import ──────────────────────────────────────────────────────────────────────────────

#[test]
fn a_complete_run_is_imported_into_the_project_holding_its_repos_and_survives_a_restart() {
    let folder = saved_run(fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "the import succeeds: {done:?}");
    let done = done.unwrap();
    assert_eq!(done.project_id, app.project_id);
    assert_eq!(done.run_id, RUN);
    assert!(!done.already_imported);
    assert_eq!(done.findings, 5);
    let entries = app.state.inspections.list(&app.project_id);
    assert_eq!(entries.len(), 1, "one entry");
    assert_eq!(entries[0].id, done.entry_id);
    assert_eq!(entries[0].report.run_id.as_deref(), Some(RUN));
    assert_eq!(entries[0].repos[0].sha.as_deref(), Some(COMMIT));
    assert_eq!(
        entries[0].rules_fingerprint,
        fixture_report().provenance.rules_fingerprint,
        "the entry keeps the report's own fingerprint"
    );
    // A new app process on the same data folder sees it.
    let reopened = AppState::from_data_dir(app._dir.path());
    let latest = reopened.inspections.latest(&app.project_id);
    assert_eq!(latest.map(|e| e.id), Some(done.entry_id.clone()));
    assert!(
        done.message().contains(&done.entry_id),
        "{}",
        done.message()
    );
}

#[test]
fn the_import_applies_the_app_secret_sweep_to_a_report_saved_unswept() {
    // A report.json that reached the folder with a raw secret (written without the seal).
    let bytes = serde_json::to_vec(&fixture_report()).unwrap();
    assert!(
        String::from_utf8_lossy(&bytes).contains(&secret().value),
        "the fixture carries the raw value"
    );
    let folder = run_folder_with(&run_record_json(RUN), Some(&bytes));
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "the import succeeds: {done:?}");
    let stored = std::fs::read_to_string(
        app.state
            .inspections
            .file_for(&app.project_id)
            .expect("file backed"),
    )
    .unwrap();
    assert!(
        !stored.contains(&secret().value),
        "the stored entry carries only redacted text"
    );
}

#[test]
fn importing_twice_does_not_create_a_duplicate() {
    let folder = saved_run(fixture_report());
    let app = app();
    let first = import_cli_run(&app.state, &request(&folder.dir)).expect("first import");
    let second = import_cli_run(&app.state, &request(&folder.dir));
    assert!(
        second.is_ok(),
        "a second import is not an error: {second:?}"
    );
    let second = second.unwrap();
    assert!(second.already_imported, "the second import changes nothing");
    assert_eq!(second.entry_id, first.entry_id);
    assert_eq!(app.state.inspections.list(&app.project_id).len(), 1);
    // Also from a new process, which reads the store from disk.
    let reopened = AppState::from_data_dir(app._dir.path());
    let third = import_cli_run(&reopened, &request(&folder.dir)).expect("third import");
    assert!(third.already_imported);
    assert_eq!(reopened.inspections.list(&app.project_id).len(), 1);
    assert!(second.message().contains("already"), "{}", second.message());
}

#[test]
fn a_run_imported_into_one_project_is_not_imported_into_another() {
    let folder = saved_run(fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&folder.dir)).expect("first import");
    let other = app
        .state
        .projects()
        .create("Acme copy", vec![REPO.to_string()])
        .unwrap();
    let got = import_cli_run(
        &app.state,
        &ImportRequest {
            project_id: Some(&other.id),
            ..request(&folder.dir)
        },
    );
    assert_eq!(
        got.as_ref().map_err(ImportRefusal::code).err(),
        Some("imported_elsewhere")
    );
    assert!(app.state.inspections.list(&other.id).is_empty());
}

#[test]
fn the_run_folder_is_byte_identical_before_and_after_an_import() {
    let folder = saved_run(fixture_report());
    let before = snapshot(&folder.dir);
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "the import succeeds: {done:?}");
    import_cli_run(&app.state, &request(&folder.dir)).unwrap();
    assert_eq!(
        snapshot(&folder.dir),
        before,
        "no file of the run folder was written, added or removed"
    );
}

#[test]
fn a_project_named_with_project_is_used_when_it_holds_exactly_the_repos() {
    let folder = saved_run(fixture_report());
    let app = app();
    let second = app
        .state
        .projects()
        .create("Acme second", vec![REPO.to_string()])
        .unwrap();
    let done = import_cli_run(
        &app.state,
        &ImportRequest {
            project_id: Some(&second.id),
            ..request(&folder.dir)
        },
    );
    assert_eq!(done.map(|d| d.project_id), Ok(second.id));
}

// ── Each refusal names its reason ───────────────────────────────────────────────────────────

#[test]
fn an_incomplete_run_is_refused_with_its_reasons() {
    let mut record = run_record_json(RUN);
    record["status"] = "incomplete".into();
    record["incomplete_reasons"] = serde_json::json!(["the fix stage of acme/app failed"]);
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &fixture_report().seal())
        .unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "incomplete");
    let text = r.to_string();
    assert!(text.contains("is not complete"), "{text}");
    assert!(text.contains("the fix stage of acme/app failed"), "{text}");
    assert!(
        text.contains(&format!("camerata inspect --resume {RUN}")),
        "{text}"
    );
}

#[test]
fn a_run_still_marked_running_is_refused_as_incomplete() {
    let mut record = run_record_json(RUN);
    record["status"] = "running".into();
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &fixture_report().seal())
        .unwrap();
    let app = app();
    assert_eq!(refused(&app, &request(&folder.dir)).code(), "incomplete");
}

#[test]
fn a_run_with_no_engine_pin_is_refused() {
    let mut record = run_record_json(RUN);
    record.as_object_mut().unwrap().remove("pin");
    let bytes = serde_json::to_vec(&fixture_report()).unwrap();
    let folder = run_folder_with(&record, Some(&bytes));
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "pin_missing");
    assert!(r.to_string().contains("recorded no engine pin"), "{r}");
}

#[test]
fn a_run_whose_pin_names_no_build_commit_is_refused() {
    let mut record = run_record_json(RUN);
    record["pin"]["build"]["commit"] = serde_json::Value::Null;
    let bytes = serde_json::to_vec(&fixture_report()).unwrap();
    let folder = run_folder_with(&record, Some(&bytes));
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "pin_missing");
    assert!(r.to_string().contains("did not record its commit"), "{r}");
}

#[test]
fn a_report_made_by_another_version_than_the_pinned_build_is_refused() {
    let mut report = fixture_report();
    report.provenance.camerata_version = "0.0.0-acme-other".to_string();
    let folder = saved_run(report);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    assert!(r.to_string().contains("0.0.0-acme-other"), "{r}");
}

#[test]
fn a_report_of_another_run_is_refused() {
    let mut report = fixture_report();
    report.run_id = Some("run-acme-other".to_string());
    let folder = saved_run(report);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "engine_pin_mismatch");
    assert!(r.to_string().contains("run-acme-other"), "{r}");
}

#[test]
fn a_run_whose_live_library_has_since_changed_imports_with_the_rules_it_ran_with() {
    // The library gained a rule and lost none since the run started: the run is checked against
    // the rules it kept, so it imports without a rerun, and so it does with no library loaded.
    let mut grown = fixture_rules().clone();
    grown.push(library_rule("ACME-IMPORT-OTHER-1", false));
    assert_ne!(camerata_rules::corpus_version(&grown), digest());
    for live in [Some(&grown), None] {
        let folder = saved_run(fixture_report());
        let app = app();
        let done = import_cli_run(
            &app.state,
            &ImportRequest {
                rules: live,
                ..request(&folder.dir)
            },
        );
        assert!(done.is_ok(), "the run imports with its own rules: {done:?}");
    }
}

#[test]
fn a_run_whose_rules_were_not_kept_is_refused_with_the_command_that_saves_them() {
    let folder = saved_run(fixture_report());
    std::fs::remove_dir_all(
        folder
            .dir
            .join(crate::run_store::rule_snapshot::SNAPSHOT_DIR),
    )
    .unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "rules_not_kept");
    let text = r.to_string();
    assert!(
        text.contains("cannot be read back from its folder"),
        "{text}"
    );
    assert!(
        text.contains(&crate::run_store::rule_snapshot::backfill_command(RUN)),
        "{text}"
    );
    assert!(text.contains("then import again"), "{text}");
    assert!(!text.contains("export again"), "{text}");
}

#[test]
fn a_run_whose_kept_rules_are_not_the_ones_it_pinned_is_refused() {
    let folder = saved_run(fixture_report());
    let mut other = fixture_rules().clone();
    other.push(library_rule("ACME-IMPORT-OTHER-1", false));
    let (_, bytes) = crate::run_store::rule_snapshot::encode(&other);
    let pinned = crate::run_store::rule_snapshot::path_in(&folder.dir, &digest()).unwrap();
    std::fs::write(&pinned, bytes).unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "rules_not_kept");
    assert!(r.to_string().contains("not the rules it ran with"), "{r}");
}

#[test]
fn a_run_that_recorded_no_rule_library_is_refused() {
    let mut record = run_record_json(RUN);
    record["pin"]["corpus_version"] = "".into();
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &fixture_report().seal())
        .unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "rules_not_kept");
    assert!(r.to_string().contains("loaded no rule library"), "{r}");
}

#[test]
fn a_run_with_no_saved_report_is_refused() {
    let folder = run_folder_with(&run_record_json(RUN), None);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "report_missing");
    assert!(r.to_string().contains("has no saved report"), "{r}");
}

#[test]
fn a_saved_report_that_cannot_be_read_is_refused() {
    // A folder where the file should be: reading it fails whoever runs the test (root included).
    let folder = run_folder_with(&run_record_json(RUN), None);
    std::fs::create_dir(folder.dir.join(REPORT_FILE)).unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "report_unreadable");
    assert!(r.to_string().contains("cannot be read"), "{r}");
}

#[test]
fn a_saved_report_that_does_not_parse_is_refused() {
    let folder = run_folder_with(&run_record_json(RUN), Some(b"{\"repos\": [truncated"));
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "report_unreadable");
    assert!(
        r.to_string().contains("does not read back as a report"),
        "{r}"
    );
}

#[test]
fn a_report_with_no_inspected_repo_is_refused() {
    let mut report = fixture_report();
    report.provenance.audited_refs.clear();
    let bytes = serde_json::to_vec(&report).unwrap();
    let folder = run_folder_with(&run_record_json(RUN), Some(&bytes));
    let app = app();
    assert_eq!(
        refused(&app, &request(&folder.dir)).code(),
        "not_an_inspection"
    );
}

#[test]
fn a_run_no_project_holds_is_refused_and_names_its_repos() {
    let folder = saved_run(fixture_report());
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::from_data_dir(dir.path());
    state
        .projects()
        .create("Other", vec!["acme/web".to_string()])
        .unwrap();
    let got = import_cli_run(&state, &request(&folder.dir));
    let r = got.expect_err("refused");
    assert_eq!(r.code(), "no_project");
    assert!(r.to_string().contains(REPO), "{r}");
}

#[test]
fn a_run_two_projects_hold_is_refused_until_one_is_named() {
    let folder = saved_run(fixture_report());
    let app = app();
    let twin = app
        .state
        .projects()
        .create("Acme twin", vec![REPO.to_string()])
        .unwrap();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "project_ambiguous");
    let text = r.to_string();
    assert!(
        text.contains(&app.project_id) && text.contains(&twin.id),
        "{text}"
    );
    assert!(text.contains("--project"), "{text}");
}

#[test]
fn a_project_that_does_not_exist_is_refused() {
    let folder = saved_run(fixture_report());
    let app = app();
    let r = refused(
        &app,
        &ImportRequest {
            project_id: Some("proj-acme-missing"),
            ..request(&folder.dir)
        },
    );
    assert_eq!(r.code(), "project_unknown");
}

#[test]
fn a_project_without_every_repo_of_the_run_is_refused() {
    let folder = saved_run(fixture_report());
    let app = app();
    let web = app
        .state
        .projects()
        .create("Acme web", vec!["acme/web".to_string()])
        .unwrap();
    let got = import_cli_run(
        &app.state,
        &ImportRequest {
            project_id: Some(&web.id),
            ..request(&folder.dir)
        },
    );
    let r = got.expect_err("refused");
    assert_eq!(r.code(), "project_repos_differ");
    assert!(r.to_string().contains(REPO), "{r}");
    assert!(app.state.inspections.list(&web.id).is_empty());
}

#[test]
fn a_missing_run_folder_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let app = app();
    let dir = root.path().join("runs").join(RUN);
    let r = refused(&app, &request(&dir));
    assert_eq!(r.code(), "run_not_found");
}

#[test]
fn a_run_record_of_another_layout_is_refused() {
    let mut record = run_record_json(RUN);
    record["schema"] = 99.into();
    let folder = run_folder_with(&record, None);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "run_unreadable");
    assert!(r.to_string().contains("layout 99"), "{r}");
}

#[test]
fn a_run_id_that_is_not_one_folder_name_is_refused() {
    let root = Path::new("/Users/auditor/state/runs");
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", " "] {
        assert_eq!(
            run_dir_in(root, bad).map_err(|e| e.code()),
            Err("invalid_run_id"),
            "{bad:?}"
        );
    }
    assert_eq!(run_dir_in(root, RUN), Ok(root.join(RUN)));
}

#[test]
fn every_refusal_text_avoids_dashes_and_serial_commas() {
    let repos = vec![
        "acme/a".to_string(),
        "acme/b".to_string(),
        "acme/c".to_string(),
    ];
    let all = [
        ImportRefusal::InvalidRunId("x".into()),
        ImportRefusal::NoProject {
            run_id: RUN.into(),
            repos: repos.clone(),
        },
        ImportRefusal::ProjectAmbiguous {
            run_id: RUN.into(),
            repos: repos.clone(),
            projects: repos.clone(),
        },
        ImportRefusal::NoDataDir,
        ImportRefusal::RulesNotKept {
            run_id: RUN.into(),
            why: "The rules were not saved.".into(),
        },
    ];
    for r in all {
        let text = r.to_string();
        assert!(!text.contains(", and "), "no serial comma: {text}");
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text}"
        );
    }
    assert_eq!(plain_list(&repos), "acme/a, acme/b and acme/c");
}

// ── A run whose only unfinished part is the held export ─────────────────────────────────────

fn build_json(commit: &str) -> serde_json::Value {
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "commit": commit,
        "dirty": false,
        "prompt_schema": crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION,
        "clone_prompt_schema": crate::onboard::clone_advisory::cache::PROMPT_SCHEMA_VERSION
    })
}

/// The record a build that records why leaves when the client release gate refused for missing
/// reviewer decisions alone: status incomplete, no reasons, every part done but the export, the
/// `export_held` flag, and the rerun record of both builds.
fn held_record_json(run_id: &str) -> serde_json::Value {
    let mut record = legacy_held_shape_json(run_id);
    record["export_held"] = true.into();
    record
}

/// The same shape as an older build wrote it: no `export_held` field, so the record cannot say
/// why the export was refused.
fn legacy_held_shape_json(run_id: &str) -> serde_json::Value {
    let mut record = run_record_json(run_id);
    record["status"] = "incomplete".into();
    record["incomplete_reasons"] = serde_json::json!([]);
    record["plan"] = serde_json::json!([
        {"id": "merge", "kind": "merge", "status": "done"},
        {"id": "export", "kind": "export", "status": "failed"}
    ]);
    record["reruns"] = serde_json::json!([{
        "model_build": build_json(&"a".repeat(40)),
        "deterministic_build": build_json(&"b".repeat(40)),
        "at": "2026-11-28T10:00:00Z"
    }]);
    record
}

fn held_folder(record: &serde_json::Value, report: ScanReport) -> RunFolder {
    let folder = run_folder_with(record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &report.seal()).unwrap();
    folder
}

#[test]
fn a_run_saved_before_the_flag_is_refused_with_a_recheck_hint_not_imported_as_held() {
    // Nothing failed but the export part and no reason is recorded: a secret in a path looks the
    // same as a missing decision, so the run is not held and the way on is a recheck.
    let folder = held_folder(&legacy_held_shape_json(RUN), fixture_report());
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "incomplete");
    let text = r.to_string();
    assert!(text.contains("--recheck-saved"), "{text}");
    assert!(!text.contains("--resume"), "{text}");
}

#[test]
fn a_held_run_as_a_build_that_records_why_saves_it_is_imported() {
    let folder = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "a held run imports: {done:?}");
    assert_eq!(app.state.inspections.list(&app.project_id).len(), 1);
}

#[test]
fn a_run_with_the_held_flag_is_imported() {
    let mut record = held_record_json(RUN);
    record["export_held"] = true.into();
    record["plan"] = serde_json::json!([{"id": "merge", "kind": "merge", "status": "failed"}]);
    let folder = held_folder(&record, fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir));
    assert!(done.is_ok(), "the flag alone makes it held: {done:?}");
}

#[test]
fn a_run_with_a_failed_part_and_no_reasons_is_not_held_and_is_refused() {
    let mut record = legacy_held_shape_json(RUN);
    record["plan"] = serde_json::json!([
        {"id": "merge", "kind": "merge", "status": "failed"},
        {"id": "export", "kind": "export", "status": "failed"}
    ]);
    let folder = held_folder(&record, fixture_report());
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "incomplete");
}

#[test]
fn a_held_run_whose_report_is_unfinished_is_refused_without_telling_it_to_resume() {
    let mut report = fixture_report();
    report.failed_passes.push(crate::ai_audit::FailedPass {
        repo: REPO.to_string(),
        pass: "fix text".to_string(),
        reason: "a fix reply was turned down".to_string(),
        files_not_reviewed: 0,
        class: crate::ai_audit::FailureClass::Content,
        files: Vec::new(),
        attempts: Vec::new(),
        scope_note: false,
    });
    assert!(!report.incomplete_reasons().is_empty());
    let folder = held_folder(&held_record_json(RUN), report);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "held_report_unfinished");
    let text = r.to_string();
    assert!(!text.contains("--resume"), "{text}");
    assert!(text.contains("--recheck-saved"), "{text}");
}

#[test]
fn the_not_complete_refusal_never_sends_a_held_run_to_resume() {
    // A held run whose report is missing says what is missing, not "resume".
    let folder = run_folder_with(&held_record_json(RUN), None);
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "report_missing");
}

// ── The run and the project must agree on the client engagement ─────────────────────────────

#[test]
fn a_client_run_is_refused_by_a_project_that_is_not_a_client_engagement() {
    let folder = saved_run(fixture_report());
    let app = app();
    app.state
        .projects()
        .set_client_engagement(&app.project_id, false, false)
        .unwrap();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "client_engagement_differs");
    assert!(r.to_string().contains("client inspection"), "{r}");
}

#[test]
fn an_internal_run_is_refused_by_a_client_engagement_project() {
    let mut record = run_record_json(RUN);
    record["args"] = serde_json::json!({"client_engagement": false});
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &fixture_report().seal())
        .unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "client_engagement_differs");
    assert!(r.to_string().contains("internal inspection"), "{r}");
    // The same run goes into a project that is not a client engagement.
    app.state
        .projects()
        .set_client_engagement(&app.project_id, false, false)
        .unwrap();
    assert!(import_cli_run(&app.state, &request(&folder.dir)).is_ok());
}

// ── The project holds exactly the run's repos ───────────────────────────────────────────────

#[test]
fn a_project_holding_more_repos_than_the_run_is_refused_naming_the_extra_one() {
    let folder = saved_run(fixture_report());
    let app = app();
    let wide = app
        .state
        .projects()
        .create("Acme wide", vec![REPO.to_string(), "acme/web".to_string()])
        .unwrap();
    let got = import_cli_run(
        &app.state,
        &ImportRequest {
            project_id: Some(&wide.id),
            ..request(&folder.dir)
        },
    );
    let r = got.expect_err("refused");
    assert_eq!(r.code(), "project_has_other_repos");
    assert!(r.to_string().contains("acme/web"), "{r}");
    assert!(app.state.inspections.list(&wide.id).is_empty());
}

// ── Importing a rechecked run over its earlier import ───────────────────────────────────────

fn rechecked(report: &mut ScanReport, at: &str) {
    let mut rerun = crate::run_store::engine_pin::RerunRecord::new(
        &serde_json::from_value(build_json(&"a".repeat(40))).unwrap(),
        &serde_json::from_value(build_json(&"b".repeat(40))).unwrap(),
    );
    rerun.at = at.to_string();
    report.ledger.record_rerun(rerun);
}

fn decide(app: &App, key: &str, state: crate::decisions::DecisionState) {
    app.state
        .decisions
        .record_site(
            &app.project_id,
            &crate::decisions::NewDecisionReq {
                seen_severity: None,
                seen_decision: None,
                seen_members: None,
                replaces: None,
                ruling_scope: None,
                scope: crate::decisions::Scope::Site,
                key: key.to_string(),
                state,
                reason: "accepted for now".to_string(),
                decided_by: String::new(),
                needed_me: None,
                sample_verdict: None,
                except: Vec::new(),
                run_id: String::new(),
                decided_at: String::new(),
            },
            crate::decisions::DecisionCtx {
                run_id: "insp",
                engine_version: "test",
                now: "2026-11-29T00:00:00Z",
            },
        )
        .unwrap();
}

fn store_bytes(app: &App) -> Vec<u8> {
    std::fs::read(app.state.inspections.file_for(&app.project_id).unwrap()).unwrap()
}

#[test]
fn a_reimport_of_a_rechecked_run_keeps_every_decision_mapped_by_site_key() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let keys: Vec<String> = app
        .state
        .inspections
        .latest(&app.project_id)
        .unwrap()
        .report
        .findings
        .iter()
        .map(|f| f.site_key.clone())
        .collect();
    assert!(keys.iter().all(|k| !k.is_empty()));
    decide(&app, &keys[0], crate::decisions::DecisionState::Ignored);
    decide(&app, &keys[1], crate::decisions::DecisionState::Confirmed);
    // The same run, rechecked on a newer build: same sites, a rerun record dated later.
    let mut again = fixture_report();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let redone = import_cli_run(&app.state, &request(&second.dir)).expect("re-import");
    assert!(!redone.already_imported, "the rechecked report replaces it");
    assert_eq!(redone.entry_id, done.entry_id, "same inspection, same id");
    let entries = app.state.inspections.list(&app.project_id);
    assert_eq!(entries.len(), 1, "no second entry");
    assert_eq!(
        entries[0].report.ledger.rerun().map(|r| r.at.as_str()),
        Some("2026-11-29T09:00:00Z")
    );
    let active = app.state.decisions.active(&app.project_id);
    assert_eq!(active.len(), 2, "every decision is still there");
    let held: Vec<&str> = active.iter().map(|d| d.key.as_str()).collect();
    assert!(held.contains(&keys[0].as_str()) && held.contains(&keys[1].as_str()));
    // The same report again changes nothing.
    let third = import_cli_run(&app.state, &request(&second.dir)).unwrap();
    assert!(third.already_imported);
}

/// The message names the reviewer's work that is there, and a row with a check cannot go.
#[test]
fn a_reimport_keeps_a_check_says_so_and_is_refused_when_its_row_is_gone() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    assert!(!done.message().contains("Your work"), "{}", done.message());
    let latest = app.state.inspections.latest(&app.project_id).unwrap();
    let key = latest.report.findings[0].site_key.clone();
    decide(&app, &key, crate::decisions::DecisionState::Confirmed);
    let check = crate::checks::tests::a_check(&key, "2026-11-29T00:00:00Z");
    app.state
        .checks
        .begin(&app.project_id, vec![check])
        .unwrap();

    let mut again = fixture_report();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let redone = import_cli_run(&app.state, &request(&second.dir)).expect("re-import");
    let message = redone.message();
    assert!(
        message
            .ends_with(" Your work on these findings is there: 1 decision, 0 edits and 1 check."),
        "{message}"
    );
    assert_eq!(app.state.checks.active(&app.project_id).len(), 1);

    let mut gone = fixture_report();
    gone.findings.remove(0);
    rechecked(&mut gone, "2026-11-30T09:00:00Z");
    let third = held_folder(&held_record_json(RUN), gone);
    let refused = import_cli_run(&app.state, &request(&third.dir)).expect_err("refused");
    assert_eq!(refused.code(), "decisions_would_be_lost");
    assert!(refused.to_string().contains("1 check"), "{refused}");
}

#[test]
fn a_reimport_where_a_decided_site_vanished_is_refused_and_changes_nothing() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let decided = app
        .state
        .inspections
        .latest(&app.project_id)
        .unwrap()
        .report
        .findings[0]
        .site_key
        .clone();
    decide(
        &app,
        &decided,
        crate::decisions::DecisionState::FalsePositive,
    );
    let before = store_bytes(&app);
    let decisions_before = app.state.decisions.list(&app.project_id).len();
    // The rechecked report no longer has that row.
    let mut again = fixture_report();
    again.findings.remove(0);
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let got = import_cli_run(&app.state, &request(&second.dir));
    let r = got.expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    let text = r.to_string();
    assert!(text.contains("1 false positive"), "{text}");
    assert!(!text.contains("src/q0.rs"), "no client text: {text}");
    assert_eq!(
        store_bytes(&app),
        before,
        "the stored inspection is byte-identical"
    );
    assert_eq!(
        app.state.decisions.list(&app.project_id).len(),
        decisions_before
    );
}

#[test]
fn a_first_import_with_no_prior_decisions_is_unaffected() {
    let folder = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    assert!(app.state.decisions.active(&app.project_id).is_empty());
    let done = import_cli_run(&app.state, &request(&folder.dir)).unwrap();
    assert!(!done.already_imported);
}

/// Changed on purpose (#646, PO ruling 2026-11-30): a rechecked run used to be refused over an
/// inspection already exported from the app. The exported inspection now stays frozen as released
/// (#417) and the rechecked report is added as a NEW inspection beside it. The reviewer's
/// decisions carry over to it by site key, so only its new row needs a decision, and the held
/// count says so.
#[test]
fn a_rechecked_run_is_imported_beside_an_inspection_already_exported_from_the_app() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    // An inspection exported from the app had every major row decided: the gate refuses a
    // critical or high row with no decision (#1133).
    let majors: Vec<String> = app
        .state
        .inspections
        .latest(&app.project_id)
        .unwrap()
        .report
        .findings
        .iter()
        .filter(|f| f.severity == "critical" || f.severity == "high")
        .map(|f| f.site_key.clone())
        .collect();
    assert_eq!(majors.len(), 5, "the four high rows and the critical");
    for key in &majors {
        decide(&app, key, crate::decisions::DecisionState::Confirmed);
    }
    let package = crate::inspections::PackageRecord {
        generated_at: "2026-11-29T00:00:00Z".to_string(),
        zip_sha256: "00".to_string(),
        manifest_json: serde_json::Value::Null,
    };
    app.state
        .inspections
        .set_package(&app.project_id, package.clone())
        .unwrap();
    let packaged =
        serde_json::to_value(app.state.inspections.list(&app.project_id)[0].clone()).unwrap();
    // The same run rechecked on a newer build: the same rows and one new critical row.
    let mut again = fixture_report();
    again.findings.push(row(
        "SEC-NO-HARDCODED-SECRETS-1",
        "vendor/acme-lib/index.js",
        4,
        "critical",
    ));
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let redone = import_cli_run(&app.state, &request(&second.dir)).expect("imported beside");
    assert!(!redone.already_imported);
    assert_ne!(redone.entry_id, done.entry_id, "a new inspection");
    // Newest first.
    let entries = app.state.inspections.list(&app.project_id);
    assert_eq!(entries.len(), 2, "the packaged one and the new one");
    assert_eq!(entries[0].id, redone.entry_id);
    assert_eq!(
        serde_json::to_value(entries[1].clone()).unwrap(),
        packaged,
        "the packaged inspection is untouched"
    );
    assert_eq!(entries[1].package.as_ref(), Some(&package));
    assert!(entries[0].package.is_none());
    // Held count: the decision carried over by site key, so only the new row needs one.
    let sealed = entries[0].report.clone().seal();
    let reviewed = crate::reviewed_for_export(
        &app.state,
        &app.project_id,
        &sealed,
        &std::collections::HashMap::new(),
    )
    .expect("the latest inspection has no cutoff");
    let held: Vec<&str> =
        crate::release_gate::needs_decision::undecided(&sealed.findings, &reviewed)
            .map(|(f, _)| f.path.as_str())
            .collect();
    assert_eq!(
        held,
        ["vendor/acme-lib/index.js"],
        "only the new row is held"
    );
    // The same report again changes nothing.
    let third = import_cli_run(&app.state, &request(&second.dir)).unwrap();
    assert!(third.already_imported);
    assert_eq!(third.entry_id, redone.entry_id);
}

/// A second export of one inspection never overwrites the record of the first (#646): it moves to
/// the earlier packages.
#[test]
fn a_package_record_is_never_overwritten() {
    let folder = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&folder.dir)).unwrap();
    let record = |sha: &str| crate::inspections::PackageRecord {
        generated_at: "2026-11-29T00:00:00Z".to_string(),
        zip_sha256: sha.to_string(),
        manifest_json: serde_json::Value::Null,
    };
    for sha in ["aa", "bb"] {
        app.state
            .inspections
            .set_package(&app.project_id, record(sha))
            .unwrap();
    }
    let entry = app.state.inspections.latest(&app.project_id).unwrap();
    assert_eq!(entry.package, Some(record("bb")));
    assert_eq!(entry.earlier_packages, [record("aa")]);
}

// ── Reviewer work is carried exactly or the re-import is refused ────────────────────────────

/// The fixture plus three rows of one rule at three lines of one file whose snippet is the same:
/// the site keys tell them apart only by an ordinal.
fn report_with_repeats() -> ScanReport {
    let mut report = fixture_report();
    for line in [10usize, 20, 30] {
        let mut f = row("SEC-REPEAT-1", "src/dup.rs", line, "high");
        f.snippet = "same();".to_string();
        report.findings.push(f);
    }
    report
}

fn stored_keys_at(app: &App, path: &str) -> Vec<(usize, String)> {
    let mut rows: Vec<(usize, String)> = app
        .state
        .inspections
        .latest(&app.project_id)
        .unwrap()
        .report
        .findings
        .iter()
        .filter(|f| f.path == path)
        .map(|f| (f.line, f.site_key.clone()))
        .collect();
    rows.sort();
    rows
}

#[test]
fn dropping_the_decided_first_of_three_identical_rows_is_refused_because_the_ordinals_renumber() {
    let first = held_folder(&held_record_json(RUN), report_with_repeats());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let keys = stored_keys_at(&app, "src/dup.rs");
    assert_eq!(keys.len(), 3);
    assert_eq!(
        keys.iter()
            .map(|(_, k)| k.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        3,
        "the real backfilled keys are all different"
    );
    decide(&app, &keys[0].1, crate::decisions::DecisionState::Ignored);
    let before = store_bytes(&app);
    // The recheck drops the row at line 10: the other two renumber to ordinals 0 and 1, so the
    // key of the decided row would now name the row at line 20.
    let mut again = report_with_repeats();
    again
        .findings
        .retain(|f| !(f.path == "src/dup.rs" && f.line == 10));
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    let text = r.to_string();
    assert!(text.contains("1 ignored"), "{text}");
    assert!(!text.contains("src/dup.rs"), "no client text: {text}");
    assert_eq!(store_bytes(&app), before, "the store is byte-identical");
}

#[test]
fn three_identical_rows_that_stay_three_carry_their_decisions_over() {
    let first = held_folder(&held_record_json(RUN), report_with_repeats());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let keys = stored_keys_at(&app, "src/dup.rs");
    decide(&app, &keys[1].1, crate::decisions::DecisionState::Confirmed);
    let mut again = report_with_repeats();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    assert!(import_cli_run(&app.state, &request(&second.dir)).is_ok());
    assert_eq!(stored_keys_at(&app, "src/dup.rs"), keys);
}

#[test]
fn a_reimport_keeps_the_sessions_the_app_recorded_since() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let session: crate::llm::ModelSession = serde_json::from_value(
        serde_json::json!({"session_id": "s-app", "cwd": "/Users/auditor/x"}),
    )
    .unwrap();
    app.state
        .inspections
        .record_model_session(&app.project_id, session)
        .unwrap();
    let mut again = fixture_report();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    import_cli_run(&app.state, &request(&second.dir)).unwrap();
    let entry = app.state.inspections.latest(&app.project_id).unwrap();
    assert!(
        entry.model_sessions.iter().any(|s| s.session_id == "s-app"),
        "{:?}",
        entry.model_sessions
    );
}

#[test]
fn a_rechecked_run_is_not_imported_over_an_inspection_an_alternatives_rescan_changed() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let report = app
        .state
        .inspections
        .latest(&app.project_id)
        .unwrap()
        .report;
    app.state
        .inspections
        .update_latest_report(&app.project_id, report)
        .unwrap();
    let before = store_bytes(&app);
    let mut again = fixture_report();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "amended_in_app");
    assert_eq!(store_bytes(&app), before);
}

#[test]
fn a_reimport_runs_the_engagement_and_exact_repo_checks_of_a_first_import() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let mut again = fixture_report();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let before = store_bytes(&app);
    // The project stopped being a client engagement since the first import.
    app.state
        .projects()
        .set_client_engagement(&app.project_id, false, false)
        .unwrap();
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "client_engagement_differs");
    app.state
        .projects()
        .set_client_engagement(&app.project_id, true, false)
        .unwrap();
    // The project gained a repository.
    app.state
        .projects()
        .update(&app.project_id, |p| p.repos.push("acme/web".to_string()));
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "project_has_other_repos");
    assert_eq!(store_bytes(&app), before);
}

fn edit_of(app: &App, key: &str, entry_id: &str) {
    app.state
        .edits
        .record_edit(
            &app.project_id,
            crate::edits::EditDraft {
                key: key.to_string(),
                field: crate::edits::EditField::Severity,
                old: "high".to_string(),
                new: "low".to_string(),
                reason: "not reachable".to_string(),
                by: String::new(),
                run_id: String::new(),
                fingerprint: "fp".to_string(),
            },
            crate::edits::EditCtx {
                run_id: entry_id,
                now: "2026-11-29T00:00:00Z",
            },
        )
        .unwrap();
}

#[test]
fn an_edit_on_a_site_that_vanished_refuses_the_reimport_and_one_that_stays_carries_over() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let keys = stored_keys_at(&app, "src/q0.rs");
    edit_of(&app, &keys[0].1, &done.entry_id);
    let before = store_bytes(&app);
    let mut gone = fixture_report();
    gone.findings.retain(|f| f.path != "src/q0.rs");
    rechecked(&mut gone, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), gone);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    assert!(r.to_string().contains("1 edit of severity"), "{r}");
    assert_eq!(store_bytes(&app), before);
    let mut same = fixture_report();
    rechecked(&mut same, "2026-11-29T09:00:00Z");
    let third = held_folder(&held_record_json(RUN), same);
    assert!(import_cli_run(&app.state, &request(&third.dir)).is_ok());
    assert_eq!(app.state.edits.active(&app.project_id).len(), 1);
}

fn with_convention(options: &[&str]) -> ScanReport {
    let mut report = fixture_report();
    report.conventions = vec![camerata_api_types::audit::RuleConvention {
        repo: REPO.to_string(),
        rule_id: "SEC-CONV-1".to_string(),
        options: options
            .iter()
            .map(|o| camerata_api_types::audit::OptionCensus {
                option_id: o.to_string(),
                label: o.to_string(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }];
    report
}

#[test]
fn a_standards_ruling_whose_option_is_gone_refuses_the_reimport() {
    let first = held_folder(&held_record_json(RUN), with_convention(&["a", "b"]));
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    app.state
        .decisions
        .record_standard(
            &app.project_id,
            &camerata_api_types::decisions::PostStandardReq {
                seen_ruling: None,
                repo: REPO.to_string(),
                rule_id: "SEC-CONV-1".to_string(),
                choice: camerata_api_types::decisions::StandardChoice::Accept {
                    option_id: "b".to_string(),
                },
                reason: String::new(),
            },
            "reviewer",
            crate::decisions::DecisionCtx {
                run_id: &done.entry_id,
                engine_version: "test",
                now: "2026-11-29T00:00:00Z",
            },
        )
        .unwrap();
    let before = store_bytes(&app);
    let mut again = with_convention(&["a"]);
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    assert!(r.to_string().contains("1 standard ruling"), "{r}");
    assert_eq!(store_bytes(&app), before);
    let mut kept = with_convention(&["a", "b"]);
    rechecked(&mut kept, "2026-11-29T09:00:00Z");
    let third = held_folder(&held_record_json(RUN), kept);
    assert!(import_cli_run(&app.state, &request(&third.dir)).is_ok());
}

#[test]
fn decisions_on_sites_the_inspection_never_had_do_not_block_a_reimport() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    // A decision from another inspection of the project, about a site this one never held.
    decide(
        &app,
        "acme/app\u{0}src/elsewhere.rs\u{0}fp\u{0}0",
        crate::decisions::DecisionState::Ignored,
    );
    let mut again = fixture_report();
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    assert!(import_cli_run(&app.state, &request(&second.dir)).is_ok());
}

#[test]
fn a_run_a_process_is_working_on_is_refused_as_busy() {
    let folder = held_folder(&held_record_json(RUN), fixture_report());
    let lock = std::fs::File::create(folder.dir.join("lock.json")).unwrap();
    lock.lock().unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "run_busy");
    drop(lock);
}

#[test]
fn reviewer_work_that_is_gone_or_would_land_on_another_row_is_counted_by_kind() {
    use crate::decisions::DecisionState as D;
    let first = held_folder(&held_record_json(RUN), report_with_repeats());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let dup = stored_keys_at(&app, "src/dup.rs");
    let q0 = stored_keys_at(&app, "src/q0.rs");
    let q1 = stored_keys_at(&app, "src/q1.rs");
    let q2 = stored_keys_at(&app, "src/q2.rs");
    // Gone: two false positives and a confirmed row whose files the recheck no longer reports.
    decide(&app, &q0[0].1, D::FalsePositive);
    decide(&app, &q1[0].1, D::FalsePositive);
    decide(&app, &q2[0].1, D::Confirmed);
    // Moved: the decided first of three identical rows, when the recheck drops one of them.
    decide(&app, &dup[0].1, D::Ignored);
    let before = store_bytes(&app);
    let mut again = report_with_repeats();
    again
        .findings
        .retain(|f| !matches!(f.path.as_str(), "src/q0.rs" | "src/q1.rs" | "src/q2.rs"));
    again
        .findings
        .retain(|f| !(f.path == "src/dup.rs" && f.line == 10));
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    let text = r.to_string();
    assert!(
        text.contains("Gone from the rechecked report: 1 confirmed and 2 false positive"),
        "{text}"
    );
    assert!(
        text.contains("Would land on another row or have no destination: 1 ignored"),
        "{text}"
    );
    assert_eq!(store_bytes(&app), before);
}

// ── Round 3: node edits, sub-group moves, sessions, advisory ordering ───────────────────────

fn node_edit(app: &App, node: &str, entry_id: &str) {
    app.state
        .edits
        .record_edit(
            &app.project_id,
            crate::edits::EditDraft {
                key: node.to_string(),
                field: crate::edits::EditField::Summary,
                old: "Queries are built from text.".to_string(),
                new: "Queries take the caller's text.".to_string(),
                reason: "clearer".to_string(),
                by: String::new(),
                run_id: String::new(),
                fingerprint: String::new(),
            },
            crate::edits::EditCtx {
                run_id: entry_id,
                now: "2026-11-29T00:00:00Z",
            },
        )
        .unwrap();
}

#[test]
fn a_text_edit_of_a_tree_node_the_recheck_drops_refuses_the_reimport() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    // The sealed report's tree has a node for the rule; its summary is edited.
    let node = "rule:SEC-NO-RAW-SQL-CONCAT-1";
    let stored = app.state.inspections.latest(&app.project_id).unwrap();
    assert!(
        stored
            .report
            .tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == node),
        "the stored tree holds the rule's node"
    );
    node_edit(&app, node, &done.entry_id);
    let before = store_bytes(&app);
    // The recheck no longer reports any row of that rule, so its node is gone: no row decision is
    // involved, only the text edit of the node.
    let mut gone = fixture_report();
    gone.findings
        .retain(|f| f.rule_id != "SEC-NO-RAW-SQL-CONCAT-1");
    rechecked(&mut gone, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), gone);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    assert!(r.to_string().contains("1 edit of summary"), "{r}");
    assert_eq!(store_bytes(&app), before);
    // A recheck whose tree still has the node carries the edit over.
    let mut kept = fixture_report();
    rechecked(&mut kept, "2026-11-29T09:00:00Z");
    let third = held_folder(&held_record_json(RUN), kept);
    assert!(import_cli_run(&app.state, &request(&third.dir)).is_ok());
    assert_eq!(app.state.edits.active(&app.project_id).len(), 1);
}

fn split_of(app: &App, site: &str, entry_id: &str) {
    app.state
        .edits
        .record_edit(
            &app.project_id,
            crate::edits::EditDraft {
                key: site.to_string(),
                field: crate::edits::EditField::Subgroup,
                old: "sub:SEC-NO-RAW-SQL-CONCAT-1/1".to_string(),
                new: "Reads the caller's text".to_string(),
                reason: "a different cause".to_string(),
                by: String::new(),
                run_id: String::new(),
                fingerprint: "fp".to_string(),
            },
            crate::edits::EditCtx {
                run_id: entry_id,
                now: "2026-11-29T00:00:00Z",
            },
        )
        .unwrap();
}

/// A split's destination is a sub-group the overlay builds from the reviewer's label, so it is
/// never a sealed node id: the split survives when its rows are still there.
#[test]
fn a_split_survives_a_recheck_that_keeps_its_rows_and_refuses_one_that_drops_them() {
    let first = held_folder(&held_record_json(RUN), fixture_report());
    let app = app();
    let done = import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let key = stored_keys_at(&app, "src/q0.rs")[0].1.clone();
    split_of(&app, &key, &done.entry_id);
    let before = store_bytes(&app);
    let mut dropped = fixture_report();
    dropped.findings.retain(|f| f.path != "src/q0.rs");
    rechecked(&mut dropped, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), dropped);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    assert!(r.to_string().contains("1 move to a rule group"), "{r}");
    assert_eq!(store_bytes(&app), before);
    let mut kept = fixture_report();
    rechecked(&mut kept, "2026-11-29T09:00:00Z");
    let third = held_folder(&held_record_json(RUN), kept);
    assert!(
        import_cli_run(&app.state, &request(&third.dir)).is_ok(),
        "the split survives"
    );
    assert_eq!(app.state.edits.active(&app.project_id).len(), 1);
}

#[test]
fn sessions_forgotten_with_a_deleted_checkout_do_not_come_back_on_a_reimport() {
    let mut report = fixture_report();
    report.provenance.model_sessions = vec![serde_json::from_value(
        serde_json::json!({"session_id": "s-run", "cwd": "/Users/auditor/x"}),
    )
    .unwrap()];
    let first = held_folder(&held_record_json(RUN), report.clone());
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    assert_eq!(
        app.state
            .inspections
            .latest(&app.project_id)
            .unwrap()
            .model_sessions
            .len(),
        1
    );
    app.state
        .inspections
        .forget_model_sessions(&app.project_id, &["s-run".to_string()])
        .unwrap();
    rechecked(&mut report, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), report);
    import_cli_run(&app.state, &request(&second.dir)).unwrap();
    let entry = app.state.inspections.latest(&app.project_id).unwrap();
    assert!(
        entry.model_sessions.is_empty(),
        "{:?}",
        entry.model_sessions
    );
}

fn dependency_row(advisory: &str) -> crate::onboard::Finding {
    let mut f = row(crate::dep_audit::DEP_AUDIT_RULE_ID, "Cargo.lock", 5, "high");
    f.snippet = "tokio@1.0.0".to_string();
    f.captures.insert(
        crate::dep_audit::ADVISORY_CAPTURE.to_string(),
        advisory.to_string(),
    );
    f
}

/// Two dependency rows of one package version share a file, a line and a fingerprint; the ordinal
/// follows the advisory id, so swapping one advisory moves the decided key to the other row.
#[test]
fn same_line_dependency_rows_whose_advisories_change_are_refused_not_swapped_unseen() {
    let mut report = fixture_report();
    report.findings.push(dependency_row("RUSTSEC-A"));
    report.findings.push(dependency_row("RUSTSEC-B"));
    let first = held_folder(&held_record_json(RUN), report);
    let app = app();
    import_cli_run(&app.state, &request(&first.dir)).unwrap();
    let keys = stored_keys_at(&app, "Cargo.lock");
    assert_eq!(keys.len(), 2);
    decide(&app, &keys[0].1, crate::decisions::DecisionState::Ignored);
    let before = store_bytes(&app);
    // Advisory A is withdrawn and C appears: the rows are still two, on the same line.
    let mut again = fixture_report();
    again.findings.push(dependency_row("RUSTSEC-B"));
    again.findings.push(dependency_row("RUSTSEC-C"));
    rechecked(&mut again, "2026-11-29T09:00:00Z");
    let second = held_folder(&held_record_json(RUN), again);
    let r = import_cli_run(&app.state, &request(&second.dir)).expect_err("refused");
    assert_eq!(r.code(), "decisions_would_be_lost");
    assert!(r.to_string().contains("1 ignored"), "{r}");
    assert_eq!(store_bytes(&app), before);
}

#[test]
fn the_probe_for_a_working_process_runs_before_the_record_is_read() {
    // A busy run whose record cannot be read is reported busy, not unreadable: the probe is first.
    let folder = run_folder_with(&held_record_json(RUN), None);
    std::fs::write(folder.dir.join("run.json"), b"{ not json").unwrap();
    let lock = std::fs::File::create(folder.dir.join("lock.json")).unwrap();
    lock.lock().unwrap();
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "run_busy");
    drop(lock);
}

// ── Round 4: a run left running by an interrupted recheck, and a recheck that is a dead end ──

#[test]
fn a_held_run_left_running_by_a_killed_recheck_is_imported_as_the_held_run_it_was() {
    let mut record = held_record_json(RUN);
    record["status"] = "running".into();
    record["export_held"] = serde_json::Value::Null;
    record.as_object_mut().unwrap().remove("export_held");
    record["reopened_from"] = "held".into();
    let folder = held_folder(&record, fixture_report());
    let app = app();
    assert!(import_cli_run(&app.state, &request(&folder.dir)).is_ok());
}

#[test]
fn a_run_left_running_whose_export_alone_was_refused_gets_the_recheck_hint() {
    let mut record = legacy_held_shape_json(RUN);
    record["status"] = "running".into();
    record["reopened_from"] = "export_refused".into();
    let folder = held_folder(&record, fixture_report());
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "incomplete");
    assert!(r.to_string().contains("--recheck-saved"), "{r}");
}

/// A recheck of a pre-flag run is refused when the prompts or the rule library changed since its
/// build: the import then does not send the owner to a dead end.
#[test]
fn the_import_hint_for_a_pre_flag_run_whose_recheck_is_refused_names_the_real_next_step() {
    let mut record = legacy_held_shape_json(RUN);
    record["pin"]["build"]["prompt_schema"] =
        (crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION + 1).into();
    let folder = held_folder(&record, fixture_report());
    let app = app();
    let r = refused(&app, &request(&folder.dir));
    assert_eq!(r.code(), "incomplete");
    let text = r.to_string();
    assert!(text.contains("is refused on this build"), "{text}");
    assert!(
        text.contains("questions Camerata asks the model changed"),
        "{text}"
    );
    assert!(text.contains("run a new inspection"), "{text}");
    assert!(!text.contains("--resume"), "{text}");
    // With the build matching, the hint is the plain recheck.
    let folder = held_folder(&legacy_held_shape_json(RUN), fixture_report());
    let text = refused(&app, &request(&folder.dir)).to_string();
    assert!(
        text.contains("--recheck-saved") && !text.contains("is refused on this build"),
        "{text}"
    );
}

/// Rule fit (#616): a finder-named row with a fit, one with no fit and the run's decisions.
fn report_with_rule_fit() -> (ScanReport, crate::rule_fit::RuleFitBlock) {
    use crate::rule_fit::{FitBy, FitOutcome, RuleFitBlock, RuleFitDecision};
    let mut report = fixture_report();
    report
        .findings
        .push(row("AI-RAW-SQL-CONCAT", "src/r.rs", 5, "high"));
    report
        .findings
        .push(row("AI-PAGINATION-ABSENT", "src/l.rs", 9, "medium"));
    let mut block = RuleFitBlock::default();
    block.set(RuleFitDecision {
        invented_id: "AI-RAW-SQL-CONCAT".to_string(),
        outcome: FitOutcome::Fit,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        proposed: String::new(),
        reason: "invented id AI-RAW-SQL-CONCAT matches library rule SEC-NO-RAW-SQL-CONCAT-1"
            .to_string(),
        by: FitBy::Engine,
        model: String::new(),
        effort: String::new(),
    });
    block.set(RuleFitDecision {
        invented_id: "AI-PAGINATION-ABSENT".to_string(),
        outcome: FitOutcome::NoFit,
        rule_id: String::new(),
        proposed: String::new(),
        reason: "no listed rule is about this".to_string(),
        by: FitBy::Model,
        model: "claude-sonnet-5-5".to_string(),
        effort: "medium".to_string(),
    });
    block.calls = 1;
    block.model = "claude-sonnet-5-5".to_string();
    block.effort = "medium".to_string();
    crate::rule_fit::apply(&mut report.findings, &block);
    report.ledger.record_rule_fit(block.clone());
    (report, block)
}

/// Round 2 of #616: a run that carries rule fit fields (decisions on the ledger, the fit and its
/// reason on the rows, the rule fit model on the pin) imports, and the app keeps all of it.
#[test]
fn a_run_that_carries_rule_fit_decisions_imports_with_them() {
    let (report, block) = report_with_rule_fit();
    let mut record = run_record_json(RUN);
    record["pin"]["rule_fit_model"] = serde_json::json!("claude-sonnet-5-5");
    let folder = run_folder_with(&record, None);
    crate::run_store::write_report(&folder.dir.join(REPORT_FILE), &report.seal()).unwrap();
    let app = app();
    let done = import_cli_run(&app.state, &request(&folder.dir)).expect("the run imports");
    assert_eq!(done.findings, 7);
    let entries = app.state.inspections.list(&app.project_id);
    let stored = &entries[0].report;
    assert_eq!(stored.ledger.rule_fit(), &block);
    let fitted = stored
        .findings
        .iter()
        .find(|f| f.rule_id == "AI-RAW-SQL-CONCAT")
        .expect("the row keeps its own id");
    assert_eq!(
        crate::rule_fit::fitted_rule(fitted),
        Some("SEC-NO-RAW-SQL-CONCAT-1")
    );
    assert!(stored.incomplete_reasons().is_empty());
}

/// Round 2 of #616: a run saved before rule fit existed imports with its finder-named ids
/// recorded not judged, so the app reads the inspection as held until a recheck judges them.
#[test]
fn a_run_saved_before_rule_fit_imports_with_its_ids_recorded_not_judged() {
    let mut report = fixture_report();
    report
        .findings
        .push(row("AI-PAGINATION-ABSENT", "src/l.rs", 9, "medium"));
    let folder = saved_run(report);
    let app = app();
    import_cli_run(&app.state, &request(&folder.dir)).expect("the run imports");
    let entries = app.state.inspections.list(&app.project_id);
    let stored = &entries[0].report;
    let d = stored
        .ledger
        .rule_fit()
        .of("AI-PAGINATION-ABSENT")
        .expect("the id is recorded");
    assert_eq!(d.outcome, crate::rule_fit::FitOutcome::NotJudged);
    assert!(
        stored
            .incomplete_reasons()
            .iter()
            .any(|r| r.contains("--judge-rule-fits")),
        "{:?}",
        stored.incomplete_reasons()
    );
}
