//! An earlier inspection read again has the decisions it had: what the reviewer ruled before the
//! next inspection replaced it, not what they ruled since.
//!
//! Observed through the operator's triage log (`GET .../triage-log.csv?inspection=<id>`), which
//! needs no PDF: it prints each row's decision and reason from the same reviewed report an export
//! is built from.

use super::*;
use crate::decisions::DecisionCtx;
use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope};

fn req(key: &str, state: DecisionState, reason: &str) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Site,
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        decided_by: "reviewer".to_string(),
        needed_me: None,
        sample_verdict: None,
        seen_members: None,
        seen_decision: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    }
}

/// An inspection of `REPO` with a run of its own whose rules are the bundled library, recorded
/// the way a finished scan is (so it is the latest).
fn inspect_run(fx: &Fx, run: &str, started: &str, severities: &[&str]) {
    let mut report = report_at(REPO, "1111111111111111111111111111111111111111");
    report.provenance.started_at = started.to_string();
    report.provenance.finished_at = started.to_string();
    report.run_id = Some(run.to_string());
    report.findings = severities
        .iter()
        .enumerate()
        .map(|(i, s)| {
            // An AI pass row: the triage log counts those.
            let mut f = finding(i + 1, s);
            f.rule_id = "AI-TEST-DEFECT".to_string();
            f
        })
        .collect();
    fx.state.set_last_scan(fx.project_id.clone(), report);
    crate::export_rules::test_support::attach_bundled_rules(&fx.state, &fx.project_id);
}

fn decide(fx: &Fx, key: &str, state: DecisionState, reason: &str, at: &str) -> String {
    let ctx = DecisionCtx {
        run_id: "ignored",
        engine_version: "test",
        now: at,
    };
    let mut r = req(key, state, reason);
    r.decided_at = at.to_string();
    fx.state
        .decisions
        .record_site(&fx.project_id, &r, ctx)
        .expect("a decision")
        .id
}

async fn triage_log(fx: &Fx, inspection: &str) -> String {
    let uri = format!(
        "/api/projects/{}/{}?inspection={inspection}",
        fx.project_id,
        camerata_api_types::pkg_triage_log_file!()
    );
    let resp = crate::router(fx.state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert_eq!(status, StatusCode::OK, "{text}");
    text
}

/// The first inspection is decided, the second is recorded and the reviewer then changes their
/// mind on the same row: the first inspection still reads the ruling it had.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_keeps_the_decisions_it_had_when_the_next_one_replaced_it() {
    let fx = fixture();
    fx.state.projects.set_active(&fx.project_id);
    inspect_run(&fx, "run-1", "2026-12-01T10:00:00Z", &["high", "critical"]);
    let first = fx.state.inspections.latest(&fx.project_id).unwrap();
    let key = first.report.findings[0].site_key.clone();
    assert!(!key.is_empty());

    // Decided while the first inspection is the latest.
    let early = decide(
        &fx,
        &key,
        DecisionState::FalsePositive,
        "a test double, not shipped",
        "2026-12-01T12:00:00Z",
    );
    // The second inspection of the same code.
    inspect_run(&fx, "run-2", "2026-12-02T10:00:00Z", &["high", "critical"]);
    let second = fx.state.inspections.latest(&fx.project_id).unwrap();
    assert_ne!(first.id, second.id);
    let recorded = second.recorded_at.as_deref().expect("stamped when stored");
    assert!(chrono::DateTime::parse_from_rfc3339(recorded).is_ok());
    // The dates here are fixed, so the moment it was recorded is too.
    fx.state
        .inspections
        .set_recorded_at(&fx.project_id, &second.id, Some("2026-12-02T10:00:05Z"));
    // The reviewer changes their mind afterwards, on the latest.
    fx.state
        .decisions
        .revoke(&fx.project_id, &early, "2026-12-03T09:00:00Z")
        .expect("revoked");
    decide(
        &fx,
        &key,
        DecisionState::FalsePositive,
        "accepted risk, signed off in December",
        "2026-12-03T09:01:00Z",
    );

    let then = triage_log(&fx, &first.id).await;
    assert!(
        then.contains("a test double, not shipped"),
        "the earlier inspection keeps its ruling:\n{then}"
    );
    assert!(
        !then.contains("accepted risk, signed off in December"),
        "a ruling made after the next inspection replaced it is not the earlier one's:\n{then}"
    );
    let now = triage_log(&fx, &second.id).await;
    assert!(
        now.contains("accepted risk, signed off in December"),
        "the latest has today's ruling:\n{now}"
    );
    assert!(!now.contains("a test double, not shipped"), "{now}");
}

/// The second run finished, then the reviewer ruled on the first inspection (still the latest on
/// screen) and only then was the second run recorded: the ruling is the first inspection's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_ruling_made_after_the_next_run_finished_and_before_it_was_recorded_is_exported() {
    let fx = fixture();
    fx.state.projects.set_active(&fx.project_id);
    inspect_run(&fx, "run-1", "2026-12-01T10:00:00Z", &["high", "critical"]);
    let first = fx.state.inspections.latest(&fx.project_id).unwrap();
    let key = first.report.findings[0].site_key.clone();
    decide(
        &fx,
        &key,
        DecisionState::FalsePositive,
        "ruled while the first was the latest",
        "2026-12-02T11:00:00Z",
    );
    // Finished an hour before the ruling, recorded now.
    inspect_run(&fx, "run-2", "2026-12-02T10:00:00Z", &["high", "critical"]);

    let then = triage_log(&fx, &first.id).await;
    assert!(
        then.contains("ruled while the first was the latest"),
        "the earlier inspection lost a ruling it had:\n{then}"
    );
}

/// The next inspection was saved before its recorded moment was kept. With nothing changed since
/// it finished the earlier one is exact and is exported. With a ruling, or a revoke, after it
/// finished nobody knows which side it falls on: refused, never left out.
#[test]
fn a_next_inspection_without_its_recorded_moment_refuses_only_when_something_changed_since() {
    let fx = fixture();
    fx.state.projects.set_active(&fx.project_id);
    inspect_run(&fx, "run-1", "2026-12-01T10:00:00Z", &["high", "critical"]);
    let first = fx.state.inspections.latest(&fx.project_id).unwrap();
    let key = first.report.findings[0].site_key.clone();
    let made = "2026-12-01T12:00:00Z";
    let ruling = decide(&fx, &key, DecisionState::FalsePositive, "a double", made);
    inspect_run(&fx, "run-2", "2026-12-02T10:00:00Z", &["high", "critical"]);
    let second = fx.state.inspections.latest(&fx.project_id).unwrap();
    fx.state
        .inspections
        .set_recorded_at(&fx.project_id, &second.id, None);
    let as_of = || crate::earlier_export::AsOf::of_entry(&fx.state, &fx.project_id, &first.id);

    assert!(as_of().expect("nothing changed since").is_some());

    fx.state
        .decisions
        .revoke(&fx.project_id, &ruling, "2026-12-02T10:30:00Z")
        .expect("revoked");
    let why = as_of().expect_err("the revoke may be either inspection's");
    assert!(
        why.starts_with("This earlier inspection cannot be exported again")
            && why.contains("did not keep when it was recorded"),
        "{why}"
    );
}

/// An inspection that was stopped stands between the two with the end it had itself, which is later
/// than what was ruled since. When the earlier one was replaced is as unknown as before.
#[test]
fn a_stopped_inspection_does_not_hide_that_the_moment_was_not_kept() {
    let fx = fixture();
    fx.state.projects.set_active(&fx.project_id);
    inspect_run(&fx, "run-1", "2026-12-01T10:00:00Z", &["high", "critical"]);
    let first = fx.state.inspections.latest(&fx.project_id).unwrap();
    let key = first.report.findings[0].site_key.clone();
    inspect_run(&fx, "run-2", "2026-12-02T10:00:00Z", &["high", "critical"]);
    let second = fx.state.inspections.latest(&fx.project_id).unwrap();
    let forget = |id: &str| {
        let inspections = &fx.state.inspections;
        inspections.set_recorded_at(&fx.project_id, id, None);
    };
    forget(&second.id);
    let as_of = || crate::earlier_export::AsOf::of_entry(&fx.state, &fx.project_id, &first.id);
    let mut stopped = report_at(REPO, "1111111111111111111111111111111111111111");
    stopped.provenance.started_at = "2026-12-20T10:00:00Z".to_string();
    stopped.provenance.finished_at = "2026-12-20T11:00:00Z".to_string();
    stopped.ai_error = Some("the inspection was stopped".to_string());
    fx.state.set_stopped_scan(
        &fx.project_id,
        stopped,
        crate::inspections::InspectionKind::Full,
    );
    let ids = fx.state.inspections.list(&fx.project_id);
    assert_eq!((ids.len(), &ids[0].id), (3, &second.id));
    assert!(ids[1].recorded_at.is_none());

    assert!(as_of().expect("nothing changed since").is_some());

    // Ruled on the second one, days before the third was started and stopped.
    let made = "2026-12-03T09:00:00Z";
    decide(&fx, &key, DecisionState::FalsePositive, "a double", made);
    let why = as_of().expect_err("the ruling may be either inspection's");
    assert!(why.contains("did not keep when it was recorded"), "{why}");

    // A later one that knows its moment changes nothing about that.
    inspect_run(&fx, "run-4", "2026-12-21T10:00:00Z", &["high"]);
    let why = as_of().expect_err("still not known");
    assert!(why.contains("did not keep when it was recorded"), "{why}");
}

/// A record whose stamp does not parse, written between the cutoff's check and the export's
/// read, refuses the export instead of vanishing into an empty overlay.
#[test]
fn a_bad_stamp_written_after_the_cutoff_was_checked_refuses_the_export() {
    for which in ["decision", "edit", "added finding"] {
        let fx = fixture();
        fx.state.projects.set_active(&fx.project_id);
        inspect_run(&fx, "run-1", "2026-12-01T10:00:00Z", &["high", "critical"]);
        let first = fx.state.inspections.latest(&fx.project_id).unwrap();
        inspect_run(&fx, "run-2", "2026-12-02T10:00:00Z", &["high", "critical"]);
        let as_of = crate::earlier_export::AsOf::of_entry(&fx.state, &fx.project_id, &first.id)
            .expect("valid stamps")
            .expect("an earlier inspection");
        let key = first.report.findings[0].site_key.clone();
        match which {
            "decision" => {
                let r = req(&key, DecisionState::FalsePositive, "concurrent");
                let ctx = DecisionCtx {
                    run_id: "run-2",
                    engine_version: "test",
                    now: "not-a-date",
                };
                fx.state
                    .decisions
                    .record_site(&fx.project_id, &r, ctx)
                    .expect("a decision");
            }
            "edit" => {
                let draft = crate::edits::EditDraft {
                    key: key.clone(),
                    field: crate::edits::EditField::Summary,
                    old: "a".to_string(),
                    new: "b".to_string(),
                    reason: "concurrent".to_string(),
                    by: "reviewer".to_string(),
                    run_id: "run-2".to_string(),
                    fingerprint: String::new(),
                };
                fx.state
                    .edits
                    .record_edit(
                        &fx.project_id,
                        draft,
                        crate::edits::EditCtx {
                            run_id: "run-2",
                            now: "not-a-date",
                        },
                    )
                    .expect("an edit");
            }
            _ => {
                let mut f = finding(1, "high");
                f.detail = "the detail".to_string();
                f.kind = Some(camerata_api_types::audit::FindingKind::Defect);
                let added = crate::edits::AddedFinding {
                    finding: f,
                    reason: "concurrent".to_string(),
                    by: "reviewer".to_string(),
                    at: "not-a-date".to_string(),
                    run_id: "run-2".to_string(),
                };
                fx.state
                    .edits
                    .add_finding(&fx.project_id, added)
                    .expect("an added finding");
            }
        }
        let sealed = first.report.clone().seal();
        let message = crate::reviewed_for_export_of(
            &fx.state,
            &fx.project_id,
            &sealed,
            &std::collections::HashMap::new(),
            Some("run-1"),
            Some(&as_of),
        )
        .expect_err("an unreadable stamp refuses the export");
        assert!(
            message.contains("\"not-a-date\""),
            "{which}: the refusal names the stamp: {message}"
        );
        if which == "decision" {
            let message = crate::decisions_of(&fx.state, &fx.project_id, Some(&as_of))
                .expect_err("the restored keys refuse too");
            assert!(message.contains("\"not-a-date\""), "{message}");
        }
    }
}

/// Whether an export of `inspection` on the route `of` is refused for the `changes` the app still
/// holds. Nothing else holds it here: past the gate it asks for Typst, which is not there.
async fn is_held_by(fx: &Fx, of: &str, inspection: &str, changes: serde_json::Value) -> bool {
    let body = serde_json::json!({
        "dispositions": {}, "options": { "unsynced_changes": changes },
    });
    let request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/projects/{}/{of}?inspection={inspection}",
            fx.project_id
        ))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let nowhere = std::path::PathBuf::from("/nonexistent/typst");
    let answer = crate::report_export::TYPST_PROGRAM
        .scope(nowhere, crate::router(fx.state.clone()).oneshot(request))
        .await
        .unwrap();
    let status = answer.status();
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let is_held = text.contains("has not reached the decision store");
    let expected = match is_held {
        true => StatusCode::UNPROCESSABLE_ENTITY,
        false => StatusCode::INTERNAL_SERVER_ERROR,
    };
    assert_eq!(status, expected, "{text}");
    is_held
}

/// A decision was made before the next inspection replaced this one, and its request has not
/// arrived yet (review of 663300d3, Later 1). The earlier inspection would go out without it, so
/// its export waits for it, and for nothing that was decided since.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_waits_only_for_what_was_decided_before_the_next_one() {
    let fx = fixture();
    fx.state.projects.set_active(&fx.project_id);
    inspect_run(&fx, "run-1", "2026-12-01T10:00:00Z", &["high", "critical"]);
    let first = fx.state.inspections.latest(&fx.project_id).unwrap();
    let key = first.report.findings[0].site_key.clone();
    inspect_run(&fx, "run-2", "2026-12-02T10:00:00Z", &["high", "critical"]);
    let second = fx.state.inspections.latest(&fx.project_id).unwrap();
    fx.state
        .inspections
        .set_recorded_at(&fx.project_id, &second.id, Some("2026-12-02T10:00:05Z"));
    let decision =
        |at: &str| serde_json::json!([{ "key": key, "change": "decision", "decided_at": at }]);
    let cases = [
        ("before", decision("2026-12-02T10:00:04Z"), true),
        ("at the moment", decision("2026-12-02T10:00:05Z"), true),
        ("since", decision("2026-12-02T10:00:06Z"), false),
        (
            "nobody knows when",
            serde_json::json!([{ "key": key, "change": "decision" }]),
            true,
        ),
        ("no date", decision("yesterday"), true),
        (
            "an undo",
            serde_json::json!([{ "key": key, "change": "undo" }]),
            false,
        ),
    ];
    for of in ["product-export", "audit-report"] {
        for (when, changes, holds) in &cases {
            let earlier = is_held_by(&fx, of, &first.id, changes.clone()).await;
            assert_eq!(earlier, *holds, "{of}, earlier: {when}");
            let latest = is_held_by(&fx, of, &second.id, changes.clone()).await;
            assert!(latest, "{of}, the latest waits for everything: {when}");
        }
    }
}
