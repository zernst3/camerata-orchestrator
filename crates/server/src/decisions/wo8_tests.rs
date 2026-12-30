//! WO8: the decision follow-ups. A restored thrown-out finding is a decision, not a text change;
//! one hold list; the store alone once it has records; the client's acknowledgement.

use std::collections::HashMap;
use std::sync::Arc;

use axum::http::StatusCode;
use camerata_worktracker::InMemoryStoryStore;

use super::tests::{call, call_unfilled};
use super::*;
use crate::engine_discard::{self, RestoredKeys};
use crate::inspections::{InspectionEntry, InspectionKind, PackageRecord};
use crate::onboard::{Finding, ScanReport};
use crate::release_gate::evidence::ReviewerDecisions;
use crate::{router, AppState};

// ── fixtures ──────────────────────────────────────────────────────────────────────────────

const NOW: &str = "2026-11-04T09:00:00Z";

fn ctx(run_id: &str) -> DecisionCtx<'_> {
    DecisionCtx {
        run_id,
        engine_version: "0.0.0-test",
        now: NOW,
    }
}

fn row(rule_id: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "medium".to_string(),
        snippet: snippet.to_string(),
        detail: format!("Title for {rule_id} \u{2014} The handler trusts the caller here."),
        ..Finding::default()
    }
}

/// A model-invented row whose own text says to discard it: the seal's safety net throws it out.
fn discard_shaped_row() -> Finding {
    Finding {
        rule_id: "AI-NOTE".to_string(),
        detail: "A title \u{2014} Discard this finding.".to_string(),
        ..row("AI-NOTE", "src/note.rs", 4, "db.query(q)")
    }
}

fn report_of(rows: Vec<Finding>) -> ScanReport {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = rows;
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    report
}

fn req(key: &str, state: DecisionState, reason: &str) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Site,
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        decided_by: "zach".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    }
}

fn node_req(node_id: &str, state: DecisionState, reason: &str) -> NewDecisionReq {
    NewDecisionReq {
        scope: Scope::Node(node_id.to_string()),
        ..req("", state, reason)
    }
}

fn app_with_project() -> (AppState, axum::Router, String) {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let app = router(state.clone());
    (state, app, project.id)
}

fn to_json<T: serde::Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap()
}

// ── A12 item 2: a restore is a decision ───────────────────────────────────────────────────

#[test]
fn a_restored_row_is_never_thrown_out_again_on_seal_or_rerun() {
    let kept = row("SEC-1", "src/a.rs", 10, "let a = secret_a();");
    let report = report_of(vec![kept, discard_shaped_row()]);

    // Without a restore the seal's safety net throws the row out, and keeps it apart.
    let sealed = report.clone().seal();
    assert_eq!(sealed.discarded.len(), 1, "the baseline throws it out");
    let key = sealed.discarded[0].site_key.clone();
    assert!(!key.is_empty());

    // The reviewer puts it back: one decision in the store.
    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &req(
                &key,
                DecisionState::EngineRestored,
                "a real problem: it names the query",
            ),
            ctx("insp-1"),
        )
        .unwrap();
    let restored = restored_keys_of(&store.active("p"));
    assert!(!restored.is_empty());

    // The stored report is sealed again (an export, a reload): the row stays among the kept
    // rows. And again: the seal does not undo it a second time.
    let once = sealed.into_inner().seal_with_restored(&restored);
    assert!(once.discarded.is_empty(), "{:?}", once.discarded);
    assert!(once.findings.iter().any(|f| f.site_key == key));
    let twice = once.into_inner().seal_with_restored(&restored);
    assert!(twice.discarded.is_empty(), "{:?}", twice.discarded);
    assert!(twice.findings.iter().any(|f| f.site_key == key));
    assert!(twice.discarded_reconciles(), "the ledger still reconciles");
    let back = twice.findings.iter().find(|f| f.site_key == key).unwrap();
    assert!(!engine_discard::is_discarded(back));
    assert!(back
        .captures
        .contains_key(engine_discard::ENGINE_RESTORED_CAPTURE));

    // A rerun: a fresh report whose row carries no mark yet. The safety net skips it.
    let rerun = report.seal_with_restored(&restored);
    assert!(rerun.discarded.is_empty(), "{:?}", rerun.discarded);
    assert!(rerun.findings.iter().any(|f| f.site_key == key));
}

#[test]
fn every_throw_out_step_skips_a_restored_row() {
    let mut rows = vec![discard_shaped_row()];
    let key = crate::report_export::finding_key(&rows[0]);
    let restored = RestoredKeys::from_keys([key.as_str()]);
    let thrown = crate::junk_finding::take_thrown_out(&mut rows, &restored);
    assert!(thrown.is_empty(), "the seal's safety net skips it");
    assert_eq!(rows.len(), 1);

    // The ordinal is not part of the match: a throw-out step can run before the final keys.
    let ordinal_other = format!("{}9", key.trim_end_matches('0'));
    assert!(RestoredKeys::from_keys([ordinal_other.as_str()]).covers(&rows[0]));
}

#[test]
fn a_restored_row_is_held_until_decided() {
    let kept = row("SEC-1", "src/a.rs", 10, "let a = secret_a();");
    let key = crate::report_export::finding_key(&kept);
    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &req(&key, DecisionState::EngineRestored, "the engine was wrong"),
            ctx("insp-1"),
        )
        .unwrap();

    // Held from every batch decision, and decided by nobody yet.
    let held = held_keys(std::slice::from_ref(&kept), &store.active("p"), &none());
    assert!(held.contains(&key), "{held:?}");
    assert!(
        !StoreDecisions::for_project(&store, "p").has_decision(&kept),
        "a restore decides nothing"
    );

    // The reviewer's ruling releases the hold and counts as the decision.
    store
        .record_site("p", &req(&key, DecisionState::Confirmed, ""), ctx("insp-1"))
        .unwrap();
    let held = held_keys(std::slice::from_ref(&kept), &store.active("p"), &none());
    assert!(!held.contains(&key), "{held:?}");
    assert!(StoreDecisions::for_project(&store, "p").has_decision(&kept));
}

#[test]
fn a_restore_needs_a_reason() {
    let store = DecisionStore::new();
    let refused = store.record_site(
        "p",
        &req("k1", DecisionState::EngineRestored, "  "),
        ctx("insp-1"),
    );
    assert!(
        matches!(refused, Err(DecisionStoreError::ReasonRequired(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_no_on_a_thrown_out_finding_restores_and_holds_it() {
    let (state, app, pid) = app_with_project();
    let mut report = report_of(vec![row("SEC-1", "src/a.rs", 10, "let a = secret_a();")]);
    report.discarded = vec![discard_shaped_row()];
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(&pid, report, InspectionKind::Full),
        ))
        .unwrap();
    let thrown_key = entry.report.discarded[0].site_key.clone();
    let uri = format!("/api/projects/{pid}/decisions");

    // A restore needs a reason (who and why), and a row the engine actually threw out.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req(
            &thrown_key,
            DecisionState::EngineRestored,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "reason_required");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req(
            "not\u{0}a\u{0}thrown\u{0}row",
            DecisionState::EngineRestored,
            "no such row",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "not_thrown_out");

    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req(
            &thrown_key,
            DecisionState::EngineRestored,
            "a real problem: the query is built from input",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The row is back among the reviewed rows, no longer marked thrown out, and held.
    let records = state.decisions.list(&pid);
    let sealed = entry
        .report
        .clone()
        .seal_with_restored(&restored_keys_of(&state.decisions.active(&pid)));
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    let row = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.site_key == thrown_key)
        .expect("the restored row is among the reviewed rows");
    assert!(!engine_discard::is_discarded(row));
    assert!(reviewed.report().discarded.is_empty());
    let held = held_keys(
        &reviewed.report().findings,
        &state.decisions.active(&pid),
        &none(),
    );
    assert!(held.contains(&thrown_key));

    // The release gate refuses it until it is decided.
    let problems = crate::release_gate::held::restored_without_decision(
        &reviewed.report().findings,
        &reviewed,
    );
    assert_eq!(problems.len(), 1, "{problems:?}");

    // Zach's ruling releases it.
    state
        .decisions
        .record_site(
            &pid,
            &req(&thrown_key, DecisionState::Confirmed, ""),
            ctx(&entry.id),
        )
        .unwrap();
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &state.decisions.list(&pid), &[], &[]);
    assert!(crate::release_gate::held::restored_without_decision(
        &reviewed.report().findings,
        &reviewed
    )
    .is_empty());
}

// ── one hold list ─────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn hold_set_is_the_only_hold_list() {
    // One rule node with a plain row and a row for each reason a row is held.
    let plain = row("SEC-1", "src/plain.rs", 1, "let p = plain();");
    let mut unverified = row("SEC-1", "src/unverified.rs", 2, "let u = unverified();");
    unverified.captures.insert(
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found near the cited line".to_string(),
    );
    let mut junk = row("SEC-1", "src/junk.rs", 3, "let j = junk();");
    // Real junk text (a refusal): the seal marks it, and the hold function reads the sealed report.
    junk.detail = "A title \u{2014} I cannot say.".to_string();
    let merged = row("SEC-1", "src/merged.rs", 4, "let m = merged();");
    let restored = row("SEC-1", "src/restored.rs", 5, "let r = restored();");

    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(vec![
                    plain.clone(),
                    unverified.clone(),
                    junk.clone(),
                    merged.clone(),
                    restored.clone(),
                ]),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let key_of = |path: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    let (plain_k, unverified_k, junk_k, merged_k, restored_k) = (
        key_of("src/plain.rs"),
        key_of("src/unverified.rs"),
        key_of("src/junk.rs"),
        key_of("src/merged.rs"),
        key_of("src/restored.rs"),
    );
    state
        .decisions
        .record_site(
            &pid,
            &req(
                &merged_k,
                DecisionState::MergedInto(plain_k.clone()),
                "same cause",
            ),
            ctx(&entry.id),
        )
        .unwrap();
    state
        .decisions
        .record_site(
            &pid,
            &req(
                &restored_k,
                DecisionState::EngineRestored,
                "the engine was wrong",
            ),
            ctx(&entry.id),
        )
        .unwrap();

    // Each reason is in the hold list, from one function.
    // The one hold function reads the sealed report the gate reads.
    let (_, reviewed) = crate::edits::routes::review_of(&state, &pid, &entry);
    let held = crate::release_gate::holds::hold_set(&reviewed).kept_out_of_a_batch;
    for (reason, key) in [
        ("evidence unverified", &unverified_k),
        ("junk", &junk_k),
        ("merged", &merged_k),
        ("restored and undecided", &restored_k),
    ] {
        assert!(held.contains(key), "{reason} is not held: {held:?}");
    }
    assert!(!held.contains(&plain_k));

    // A node decision leaves every held row out, by the route.
    let node = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == crate::review_tree::NodeLevel::Rule)
        .unwrap()
        .id
        .clone();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::Confirmed,
            "the pattern is real",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.inherited_count, 1, "only the plain row is covered");
    let mut left_out = done.decision.except;
    left_out.sort();
    let mut want = vec![unverified_k, junk_k, merged_k, restored_k];
    want.sort();
    assert_eq!(left_out, want);

    // And by the store's own `except` path.
    let store = DecisionStore::new();
    let members: Vec<String> = entry
        .report
        .findings
        .iter()
        .map(|f| f.site_key.clone())
        .collect();
    let mut with_held = node_req(&node, DecisionState::Confirmed, "r");
    with_held.except = held.iter().cloned().collect();
    let (record, written) = store
        .record_node("q", &node, &members, &with_held, ctx("insp-1"))
        .unwrap();
    assert_eq!(written, 1);
    assert_eq!(record.applies_to, vec![plain_k]);

    // The route and the apply step have no hold list of their own: neither names a hold capture.
    for (file, text) in [
        ("routes.rs", include_str!("routes.rs")),
        ("apply.rs", include_str!("apply.rs")),
    ] {
        for capture in [
            "EVIDENCE_UNVERIFIED_CAPTURE",
            "JUNK_CONTENT_CAPTURE",
            "ENGINE_RESTORED_CAPTURE",
        ] {
            assert!(
                !text.contains(capture),
                "{file} reads {capture}; every hold reason lives in held_keys"
            );
        }
    }
}

// ── the store alone ───────────────────────────────────────────────────────────────────────

fn wire(state: &str, reason: &str, bucket: &str) -> crate::report_export::DispositionWire {
    crate::report_export::DispositionWire {
        state: state.to_string(),
        reason: reason.to_string(),
        bucket: bucket.to_string(),
        confirmed_by_client: false,
    }
}

#[test]
fn decisions_come_from_the_store_only_once_it_has_records() {
    let store = DecisionStore::new();
    let mut from_request = HashMap::new();
    from_request.insert("k1".to_string(), wire("Ignored", "from the draft", "Later"));
    from_request.insert("k9".to_string(), wire("Confirmed", "", "Later"));

    // An empty store: the request's dispositions are used as they are (one more release).
    let e = effective_dispositions(&store, "p", &from_request);
    assert!(!e.from_store);
    assert_eq!(e.map, from_request);

    store
        .record_site(
            "p",
            &req("k1", DecisionState::TechDebtNow, "pull it in"),
            ctx("insp-1"),
        )
        .unwrap();

    // Once the store holds a record, the request contributes nothing: not even for a key the
    // store has no record for.
    let e = effective_dispositions(&store, "p", &from_request);
    assert!(e.from_store);
    assert_eq!(e.map.len(), 1, "{:?}", e.map);
    assert_eq!(e.map["k1"], wire("TechDebt", "pull it in", "Now"));
    assert!(!e.map.contains_key("k9"), "the request's k9 is not used");

    // A key the store revoked is undecided: the request's entry for it is NOT used.
    let k1 = store.list("p").into_iter().find(|d| d.key == "k1").unwrap();
    store.revoke("p", &k1.id, NOW).unwrap();
    store
        .record_site(
            "p",
            &req("k2", DecisionState::FalsePositive, "generated"),
            ctx("i"),
        )
        .unwrap();
    let e = effective_dispositions(&store, "p", &from_request);
    assert!(!e.map.contains_key("k1"), "{:?}", e.map);
    assert!(!e.map.contains_key("k9"));
    assert_eq!(e.map["k2"].state, "FalsePositive");
}

// ── the client's acknowledgement ──────────────────────────────────────────────────────────

fn ack(by: &str, note: &str) -> ClientAck {
    ClientAck {
        by: by.to_string(),
        at: NOW.to_string(),
        note: note.to_string(),
    }
}

#[test]
fn the_store_acknowledges_only_an_ignored_decision_and_a_group_with_its_records() {
    let store = DecisionStore::new();
    let ignored = store
        .record_site(
            "p",
            &req("k1", DecisionState::Ignored, "defense in depth"),
            ctx("i"),
        )
        .unwrap();
    let confirmed = store
        .record_site("p", &req("k2", DecisionState::Confirmed, ""), ctx("i"))
        .unwrap();

    assert!(matches!(
        store.ack_client("p", &confirmed.id, ack("cto@acme.test", "ok")),
        Err(DecisionStoreError::AckNeedsIgnored(_))
    ));
    assert!(matches!(
        store.ack_client("p", &ignored.id, ack("  ", "ok")),
        Err(DecisionStoreError::AckNeedsWho)
    ));
    let (acked, also) = store
        .ack_client(
            "p",
            &ignored.id,
            ack("cto@acme.test", "accepted on the call"),
        )
        .expect("an Ignored decision can be acknowledged");
    assert_eq!(also, 0);
    let ack_record = acked.confirmed_by_client.expect("stamped");
    assert_eq!(ack_record.by, "cto@acme.test");
    assert!(matches!(
        store.ack_client("p", &ignored.id, ack("cto@acme.test", "again")),
        Err(DecisionStoreError::AlreadyAcknowledged(_))
    ));

    // A group decision is acknowledged with every per-site record it wrote.
    let (node, written) = store
        .record_node(
            "p",
            "rule:SEC-1",
            &["a".to_string(), "b".to_string()],
            &node_req("rule:SEC-1", DecisionState::Ignored, "test fixtures"),
            ctx("i"),
        )
        .unwrap();
    let (_, also) = store
        .ack_client("p", &node.id, ack("cto@acme.test", ""))
        .unwrap();
    assert_eq!(also, written);
    assert!(store
        .active("p")
        .iter()
        .filter(|d| d.inherited_from.as_deref() == Some(node.id.as_str()))
        .all(|d| d.confirmed_by_client.is_some()));
}

#[tokio::test]
async fn confirmed_by_client_is_false_until_the_client_ack_route_is_called() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(vec![row("SEC-1", "src/a.rs", 10, "let a = secret_a();")]),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let key = entry.report.findings[0].site_key.clone();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req(
            &key,
            DecisionState::Ignored,
            "defense in depth only",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let decided: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert!(decided.decision.confirmed_by_client.is_none());

    let label_of = |records: &[Decision]| -> String {
        let sealed = entry.report.clone().seal();
        let reviewed = crate::report_export::apply_overlay(&sealed, records, &[], &[]);
        let json = crate::report_export::build_report_json(
            &reviewed,
            None,
            &crate::report_export::ReportOptions::default(),
        );
        serde_json::to_string(&json).unwrap()
    };
    let before = label_of(&state.decisions.list(&pid));
    assert!(before.contains("Needs client confirmation"), "{before}");
    assert!(!before.contains("Accepted risk"), "{before}");

    let uri = format!(
        "/api/projects/{pid}/decisions/{}/client-ack",
        decided.decision.id
    );
    let body = to_json(&camerata_api_types::edits::ClientAckReq {
        by: "cto@acme.test".to_string(),
        note: "accepted on the call".to_string(),
    });

    // Not before delivery: nothing has been handed to the client yet.
    let (status, refused) = call(&app, "POST", &uri, Some(body.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "not_delivered");
    assert!(state.decisions.list(&pid)[0].confirmed_by_client.is_none());

    state
        .inspections
        .set_package(
            &pid,
            PackageRecord {
                generated_at: NOW.to_string(),
                zip_sha256: "00".to_string(),
                manifest_json: serde_json::Value::Null,
            },
        )
        .unwrap();
    let (status, done) = call(&app, "POST", &uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let recorded: camerata_api_types::edits::ClientAckRecorded =
        serde_json::from_value(done).unwrap();
    assert_eq!(
        recorded
            .decision
            .confirmed_by_client
            .as_ref()
            .map(|a| a.by.as_str()),
        Some("cto@acme.test")
    );

    let after = label_of(&state.decisions.list(&pid));
    assert!(
        after.contains("Accepted risk: defense in depth only"),
        "{after}"
    );
    // The bare words are the heading the package's texts are printed under.
    assert!(!after.contains("Needs client confirmation ("), "{after}");
}

/// No Engine Check evidence: the hold list of these tests is the decisions' and the rows' alone.
fn none() -> crate::engine_check::EngineCheckEvidence {
    crate::engine_check::EngineCheckEvidence::NotRecorded
}

// ── Needed me (WO11a) ──────────────────────────────────────────────────────────────────────

#[test]
fn needed_me_changes_the_flag_in_place_and_keeps_the_ruling_and_the_clients_ack() {
    let store = DecisionStore::new();
    let ignored = store
        .record_site(
            "p",
            &req("k1", DecisionState::Ignored, "defense in depth"),
            ctx("i"),
        )
        .unwrap();
    store
        .ack_client("p", &ignored.id, ack("cto@acme.test", "accepted"))
        .unwrap();
    assert_eq!(store.active("p")[0].needed_me, None);

    let marked = store.set_needed_me("p", &ignored.id, true).unwrap();
    assert_eq!(marked.needed_me, Some(true));
    assert_eq!(store.list("p").len(), 1, "no second record is written");
    let kept = &store.active("p")[0];
    assert_eq!(kept.needed_me, Some(true));
    assert_eq!(kept.state, DecisionState::Ignored);
    assert_eq!(kept.reason, "defense in depth");
    assert_eq!(kept.decided_at, ignored.decided_at);
    assert!(
        kept.confirmed_by_client.is_some(),
        "the client's acknowledgement stays"
    );
    assert_eq!(
        store
            .set_needed_me("p", &ignored.id, false)
            .unwrap()
            .needed_me,
        Some(false)
    );

    // A group decision has no such flag; an unknown or revoked record is refused.
    let (node, _) = store
        .record_node(
            "p",
            "rule:SEC-1",
            &["a".to_string()],
            &node_req("rule:SEC-1", DecisionState::Confirmed, "same pattern"),
            ctx("i"),
        )
        .unwrap();
    assert!(matches!(
        store.set_needed_me("p", &node.id, true),
        Err(DecisionStoreError::NeededMeNeedsSite(_))
    ));
    assert!(matches!(
        store.set_needed_me("p", "dec-missing", true),
        Err(DecisionStoreError::NotFound(_))
    ));
    store.revoke("p", &ignored.id, NOW).unwrap();
    assert!(matches!(
        store.set_needed_me("p", &ignored.id, true),
        Err(DecisionStoreError::AlreadyRevoked(_))
    ));
}

#[tokio::test]
async fn the_needed_me_route_answers_the_updated_record_and_refuses_what_it_cannot_change() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(vec![row("SEC-1", "src/a.rs", 10, "let a = secret_a();")]),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let key = entry.report.findings[0].site_key.clone();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req(
            &key,
            DecisionState::Confirmed,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let decided: DecisionRecorded = serde_json::from_value(body).unwrap();
    let uri = format!(
        "/api/projects/{pid}/decisions/{}/needed-me",
        decided.decision.id
    );

    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(serde_json::json!({"needed_me": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let updated: Decision = serde_json::from_value(body).unwrap();
    assert_eq!(updated.id, decided.decision.id);
    assert_eq!(updated.needed_me, Some(true));
    assert_eq!(state.decisions.list(&pid)[0].needed_me, Some(true));

    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions/dec-missing/needed-me"),
        Some(serde_json::json!({"needed_me": true})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "not_found");
    let (status, _) = call(
        &app,
        "POST",
        &uri,
        Some(serde_json::json!({"needed_me": "yes"})),
    )
    .await;
    assert!(
        status.is_client_error(),
        "a body that is not a flag is refused"
    );
}

// ── a problem split out of a ruled-out one ────────────────────────────────────────────────

#[test]
fn a_split_out_problem_is_held_and_a_group_decision_leaves_it_undecided() {
    let mut host = row("SEC-1", "src/a.rs", 10, "let a = x();");
    host.also_locations = vec![crate::onboard::MergedLocation::site(
        "acme/app",
        "src/b.rs",
        3,
        "SEC-2",
        "let b = y();",
        false,
    )];
    let plain = row("SEC-2", "src/c.rs", 5, "let c = z();");
    let sealed = report_of(vec![host, plain]).seal();
    let host_key = sealed
        .findings
        .iter()
        .find(|f| f.rule_id == "SEC-1")
        .unwrap()
        .site_key
        .clone();
    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &req(&host_key, DecisionState::FalsePositive, "a constant"),
            ctx("insp-1"),
        )
        .unwrap();
    let reviewed = crate::report_export::apply_overlay(&sealed, &store.list("p"), &[], &[]);
    let split = reviewed
        .report()
        .findings
        .iter()
        .find(|f| {
            f.captures
                .contains_key(crate::report_export::unfold::UNFOLDED_FROM_CAPTURE)
        })
        .expect("the split-out problem")
        .clone();
    let plain_key = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.path == "src/c.rs")
        .unwrap()
        .site_key
        .clone();

    // Held from every batch decision.
    let held = held_keys(&reviewed.report().findings, &store.active("p"), &none());
    assert!(held.contains(&split.site_key), "{held:?}");
    assert!(!held.contains(&plain_key));

    // A group decision on rule SEC-2 covers the plain row and leaves the split-out one alone.
    let members = vec![split.site_key.clone(), plain_key.clone()];
    let mut group = node_req("rule:SEC-2", DecisionState::Confirmed, "pattern");
    group.except = held.iter().cloned().collect();
    let (record, written) = store
        .record_node("p", "rule:SEC-2", &members, &group, ctx("insp-1"))
        .unwrap();
    assert_eq!(written, 1);
    assert_eq!(record.applies_to, vec![plain_key]);
    let after = crate::report_export::apply_overlay(&sealed, &store.list("p"), &[], &[]);
    assert!(
        !StoreDecisions::for_project(&store, "p").has_decision(&split),
        "the group decision did not decide it"
    );
    assert_eq!(
        crate::release_gate::held::split_out_without_decision(&after.report().findings, &after)
            .len(),
        1
    );
}

// ── a decision on a Fix or rule group covers its critical and unsure rows (#611) ─────────────

/// The id of the one rule group (`sub:`) the six rows of [`fix_decision_rows`] share.
fn the_rule_group_of(entry: &InspectionEntry) -> String {
    let tree = entry.report.tree.as_ref().unwrap();
    let subs: Vec<&crate::review_tree::TreeNode> = tree
        .nodes
        .iter()
        .filter(|n| n.level == crate::review_tree::NodeLevel::Subgroup)
        .collect();
    assert_eq!(subs.len(), 1, "the six rows share one rule group: {subs:?}");
    subs[0].id.clone()
}

fn fix_decision_rows() -> Vec<Finding> {
    let mut critical = row("SEC-1", "src/critical.rs", 1, "let a = critical();");
    critical.severity = "critical".to_string();
    let mut unsure = row("SEC-1", "src/unsure.rs", 2, "let b = unsure();");
    unsure.needs_review = true;
    let plain = row("SEC-1", "src/plain.rs", 3, "let c = plain();");
    let mut unverified = row("SEC-1", "src/unverified.rs", 4, "let d = unverified();");
    unverified.severity = "critical".to_string();
    unverified.captures.insert(
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found near the cited line".to_string(),
    );
    let mut own = row("SEC-1", "src/own.rs", 5, "let e = own();");
    own.severity = "critical".to_string();
    let mut outlier = row("SEC-1", "src/outlier.rs", 6, "let f = outlier();");
    outlier.severity = "critical".to_string();
    vec![critical, unsure, plain, unverified, own, outlier]
}

#[tokio::test]
async fn a_rule_group_decision_covers_critical_and_unsure_rows_and_leaves_the_rest() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(fix_decision_rows()),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let key_of = |path: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    // The reviewer already decided one critical row in person: a group record must not overwrite.
    state
        .decisions
        .record_site(
            &pid,
            &req(
                &key_of("src/own.rs"),
                DecisionState::TechDebtLater,
                "own call",
            ),
            ctx(&entry.id),
        )
        .unwrap();
    let node = the_rule_group_of(&entry);
    let mut body = node_req(
        &node,
        DecisionState::Confirmed,
        "read every row, same cause",
    );
    // The reviewer unticked one critical row as an outlier.
    body.except = vec![key_of("src/outlier.rs")];
    let (status, value) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(body)))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to.clone();
    covered.sort();
    let mut want = vec![
        key_of("src/critical.rs"),
        key_of("src/unsure.rs"),
        key_of("src/plain.rs"),
    ];
    want.sort();
    assert_eq!(covered, want, "{:?}", done.decision);
    assert_eq!(done.inherited_count, 3);
}

/// A rule decision still leaves every critical and unsure row out: only a Fix or a rule group is
/// read as the reviewer looking at the rows.
#[tokio::test]
async fn a_rule_decision_still_leaves_critical_and_unsure_rows_out() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(
                &pid,
                report_of(fix_decision_rows()),
                InspectionKind::Full,
            ),
        ))
        .unwrap();
    let rule = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == crate::review_tree::NodeLevel::Rule)
        .unwrap()
        .id
        .clone();
    let (status, value) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &rule,
            DecisionState::Confirmed,
            "the rule is real",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(
        done.inherited_count, 1,
        "only the plain row: {:?}",
        done.decision
    );
}

// ── #333: a ruling closes only the rule it names ──────────────────────────────────────────────

/// Two rules at one place (`src/place.rs:9`): the carrier `SEC-1` and the carried `SEC-2`, rated
/// `carried_severity`.
fn place_rows(carried_severity: &str) -> Vec<Finding> {
    place_rows_rated("high", carried_severity)
}

/// [`place_rows`] with the carrier rated `carrier_severity` too.
fn place_rows_rated(carrier_severity: &str, carried_severity: &str) -> Vec<Finding> {
    let mut carrier = row("SEC-1", "src/place.rs", 9, "db.query(input)");
    carrier.severity = carrier_severity.to_string();
    let mut carried = row("SEC-2", "src/place.rs", 9, "db.query(input)");
    carried.severity = carried_severity.to_string();
    carried.detail = format!(
        "Another title{}Another reading of the same line.",
        crate::ai_audit::HEADLINE_SEP
    );
    vec![carrier, carried]
}

/// The app, the project and the entry of an inspection of `rows`, with its one place.
fn place_project(rows: Vec<Finding>) -> (AppState, axum::Router, String, InspectionEntry, String) {
    let (state, app, pid) = app_with_project();
    // The rules the inspection ran with, saved with it as the base's runs save them: a decision
    // on a node reads its rule corpus.
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(&pid, report_of(rows), InspectionKind::Full),
        ))
        .unwrap();
    let place = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .places
        .first()
        .expect("the two rows share a place")
        .node_id();
    (state, app, pid, entry, place)
}

fn key_of_rule(entry: &InspectionEntry, rule: &str) -> String {
    entry
        .report
        .findings
        .iter()
        .find(|f| f.rule_id == rule)
        .unwrap()
        .site_key
        .clone()
}

/// Every member key of a node as the screens' tree holds it now (#1215): the reviewed report's
/// tree, which holds the rows the reviewer added and the splits made.
pub(super) fn reviewed_members(state: &AppState, pid: &str, node_id: &str) -> Vec<String> {
    let latest = state.inspections.latest(pid).expect("an inspection");
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, &latest);
    reviewed
        .report()
        .tree
        .as_ref()
        .map(|t| t.batch_members(node_id))
        .unwrap_or_default()
}

/// The members of a node with the held flag and the decision the screen shows, as the review route reads it
/// (#1215): the reviewed tree's members, each held when the gate with the inspection's rules
/// lists it as awaiting a ruling.
pub(super) fn reviewed_seen_members(state: &AppState, pid: &str, node_id: &str) -> Vec<SeenMember> {
    let latest = state.inspections.latest(pid).expect("an inspection");
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, &latest);
    let (corpus, _) =
        crate::routes::review_corpus_with_problem(state, pid, latest.report.run_id.as_deref());
    let held =
        crate::release_gate::holds::hold_set_with(&reviewed, corpus.as_deref()).awaiting_a_ruling;
    let standings = crate::kept_review::review(state, pid, &latest.id)
        .expect("the review")
        .standings();
    reviewed
        .report()
        .tree
        .as_ref()
        .map(|t| t.batch_members(node_id))
        .unwrap_or_default()
        .into_iter()
        .map(|key| {
            let standing = standings.get(&key);
            let decision = standing.and_then(|s| s.decision.as_ref());
            let stale = standing.and_then(|s| s.stale.as_ref());
            SeenMember {
                held: held.contains(&key),
                decision: decision.map_or(String::new(), |d| d.decision_id.clone()),
                stale: stale.map_or(String::new(), |d| d.decision_id.clone()),
                key,
                ..Default::default()
            }
        })
        .collect()
}

/// Post a decision as the app does: a node decision carries the members the screen showed, here
/// read from the reviewed tree at the moment of the call, so a test that does not mean to be
/// stale is not. A request that already carries a list keeps it.
async fn post_decision(
    state: &AppState,
    app: &axum::Router,
    pid: &str,
    mut body: NewDecisionReq,
) -> (StatusCode, serde_json::Value) {
    if let Scope::Node(node) = &body.scope {
        if body.seen_members.is_none() {
            body.seen_members = Some(reviewed_seen_members(state, pid, node));
        }
    }
    post_decision_raw(app, pid, body).await
}

/// Post a decision exactly as given, with no list filled in.
async fn post_decision_raw(
    app: &axum::Router,
    pid: &str,
    body: NewDecisionReq,
) -> (StatusCode, serde_json::Value) {
    call_unfilled(
        app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(body)))),
    )
    .await
}

/// A false positive or an ignore on a place that would close more than one rule, without the
/// explicit whole-place ruling, is refused: the old one-click ruling carried every rule away.
#[tokio::test]
async fn a_closing_place_ruling_over_several_rules_needs_the_whole_place_ruling() {
    for state_ in [DecisionState::FalsePositive, DecisionState::Ignored] {
        // Neither rule is major: a place ruling leaves a high or critical row out (#1133).
        let (state, app, pid, _entry, place) = place_project(place_rows_rated("medium", "low"));
        let (status, value) = post_decision(
            &state,
            &app,
            &pid,
            node_req(&place, state_.clone(), "not a problem"),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{state_:?}: {value}");
        assert_eq!(value["code"], "whole_place_required", "{value}");
        assert!(
            state.decisions.active(&pid).is_empty(),
            "nothing is written: {:?}",
            state.decisions.active(&pid)
        );
    }
}

/// A closing place ruling that leaves the other rules out writes the record of the rule it names
/// and nothing else, and stores `this_rule`: the other rule stays open.
#[tokio::test]
async fn a_closing_ruling_that_names_one_rule_closes_only_that_rule() {
    use camerata_api_types::decisions::RulingScope;
    // Neither rule is major: a place ruling leaves a high or critical row out (#1133).
    let (state, app, pid, entry, place) = place_project(place_rows_rated("medium", "low"));
    let carrier = key_of_rule(&entry, "SEC-1");
    let carried = key_of_rule(&entry, "SEC-2");
    let mut body = node_req(
        &place,
        DecisionState::FalsePositive,
        "the input is a constant",
    );
    body.except = vec![carried.clone()];
    body.ruling_scope = Some(RulingScope::ThisRule);
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![carrier.clone()]);
    assert_eq!(done.decision.ruling_scope, Some(RulingScope::ThisRule));
    let active = state.decisions.active(&pid);
    assert!(
        active.iter().all(|d| d.key != carried),
        "the carried rule has no record: {active:?}"
    );
    let own = active
        .iter()
        .find(|d| d.key == carrier)
        .expect("the carrier's record");
    assert_eq!(own.ruling_scope, Some(RulingScope::ThisRule));

    // A site ruling names one rule by itself and stores `this_rule` when the request said none.
    let (state, _app, pid, entry, _place) = place_project(place_rows("medium"));
    let key = key_of_rule(&entry, "SEC-2");
    let site = state
        .decisions
        .record_site(
            &pid,
            &req(&key, DecisionState::Ignored, "accepted"),
            ctx(&entry.id),
        )
        .unwrap();
    assert_eq!(site.ruling_scope, Some(RulingScope::ThisRule));
    // A state that closes nothing stores no scope.
    let confirmed = state
        .decisions
        .record_site(
            &pid,
            &super::tests::over(
                &state.decisions,
                &pid,
                req(&key, DecisionState::Confirmed, "real"),
            ),
            ctx(&entry.id),
        )
        .unwrap();
    assert_eq!(confirmed.ruling_scope, None);
}

/// The whole-place ruling closes every rule at the place, but never a carried rule rated High or
/// Critical: that needs a ruling by name.
#[tokio::test]
async fn a_whole_place_ruling_never_closes_a_carried_high_or_critical_rule() {
    use camerata_api_types::decisions::RulingScope;
    // A carried High rule: refused, nothing written.
    let (state, app, pid, _entry, place) = place_project(place_rows("high"));
    let mut body = node_req(
        &place,
        DecisionState::Ignored,
        "test fixture code, never shipped",
    );
    body.ruling_scope = Some(RulingScope::WholePlace);
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "whole_place_high_severity", "{value}");
    assert!(state.decisions.active(&pid).is_empty());

    // A Medium carrier with a carried Low rule: the whole place closes, and every record says so.
    // (A High carrier may not be ruled on as a whole place at all: owner ruling 2026-11-30,
    // `a_whole_place_ruling_is_refused_on_a_high_or_critical_carrier`.)
    let (state, app, pid, entry, place) = place_project(place_rows_rated("medium", "low"));
    let mut body = node_req(
        &place,
        DecisionState::FalsePositive,
        "test fixture code, never shipped",
    );
    body.ruling_scope = Some(RulingScope::WholePlace);
    let (status, value) = post_decision(&state, &app, &pid, body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    let mut covered = done.decision.applies_to;
    covered.sort();
    let mut want = vec![key_of_rule(&entry, "SEC-1"), key_of_rule(&entry, "SEC-2")];
    want.sort();
    assert_eq!(covered, want);
    assert!(state
        .decisions
        .active(&pid)
        .iter()
        .all(|d| d.ruling_scope == Some(RulingScope::WholePlace)));
    // The package says what the ruling was about and names the row that heads the place, so the
    // gate can check what it closed.
    let (_, reviewed) = crate::edits::routes::review_of(&state, &pid, &entry);
    let rows = crate::report_export::decisions_file::decision_rows(&reviewed);
    let node = rows
        .iter()
        .find(|r| r.scope == "node")
        .expect("the place record");
    assert_eq!(node.ruling_scope, "whole_place");
    let carrier = &entry.report.tree.as_ref().unwrap().places[0].carrier;
    assert_eq!(node.carrier, crate::report_export::site_id(carrier));
}

/// Owner ruling 2026-11-30 (#333): no ruling on the whole place when the CARRIER itself is rated
/// High or Critical; each rule at that place is decided on its own.
#[tokio::test]
async fn a_whole_place_ruling_is_refused_on_a_high_or_critical_carrier() {
    use camerata_api_types::decisions::RulingScope;
    for carrier in ["high", "critical"] {
        let (state, app, pid, _entry, place) = place_project(place_rows_rated(carrier, "low"));
        let mut body = node_req(&place, DecisionState::FalsePositive, "test fixture code");
        body.ruling_scope = Some(RulingScope::WholePlace);
        let (status, value) = post_decision(&state, &app, &pid, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{carrier}: {value}");
        assert_eq!(value["code"], "whole_place_high_severity", "{value}");
        assert!(
            value["message"]
                .as_str()
                .unwrap_or_default()
                .contains("on its own"),
            "{value}"
        );
        assert!(state.decisions.active(&pid).is_empty());
    }
}

/// The High or Critical check reads the severity the reviewer sees (the reviewed report, edits
/// applied), as the app and the gate do, not the engine's: a row the engine rated High and the
/// reviewer set to Low does not stop a ruling on the whole place, and one set up to High does.
/// (A row whose severity the reviewer set is decided alone, so a place ruling leaves it out; the
/// check is held in one function so it reads the same severity wherever it is asked.)
#[test]
fn the_whole_place_check_reads_the_severity_the_reviewer_set() {
    use camerata_api_types::edits::{Edit, EditField};
    let sealed = report_of(place_rows_rated("high", "low")).seal();
    let key = |rule: &str| {
        sealed
            .findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap()
            .site_key
            .clone()
    };
    let edit = |n: usize, rule: &str, to: &str| {
        let f = sealed.findings.iter().find(|f| f.rule_id == rule).unwrap();
        Edit {
            id: format!("edit-{n:06}"),
            key: f.site_key.clone(),
            field: EditField::Severity,
            old: f.severity.clone(),
            new: to.to_string(),
            reason: "the reach was misread".to_string(),
            by: "auditor".to_string(),
            at: NOW.to_string(),
            run_id: "insp-1".to_string(),
            fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(
                &f.rule_id, &f.snippet,
            ),
            stale: false,
            discarded_at: None,
            reapplied_from: None,
            group: None,
            group_node: None,
        }
    };
    let (one, two) = (key("SEC-1"), key("SEC-2"));
    let keys = [one.as_str(), two.as_str()];
    let unedited = crate::report_export::apply_overlay(&sealed, &[], &[], &[]);
    assert_eq!(
        routes::whole_place_blockers(&unedited, &keys),
        vec![one.clone()]
    );
    let edited = crate::report_export::apply_overlay(
        &sealed,
        &[],
        &[edit(1, "SEC-1", "low"), edit(2, "SEC-2", "high")],
        &[],
    );
    assert_eq!(
        routes::whole_place_blockers(&edited, &keys),
        vec![two.clone()],
        "the reviewer's severities decide"
    );
}

/// After the carrier is ruled out by name, the promoted row's own place ruling writes its rule
/// alone: the rule already ruled out is left as it is, not counted again.
#[tokio::test]
async fn a_ruling_from_the_promoted_row_leaves_the_rule_already_ruled_out_alone() {
    use camerata_api_types::decisions::RulingScope;
    let mut rows = place_rows_rated("medium", "low");
    let mut third = row("SEC-3", "src/place.rs", 9, "db.query(input)");
    third.severity = "low".to_string();
    rows.push(third);
    let (state, app, pid, entry, place) = place_project(rows);
    let (a, b, c) = (
        key_of_rule(&entry, "SEC-1"),
        key_of_rule(&entry, "SEC-2"),
        key_of_rule(&entry, "SEC-3"),
    );
    let mut first = node_req(
        &place,
        DecisionState::FalsePositive,
        "the input is a constant",
    );
    first.except = vec![b.clone(), c.clone()];
    first.ruling_scope = Some(RulingScope::ThisRule);
    let (status, value) = post_decision(&state, &app, &pid, first).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    // The app's plan from the promoted row: its own rule, the other open rule left out.
    let mut second = node_req(&place, DecisionState::Ignored, "accepted for now");
    second.except = vec![c.clone()];
    second.ruling_scope = Some(RulingScope::ThisRule);
    let (status, value) = post_decision(&state, &app, &pid, second).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done: DecisionRecorded = serde_json::from_value(value).unwrap();
    assert_eq!(done.decision.applies_to, vec![b.clone()]);
    let active = state.decisions.active(&pid);
    let latest_on_a = active.iter().rfind(|d| d.key == a).unwrap();
    assert_eq!(
        latest_on_a.state,
        DecisionState::FalsePositive,
        "left as it was"
    );
}

/// A ruling on the whole place is made on the place: a site ruling, or a ruling on a rule, an
/// area or a Fix, that says `whole_place` is refused, not stored.
#[tokio::test]
async fn whole_place_is_refused_on_anything_but_a_place() {
    use camerata_api_types::decisions::RulingScope;
    let (state, app, pid, entry, _place) = place_project(place_rows_rated("medium", "low"));
    let mut site = req(
        &key_of_rule(&entry, "SEC-2"),
        DecisionState::FalsePositive,
        "not real",
    );
    site.ruling_scope = Some(RulingScope::WholePlace);
    let (status, value) = post_decision(&state, &app, &pid, site).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "whole_place_needs_a_place", "{value}");
    let rule_node = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == crate::review_tree::NodeLevel::Rule)
        .unwrap()
        .id
        .clone();
    let mut node = node_req(&rule_node, DecisionState::FalsePositive, "not real");
    node.ruling_scope = Some(RulingScope::WholePlace);
    let (status, value) = post_decision(&state, &app, &pid, node).await;
    assert_eq!(status, StatusCode::CONFLICT, "{value}");
    assert_eq!(value["code"], "whole_place_needs_a_place", "{value}");
    assert!(state.decisions.active(&pid).is_empty());
}

#[path = "place_head_tests.rs"]
mod place_head_tests;
