//! A kept review never shows an old decision (#1172). Every write path is made through its route
//! while the review is kept; the next read must be what the same folder answers when the app is
//! opened again, which keeps nothing.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use serde_json::{json, Value};

use crate::review_view::saved_inspection_tests::saved::Saved;

/// Enough findings for two rules and every path, few enough to read twice per write.
const FEW: usize = 340;

/// Every read a review screen makes.
fn reads(saved: &Saved) -> Vec<String> {
    vec![
        "review".to_string(),
        "review/tree".to_string(),
        format!("review/sites?node=rule:{}&limit=500", saved.big_rule),
        "review/queue?show_below=true".to_string(),
        "review/engine-check".to_string(),
        "review/export-gate".to_string(),
        "review/settings".to_string(),
        "decisions".to_string(),
        "edits".to_string(),
        "reviewed-report".to_string(),
    ]
}

async fn everything(saved: &Saved, app: &axum::Router) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for path in reads(saved) {
        let (status, body) = saved.call_on(app, "GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        out.insert(path, serde_json::from_str(&body).expect("JSON"));
    }
    out
}

/// What the screens show, held between the steps of one test.
struct Screens {
    saved: Saved,
    shown: BTreeMap<String, Value>,
}

impl Screens {
    async fn open(saved: Saved) -> Self {
        let shown = everything(&saved, &saved.app).await;
        Self { saved, shown }
    }

    /// After the write `what`: the next read of every screen is what the stores say, and
    /// `changed` (one of the reads) is not what it was.
    async fn follow(&mut self, what: &str, changed: &str) {
        let now = everything(&self.saved, &self.saved.app).await;
        let fresh = everything(&self.saved, &self.saved.opened_again()).await;
        for (path, body) in &now {
            assert!(
                *body == fresh[path],
                "after {what}, {path} is not what the stores say"
            );
        }
        let path = reads(&self.saved)
            .into_iter()
            .find(|p| p.starts_with(changed))
            .expect("a read");
        assert_ne!(now[&path], self.shown[&path], "{what} shows on {path}");
        self.shown = now;
    }

    async fn write(&mut self, what: &str, path: &str, body: Value, changed: &str) -> Value {
        let reply = self.saved.send(path, body).await;
        self.follow(what, changed).await;
        reply
    }

    fn keys(&self) -> Vec<String> {
        let mut rows = self.saved.rows();
        rows.retain(|f| f.rule_id == self.saved.big_rule);
        rows.into_iter().map(|f| f.site_key).collect()
    }
}

fn site(key: &str, state: Value, reason: &str) -> Value {
    json!({ "scope": "site", "key": key, "state": state, "reason": reason })
}

/// The id of the decision a write recorded.
fn decision_id(reply: &Value) -> String {
    reply["decision"]["id"].as_str().expect("an id").to_string()
}

#[tokio::test]
async fn every_decision_path_shows_on_the_next_read() {
    let mut on = Screens::open(Saved::of(FEW)).await;
    let keys = on.keys();

    let confirmed = on
        .write(
            "a decision",
            "decisions",
            site(&keys[0], json!("confirmed"), ""),
            "review",
        )
        .await;
    let id = decision_id(&confirmed);
    on.write(
        "the needed-me mark",
        &format!("decisions/{id}/needed-me"),
        json!({ "needed_me": true }),
        "decisions",
    )
    .await;
    on.write(
        "an undo",
        &format!("decisions/{id}/revoke"),
        json!({}),
        "review",
    )
    .await;

    let ignored = on
        .write(
            "a decision to ignore",
            "decisions",
            site(&keys[1], json!("ignored"), "accepted until the rewrite"),
            "review",
        )
        .await;
    on.saved
        .state
        .inspections
        .set_package(
            &on.saved.project_id,
            crate::inspections::PackageRecord {
                generated_at: "2026-12-01T00:00:00Z".to_string(),
                zip_sha256: "00".to_string(),
                manifest_json: Value::Null,
            },
        )
        .expect("a delivery");
    on.write(
        "the client's acknowledgement",
        &format!("decisions/{}/client-ack", decision_id(&ignored)),
        json!({ "by": "the client's lead" }),
        "decisions",
    )
    .await;

    // One row of the other rule decided by itself, then a decision on all the members a screen
    // showed. That rule is not of high severity: a group decision never covers a high one.
    let others: Vec<_> = on
        .saved
        .rows()
        .into_iter()
        .filter(|f| f.rule_id != on.saved.big_rule)
        .collect();
    let seen: Vec<&str> = others.iter().map(|f| f.site_key.as_str()).collect();
    on.write(
        "a row decided by itself",
        "decisions",
        site(seen[0], json!("ignored"), "accepted until the rewrite"),
        "review",
    )
    .await;
    let node = format!("rule:{}", others[0].rule_id);
    let group = on
        .write(
            "a group decision",
            "decisions",
            json!({
                "scope": { "node": node },
                "state": "confirmed",
                "reason": "the pattern is real",
                "seen_members": seen
                    .iter()
                    .map(|key| json!({ "key": key, "held": false }))
                    .collect::<Vec<_>>(),
            }),
            "review/tree",
        )
        .await;
    on.write(
        "the group decision applied to the rows it left alone",
        &format!("decisions/{}/apply-to-kept", decision_id(&group)),
        json!({}),
        "review/tree",
    )
    .await;
    on.write(
        "the undo of a group decision",
        &format!("decisions/{}/revoke", decision_id(&group)),
        json!({}),
        "review/tree",
    )
    .await;

    on.write(
        "a merge",
        "merge",
        json!({ "key": keys[2], "target": keys[3], "reason": "one problem in two rows" }),
        "review/sites",
    )
    .await;

    let thrown_out = on.saved.thrown_out()[0].clone();
    on.write(
        "a finding put back",
        "decisions",
        site(&thrown_out, json!("engine_restored"), "nothing checks it"),
        "review",
    )
    .await;
    let latest = on.saved.state.inspections.latest(&on.saved.project_id);
    let kept = super::review(
        &on.saved.state,
        &on.saved.project_id,
        &latest.expect("saved").id,
    )
    .expect("a review");
    assert!(
        kept.sealed()
            .findings
            .iter()
            .any(|f| f.site_key == thrown_out),
        "the report under the review holds it too"
    );
}

#[tokio::test]
async fn every_edit_path_shows_on_the_next_read() {
    let mut on = Screens::open(Saved::of(FEW)).await;
    let keys = on.keys();

    let edit = on
        .write(
            "an edit",
            "edits",
            json!({ "key": keys[0], "field": "severity", "new": "low", "reason": "one caller" }),
            "review/sites",
        )
        .await;
    let edit_id = edit["edit"]["id"].as_str().expect("an id").to_string();
    on.write(
        "a discarded edit",
        &format!("edits/{edit_id}/discard"),
        json!({}),
        "review/sites",
    )
    .await;
    let row = on
        .saved
        .rows()
        .into_iter()
        .find(|f| f.severity == "medium" || f.severity == "low");
    let row = row.expect("a row a rule covers");
    let other = if row.severity == "low" {
        "medium"
    } else {
        "low"
    };
    let set = on
        .write(
            "one severity for a group",
            "edits/group-severity",
            json!({ "node": format!("rule:{}", row.rule_id), "severity": other,
                    "reason": "one cause",
                    "rows": [{ "key": row.site_key, "severity": row.severity }] }),
            "reviewed-report",
        )
        .await;
    let group = set["group"].as_str().expect("a group id");
    on.write(
        "the undo of that",
        &format!("edits/groups/{group}/discard"),
        json!({}),
        "reviewed-report",
    )
    .await;
    on.write(
        "a split",
        "edits/split",
        json!({ "keys": [keys[1], keys[2]], "subgroup": "Admin pages", "reason": "another cause" }),
        "review/tree",
    )
    .await;
    on.write(
        "a node's summary",
        "edits",
        json!({
            "key": format!("rule:{}", on.saved.big_rule),
            "field": "summary",
            "new": "The admin pages only.",
            "reason": "read by hand",
        }),
        "review/tree",
    )
    .await;
    on.write(
        "a finding the engine missed",
        "added-findings",
        json!({
            "repo": "acme/service-01",
            "path": "src/missed.rs",
            "line": 4,
            "rule_id": on.saved.big_rule,
            "severity": "medium",
            "snippet": "run(input)",
            "headline": "The import job trusts its input",
            "detail": "Nothing checks the file before it runs.",
            "kind": { "kind": "defect" },
            "reason": "read by hand",
        }),
        "review",
    )
    .await;
}

#[tokio::test]
async fn settings_verdicts_and_an_old_draft_show_on_the_next_read() {
    let mut on = Screens::open(Saved::of(FEW)).await;
    let keys = on.keys();

    on.write(
        "the sample size",
        "sample-size",
        json!({ "sample_size_per_run": 7 }),
        "review/engine-check",
    )
    .await;
    on.write(
        "the escalation line",
        "escalation-budget",
        json!({
            "rate_per_kloc": 1.0,
            "floor": 3,
            "over_budget_reasons": ["evidence_unverified"],
        }),
        "review/settings",
    )
    .await;
    on.write(
        "a stage's model",
        "step-models",
        json!({ "step": "audit", "model": "claude-haiku-5-5" }),
        "review/settings",
    )
    .await;

    let lane = on.saved.read("review/engine-check").await;
    let card = lane["cards"][0]["site"]["site_key"]
        .as_str()
        .expect("a card");
    let segment: String = card.bytes().map(|b| format!("%{b:02X}")).collect();
    on.write(
        "an Engine Check verdict",
        &format!("review/engine-check/{segment}"),
        json!({ "right": true }),
        "review/engine-check",
    )
    .await;

    let row = on
        .saved
        .rows()
        .into_iter()
        .find(|f| f.site_key == keys[5])
        .expect("the row");
    on.write(
        "an old draft's decisions",
        "decisions",
        json!({
            "migrated_from_draft": true,
            "dispositions": {
                crate::decisions::legacy_finding_key(&row):
                    { "state": "Confirmed", "reason": "", "bucket": "" },
            },
        }),
        "review",
    )
    .await;
}

/// A second inspection of the project: what an import of a run does to the store. The decision made
/// on the first shows as stale on its moved row, and its replacement links to it.
#[tokio::test]
async fn an_imported_inspection_shows_on_the_next_read_and_so_does_a_decision_on_a_moved_row() {
    let mut on = Screens::open(Saved::of(FEW)).await;
    // Every tenth finding moves: the first of the report does.
    let rows = on.saved.rows();
    let moves = rows
        .iter()
        .find(|f| f.path == "src/area0/file0.rs")
        .expect("the first row")
        .site_key
        .clone();
    let first = on
        .write(
            "a decision",
            "decisions",
            site(&moves, json!("confirmed"), ""),
            "review",
        )
        .await;
    let edit = on
        .write(
            "an edit",
            "edits",
            json!({ "key": moves, "field": "severity", "new": "low", "reason": "one caller" }),
            "review/sites",
        )
        .await;
    on.saved.inspect_again();
    on.follow("a new inspection", "review").await;
    let stale = on.shown["decisions"]["standings"]
        .as_array()
        .expect("standings")
        .iter()
        .find(|s| !s["stale"].is_null())
        .expect("the moved row waits for a decision")
        .clone();
    assert_eq!(stale["stale"]["decision_id"], first["decision"]["id"]);

    let key = stale["key"].as_str().expect("a key");
    let second = on
        .write(
            "its replacement",
            "decisions",
            site(key, json!("confirmed"), ""),
            "review",
        )
        .await;
    assert_eq!(second["decision"]["replaces"], first["decision"]["id"]);

    let edit_id = edit["edit"]["id"].as_str().expect("an id");
    on.write(
        "a stale edit made again on the moved row",
        &format!("edits/{edit_id}/reapply"),
        json!({}),
        "review/sites",
    )
    .await;

    // The same run imported again replaces the report in place.
    let latest = on
        .saved
        .state
        .inspections
        .latest(&on.saved.project_id)
        .expect("saved");
    let mut report = latest.report;
    report.findings.pop();
    on.saved
        .state
        .inspections
        .replace_report(&latest.id, report)
        .expect("written");
    on.follow("a run imported again", "review").await;

    let latest = on
        .saved
        .state
        .inspections
        .latest(&on.saved.project_id)
        .expect("saved");
    let mut report = latest.report;
    report.findings.pop();
    on.saved
        .state
        .inspections
        .update_latest_report(&on.saved.project_id, report)
        .expect("written");
    on.follow("an amended inspection", "review").await;
}

/// Where a moved row was comes from the earlier runs the reviewer worked on: an earlier run that is
/// imported again says another line, and undoing the last work on it drops the link.
#[tokio::test]
async fn a_change_to_the_earlier_run_shows_on_the_next_read_of_a_moved_row() {
    let mut on = Screens::open(Saved::of(FEW)).await;
    let earlier = on.saved.state.inspections.latest(&on.saved.project_id);
    let earlier = earlier.expect("saved");
    let moves = earlier
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/area0/file0.rs")
        .expect("the first row")
        .site_key
        .clone();
    let decided = on
        .write(
            "a decision",
            "decisions",
            site(&moves, json!("confirmed"), ""),
            "review",
        )
        .await;
    on.saved.inspect_again();
    on.follow("a new inspection", "review").await;

    let mut report = earlier.report;
    for f in &mut report.findings {
        f.line += 1;
    }
    on.saved
        .state
        .inspections
        .replace_report(&earlier.id, report)
        .expect("written");
    on.follow("the earlier run imported again", "review/sites")
        .await;

    on.write(
        "the undo of the last work on the earlier run",
        &format!("decisions/{}/revoke", decision_id(&decided)),
        json!({}),
        "review/sites",
    )
    .await;
}

/// Two windows on one server: a decision made in one is on the next read of the other, for the
/// latest inspection and for an earlier one kept beside it.
#[tokio::test]
async fn a_second_window_reads_the_first_ones_decision() {
    let saved = Saved::of(FEW);
    let first = saved
        .state
        .inspections
        .latest(&saved.project_id)
        .expect("saved")
        .id;
    saved.inspect_again();
    let other = crate::router(saved.state.clone());
    let earlier = format!("review?inspection={first}");
    let confirmed = |shell: &str| {
        let shell: Value = serde_json::from_str(shell).expect("JSON");
        shell["counts"]["confirmed"].as_u64().expect("a count")
    };
    for path in ["review", earlier.as_str()] {
        let (_, shell) = saved.call_on(&other, "GET", path, None).await;
        assert_eq!(confirmed(&shell), 0, "{path}");
    }
    // A key both inspections hold.
    let key = saved.rows()[1].site_key.clone();
    let done = saved
        .send("decisions", site(&key, json!("confirmed"), ""))
        .await;
    for path in ["review", earlier.as_str()] {
        let (_, shell) = saved.call_on(&other, "GET", path, None).await;
        assert_eq!(confirmed(&shell), 1, "{path}");
    }
    let undo = format!("decisions/{}/revoke", decision_id(&done));
    let (status, reply) = saved.call_on(&other, "POST", &undo, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    for path in ["review", earlier.as_str()] {
        let (_, shell) = saved.call("GET", path, None).await;
        assert_eq!(confirmed(&shell), 0, "{path}");
    }
}

/// A ruling on a rule's standard is in the decision store too: the review is built again.
#[tokio::test]
async fn a_ruling_on_a_standard_builds_the_review_again() {
    use camerata_api_types::decisions::{PostStandardReq, StandardChoice};
    let saved = Saved::of(FEW);
    let run = saved
        .state
        .inspections
        .latest(&saved.project_id)
        .expect("saved")
        .id;
    let review = || super::review(&saved.state, &saved.project_id, &run).expect("a review");
    assert!(review().reviewed().standards().is_empty());
    let ruling = saved
        .state
        .decisions
        .record_standard(
            &saved.project_id,
            &PostStandardReq {
                seen_ruling: None,
                repo: "acme/service-01".to_string(),
                rule_id: saved.big_rule.clone(),
                choice: StandardChoice::LeaveToClient,
                reason: "theirs to pick".to_string(),
            },
            "reviewer",
            crate::decisions::DecisionCtx {
                run_id: &run,
                engine_version: "0.0.0-test",
                now: "2026-11-03T10:00:00Z",
            },
        )
        .expect("recorded");
    assert_eq!(review().reviewed().standards().len(), 1);
    saved
        .state
        .decisions
        .revoke_standard(&saved.project_id, &ruling.id, "2026-11-03T11:00:00Z")
        .expect("revoked");
    assert!(review().reviewed().standards().is_empty());
}

/// The rules' kept file is damaged while the review is kept: the next read says so and shows no
/// rule data, as it did when every read opened the file.
#[tokio::test]
async fn damaged_rules_are_seen_on_the_next_read() {
    let saved = Saved::of(FEW);
    let store = &saved.state.inspections;
    // A row that cites no known rule, up for escalation: whether the line reads it as held turns
    // on the rules.
    let mut report = store.latest(&saved.project_id).expect("saved").report;
    report.findings[0].rule_id = "AI-NOT-IN-THE-LIBRARY".to_string();
    report.normalize_loaded();
    let uncited = report
        .findings
        .iter()
        .find(|f| f.rule_id == "AI-NOT-IN-THE-LIBRARY")
        .expect("the row");
    let candidate = serde_json::from_value(json!({
        "key": uncited.site_key,
        "node_id": uncited.group_path[1],
        "reason": "conflicting_verdicts",
        "severity": "high",
        "stage2_severity": "high",
        "stage2_rank": 1,
        "global_rank": 1,
        "slot": 1,
        "escalated": false,
        "over_budget_reason": null,
        "why": "two reviewers disagree",
    }))
    .expect("a candidate");
    let tree = report.tree.as_mut().expect("a tree");
    tree.candidates.push(candidate);
    store
        .update_latest_report(&saved.project_id, report)
        .expect("written");
    let held = |saved: &Saved| {
        let latest = saved.state.inspections.latest(&saved.project_id);
        let id = latest.expect("saved").id;
        let kept = super::review(&saved.state, &saved.project_id, &id).expect("a review");
        let tree = kept.sealed().tree.as_ref().expect("a tree");
        tree.candidates.iter().any(|c| c.held)
    };
    let mut on = Screens::open(saved).await;
    assert!(on.shown["review/export-gate"]["corpus_problem"].is_null());
    assert!(held(&on.saved), "it cites no rule of the library");
    let store = &on.saved.state.inspections;
    let digest = store
        .latest(&on.saved.project_id)
        .and_then(|e| e.rule_digest)
        .expect("kept with its rules");
    let file = store.rule_snapshot_path(&digest).expect("on disk");
    let good = std::fs::read(&file).expect("read");
    std::fs::write(&file, b"{ not a snapshot").expect("damaged");
    on.follow("damage to the rules", "review/export-gate").await;
    assert!(on.shown["review/export-gate"]["corpus_problem"].is_string());
    assert!(!held(&on.saved), "nothing to cite against");
    std::fs::write(&file, good).expect("restored");
    on.follow("the repair", "review/export-gate").await;
    assert!(on.shown["review/export-gate"]["corpus_problem"].is_null());
}

/// The Engine Check's file is damaged while the review is kept: the next review says so, and so
/// does the one after the repair, as when every read opened the file.
#[tokio::test]
async fn a_damaged_verdict_file_is_seen_on_the_next_read() {
    let saved = Saved::of(FEW);
    let lane = saved.read("review/engine-check").await;
    let card = lane["cards"][0]["site"]["site_key"]
        .as_str()
        .expect("a card");
    let segment: String = card.bytes().map(|b| format!("%{b:02X}")).collect();
    saved
        .send(
            &format!("review/engine-check/{segment}"),
            json!({ "right": true }),
        )
        .await;
    let unreadable = || {
        let latest = saved
            .state
            .inspections
            .latest(&saved.project_id)
            .expect("saved");
        let kept = super::review(&saved.state, &saved.project_id, &latest.id).expect("a review");
        kept.reviewed().engine_check().unreadable_file().is_some()
    };
    assert!(!unreadable());
    let file = saved
        .state
        .engine_check
        .file_for(&saved.project_id)
        .expect("on disk");
    let good = std::fs::read(&file).expect("read");
    std::fs::write(&file, b"{ not verdicts").expect("damaged");
    assert!(unreadable(), "the release gate refuses the export on this");
    std::fs::write(&file, good).expect("restored");
    assert!(!unreadable(), "and so is the repair");
}

/// Stores that keep nothing on disk have no file to ask: the store itself says it was changed.
#[tokio::test]
async fn a_verdict_in_a_store_without_a_file_shows_on_the_next_read() {
    let saved = Saved::in_memory(FEW);
    let lane = saved.read("review/engine-check").await;
    let card = lane["cards"][0]["site"]["site_key"]
        .as_str()
        .expect("a card");
    let segment: String = card.bytes().map(|b| format!("%{b:02X}")).collect();
    let verdict = json!({ "right": true });
    saved
        .send(&format!("review/engine-check/{segment}"), verdict)
        .await;
    let after = saved.read("review/engine-check").await;
    assert!(lane["cards"][0]["verdict"].is_null());
    assert_eq!(after["cards"][0]["verdict"]["right"], true, "{after}");
}

/// Reads with nothing changed between them share one build, and a decision costs one more, over the
/// same sealed report.
#[tokio::test]
async fn unchanged_reads_share_one_build_and_a_decision_never_seals_the_report_again() {
    let saved = Saved::of(FEW);
    everything(&saved, &saved.app).await;
    everything(&saved, &saved.app).await;
    let kept = &saved.state.kept_reviews;
    assert_eq!((kept.builds(), kept.seals()), (1, 1), "twenty reads");
    let key = saved.rows()[0].site_key.clone();
    saved
        .send("decisions", site(&key, json!("confirmed"), ""))
        .await;
    everything(&saved, &saved.app).await;
    assert_eq!(
        (kept.builds(), kept.seals()),
        (2, 1),
        "a decision, ten reads"
    );
}

/// The Tree lane reads three sub-groups at a time: they wait for one build.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reads_that_arrive_together_share_one_build() {
    let saved = Saved::of(FEW);
    let mut together = tokio::task::JoinSet::new();
    for path in ["review", "review/tree", "review/export-gate", "decisions"] {
        let (app, uri) = (
            saved.app.clone(),
            format!("/api/projects/{}/{path}", saved.project_id),
        );
        together.spawn(async move {
            use tower::ServiceExt;
            let request = axum::http::Request::builder()
                .uri(uri)
                .body(axum::body::Body::empty())
                .expect("a request");
            app.oneshot(request).await.expect("a reply").status()
        });
    }
    while let Some(status) = together.join_next().await {
        assert_eq!(status.expect("the read ran"), StatusCode::OK);
    }
    assert_eq!(saved.state.kept_reviews.builds(), 1);
}

/// A write that lands while a review is being built is on the next read: the review built from the
/// stores as they were is kept under the stamps it started from.
#[tokio::test]
async fn a_review_built_before_a_write_is_never_served_after_it() {
    let saved = Saved::of(FEW);
    let run = saved
        .state
        .inspections
        .latest(&saved.project_id)
        .expect("saved")
        .id;
    let old = super::review(&saved.state, &saved.project_id, &run).expect("a review");
    let key = saved.rows()[0].site_key.clone();
    saved
        .send("decisions", site(&key, json!("confirmed"), ""))
        .await;
    let new = super::review(&saved.state, &saved.project_id, &run).expect("a review");
    assert_eq!(old.reviewed().records().len(), 0);
    assert_eq!(new.reviewed().records().len(), 1);
}

/// #559: a client export that finds the quoted code gone records a hold and changes nothing else.
/// The next read of every screen shows it, and shows it gone once a later export no longer finds
/// it. An export that finds the same holds again costs no build.
#[tokio::test]
async fn a_hold_the_export_recheck_records_shows_on_the_next_read() {
    let mut on = Screens::open(Saved::of(FEW)).await;
    let key = on.keys()[0].clone();
    let found = vec![crate::export_recheck::FoundHold {
        key: key.clone(),
        path: "src/a.rs".to_string(),
        reason: "the quoted code is not near its line".to_string(),
        sites: Vec::new(),
    }];
    let (holds, id) = (
        on.saved.state.recheck_holds().clone(),
        on.saved.project_id.clone(),
    );

    holds
        .sync(&id, &found, "2026-12-20T10:00:00Z")
        .expect("recorded");
    on.follow("a hold found at export", "review/export-gate")
        .await;
    let held = |shown: &BTreeMap<String, Value>| {
        shown["review/export-gate"]["held"]
            .as_array()
            .expect("the held rows")
            .iter()
            .any(|h| h["key"] == key.as_str() && h["reason"] == "evidence_unverified")
    };
    assert!(held(&on.shown), "the gate holds the row");

    let builds = on.saved.state.kept_reviews.builds();
    holds
        .sync(&id, &found, "2026-12-20T11:00:00Z")
        .expect("nothing new");
    everything(&on.saved, &on.saved.app).await;
    assert_eq!(
        on.saved.state.kept_reviews.builds(),
        builds,
        "the same holds again change nothing"
    );

    holds
        .sync(&id, &[], "2026-12-20T12:00:00Z")
        .expect("released");
    on.follow("a hold no longer found", "review/export-gate")
        .await;
    assert!(!held(&on.shown), "the gate lets the row go");
}

/// Nothing of a deleted project stays in memory, and no more than [`super::KEPT`] reviews do.
#[tokio::test]
async fn a_deleted_project_is_forgotten_and_old_reviews_give_way() {
    let saved = Saved::of(FEW);
    for _ in 0..super::KEPT {
        saved.inspect_again();
    }
    let kept = &saved.state.kept_reviews;
    for entry in saved.state.inspections.list(&saved.project_id) {
        super::review(&saved.state, &saved.project_id, &entry.id).expect("a review");
    }
    assert_eq!(super::locked(&kept.slots).len(), super::KEPT);
    kept.forget_project("another project");
    assert!(kept.holds(&saved.project_id));
    kept.forget_project(&saved.project_id);
    assert!(!kept.holds(&saved.project_id));
}

/// The earlier decision each row of the latest inspection waits with, as the screens read it.
fn waiting(saved: &Saved) -> BTreeMap<String, String> {
    let latest = saved.state.inspections.latest(&saved.project_id);
    let kept = super::review(&saved.state, &saved.project_id, &latest.expect("saved").id)
        .expect("a review");
    let sites = kept.standings().sites.into_iter();
    sites
        .filter_map(|s| s.stale.map(|d| (s.key, d.decision_id)))
        .collect()
}

/// `body` from a screen that shows no decision on the row, and `earlier` as the one that waits. Said
/// here, so that the helper does not read it from the server: these tests count the reads.
fn shown(mut body: Value, earlier: Option<&String>) -> Value {
    body["seen_decision"] = json!("");
    body["replaces"] = json!(earlier);
    body
}

/// Confirm all posts one decision a row (#1103). None of these rows moved, so none of the posts
/// works the reviewed report out: only the screen's next read does, once.
#[tokio::test]
async fn confirm_all_never_works_the_reviewed_report_out_for_rows_that_did_not_move() {
    let on = Screens::open(Saved::of(FEW)).await;
    let kept = &on.saved.state.kept_reviews;
    let before = kept.builds();
    let keys = on.keys();
    for key in &keys {
        on.saved
            .send("decisions", shown(site(key, json!("confirmed"), ""), None))
            .await;
    }
    assert_eq!(kept.builds() - before, 0, "{} posts", keys.len());
    let shell = on.saved.read("review").await;
    assert_eq!(shell["counts"]["confirmed"], keys.len());
    assert_eq!(kept.builds() - before, 1, "the next read");
}

/// Confirm all on rows that moved since they were decided: each decision still names the one it
/// replaces and the reviewed report is worked out once for all of them.
#[tokio::test]
async fn confirm_all_on_moved_rows_works_the_reviewed_report_out_once() {
    let on = Screens::open(Saved::of(FEW)).await;
    for key in on.keys() {
        on.saved
            .send("decisions", site(&key, json!("confirmed"), ""))
            .await;
    }
    on.saved.inspect_again();
    let mut waiting = waiting(&on.saved);
    assert_eq!(waiting.len(), 30, "one row in ten moved");
    let kept = &on.saved.state.kept_reviews;
    let before = kept.builds();
    let (last, earlier_on_last) = waiting.pop_last().expect("moved rows");
    for (key, earlier) in &waiting {
        let req = shown(site(key, json!("tech_debt_later"), ""), Some(earlier));
        let done = on.saved.send("decisions", req).await;
        assert_eq!(done["decision"]["replaces"], json!(earlier), "{key}");
    }
    assert!(
        kept.builds() - before <= 1,
        "{} posts, {} builds",
        waiting.len(),
        kept.builds() - before
    );

    // A false positive can move rows (what it carried becomes rows of its own): the next moved row
    // is asked about on the report as it is after it.
    let (other, _) = waiting.first_key_value().expect("a moved row");
    let ruled_out = site(other, json!("false_positive"), "checked by the caller");
    on.saved.send("decisions", ruled_out).await;
    let before = kept.builds();
    let req = shown(site(&last, json!("confirmed"), ""), Some(&earlier_on_last));
    on.saved.send("decisions", req).await;
    assert_eq!(kept.builds() - before, 1);
}

/// The question a post asks of one row has the answer the screens read, after every kind of change
/// that can take the row's earlier decision away or give it back.
#[tokio::test]
async fn the_decision_waiting_on_one_row_is_the_one_the_screens_show() {
    let saved = Saved::of(FEW);
    let first = saved.rows();
    let moving: Vec<_> = first
        .iter()
        .filter(|f| f.rule_id == saved.big_rule)
        .take(60)
        .cloned()
        .collect();
    for f in &moving {
        saved
            .send("decisions", site(&f.site_key, json!("confirmed"), ""))
            .await;
    }
    saved.inspect_again();

    // The second run threw out a row at the old place of one moved row.
    let shown = waiting(&saved);
    let from: BTreeMap<String, String> = {
        let latest = saved.state.inspections.latest(&saved.project_id);
        let kept = super::review(&saved.state, &saved.project_id, &latest.expect("saved").id)
            .expect("a review");
        let links = kept.moved.0.iter();
        links
            .filter(|l| shown.contains_key(&l.new_key))
            .map(|l| (l.new_key.clone(), l.old_key.clone()))
            .collect()
    };
    let row_at = |key: &str| {
        let old = &from[key];
        moving
            .iter()
            .find(|f| f.site_key == *old)
            .expect("the row before it moved")
            .clone()
    };
    let moved: Vec<&String> = shown.keys().collect();
    assert!(moved.len() >= 5, "{}", moved.len());
    let latest = saved.state.inspections.latest(&saved.project_id);
    let latest = latest.expect("saved");
    let mut report = latest.report;
    let mut thrown = row_at(moved[0]);
    crate::engine_discard::mark(&mut thrown, "the caller checks the value first");
    report.discarded.push(thrown);
    saved
        .state
        .inspections
        .replace_report(&latest.id, report)
        .expect("written");

    let same = |after: &str| {
        let shown = waiting(&saved);
        for f in saved.rows() {
            let one =
                super::stale_waiting_on(&saved.state, &saved.project_id, &latest.id, &f.site_key);
            assert_eq!(one.as_ref(), shown.get(&f.site_key), "after {after}");
        }
        shown.len()
    };
    let count = same("the new run");
    assert_eq!(
        count,
        moved.len() - 1,
        "a row is still there in the thrown-out list"
    );

    let restored = saved
        .send(
            "decisions",
            site(&from[moved[0]], json!("engine_restored"), "it is real"),
        )
        .await;
    assert_eq!(same("a row put back at the old place"), count);
    let undo = format!("decisions/{}/revoke", decision_id(&restored));
    saved.send(&undo, json!({})).await;
    assert_eq!(same("its undo"), count);

    let old = row_at(moved[1]);
    saved
        .send(
            "added-findings",
            json!({
                "repo": old.repo, "path": old.path, "line": old.line, "rule_id": old.rule_id,
                "severity": "medium", "snippet": old.snippet, "headline": "It is still here",
                "detail": "Read by hand.", "kind": { "kind": "defect" }, "reason": "read by hand",
            }),
        )
        .await;
    assert_eq!(same("a finding added at the old place"), count - 1);

    let decided = saved
        .send("decisions", site(moved[2], json!("confirmed"), ""))
        .await;
    assert_eq!(same("a decision"), count - 2);
    let undo = format!("decisions/{}/revoke", decision_id(&decided));
    saved.send(&undo, json!({})).await;
    assert_eq!(same("an undo"), count - 1);
    saved
        .send(
            "decisions",
            site(moved[3], json!("false_positive"), "checked by the caller"),
        )
        .await;
    assert_eq!(same("a false positive"), count - 2);

    let entry = saved.state.inspections.latest(&saved.project_id);
    let mut report = entry.expect("saved").report;
    report.findings.retain(|f| f.site_key != *moved[4]);
    saved
        .state
        .inspections
        .replace_report(&latest.id, report)
        .expect("written");
    assert_eq!(same("the run imported again without the row"), count - 3);
}

/// A ruling that lands while the review is built and is undone afterwards leaves nothing behind:
/// the rows read with it in force are not kept as the rows without it.
#[tokio::test]
async fn a_ruling_made_during_a_build_and_undone_leaves_no_row_behind() {
    let saved = Saved::of(FEW);
    let latest = saved.state.inspections.latest(&saved.project_id);
    let latest = latest.expect("saved");
    let mut report = latest.report;
    // A false positive on this row makes the other rule it matches a row of its own.
    let other_rule = report.findings.last().expect("a row").rule_id.clone();
    let host = &mut report.findings[0];
    host.also_matches = vec![other_rule];
    let host = host.site_key.clone();
    saved
        .state
        .inspections
        .replace_report(&latest.id, report)
        .expect("written");

    let rows = || {
        let slot = saved.state.kept_reviews.slot(&saved.project_id, &latest.id);
        let mut held = super::locked(&slot.held);
        super::members(&saved.state, &saved.project_id, &latest.id, &mut held)
            .expect("the rows")
            .clone()
    };
    let project = saved.project_id.clone();
    let ruling = site(&host, json!("false_positive"), "checked by the caller");
    *super::locked(&saved.state.kept_reviews.meanwhile) = Some(Box::new(move |state| {
        let req = serde_json::from_value(ruling).expect("a decision");
        state
            .decisions
            .record_site(
                &project,
                &req,
                crate::decisions::DecisionCtx {
                    run_id: "run",
                    engine_version: "1",
                    now: "2026-12-01T10:00:00Z",
                },
            )
            .expect("recorded");
    }));
    let with = rows();
    let made = saved.state.decisions.active(&saved.project_id);
    assert_eq!(made.len(), 1, "the other request wrote during the build");
    let undo = format!("decisions/{}/revoke", made[0].id);
    saved.send(&undo, json!({})).await;

    let after = rows();
    saved.state.kept_reviews.forget_project(&saved.project_id);
    let fresh = rows();
    assert_ne!(with, fresh, "the ruling moves a row");
    assert_eq!(after, fresh);
}
