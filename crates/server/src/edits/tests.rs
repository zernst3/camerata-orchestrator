//! The edit store: append-only, two edits on one field both kept, a damaged file never replaced.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{Finding, ScanReport};
use crate::{router, AppState};

const NOW: &str = "2026-11-04T09:00:00Z";

fn ctx() -> EditCtx<'static> {
    EditCtx {
        run_id: "insp-1",
        now: NOW,
    }
}

fn draft(key: &str, field: EditField, old: &str, new: &str) -> EditDraft {
    EditDraft {
        key: key.to_string(),
        field,
        old: old.to_string(),
        new: new.to_string(),
        reason: "the engine's wording was wrong".to_string(),
        by: "zach".to_string(),
        run_id: String::new(),
        fingerprint: "fp-1".to_string(),
    }
}

fn row(rule_id: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "high".to_string(),
        snippet: snippet.to_string(),
        detail: format!("Title for {rule_id} \u{2014} The handler trusts the caller here."),
        ..Finding::default()
    }
}

/// A text the reviewer changes, then changes again and accepts, stays one story: the last record
/// says what stands for the AI's text. The store reads it back after a restart.
#[test]
fn a_text_for_the_client_continues_its_earlier_record_and_survives_a_restart() {
    let choice = |shown: &str, new: Option<&str>| {
        vec![camerata_api_types::review_view::ClientTextChoice {
            shown: shown.to_string(),
            new: new.map(str::to_string),
        }]
    };
    let dir = tempfile::tempdir().unwrap();
    let store = EditStore::at(dir.path().to_path_buf());
    let record = |c: &[_]| store.record_client_texts("p", c, "", ctx());
    record(&choice("the AI's", Some(" mine "))).unwrap();
    record(&choice("mine", Some("mine, better"))).unwrap();
    record(&choice("mine, better", None)).unwrap();
    assert!(matches!(
        record(&choice("x", Some("  "))),
        Err(EditStoreError::InvalidValue(_))
    ));
    assert!(matches!(
        record(&choice("x", Some("x "))),
        Err(EditStoreError::NoChange)
    ));
    let kept = EditStore::at(dir.path().to_path_buf()).client_texts("p");
    let seen: Vec<_> = kept
        .iter()
        .map(|r| (r.shown.as_str(), r.new.as_deref(), r.accepted))
        .collect();
    assert_eq!(
        seen,
        [
            ("the AI's", Some("mine"), false),
            ("the AI's", Some("mine, better"), false),
            ("the AI's", Some("mine, better"), true),
        ]
    );
    assert!(store.list("p").is_empty(), "no edit of a finding");
}

#[test]
fn two_edits_on_one_field_both_kept_and_the_later_applies() {
    let store = EditStore::new();
    let first = store
        .record_edit(
            "p",
            draft("k1", EditField::Headline, "Engine title", "First rewrite"),
            ctx(),
        )
        .unwrap();
    let second = store
        .record_edit(
            "p",
            draft("k1", EditField::Headline, "First rewrite", "Second rewrite"),
            ctx(),
        )
        .unwrap();
    assert_ne!(first.id, second.id);
    let kept = store.list("p");
    assert_eq!(kept.len(), 2, "both are kept");
    assert_eq!(kept[0].new, "First rewrite");
    assert_eq!(kept[1].new, "Second rewrite");

    // Applied in the order written: the later one is what the row says.
    let report = {
        let mut r = ScanReport::gated(&["acme/app".to_string()]);
        r.gated = false;
        r.findings = vec![row("SEC-1", "src/a.rs", 10, "let a = secret_a();")];
        r.seal()
    };
    let key = report.findings[0].site_key.clone();
    let fp = camerata_api_types::fingerprint::fingerprint("SEC-1", "let a = secret_a();");
    let mut edits = Vec::new();
    for (old, new) in [
        ("Engine title", "First rewrite"),
        ("First rewrite", "Second rewrite"),
    ] {
        let mut d = draft(&key, EditField::Headline, old, new);
        d.fingerprint = fp.clone();
        edits.push(store.record_edit("q", d, ctx()).unwrap());
    }
    let reviewed = crate::report_export::apply_overlay(&report, &[], &edits, &[]);
    let edited = &reviewed.report().findings[0];
    assert_eq!(crate::ai_audit::finding_headline(edited), "Second rewrite");
    let ids = crate::report_export::edit_ids_of(edited);
    assert_eq!(ids, vec![edits[0].id.clone(), edits[1].id.clone()]);
    assert_eq!(reviewed.applied_edits().len(), 2);
    // The sealed report is untouched.
    assert_eq!(
        crate::ai_audit::finding_headline(&report.findings[0]),
        "Title for SEC-1"
    );
}

#[test]
fn an_edit_needs_a_key_a_valid_value_and_a_reason_where_it_makes_a_claim() {
    let store = EditStore::new();
    let mut no_key = draft("  ", EditField::Headline, "a", "b");
    no_key.key = "  ".to_string();
    assert!(matches!(
        store.record_edit("p", no_key, ctx()),
        Err(EditStoreError::KeyRequired)
    ));
    let mut no_reason = draft("k", EditField::Severity, "high", "low");
    no_reason.reason = " ".to_string();
    assert!(matches!(
        store.record_edit("p", no_reason, ctx()),
        Err(EditStoreError::ReasonRequired(_))
    ));
    assert!(matches!(
        store.record_edit(
            "p",
            draft("k", EditField::Severity, "high", "urgent"),
            ctx()
        ),
        Err(EditStoreError::InvalidValue(_))
    ));
    assert!(matches!(
        store.record_edit("p", draft("k", EditField::FixType, "", "Best fix"), ctx()),
        Err(EditStoreError::InvalidValue(_))
    ));
    assert!(matches!(
        store.record_edit("p", draft("k", EditField::Kind, "", "deviation"), ctx()),
        Err(EditStoreError::InvalidValue(_))
    ));
    // Printed in the client's files, a long dash at the end of a text is dropped.
    assert!(matches!(
        store.record_edit("p", draft("k", EditField::Subgroup, "", "\u{2014}"), ctx()),
        Err(EditStoreError::InvalidValue(_))
    ));
    assert!(store
        .record_edit("p", draft("k", EditField::Kind, "", "defect"), ctx())
        .is_ok());
    assert!(matches!(
        store.record_edit("p", draft("k", EditField::Headline, "same", "same"), ctx()),
        Err(EditStoreError::NoChange)
    ));
}

#[test]
fn a_discarded_edit_is_kept_and_a_reapplied_one_points_back() {
    let store = EditStore::new();
    let old = store
        .record_edit("p", draft("k1", EditField::Headline, "a", "b"), ctx())
        .unwrap();
    let again = store
        .reapply(
            "p",
            &old.id,
            draft("k2", EditField::Headline, "a", "b"),
            ctx(),
        )
        .unwrap();
    assert_eq!(again.reapplied_from.as_deref(), Some(old.id.as_str()));
    let all = store.list("p");
    assert_eq!(all.len(), 2, "nothing is deleted");
    assert!(all[0].discarded_at.is_some(), "the stale edit is replaced");
    assert_eq!(store.active("p").len(), 1);
    assert!(matches!(
        store.discard("p", &old.id, NOW),
        Err(EditStoreError::AlreadyDiscarded(_))
    ));
    let gone = store.discard("p", &again.id, NOW).unwrap();
    assert!(gone.discarded_at.is_some());
    assert!(store.active("p").is_empty());
    assert!(matches!(
        store.discard("p", "edit-999999", NOW),
        Err(EditStoreError::NotFound(_))
    ));
}

#[test]
fn edits_and_added_findings_survive_a_restart_and_a_failed_write_leaves_the_mirror_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edits");
    let store = EditStore::at(path.clone());
    store
        .record_edit("p", draft("k1", EditField::Headline, "a", "b"), ctx())
        .unwrap();
    let mut added = row("SEC-9", "src/new.rs", 3, "danger();");
    added.site_key = "k-added".to_string();
    added.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    store
        .add_finding(
            "p",
            AddedFinding {
                finding: added,
                reason: "the scan missed it".to_string(),
                by: "zach".to_string(),
                at: NOW.to_string(),
                run_id: "insp-1".to_string(),
            },
        )
        .unwrap();
    let reopened = EditStore::at(path.clone());
    assert_eq!(reopened.list("p").len(), 1);
    assert_eq!(reopened.added("p").len(), 1);

    // A directory in the way of the write: the mirror keeps what it had.
    std::fs::remove_dir_all(&path).unwrap();
    std::fs::write(&path, "a file where the directory should be").unwrap();
    let failed = store.record_edit("p", draft("k2", EditField::Headline, "a", "c"), ctx());
    assert!(
        matches!(failed, Err(EditStoreError::Persist(_))),
        "{failed:?}"
    );
    assert_eq!(store.list("p").len(), 1);
}

#[test]
fn an_added_finding_needs_its_evidence_a_kind_and_a_reason() {
    let store = EditStore::new();
    let complete = || {
        let mut f = row("SEC-9", "src/new.rs", 3, "danger();");
        f.site_key = "k-added".to_string();
        f.kind = Some(camerata_api_types::audit::FindingKind::Defect);
        AddedFinding {
            finding: f,
            reason: "the scan missed it".to_string(),
            by: "zach".to_string(),
            at: NOW.to_string(),
            run_id: String::new(),
        }
    };
    let mut no_kind = complete();
    no_kind.finding.kind = None;
    assert!(matches!(
        store.add_finding("p", no_kind),
        Err(EditStoreError::AddedFindingIncomplete(_))
    ));
    let mut no_snippet = complete();
    no_snippet.finding.snippet = " ".to_string();
    assert!(matches!(
        store.add_finding("p", no_snippet),
        Err(EditStoreError::AddedFindingIncomplete(_))
    ));
    let mut no_reason = complete();
    no_reason.reason = String::new();
    assert!(matches!(
        store.add_finding("p", no_reason),
        Err(EditStoreError::ReasonRequired(_))
    ));
    assert!(store.add_finding("p", complete()).is_ok());
    assert!(store.add_finding("p", complete()).is_err(), "no duplicate");
}

// ── a damaged file ────────────────────────────────────────────────────────────────────────

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn a_damaged_edit_store_answers_503_and_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let edits_dir = dir.path().join("edits");
    let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state.edits = EditStore::at(edits_dir.clone());
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap();
    let pid = project.id;
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![row("SEC-1", "src/a.rs", 10, "let a = secret_a();")];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    let entry = state
        .inspections
        .append(InspectionEntry::from_report(
            &pid,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    let key = entry.report.findings[0].site_key.clone();
    state
        .edits
        .record_edit(&pid, draft(&key, EditField::Headline, "a", "b"), ctx())
        .unwrap();
    let file = state.edits.file_for(&pid).unwrap();
    std::fs::write(&file, "{ this is not json").unwrap();

    // A restart finds it damaged.
    state.edits = EditStore::at(edits_dir);
    let app = router(state.clone());
    let base = format!("/api/projects/{pid}");
    let new_edit = serde_json::json!({
        "key": key, "field": "headline", "new": "A better title", "reason": "", "by": "zach"
    });
    for (method, uri, body) in [
        ("GET", format!("{base}/edits"), None),
        ("POST", format!("{base}/edits"), Some(new_edit.clone())),
        (
            "POST",
            format!("{base}/edits/split"),
            Some(serde_json::json!({
                "keys": [key], "subgroup": "x", "reason": "r", "by": "zach"
            })),
        ),
        ("GET", format!("{base}/client-texts"), None),
        (
            "POST",
            format!("{base}/client-texts"),
            Some(serde_json::json!({ "texts": [{ "shown": "a" }] })),
        ),
        ("POST", format!("{base}/edits/edit-000001/discard"), None),
        ("POST", format!("{base}/edits/edit-000001/reapply"), None),
        (
            "POST",
            format!("{base}/added-findings"),
            Some(serde_json::json!({
                "repo": "acme/app", "path": "src/n.rs", "line": 1, "rule_id": "SEC-9",
                "severity": "high", "snippet": "x", "headline": "h", "detail": "d",
                "kind": { "kind": "defect" }, "reason": "r"
            })),
        ),
        ("GET", format!("{base}/reviewed-report"), None),
    ] {
        let (status, body) = call(&app, method, &uri, body).await;
        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{method} {uri} must answer 503 for a damaged store: {body}"
        );
        assert_eq!(body["code"], "store_corrupt", "{method} {uri}: {body}");
    }

    // The export is refused too: nothing is exported from guesses.
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/product-export"),
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");

    // The damaged file is kept aside byte for byte, nothing was written over it, and a direct
    // write is refused as well.
    assert_eq!(
        std::fs::read_to_string(file.with_extension("json.corrupt")).unwrap(),
        "{ this is not json"
    );
    assert!(!file.exists(), "no empty store was created over it");
    assert!(matches!(
        state
            .edits
            .record_edit(&pid, draft(&key, EditField::Headline, "a", "c"), ctx())
            .unwrap_err(),
        EditStoreError::Corrupt
    ));
    assert!(!state.edits.is_corrupt("some-other-project"));
}

#[test]
fn every_edit_field_requires_a_reason() {
    let store = EditStore::new();
    for field in EditField::ALL {
        let new = match field {
            EditField::Severity => "low",
            EditField::FixType => "Tailored fix",
            EditField::Kind => "defect",
            _ => "a new value",
        };
        let mut blank = draft("k", field, "an old value", new);
        blank.reason = "  ".to_string();
        assert!(
            matches!(
                store.record_edit("p", blank, ctx()),
                Err(EditStoreError::ReasonRequired(_))
            ),
            "{field:?} was accepted without a reason"
        );
        assert!(
            store
                .record_edit("p", draft("k", field, "an old value", new), ctx())
                .is_ok(),
            "{field:?} with a reason"
        );
    }
}

// ── node summary edits (review UI spec U4) ────────────────────────────────────────────────

/// An inspection of two rows under one rule whose rule node carries `summary`.
fn inspection_with_node_summary(pid: &str, summary: &str) -> InspectionEntry {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
    ];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    report.attach_tree();
    if let Some(tree) = report.tree.as_mut() {
        if let Some(node) = tree.nodes.iter_mut().find(|n| n.id == "rule:SEC-1") {
            node.summary = Some(summary.to_string());
        }
    }
    InspectionEntry::from_report(pid, report, InspectionKind::Full)
}

/// The sub-group of the reviewed tree that holds `key`.
fn reviewed_subgroup_of(state: &AppState, pid: &str, entry: &InspectionEntry, key: &str) -> String {
    let (_, reviewed) = crate::edits::routes::review_of(state, pid, entry);
    reviewed
        .report()
        .tree
        .as_ref()
        .expect("a tree")
        .nodes
        .iter()
        .find(|n| {
            n.level == crate::review_tree::NodeLevel::Subgroup && n.members.iter().any(|m| m == key)
        })
        .expect("a sub-group holds the row")
        .id
        .clone()
}

/// #1220: a sub-group made by a split exists only in the reviewed tree, and its summary can be
/// edited like a sealed node's.
#[tokio::test]
async fn a_node_made_by_a_split_can_have_its_summary_edited() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
    ];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    report.attach_tree();
    let entry = state
        .inspections
        .append(InspectionEntry::from_report(
            &pid,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    let key = entry
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/a.rs")
        .unwrap()
        .site_key
        .clone();
    let app = router(state.clone());
    let base = format!("/api/projects/{pid}");
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits/split"),
        Some(serde_json::json!({
            "keys": [key], "subgroup": "special", "reason": "they differ", "by": "zach"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let node = reviewed_subgroup_of(&state, &pid, &entry, &key);
    assert!(
        !entry
            .report
            .tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == node),
        "the split node exists only in the reviewed tree: {node}"
    );

    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(serde_json::json!({
            "key": node, "field": "summary",
            "new": "The split group's reading.",
            "reason": "the new group needs its own summary", "by": "zach"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["edit"]["old"], "", "{body}");
    assert_eq!(
        body["edit"]["fingerprint_at_edit"],
        crate::report_export::summary_fingerprint(""),
        "{body}"
    );

    let (status, body) = call(&app, "GET", &format!("{base}/review/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == node)
        .unwrap_or_else(|| panic!("no split node in {body}"));
    assert_eq!(shown["summary"], "The split group's reading.", "{shown}");
    assert_eq!(shown["summary_source"], "reviewer", "{shown}");
    assert_eq!(shown["summary_edit"]["stale"], false, "{shown}");
}

/// A decision on a group made by a split holds the split, whatever its name is typed with. The
/// group's id is made from the typed name, so the same id is found for the guard.
#[tokio::test]
async fn a_split_with_a_decided_group_is_not_discarded_whatever_its_name() {
    for name in ["special", "raw \u{2014} SQL", "3 \u{d7} 4"] {
        let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
        let pid = state
            .projects
            .create("Acme", vec!["acme/app".to_string()])
            .unwrap()
            .id;
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        report.findings = vec![
            row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
            row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        ];
        for f in &mut report.findings {
            f.severity = "medium".to_string();
        }
        report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
        report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
        report.attach_tree();
        // A decision on a group reads the rules the inspection ran with.
        let entry = state
            .inspections
            .append(crate::export_rules::test_support::with_bundled_rules(
                &state,
                InspectionEntry::from_report(&pid, report, InspectionKind::Full),
            ))
            .unwrap();
        let key = entry.report.findings[0].site_key.clone();
        let app = router(state.clone());
        let base = format!("/api/projects/{pid}");
        let (status, body) = call(
            &app,
            "POST",
            &format!("{base}/edits/split"),
            Some(serde_json::json!({
                "keys": [key], "subgroup": name, "reason": "they differ", "by": "zach"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{name}: {body}");
        let edit = state.edits.list(&pid)[0].id.clone();
        let node = reviewed_subgroup_of(&state, &pid, &entry, &key);
        let (status, body) = call(
            &app,
            "POST",
            &format!("{base}/decisions"),
            Some(serde_json::json!({
                "state": "confirmed", "reason": "seen", "scope": {"node": node},
                "decided_by": "zach", "seen_members": [{"key": key, "held": false}]
            })),
        )
        .await;
        assert!(status.is_success(), "{name}: {status} {body}");
        let (status, body) =
            call(&app, "POST", &format!("{base}/edits/{edit}/discard"), None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{name}: {body}");
    }
}

/// Every choice of one request is about the texts the window showed, so a text that moves on in the
/// same request takes no other along; and a choice made again adds no record.
#[test]
fn the_choices_of_one_request_stand_apart_and_a_repeated_one_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = EditStore::at(dir.path().to_path_buf());
    let choice =
        |shown: &str, new: Option<&str>| camerata_api_types::review_view::ClientTextChoice {
            shown: shown.to_string(),
            new: new.map(str::to_string),
        };
    let both = [choice("A", Some("B")), choice("B", Some("Y"))];
    store.record_client_texts("p", &both, "", ctx()).unwrap();
    let now: Vec<_> = store
        .client_texts("p")
        .into_iter()
        .map(|t| (t.shown, t.new.unwrap_or_default()))
        .collect();
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(now, vec![pair("A", "B"), pair("B", "Y")]);

    for _ in 0..3 {
        let again = [choice("Y", None), choice("C", None)];
        store.record_client_texts("p", &again, "", ctx()).unwrap();
    }
    assert_eq!(store.client_texts("p").len(), 4);

    // Changed and changed back in one request: the last one counts.
    let back = [choice("C", Some("D")), choice("C", None)];
    store.record_client_texts("p", &back, "", ctx()).unwrap();
    let last = store.client_texts("p").pop().unwrap();
    assert_eq!((last.shown.as_str(), last.accepted), ("C", true));
}

/// #1220 twin: a node of the sealed tree still has its summary edited, against the model's text
/// in the reviewed tree.
#[tokio::test]
async fn a_sealed_tree_node_can_have_its_summary_edited() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    state
        .inspections
        .append(inspection_with_node_summary(&pid, "The model's reading."))
        .unwrap();
    let app = router(state);
    let base = format!("/api/projects/{pid}");
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(serde_json::json!({
            "key": "rule:SEC-1", "field": "summary",
            "new": "The reviewer's reading.",
            "reason": "the model missed the shared helper", "by": "zach"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["edit"]["old"], "The model's reading.", "{body}");
    assert_eq!(
        body["edit"]["fingerprint_at_edit"],
        crate::report_export::summary_fingerprint("The model's reading."),
        "{body}"
    );

    let (status, body) = call(&app, "GET", &format!("{base}/review/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap_or_else(|| panic!("no rule node in {body}"));
    assert_eq!(shown["summary"], "The reviewer's reading.", "{shown}");
    assert_eq!(shown["summary_source"], "reviewer", "{shown}");
    assert_eq!(shown["summary_edit"]["stale"], false, "{shown}");
}

/// A second summary edit on a node replaces the first: its old value is the screen's text after
/// the first edit, while its fingerprint is the base text of the reviewed tree.
#[tokio::test]
async fn a_second_summary_edit_on_a_node_replaces_the_first() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    state
        .inspections
        .append(inspection_with_node_summary(&pid, "The model's reading."))
        .unwrap();
    let app = router(state);
    let base = format!("/api/projects/{pid}");
    let edit = |new: &str| {
        serde_json::json!({
            "key": "rule:SEC-1", "field": "summary",
            "new": new, "reason": "the wording was wrong", "by": "zach"
        })
    };
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(edit("First reading.")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(edit("Second reading.")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["edit"]["old"], "First reading.", "{body}");

    let (status, body) = call(&app, "GET", &format!("{base}/review/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap_or_else(|| panic!("no rule node in {body}"));
    assert_eq!(shown["summary"], "Second reading.", "{shown}");
    assert_eq!(shown["summary_edit"]["stale"], false, "{shown}");
}

/// Old edit files keep working: two summary edits on one node, both fingerprinted from the
/// model's text, load in order and the second one applies and is not stale.
#[tokio::test]
async fn an_old_edit_pair_fingerprinted_from_the_model_text_still_applies_its_second_edit() {
    let dir = tempfile::tempdir().unwrap();
    let edits_dir = dir.path().join("edits");
    let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state.edits = EditStore::at(edits_dir.clone());
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    let entry = state
        .inspections
        .append(inspection_with_node_summary(&pid, "The model's reading."))
        .unwrap();
    let model = crate::report_export::summary_fingerprint("The model's reading.");
    let path = state.edits.file_for(&pid).unwrap();
    std::fs::create_dir_all(&edits_dir).unwrap();
    std::fs::write(
        &path,
        serde_json::json!({
            "project_id": pid,
            "version": 1,
            "edits": [
                {
                    "id": "edit-000001",
                    "key": "rule:SEC-1",
                    "field": "summary",
                    "old": "The model's reading.",
                    "new": "First reading.",
                    "reason": "the model missed the shared helper",
                    "by": "zach",
                    "at": NOW,
                    "run_id": entry.id,
                    "fingerprint_at_edit": model,
                },
                {
                    "id": "edit-000002",
                    "key": "rule:SEC-1",
                    "field": "summary",
                    "old": "First reading.",
                    "new": "Second reading.",
                    "reason": "the wording was wrong",
                    "by": "zach",
                    "at": NOW,
                    "run_id": entry.id,
                    "fingerprint_at_edit": model,
                }
            ],
            "added": [],
        })
        .to_string(),
    )
    .unwrap();
    state.edits = EditStore::at(edits_dir);

    let app = router(state);
    let (status, body) = call(
        &app,
        "GET",
        &format!("/api/projects/{pid}/review/tree"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap_or_else(|| panic!("no rule node in {body}"));
    assert_eq!(shown["summary"], "Second reading.", "{shown}");
    assert_eq!(shown["summary_source"], "reviewer", "{shown}");
    assert_eq!(shown["summary_edit"]["stale"], false, "{shown}");
}

/// Discarding an earlier summary edit never makes a later one stale: both were fingerprinted from
/// the base text of the reviewed tree, so the later one still applies.
#[tokio::test]
async fn discarding_an_earlier_summary_edit_leaves_the_later_one_applied() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    state
        .inspections
        .append(inspection_with_node_summary(&pid, "The model's reading."))
        .unwrap();
    let app = router(state);
    let base = format!("/api/projects/{pid}");
    let edit = |new: &str| {
        serde_json::json!({
            "key": "rule:SEC-1", "field": "summary",
            "new": new, "reason": "the wording was wrong", "by": "zach"
        })
    };
    let (status, first) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(edit("First reading.")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(edit("Second reading.")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let first_id = first["edit"]["id"].as_str().unwrap().to_string();

    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits/{first_id}/discard"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(&app, "GET", &format!("{base}/review/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap_or_else(|| panic!("no rule node in {body}"));
    assert_eq!(shown["summary"], "Second reading.", "{shown}");
    assert_eq!(shown["summary_edit"]["stale"], false, "{shown}");
}

#[tokio::test]
async fn a_node_summary_edit_shows_on_the_reviewed_report_and_the_tree_and_goes_stale_on_a_rerun() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    state
        .inspections
        .append(inspection_with_node_summary(&pid, "The model's reading."))
        .unwrap();
    let app = router(state.clone());
    let base = format!("/api/projects/{pid}");

    // The edit is made at the node: its key is the node id.
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/edits"),
        Some(serde_json::json!({
            "key": "rule:SEC-1", "field": "summary",
            "new": "Both sites read the secret from the environment.",
            "reason": "the model missed the shared helper", "by": "zach"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["edit"]["field"], "summary", "{body}");
    assert_eq!(body["edit"]["old"], "The model's reading.", "{body}");
    assert!(
        !body["edit"]["fingerprint_at_edit"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "{body}"
    );

    // The reviewed report carries the reviewer's summary.
    let (status, body) = call(&app, "GET", &format!("{base}/reviewed-report"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let node = body["tree"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap_or_else(|| panic!("no rule node in {body}"));
    assert_eq!(
        node["summary"],
        "Both sites read the secret from the environment."
    );
    assert_eq!(node["summary_source"], "reviewer");

    // The tree the screen reads shows the edit beside the node.
    let (status, body) = call(&app, "GET", &format!("{base}/review/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let node = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap();
    assert_eq!(node["summary_source"], "reviewer", "{node}");
    assert_eq!(
        node["summary_edit"]["new"], "Both sites read the secret from the environment.",
        "{node}"
    );
    assert_eq!(node["summary_edit"]["stale"], false, "{node}");

    // A rerun writes a different model summary: the edit is stale, shown and not applied.
    state
        .inspections
        .append(inspection_with_node_summary(
            &pid,
            "After the rerun the model says this.",
        ))
        .unwrap();
    let (status, body) = call(&app, "GET", &format!("{base}/review/tree"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let node = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "rule:SEC-1")
        .unwrap();
    assert_eq!(
        node["summary"], "After the rerun the model says this.",
        "{node}"
    );
    assert_eq!(node["summary_source"], "model", "{node}");
    assert_eq!(node["summary_edit"]["stale"], true, "{node}");
    assert_eq!(
        node["summary_edit"]["current_value"], "After the rerun the model says this.",
        "{node}"
    );
}

#[tokio::test]
async fn a_summary_edit_of_a_node_that_is_not_in_the_tree_is_refused() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    state
        .inspections
        .append(inspection_with_node_summary(&pid, "The model's reading."))
        .unwrap();
    let app = router(state);
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/edits"),
        Some(serde_json::json!({
            "key": "rule:NOPE-9", "field": "summary", "new": "x", "reason": "r", "by": "zach"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "unknown_node", "{body}");
}

// ── an added finding in a project still in onboarding (2026-11-20) ───────────────────────────

/// A project that has not applied its rules yet lists no repos; its saved inspection audited
/// `acme/app` from a folder with no commit. The evidence check of a reviewer-added finding reads
/// that source: a matching snippet is verified, a non-matching one is still held.
#[tokio::test]
async fn an_added_finding_is_checked_against_the_source_of_an_onboarding_project() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("app");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(
        folder.join("src/n.rs"),
        "fn a() {}\nfn danger() {\n    unsafe_call();\n}\n",
    )
    .unwrap();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state
        .settings
        .set_repo_path("acme/app", Some(folder.to_string_lossy().into_owned()));
    let project = state.projects.create("Acme", Vec::new()).unwrap();
    assert!(project.repos.is_empty(), "onboarding: no repos listed yet");
    let pid = project.id;
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.provenance.audited_refs = vec![crate::onboard::AuditedRef {
        repo: "acme/app".to_string(),
        sha: None,
        branch: None,
        origin_url: None,
        default_branch: None,
        dirty: false,
    }];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    state
        .inspections
        .append(InspectionEntry::from_report(
            &pid,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    let app = router(state);
    let uri = format!("/api/projects/{pid}/added-findings");
    let body = |snippet: &str, line: u32| {
        serde_json::json!({
            "repo": "acme/app", "path": "src/n.rs", "line": line, "rule_id": "SEC-9",
            "severity": "high", "snippet": snippet, "headline": "h", "detail": "d",
            "kind": { "kind": "defect" }, "reason": "r"
        })
    };

    let (status, found) = call(&app, "POST", &uri, Some(body("unsafe_call();", 3))).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["evidence_verified"], true, "{found}");

    let (status, held) = call(
        &app,
        "POST",
        &uri,
        Some(body("this text is nowhere in the file();", 3)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{held}");
    assert_eq!(held["evidence_verified"], false, "{held}");
    assert!(
        !held["evidence_note"].as_str().unwrap().is_empty(),
        "{held}"
    );
}

/// Review round 1, item 6: the same severity in another case is no change.
#[test]
fn a_severity_in_another_case_is_no_change() {
    let store = EditStore::new();
    assert!(matches!(
        store.record_edit("p", draft("k", EditField::Severity, "high", "High"), ctx()),
        Err(EditStoreError::NoChange)
    ));
}

/// The severities of a group are one write: when one row got another edit since the check, or one
/// draft is refused, none of them is there. Together they carry one tie, and are taken back by it.
#[test]
fn edits_written_together_are_all_there_or_none() {
    let store = EditStore::new();
    let low = |key: &str| draft(key, EditField::Severity, "high", "low");
    let own = store.record_edit("p", low("b"), ctx()).unwrap();
    let unseen = vec![(low("a"), None), (low("b"), None)];
    assert!(matches!(
        store.record_together("p", "sub:X/1", unseen, ctx()),
        Err(EditStoreError::EditedMeanwhile)
    ));
    let same = draft("b", EditField::Severity, "low", "low");
    let unchanged = vec![(low("a"), None), (same, Some(own.id.clone()))];
    assert!(matches!(
        store.record_together("p", "sub:X/1", unchanged, ctx()),
        Err(EditStoreError::NoChange)
    ));
    assert_eq!(store.active("p"), vec![own.clone()]);

    let seen = vec![(low("a"), None), (low("b"), Some(own.id.clone()))];
    let written = store.record_together("p", "sub:X/1", seen, ctx()).unwrap();
    let tie = written[0].group.clone().expect("a tie");
    assert!(written.iter().all(|e| e.group.as_ref() == Some(&tie)));
    let on = |e: &Edit| e.group_node.as_deref() == Some("sub:X/1");
    assert!(written.iter().all(on), "and the group they were given on");
    assert_eq!(store.active("p").len(), 3);
    let taken = store.discard_together("p", &tie, NOW).unwrap();
    assert_eq!(taken.len(), 2);
    assert_eq!(store.active("p"), vec![own]);
    assert!(matches!(
        store.discard_together("p", &tie, NOW),
        Err(EditStoreError::AlreadyDiscarded(_))
    ));
    assert!(matches!(
        store.discard_together("p", "group-none", NOW),
        Err(EditStoreError::NotFound(_))
    ));
}
