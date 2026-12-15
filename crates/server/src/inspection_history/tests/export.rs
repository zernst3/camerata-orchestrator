//! The export of an earlier inspection: built from its own report and its frozen rules, and
//! recorded on the inspection it came from.

use super::*;

fn export_uri(fx: &Fx, route: &str, inspection: &str) -> String {
    format!(
        "/api/projects/{}/{route}?inspection={inspection}",
        fx.project_id
    )
}

fn two_inspections(fx: &Fx) -> (String, String) {
    fx.state.projects.set_active(&fx.project_id);
    for (run, started) in [
        ("run-1", "2026-12-01T10:00:00Z"),
        ("run-2", "2026-12-02T10:00:00Z"),
    ] {
        let mut report = report_at(REPO, "1111111111111111111111111111111111111111");
        report.provenance.started_at = started.to_string();
        report.provenance.finished_at = started.to_string();
        report.run_id = Some(run.to_string());
        report.findings = vec![finding(1, "high")];
        fx.state.set_last_scan(fx.project_id.clone(), report);
        crate::export_rules::test_support::attach_bundled_rules(&fx.state, &fx.project_id);
    }
    let all = fx.state.inspections.list(&fx.project_id);
    (all[1].id.clone(), all[0].id.clone())
}

/// The package of an earlier inspection is not refused as read only: it is the inspection's own
/// package, built again. (With no PDF compiler on the machine the build stops at the PDF, which
/// is a 500 naming it; what must not happen is the read only refusal.)
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_package_of_an_earlier_inspection_is_not_refused_as_read_only() {
    let fx = fixture();
    let (earlier, _latest) = two_inspections(&fx);
    let (status, body) = call(
        &fx.state,
        "POST",
        &export_uri(&fx, "product-export", &earlier),
        serde_json::json!({}),
    )
    .await;
    assert_ne!(status, StatusCode::CONFLICT, "refused as read only: {body}");
    assert_ne!(body["code"], "read_only", "{body}");
}

/// The same for the PDF alone: the report of an earlier inspection is rebuilt, no longer refused
/// as "built from the latest inspection only".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_report_of_an_earlier_inspection_is_rebuilt_not_refused() {
    let fx = fixture();
    let (earlier, _latest) = two_inspections(&fx);
    let (status, body) = call(
        &fx.state,
        "POST",
        &export_uri(&fx, "audit-report", &earlier),
        serde_json::json!({}),
    )
    .await;
    assert_ne!(status, StatusCode::CONFLICT, "refused: {body}");
    assert_ne!(body["code"], "not_rebuilt", "{body}");
}

/// A decision, an edit or any other write on an earlier inspection stays refused: only the
/// export is lifted.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_decision_on_an_earlier_inspection_is_still_refused() {
    let fx = fixture();
    let (earlier, _latest) = two_inspections(&fx);
    let key = fx
        .state
        .inspections
        .get(&fx.project_id, &earlier)
        .unwrap()
        .report
        .findings[0]
        .site_key
        .clone();
    let (status, body) = call(
        &fx.state,
        "POST",
        &format!(
            "/api/projects/{}/decisions?inspection={earlier}",
            fx.project_id
        ),
        serde_json::json!({ "scope": "site", "key": key, "state": "confirmed" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "read_only");
}

/// The rules an earlier inspection is exported with are the ones it ran with, not the ones a
/// later inspection ran with and not today's library (#560, #1180).
#[test]
fn an_earlier_inspection_is_exported_with_its_own_frozen_rules() {
    let fx = fixture();
    fx.state.projects.set_active(&fx.project_id);
    let full = crate::export_rules::test_support::bundled_rules();
    // The later inspection ran with a library that no longer has its first rule.
    let mut smaller = camerata_rules::RuleSet::default();
    for rule in full.iter().skip(1) {
        smaller.push(rule.clone());
    }
    let dropped = full.iter().next().expect("a rule").id.0.clone();
    assert!(smaller.get_by_id(&dropped).is_none());
    for (run, started, rules) in [
        ("run-1", "2026-12-01T10:00:00Z", full),
        ("run-2", "2026-12-02T10:00:00Z", &smaller),
    ] {
        let mut report = report_at(REPO, "1111111111111111111111111111111111111111");
        report.provenance.started_at = started.to_string();
        report.provenance.finished_at = started.to_string();
        report.run_id = Some(run.to_string());
        fx.state.set_last_scan(fx.project_id.clone(), report);
        crate::export_rules::test_support::attach_rules(&fx.state, &fx.project_id, rules);
    }
    let earlier = crate::export_rules::rules_for_run(&fx.state, &fx.project_id, Some("run-1"))
        .expect("the earlier inspection's rules");
    assert_eq!(earlier.len(), full.len(), "all of its own rules");
    assert!(earlier.get_by_id(&dropped).is_some());
    let later = crate::export_rules::rules_for_run(&fx.state, &fx.project_id, Some("run-2"))
        .expect("the later inspection's rules");
    assert!(later.get_by_id(&dropped).is_none());
}
