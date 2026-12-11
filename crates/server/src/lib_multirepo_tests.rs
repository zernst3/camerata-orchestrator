//! Several repos in one scan: the external-tool reconciliation and the refusal of a run that would
//! cover fewer repos than it was asked to.

use super::*;
use crate::scan_ledger::RuleTier;

const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

fn two_repo_report() -> crate::onboard::ScanReport {
    crate::onboard::ScanReport::gated(&["acme/one".to_string(), "acme/two".to_string()])
}

fn preview_finding(repo: &str) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: repo.to_string(),
        path: "src/db.py".to_string(),
        line: 10,
        rule_id: "camerata.security.taint-sql-injection-python".to_string(),
        severity: "high".to_string(),
        preview: true,
        preview_tool: Some("semgrep".to_string()),
        ..crate::onboard::Finding::default()
    }
}

fn record_for_both(report: &mut crate::onboard::ScanReport) {
    for repo in ["acme/one", "acme/two"] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 3, 0);
    }
}

fn attempted_on(
    repos: &[&str],
) -> std::collections::HashMap<String, std::collections::HashSet<&'static str>> {
    repos
        .iter()
        .map(|r| ((*r).to_string(), ["semgrep"].into_iter().collect()))
        .collect()
}

#[test]
fn a_tool_that_failed_on_one_repo_is_not_reported_as_having_run_on_it() {
    let mut report = two_repo_report();
    record_for_both(&mut report);
    report.coverage_notes = vec![crate::onboard::CoverageNote {
        tool_failed: false,
        repo: Some("acme/two".to_string()),
        tool: "semgrep".to_string(),
        message: "Could not preview 1 rule(s) with semgrep: exited 2".to_string(),
    }];
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one", "acme/two"]), None);

    let one = report.ledger.rule_for_repo(RULE, "acme/one").unwrap();
    let two = report.ledger.rule_for_repo(RULE, "acme/two").unwrap();
    assert!(one.ran && one.skip_reason.is_none(), "{one:?}");
    assert!(!two.ran, "{two:?}");
    assert!(two.skip_reason.as_deref().unwrap().contains("did not run"));

    // The failed pass names the repo it failed on, not every repo of the scan.
    let passes: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| f.pass == "commodity taint pass")
        .collect();
    assert_eq!(passes.len(), 1, "{passes:?}");
    assert_eq!(passes[0].repo, "acme/two");

    // And the rule is not clean for the project.
    assert!(!report.ledger.healthy_rule_ids().contains(&RULE.to_string()));
    assert_eq!(
        report.ledger.rule(RULE).unwrap().repos_not_run,
        vec!["acme/two".to_string()]
    );
}

/// A note about files that could not be copied into the private copy is keyed by its own id, so
/// a zero-finding rule of a tool is not marked "did not run" because of it.
#[test]
fn a_not_copied_note_does_not_mark_a_zero_finding_rule_as_not_run() {
    let mut report = two_repo_report();
    record_for_both(&mut report);
    report.coverage_notes = vec![crate::scan_mirror::not_copied_note(
        "acme/one",
        crate::scan_mirror::MIRROR_NOTE_TOOL,
        &["src/acme-a.js".to_string()],
    )
    .expect("note")];
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one", "acme/two"]), None);

    let one = report.ledger.rule_for_repo(RULE, "acme/one").unwrap();
    assert!(one.ran && one.skip_reason.is_none(), "{one:?}");
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    assert_eq!(report.ledger.healthy_rule_ids(), vec![RULE.to_string()]);
}

#[test]
fn findings_from_one_repo_are_no_evidence_the_tool_ran_on_the_other() {
    let mut report = two_repo_report();
    record_for_both(&mut report);
    report.findings = vec![preview_finding("acme/one")];
    // The tool was invoked for repo one only.
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one"]), None);

    let one = report.ledger.rule_for_repo(RULE, "acme/one").unwrap();
    assert!(one.ran);
    assert_eq!(one.findings_emitted, 1);
    let two = report.ledger.rule_for_repo(RULE, "acme/two").unwrap();
    assert!(!two.ran, "never invoked for acme/two: {two:?}");
    assert!(two
        .skip_reason
        .as_deref()
        .unwrap()
        .contains("never invoked for acme/two"));
    assert_eq!(
        report
            .failed_passes
            .iter()
            .filter(|f| f.repo == "acme/two")
            .count(),
        1
    );
}

#[test]
fn a_clean_run_on_every_repo_stays_verified_clean() {
    let mut report = two_repo_report();
    record_for_both(&mut report);
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one", "acme/two"]), None);
    assert_eq!(report.ledger.healthy_rule_ids(), vec![RULE.to_string()]);
    assert!(report.failed_passes.is_empty());
}

#[test]
fn a_finding_of_a_rule_nobody_selected_is_tracked_for_its_own_repo() {
    let mut report = two_repo_report();
    // Tracked for repo one only; repo two's finding for the same rule must still be recorded.
    report
        .ledger
        .record_rule("acme/one", RULE, RuleTier::ExternalTool, true, None, 3, 0);
    report.findings = vec![preview_finding("acme/two")];
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one", "acme/two"]), None);
    let two = report.ledger.rule_for_repo(RULE, "acme/two").unwrap();
    assert!(two.ran);
    assert_eq!(two.findings_emitted, 1);
}

#[test]
fn an_unresolvable_repo_stops_the_run_unless_a_partial_run_was_asked_for() {
    let unresolved = vec![
        ("acme/two".to_string(), "no local folder is set".to_string()),
        (
            "acme/three".to_string(),
            "/Users/auditor/three is not a local git clone".to_string(),
        ),
    ];
    let refusal = partial_run_refusal(&unresolved, 3, false).expect("refused");
    assert!(refusal.contains("2 of 3 repositories"), "{refusal}");
    assert!(refusal.contains("acme/two"), "{refusal}");
    assert!(refusal.contains("acme/three"), "{refusal}");
    assert!(refusal.contains("allow_partial"), "{refusal}");
    assert!(!refusal.contains('\u{2014}'), "no em dash: {refusal}");
    assert!(partial_run_refusal(&unresolved, 3, true).is_none());
    assert!(partial_run_refusal(&[], 3, false).is_none());
}

#[test]
fn a_repo_left_out_of_a_partial_run_is_recorded_as_not_inspected() {
    let mut report = crate::onboard::ScanReport::gated(&["acme/one".to_string()]);
    let selected = vec![crate::onboard::SelectedRule {
        id: "ARCH-X-1".to_string(),
        directive: "x".to_string(),
        repos: Vec::new(),
    }];
    record_unresolved_repos(
        &mut report,
        &[("acme/two".to_string(), "no local folder is set".to_string())],
        &selected,
        None,
    );
    assert_eq!(
        report.repos_not_inspected,
        vec![("acme/two".to_string(), "no local folder is set".to_string())]
    );
    assert!(report
        .failed_passes
        .iter()
        .any(|f| f.repo == "acme/two" && f.pass == crate::onboard::REPOSITORY_READ_PASS));
    let entry = report.ledger.rule_for_repo("ARCH-X-1", "acme/two").unwrap();
    assert!(!entry.ran);
    // Recording the same repo twice does not duplicate it.
    record_unresolved_repos(
        &mut report,
        &[("acme/two".to_string(), "again".to_string())],
        &selected,
        None,
    );
    assert_eq!(report.repos_not_inspected.len(), 1);
}

// ── a refusal renders as a refusal ──────────────────────────────────────────────────────

mod refusal_routes {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn post(uri: &str, body: &str) -> serde_json::Value {
        let state = AppState::new(std::sync::Arc::new(InMemoryStoryStore::new()));
        // The maintainer's own project: without one a scan is treated as a client engagement
        // and refused before any repo is looked at, which is a different refusal.
        let p = state
            .projects
            .create("Acme", vec!["me/api".to_string()])
            .unwrap();
        state.projects.set_client_engagement(&p.id, false, false);
        let app = router(state);
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// The desktop shows `blocked` as a refusal banner. A report with only a message on it, and
    /// no `blocked`, shows as a scan that ran and found nothing.
    fn assert_is_a_refusal(json: &serde_json::Value) {
        assert_eq!(json["blocked"], true, "{json:?}");
        assert_eq!(json["gated"], false, "{json:?}");
        let reason = json["ai_blocked_reason"].as_str().expect("a reason");
        assert!(reason.contains("1 of 1 repositories"), "{reason}");
        assert!(reason.contains("me/api"), "{reason}");
        assert_eq!(json["message"].as_str(), Some(reason), "{json:?}");
        assert_eq!(json["findings"].as_array().map(Vec::len), Some(0));
    }

    #[tokio::test]
    async fn a_scan_of_a_repo_with_no_local_folder_is_a_refusal() {
        let json = post("/api/onboard/scan", r#"{"repos":["me/api"]}"#).await;
        assert_is_a_refusal(&json);
    }

    /// The app's scan job (its only audit route since #829) fails at once with the same refusal,
    /// which the desktop shows as the job's failure; no report is made.
    #[tokio::test]
    async fn an_audit_job_of_a_repo_with_no_local_folder_is_a_refusal() {
        let state = AppState::new(std::sync::Arc::new(InMemoryStoryStore::new()));
        let p = state
            .projects
            .create("Acme", vec!["me/api".to_string()])
            .unwrap();
        state.projects.set_client_engagement(&p.id, false, false);
        let req: AuditReq = serde_json::from_str(r#"{"repos":["me/api"]}"#).unwrap();
        let id = crate::start_audit_job(&state, req, crate::AuditJobOptions::default()).await;
        let job = state.jobs.get(&id).expect("the job exists");
        assert_eq!(job.status, "failed", "{:?}", job.message);
        let reason = job.message.clone().expect("a reason");
        assert!(reason.contains("1 of 1 repositories"), "{reason}");
        assert!(reason.contains("me/api"), "{reason}");
        assert!(job.report.is_none(), "no report was made");
    }
}

// ── the manifest is corrected for a repo that was never read ────────────────────────────

#[test]
fn a_manifest_stamped_complete_is_corrected_when_a_repo_was_never_read() {
    let mut report = crate::onboard::ScanReport::gated(&["acme/one".to_string()]);
    report.gated = false;
    let mut manifest = crate::scan_cache::ManifestBuilder::new()
        .with_ai_covered(true)
        .finish();
    assert!(manifest.ai_covered && report.ai_review_complete());

    // Nothing unresolved: the stamp is left alone.
    record_unresolved_repos_before_storing(&mut report, &mut manifest, &[], &[], None);
    assert!(manifest.ai_covered);

    record_unresolved_repos_before_storing(
        &mut report,
        &mut manifest,
        &[("acme/two".to_string(), "no local folder is set".to_string())],
        &[],
        None,
    );
    assert!(!report.ai_review_complete());
    assert!(
        !manifest.ai_covered,
        "a baseline from a run that never read a repo is not a complete one"
    );
}

fn semgrep_note(repo: &str, tool_failed: bool) -> crate::onboard::CoverageNote {
    crate::onboard::CoverageNote {
        tool_failed,
        repo: Some(repo.to_string()),
        tool: "semgrep".to_string(),
        message: "Could not preview 2 rule(s) with semgrep: exited 2".to_string(),
    }
}

#[test]
fn a_tool_that_was_invoked_and_failed_is_a_failed_part_that_locks_the_export() {
    let mut report = two_repo_report();
    record_for_both(&mut report);
    // A second rule on the same tool and repo must not make a second failed part.
    report.ledger.record_rule(
        "acme/two",
        "SEC-NO-COMMAND-INJECTION-1",
        RuleTier::ExternalTool,
        true,
        None,
        3,
        0,
    );
    report.coverage_notes = vec![semgrep_note("acme/two", true)];
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one", "acme/two"]), None);

    let parts: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| f.pass == "commodity taint pass")
        .collect();
    assert_eq!(
        parts.len(),
        1,
        "one failed part per repo and pass: {parts:?}"
    );
    assert!(!parts[0].scope_note, "{:?}", parts[0]);
    assert_eq!(parts[0].class, crate::ai_audit::FailureClass::Io);
    assert_eq!(parts[0].repo, "acme/two");
    assert!(
        !report.incomplete_reasons().is_empty(),
        "a crashed tool makes the run incomplete"
    );
}

#[test]
fn a_tool_that_was_not_run_stays_a_disclosed_scope_note() {
    let mut report = two_repo_report();
    record_for_both(&mut report);
    report.coverage_notes = vec![semgrep_note("acme/two", false)];
    reconcile_external_tool_ledger(&mut report, &attempted_on(&["acme/one", "acme/two"]), None);

    let parts: Vec<_> = report
        .failed_passes
        .iter()
        .filter(|f| f.pass == "commodity taint pass")
        .collect();
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert!(parts[0].scope_note, "{:?}", parts[0]);
    assert!(
        report.incomplete_reasons().is_empty(),
        "a tool not run by policy or absence never locks: {:?}",
        report.incomplete_reasons()
    );
}
