#![allow(clippy::unwrap_used)]
//! A rule corpus that did not load in full stops the export, the release gate and the decision
//! route (#628), with a plain message naming the file.
//!
//! Since #560 those three read the rules an inspection ran with (its rule snapshot), not the
//! live library. The snapshot is the corpus the inspection loaded at its start, and that load
//! is lenient: a rule file that does not parse is recorded on the report and left out. So the
//! snapshot of such an inspection verifies and reads back short of the failed rule, and a row that
//! rule would raise to critical at export reads as an ordinary row. These tests build that state
//! the way an inspection does (the scan's own loader over a made-up corpus in a temp folder, its
//! failures recorded on the report, the rules it did load kept as the snapshot) and hold each
//! surface to a refusal that names the file. A corpus folder that does not exist at all is the
//! second case on every surface, and a folder that exists but holds no rule file is the third.
//!
//! No model call, no network, no spawned program.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use tower::ServiceExt;

#[path = "common/seen_members.rs"]
mod seen_members;

/// The rule every row is reported under. Its file is the one that breaks.
const RULE: &str = "MADE-UP-RAISED-1";

/// The broken rule file's path inside the corpus.
const BROKEN_FILE: &str = "made-up/made-up-raised-1.toml";

/// How a corpus for one test is laid out.
#[derive(Clone, Copy)]
enum Corpus {
    /// A good rule plus the rule the rows are under, whose file does not parse.
    OneFileBroken,
    /// No corpus folder at all.
    Missing,
    /// A corpus folder that exists but holds no rule file (a corpus path set to the wrong
    /// folder): a note and an empty subfolder, nothing to load.
    Empty,
}

/// A temp folder holding the corpus `kind` asks for, and the path the inspection loads.
fn corpus(kind: Corpus) -> (tempfile::TempDir, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("principles");
    if let Corpus::Empty = kind {
        std::fs::create_dir_all(dir.join("made-up")).unwrap();
        std::fs::write(dir.join("README.md"), "Not a rule.\n").unwrap();
    }
    if let Corpus::OneFileBroken = kind {
        std::fs::create_dir_all(dir.join("made-up")).unwrap();
        std::fs::write(
            dir.join("made-up/made-up-plain-1.toml"),
            "id = \"MADE-UP-PLAIN-1\"\ntitle = \"T\"\nenforcement = \"prose\"\n\
             directive = \"Do it.\"\n",
        )
        .unwrap();
        // Would raise every row of RULE to critical at export, if it parsed. The unclosed
        // string is the break.
        std::fs::write(
            dir.join(BROKEN_FILE),
            format!(
                "id = \"{RULE}\"\ntitle = \"T\nenforcement = \"prose\"\n\
                 directive = \"Do it.\"\nmin_severity = \"critical\"\n"
            ),
        )
        .unwrap();
    }
    (root, dir)
}

fn row(path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: RULE.to_string(),
        severity: "medium".to_string(),
        snippet: format!("run({line})"),
        detail: format!("Title {line}: the call trusts the caller here."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

/// An inspection of two rows under `RULE`, started over `corpus_dir` the way every inspection
/// starts: the scan's loader, its failures recorded on the report, the rules it loaded kept as
/// the rules the inspection ran with.
struct Inspected {
    state: AppState,
    project: String,
    group: String,
    report: ScanReport,
    rules: Option<camerata_rules::RuleSet>,
}

async fn inspect(corpus_dir: &std::path::Path) -> Inspected {
    let (rules, failures) = camerata_server::load_corpus_for_scan(corpus_dir).await;
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap();
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![row("src/a.rs", 1), row("src/b.rs", 2)];
    report.provenance.started_at = "2026-12-01T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-12-01T10:00:00Z".to_string();
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    let entry = state
        .inspections()
        .append(InspectionEntry::from_report(
            &project.id,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    if let Some(rules) = &rules {
        assert!(state
            .inspections()
            .attach_rule_snapshot(&project.id, rules)
            .unwrap());
    }
    let group = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == camerata_server::review_tree::NodeLevel::Subgroup)
        .unwrap()
        .id
        .clone();
    Inspected {
        state,
        project: project.id,
        group,
        report: entry.report,
        rules,
    }
}

/// What a refusal must say: the file (or, for a missing corpus, the folder) by its path.
fn names(message: &str, kind: Corpus, corpus_dir: &std::path::Path) -> bool {
    match kind {
        Corpus::OneFileBroken => {
            message.contains(&corpus_dir.join(BROKEN_FILE).display().to_string())
        }
        Corpus::Missing | Corpus::Empty => message.contains(&corpus_dir.display().to_string()),
    }
}

/// A refusal for a corpus that did not load in full is the refusal's own words: the remedy is to
/// mend the corpus and inspect again, never to restore the rules (they are intact, only short) or
/// to decide rows one at a time (the inspection can never be exported).
fn says_only_its_own_remedy(message: &str) {
    assert!(message.contains("run the inspection again"), "{message}");
    assert!(!message.contains("Restore the rules"), "{message}");
    assert!(!message.contains("one at a time"), "{message}");
    assert!(!message.contains("could not be read"), "{message}");
}

/// The export routes, each as the app calls it: the two client exports and the operator's
/// triage log.
const EXPORT_ROUTES: [(&str, &str); 3] = [
    ("POST", "product-export"),
    ("POST", "audit-report"),
    ("GET", "triage-log.csv"),
];

/// Export options for a made-up client, so the client name check is not what stops an export.
fn client_options() -> camerata_server::report_export::ReportOptions {
    camerata_server::report_export::ReportOptions {
        client_name: "Made Up Client".to_string(),
        ..Default::default()
    }
}

/// A group decision on the rule group `group`.
fn group_decision(group: &str) -> serde_json::Value {
    serde_json::to_value(NewDecisionReq {
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Node(group.to_string()),
        key: String::new(),
        state: DecisionState::Confirmed,
        reason: "real".to_string(),
        decided_by: "reviewer".to_string(),
        decided_at: String::new(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
    })
    .unwrap()
}

async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let body = match body {
        Some(b) if method == "POST" => Some(seen_members::with_seen_members(app, uri, b).await),
        other => other,
    };
    let mut req = Request::builder().method(method).uri(uri);
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let resp = app
        .clone()
        .oneshot(
            req.body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

// ── the export ────────────────────────────────────────────────────────────────────────────────

async fn the_export_is_refused(kind: Corpus) {
    let (_root, dir) = corpus(kind);
    let fx = inspect(&dir).await;
    let app = router(fx.state.clone());
    for (method, route) in EXPORT_ROUTES {
        let (status, body) = send(
            &app,
            method,
            &format!("/api/projects/{}/{route}", fx.project),
            (method == "POST").then(|| serde_json::json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{route}: {body}");
        assert_eq!(body["gate"], "rule_snapshot", "{route}: {body}");
        assert_eq!(body["reason"], "rules_not_loaded", "{route}: {body}");
        let message = body["message"].as_str().unwrap();
        assert!(names(message, kind, &dir), "{route}: {message}");
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_export_is_refused_when_one_rule_file_does_not_parse() {
    the_export_is_refused(Corpus::OneFileBroken).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_export_is_refused_when_the_corpus_is_missing() {
    the_export_is_refused(Corpus::Missing).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_export_is_refused_when_the_corpus_folder_is_empty() {
    the_export_is_refused(Corpus::Empty).await;
}

// ── the release gate ──────────────────────────────────────────────────────────────────────────

async fn the_release_gate_is_refused(kind: Corpus) {
    let (_root, dir) = corpus(kind);
    let fx = inspect(&dir).await;

    // The gate's own assembly, as every caller reaches it (the app's routes and the command
    // line alike), handed whatever rules the inspection kept: it refuses before it builds.
    let options = client_options();
    let sealed = fx.report.clone().seal();
    let reviewed = camerata_server::report_export::ReviewedReport::unreviewed(
        &sealed,
        &std::collections::HashMap::new(),
    );
    let error = camerata_server::release_gate::build_product_package(
        &reviewed,
        fx.rules.as_ref(),
        &options,
    )
    .await
    .err()
    .expect("the release gate refuses an inspection whose rules did not load in full");
    let refusal = error
        .downcast_ref::<camerata_server::run_store::rule_snapshot::SnapshotRefusal>()
        .unwrap_or_else(|| panic!("a rule refusal, not: {error:#}"));
    assert_eq!(refusal.code(), "rules_not_loaded");
    assert!(names(&refusal.to_string(), kind, &dir), "{refusal}");

    // The gate panel the review screen reads says the same, so the screen waits.
    let app = router(fx.state.clone());
    let (status, gate) = send(
        &app,
        "GET",
        &format!("/api/projects/{}/review/export-gate", fx.project),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{gate}");
    let problem = gate["corpus_problem"]
        .as_str()
        .unwrap_or_else(|| panic!("the gate names its corpus problem: {gate}"));
    assert!(names(problem, kind, &dir), "{problem}");
    says_only_its_own_remedy(problem);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_release_gate_is_refused_when_one_rule_file_does_not_parse() {
    the_release_gate_is_refused(Corpus::OneFileBroken).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_release_gate_is_refused_when_the_corpus_is_missing() {
    the_release_gate_is_refused(Corpus::Missing).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_release_gate_is_refused_when_the_corpus_folder_is_empty() {
    the_release_gate_is_refused(Corpus::Empty).await;
}

// ── the decision route ────────────────────────────────────────────────────────────────────────

async fn the_decision_route_is_refused(kind: Corpus) {
    let (_root, dir) = corpus(kind);
    let fx = inspect(&dir).await;
    let app = router(fx.state.clone());
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/projects/{}/decisions", fx.project),
        Some(group_decision(&fx.group)),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "corpus_unavailable", "{body}");
    let message = body["message"].as_str().unwrap_or_default();
    assert!(names(message, kind, &dir), "{body}");
    says_only_its_own_remedy(message);
    assert!(message.ends_with(" Nothing was recorded."), "{message}");
    assert!(
        fx.state.decisions().list(&fx.project).is_empty(),
        "a refused group decision writes nothing"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_decision_route_is_refused_when_one_rule_file_does_not_parse() {
    the_decision_route_is_refused(Corpus::OneFileBroken).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_decision_route_is_refused_when_the_corpus_is_missing() {
    the_decision_route_is_refused(Corpus::Missing).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_decision_route_is_refused_when_the_corpus_folder_is_empty() {
    the_decision_route_is_refused(Corpus::Empty).await;
}

// ── a corpus that loaded in full is not refused (the control) ────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_corpus_that_loaded_in_full_refuses_nothing() {
    let (_root, dir) = corpus(Corpus::OneFileBroken);
    // Mend the broken file: the same corpus, every file parsing.
    std::fs::write(
        dir.join(BROKEN_FILE),
        format!(
            "id = \"{RULE}\"\ntitle = \"T\"\nenforcement = \"prose\"\n\
             directive = \"Do it.\"\nmin_severity = \"critical\"\n"
        ),
    )
    .unwrap();
    let fx = inspect(&dir).await;
    assert!(camerata_server::unloaded_rule_files(&fx.report).is_empty());
    assert!(camerata_server::run_store::rule_snapshot::refuse_unloaded_rules(&fx.report).is_ok());

    // The gate's assembly goes past the rule check (whatever stops it later, it is not that).
    let options = client_options();
    let sealed = fx.report.clone().seal();
    let reviewed = camerata_server::report_export::ReviewedReport::unreviewed(
        &sealed,
        &std::collections::HashMap::new(),
    );
    if let Err(error) =
        camerata_server::release_gate::build_product_package(&reviewed, fx.rules.as_ref(), &options)
            .await
    {
        assert!(
            error
                .downcast_ref::<camerata_server::run_store::rule_snapshot::SnapshotRefusal>()
                .is_none(),
            "{error:#}"
        );
    }

    let app = router(fx.state.clone());
    for (method, route) in EXPORT_ROUTES {
        let (_, body) = send(
            &app,
            method,
            &format!("/api/projects/{}/{route}", fx.project),
            (method == "POST").then(|| serde_json::json!({})),
        )
        .await;
        assert_ne!(body["gate"], "rule_snapshot", "{route}: {body}");
    }
    let (_, gate) = send(
        &app,
        "GET",
        &format!("/api/projects/{}/review/export-gate", fx.project),
        None,
    )
    .await;
    assert!(gate["corpus_problem"].is_null(), "{gate}");
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/projects/{}/decisions", fx.project),
        Some(group_decision(&fx.group)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

// ── the record the refusal reads ──────────────────────────────────────────────────────────────

/// Two files that did not parse are both named, once each, in a plain list.
#[tokio::test]
async fn every_file_that_did_not_load_is_named_once() {
    let (_root, dir) = corpus(Corpus::OneFileBroken);
    std::fs::write(
        dir.join("made-up/made-up-other-1.toml"),
        "id = \"MADE-UP-OTHER-1\n",
    )
    .unwrap();
    let (_, failures) = camerata_server::load_corpus_for_scan(&dir).await;
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    // The same failure recorded twice (a resumed run records again) is still one file.
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    let broken = dir.join(BROKEN_FILE).display().to_string();
    let other = dir
        .join("made-up/made-up-other-1.toml")
        .display()
        .to_string();
    assert_eq!(
        camerata_server::unloaded_rule_files(&report),
        vec![other.clone(), broken.clone()]
    );
    let refusal =
        camerata_server::run_store::rule_snapshot::refuse_unloaded_rules(&report).unwrap_err();
    let message = refusal.to_string();
    assert!(
        message.contains(&format!(
            "{other} and {broken} were missing or could not be parsed"
        )),
        "{message}"
    );
    assert!(
        message.contains("The rules in them did not run"),
        "{message}"
    );
}

/// One file reads in the singular, and a missing folder is named as the folder.
#[tokio::test]
async fn one_file_and_a_missing_folder_read_plainly() {
    let (_root, dir) = corpus(Corpus::OneFileBroken);
    let (_, failures) = camerata_server::load_corpus_for_scan(&dir).await;
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    let message = camerata_server::run_store::rule_snapshot::refuse_unloaded_rules(&report)
        .unwrap_err()
        .to_string();
    let broken = dir.join(BROKEN_FILE).display().to_string();
    assert!(
        message.contains(&format!(
            ": {broken} was missing or could not be parsed. The rules in it did not run"
        )),
        "{message}"
    );

    let (_root, missing) = corpus(Corpus::Missing);
    let (rules, failures) = camerata_server::load_corpus_for_scan(&missing).await;
    assert!(rules.is_none());
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    assert_eq!(
        camerata_server::unloaded_rule_files(&report),
        vec![format!("the rule corpus folder {}", missing.display())]
    );
}

/// A ledger entry marked as a corpus load failure with no note naming its file still refuses,
/// naming the rule.
#[test]
fn a_ledger_record_without_its_note_still_refuses() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report
        .ledger
        .record_corpus_load_failure("MADE-UP-LEDGER-ONLY-1");
    assert_eq!(
        camerata_server::unloaded_rule_files(&report),
        vec!["the rule file of MADE-UP-LEDGER-ONLY-1".to_string()]
    );
    let refusal =
        camerata_server::run_store::rule_snapshot::refuse_unloaded_rules(&report).unwrap_err();
    assert_eq!(refusal.code(), "rules_not_loaded");
}

/// A note whose text is not the scan's own wording is named by its whole text, not dropped.
#[test]
fn a_note_in_other_words_is_named_whole() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report
        .coverage_notes
        .push(camerata_server::onboard::CoverageNote {
            tool_failed: false,
            repo: None,
            tool: camerata_server::RULE_CORPUS_COVERAGE_TOOL.to_string(),
            message: "x.toml was unreadable".to_string(),
        });
    // A note of another tool is not a rule corpus failure.
    report
        .coverage_notes
        .push(camerata_server::onboard::CoverageNote {
            tool_failed: true,
            repo: None,
            tool: "made-up-tool".to_string(),
            message: "y.toml did not parse, so rule Y-1 was not loaded".to_string(),
        });
    assert_eq!(
        camerata_server::unloaded_rule_files(&report),
        vec!["x.toml was unreadable".to_string()]
    );
}

/// Either mark on a ledger entry is enough: the note alone (a hardcoded detector ran the rule,
/// so it has no skip reason) and the skip reason alone (the note was not written) each refuse.
/// An entry skipped for another reason is not a corpus failure.
#[test]
fn either_ledger_mark_refuses_and_another_skip_does_not() {
    use camerata_server::scan_ledger::{RuleTier, CORPUS_LOAD_FAILED_REASON};
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.ledger.record_rule(
        "acme/app",
        "MADE-UP-RAN-1",
        RuleTier::Deterministic,
        true,
        None,
        1,
        0,
    );
    report.ledger.record_corpus_load_failure("MADE-UP-RAN-1");
    report.ledger.record_rule(
        "acme/app",
        "MADE-UP-SKIPPED-1",
        RuleTier::Deterministic,
        false,
        Some(CORPUS_LOAD_FAILED_REASON.to_string()),
        0,
        0,
    );
    report.ledger.record_rule(
        "acme/app",
        "MADE-UP-OTHER-SKIP-1",
        RuleTier::Deterministic,
        false,
        Some("not in this stack".to_string()),
        0,
        0,
    );
    assert_eq!(
        camerata_server::unloaded_rule_files(&report),
        vec![
            "the rule file of MADE-UP-RAN-1".to_string(),
            "the rule file of MADE-UP-SKIPPED-1".to_string(),
        ]
    );
}

/// An existing folder with no rule file in it is recorded as the folder, like a missing one: a
/// corpus path set to the wrong folder is the same mistake as a corpus path set to no folder.
#[tokio::test]
async fn an_empty_corpus_folder_is_recorded_as_the_folder() {
    let (_root, empty) = corpus(Corpus::Empty);
    let (rules, failures) = camerata_server::load_corpus_for_scan(&empty).await;
    assert!(rules.is_some_and(|r| r.is_empty()));
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].rule_id, "RULE-CORPUS");
    assert_eq!(failures[0].path, empty);
    assert_eq!(
        failures[0].error,
        "the rule corpus folder holds no rule files"
    );
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    assert_eq!(
        camerata_server::unloaded_rule_files(&report),
        vec![format!("the rule corpus folder {}", empty.display())]
    );
}

/// A corpus path that names a file, not a folder, cannot be walked: that is recorded as the
/// folder too, whatever the file is called (a name ending in `.toml` included, which would
/// otherwise read as a rule file).
#[tokio::test]
async fn a_corpus_path_that_is_a_file_is_recorded_as_the_folder() {
    let root = tempfile::tempdir().unwrap();
    for name in ["principles", "principles.toml"] {
        let path = root.path().join(name);
        std::fs::write(&path, "Not a folder.\n").unwrap();
        let (_, failures) = camerata_server::load_corpus_for_scan(&path).await;
        assert_eq!(failures.len(), 1, "{name}: {failures:?}");
        assert_eq!(failures[0].rule_id, "RULE-CORPUS", "{name}");
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        camerata_server::record_corpus_load_failures(&mut report, &failures);
        assert_eq!(
            camerata_server::unloaded_rule_files(&report),
            vec![format!("the rule corpus folder {}", path.display())],
            "{name}"
        );
    }
}

/// The user guide states the refusal in its own words, with what to do, so an operator who meets
/// it on the export, the export panel or a group decision can look it up.
#[test]
fn the_user_guide_states_the_refusal_and_what_to_do() {
    let guide = include_str!("../../../docs/USER_GUIDE.md");
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.ledger.record_corpus_load_failure("MADE-UP-GUIDE-1");
    let message = camerata_server::run_store::rule_snapshot::refuse_unloaded_rules(&report)
        .unwrap_err()
        .to_string();
    let (opening, _) = message.split_once(':').unwrap();
    let remedy = message.rsplit_once(". ").map(|(_, last)| last).unwrap();
    for text in [opening, remedy] {
        assert!(
            guide.contains(text),
            "USER_GUIDE.md must quote the refusal: {text:?}"
        );
    }
    // Section 22 lists it in the export table, and says internal exports are refused too.
    let export_table = guide
        .split_once("### Export, files and settings")
        .unwrap()
        .1;
    assert!(
        export_table.contains(opening),
        "the section 22 export table lists it"
    );
    assert!(
        guide.contains("internal export is refused too"),
        "the guide says an internal export is refused too"
    );
}
