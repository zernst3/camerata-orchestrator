#![allow(clippy::unwrap_used)]
//! No decision is lost (#1713): two windows on one project, each deciding over what it last read,
//! through the real routes. The server never puts a decision over one its sender has not seen. The
//! refusal says in plain words which rows were decided elsewhere and what they are now, and after
//! reading again the same decision goes through.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

fn row(path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: "PLAIN-1".to_string(),
        severity: "medium".to_string(),
        snippet: snippet.to_string(),
        detail: format!("Title {line} \u{2014} The call trusts the caller here."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

fn three_rows() -> Vec<Finding> {
    vec![
        row("src/a.rs", 1, "let a = one();"),
        row("src/b.rs", 2, "let b = two();"),
        row("src/c.rs", 3, "let c = three();"),
    ]
}

/// The project as the server holds it.
struct Project {
    state: AppState,
    app: axum::Router,
    id: String,
    /// The sub-group and the Fix that hold every row.
    group: String,
    fix: String,
}

impl Project {
    fn new() -> Self {
        Self::on(AppState::seeded())
    }

    /// The server is stopped and started again on the same data.
    fn restarted(&self, dir: &std::path::Path) -> Self {
        let state = AppState::from_data_dir(dir);
        Self {
            app: router(state.clone()),
            state,
            id: self.id.clone(),
            group: self.group.clone(),
            fix: self.fix.clone(),
        }
    }

    fn on(state: AppState) -> Self {
        let id = state
            .projects()
            .create("P", vec!["acme/app".to_string()])
            .unwrap()
            .id;
        let app = router(state.clone());
        let mut project = Self {
            state,
            app,
            id,
            group: String::new(),
            fix: String::new(),
        };
        project.inspect(three_rows(), "2026-11-02T10:00:00Z");
        project
    }

    /// An inspection ends with `rows`.
    fn inspect(&mut self, rows: Vec<Finding>, at: &str) -> InspectionEntry {
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        report.findings = rows;
        report.provenance.started_at = at.to_string();
        report.provenance.finished_at = at.to_string();
        let entry = self
            .state
            .inspections()
            .append(InspectionEntry::from_report(
                &self.id,
                report,
                InspectionKind::Full,
            ))
            .unwrap();
        keep_bundled_rules(&self.state, &self.id);
        self.group = entry.report.findings[0].group_path[2].clone();
        self.fix = entry.report.tree.as_ref().unwrap().fixes[0].node_id();
        entry
    }

    async fn call(&self, method: &str, tail: &str, body: Option<Value>) -> (StatusCode, Value) {
        let uri = format!("/api/projects/{}/{tail}", self.id);
        let mut req = Request::builder().method(method).uri(uri);
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        let sent = self.app.clone().oneshot(req.body(body).unwrap());
        let resp = sent.await.unwrap();
        let status = resp.status();
        let bytes = http_body_util::BodyExt::collect(resp.into_body());
        let bytes = bytes.await.unwrap().to_bytes();
        let said = String::from_utf8_lossy(&bytes).into_owned();
        (status, serde_json::from_str(&said).unwrap_or(json!(said)))
    }

    /// A window opens, or reads again: it shows the rows as they are now.
    async fn window(&self) -> Window {
        let node: String = self
            .group
            .bytes()
            .map(|b| match b.is_ascii_alphanumeric() {
                true => (b as char).to_string(),
                false => format!("%{b:02X}"),
            })
            .collect();
        let tail = format!("review/sites?node={node}");
        let (status, page) = self.call("GET", &tail, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        Window {
            rows: page["rows"].as_array().unwrap().clone(),
        }
    }

    async fn send(&self, body: Value) -> (StatusCode, Value) {
        self.call("POST", "decisions", Some(body)).await
    }

    /// The same, for a request that must be taken. Returns the record's id.
    async fn taken(&self, body: Value) -> String {
        let (status, said) = self.send(body).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        said["decision"]["id"].as_str().unwrap().to_string()
    }

    async fn undo(&self, id: &str, body: Value) -> (StatusCode, Value) {
        let tail = format!("decisions/{id}/revoke");
        self.call("POST", &tail, Some(body)).await
    }

    /// What stands on each row, in the order of the paths.
    async fn stands(&self) -> [Value; 3] {
        let now = self.window().await;
        ["src/a.rs", "src/b.rs", "src/c.rs"].map(|p| now.row(p)["decision"]["state"].clone())
    }
}

/// The rows as one window last read them.
struct Window {
    rows: Vec<Value>,
}

impl Window {
    fn row(&self, path: &str) -> &Value {
        self.rows.iter().find(|r| r["path"] == path).unwrap()
    }

    fn key(&self, path: &str) -> String {
        self.row(path)["site_key"].as_str().unwrap().to_string()
    }

    fn seen(row: &Value) -> Value {
        json!(row["decision"]["id"].as_str().unwrap_or_default())
    }

    fn decide(&self, path: &str, state: &str, reason: &str) -> Value {
        let row = self.row(path);
        json!({
            "scope": "site", "key": row["site_key"], "state": state, "reason": reason,
            "seen_decision": Self::seen(row),
        })
    }

    fn decide_all(&self, node: &str, state: &str, reason: &str) -> Value {
        let seen: Vec<Value> = self
            .rows
            .iter()
            .map(|r| {
                json!({ "key": r["site_key"], "held": !r["held"].is_null(),
                        "decision": Self::seen(r) })
            })
            .collect();
        json!({ "scope": { "node": node }, "state": state, "reason": reason, "seen_members": seen })
    }
}

/// The rules the inspection ran with, as the decision routes read them (#560).
fn keep_bundled_rules(state: &AppState, project: &str) {
    static RULES: std::sync::OnceLock<camerata_rules::RuleSet> = std::sync::OnceLock::new();
    let load = || {
        let path = camerata_rules::corpus_path();
        let rules = camerata_rules::load_corpus_lenient(&path);
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        runtime.unwrap().block_on(rules).0
    };
    let rules = RULES.get_or_init(|| std::thread::spawn(load).join().unwrap());
    let kept = state.inspections().attach_rule_snapshot(project, rules);
    assert!(kept.unwrap());
}

/// The refusal names the rows with what they are now, in plain words.
fn assert_refused(answer: (StatusCode, Value), names: &[&str]) {
    let (status, said) = answer;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "decision_changed", "{said}");
    let message = said["message"].as_str().unwrap();
    for name in names {
        assert!(message.contains(name), "{name} in {message}");
    }
    assert!(message.contains("Decided elsewhere"), "{message}");
    assert!(!message.contains(['\u{2014}', '\u{2013}']), "{message}");
}

// ── a group, a Fix ────────────────────────────────────────────────────────────────────────

/// A group or Fix decision over rows that another window's group decision covered meanwhile: none
/// of them is replaced, all are named, and after a new look the decision goes through.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_never_replaces_what_another_window_decided_meanwhile() {
    for by_fix in [false, true] {
        let p = Project::new();
        let node = if by_fix { &p.fix } else { &p.group };
        let (first, second) = (p.window().await, p.window().await);
        p.taken(second.decide_all(&p.group, "tech_debt_later", "next quarter"))
            .await;
        let late = first.decide_all(node, "confirmed", "all of them");
        let refused = p.send(late).await;
        let words = refused.1["message"].as_str().unwrap().to_string();
        let now = "is Tech debt, later now";
        assert_refused(
            refused,
            &[
                &format!("src/a.rs:1 {now}"),
                &format!("src/c.rs:3 {now}"),
                "changed since you opened it",
            ],
        );
        assert!(
            words.starts_with(if by_fix { "This Fix" } else { "This group" }),
            "{words}"
        );
        assert_eq!(p.stands().await, ["tech_debt_later"; 3].map(Value::from));

        let looked = p.window().await;
        p.taken(looked.decide_all(node, "confirmed", "all of them"))
            .await;
        assert_eq!(p.stands().await, ["confirmed"; 3].map(Value::from));
    }
}

/// A row that waits for a ruling of its own is ruled on in the other window, so it waits no longer.
/// The refusal names it too, and not only that something changed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_names_the_critical_row_ruled_on_elsewhere() {
    let mut p = Project::new();
    let mut rows = three_rows();
    rows[0].severity = "critical".to_string();
    p.inspect(rows, "2026-11-03T10:00:00Z");
    let (first, second) = (p.window().await, p.window().await);
    assert!(!first.row("src/a.rs")["held"].is_null(), "it waits");
    p.taken(second.decide("src/a.rs", "false_positive", "never called"))
        .await;
    let late = first.decide_all(&p.group, "confirmed", "all of them");
    assert_refused(p.send(late).await, &["src/a.rs:1 is False positive now"]);

    let looked = p.window().await;
    p.taken(looked.decide_all(&p.group, "confirmed", "all of them"))
        .await;
    let now = ["false_positive", "confirmed", "confirmed"].map(Value::from);
    assert_eq!(p.stands().await, now);
}

/// The other window took its decision back: the rows are not what this window saw either.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_over_rows_that_were_taken_back_elsewhere_is_refused() {
    let p = Project::new();
    let before = p.window().await;
    let id = p
        .taken(before.decide_all(&p.group, "tech_debt_later", "next quarter"))
        .await;
    let (first, _second) = (p.window().await, p.window().await);
    assert_eq!(p.undo(&id, json!({})).await.0, StatusCode::OK);
    assert_refused(
        p.send(first.decide_all(&p.group, "confirmed", "after all"))
            .await,
        &["src/a.rs:1 is Unresolved now"],
    );
    assert_eq!(p.stands().await, [Value::Null, Value::Null, Value::Null]);
}

/// Several windows decide the whole group at the same moment, each over the same reading. One of
/// them is stored and the others are told, whatever the order they arrive in.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial(process_env)]
async fn of_several_group_decisions_at_the_same_moment_one_is_stored() {
    let p = std::sync::Arc::new(Project::new());
    let window = p.window().await;
    let sent: Vec<_> = (0..8)
        .map(|i| {
            let body = window.decide_all(&p.group, "confirmed", &format!("window {i}"));
            let p = p.clone();
            tokio::spawn(async move { p.send(body).await })
        })
        .collect();
    let mut taken = 0;
    for answer in sent {
        let (status, said) = answer.await.unwrap();
        match status {
            StatusCode::OK => taken += 1,
            _ => assert_eq!(said["code"], "decision_changed", "{said}"),
        }
    }
    assert_eq!(taken, 1);
    let (_, all) = p.call("GET", "decisions", None).await;
    assert_eq!(all["decisions"].as_array().unwrap().len(), 4, "{all}");
}

/// The answer to a group decision was lost, so the window sends it again: it is the decision that
/// is there, and it is written once. What happens after it was taken back is in
/// [`a_decision_that_was_taken_back_is_not_put_back_by_a_late_request`].
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_sent_again_after_a_lost_answer_is_stored_once() {
    let p = Project::new();
    let mut sent = p
        .window()
        .await
        .decide_all(&p.group, "confirmed", "all of them");
    sent["decided_at"] = json!("2026-11-03T09:00:00Z");
    let (_, first) = p.send(sent.clone()).await;
    let (status, again) = p.send(sent.clone()).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(first, again);
    assert_eq!(first["decision"]["decided_at"], "2026-11-03T09:00:00Z");
    let (_, all) = p.call("GET", "decisions", None).await;
    assert_eq!(all["decisions"].as_array().unwrap().len(), 4, "{all}");
}

/// The reviewer gave up on a request and took the decision back, and then the request arrives: it
/// puts nothing back, whatever it decides and also after a restart. Decided again it stands.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_decision_that_was_taken_back_is_not_put_back_by_a_late_request() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::on(AppState::from_data_dir(dir.path()));
    let w = p.window().await;
    let merged = json!({ "merged_into": w.key("src/b.rs") });
    let mut merge = w.decide("src/a.rs", "confirmed", "same cause");
    merge["state"] = merged;
    for (n, mut sent) in [
        w.decide_all(&p.group, "ignored", "accepted"),
        w.decide_all(&p.fix, "ignored", "accepted"),
        merge,
        w.decide("src/a.rs", "confirmed", ""),
    ]
    .into_iter()
    .enumerate()
    {
        sent["decided_at"] = json!(format!("2026-11-03T09:0{n}:00Z"));
        let id = p.taken(sent.clone()).await;
        p.undo(&id, json!({})).await;
        p = p.restarted(dir.path());
        let (_, before) = p.call("GET", "decisions", None).await;
        let (status, said) = p.send(sent.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{said}");
        assert_eq!(said["code"], "already_taken_back", "{said}");
        let message = said["message"].as_str().unwrap();
        assert!(message.contains("taken back before"), "{message}");
        let (_, after) = p.call("GET", "decisions", None).await;
        assert_eq!(before["decisions"], after["decisions"]);
        assert_eq!(p.stands().await, [Value::Null, Value::Null, Value::Null]);

        sent["decided_at"] = json!(format!("2026-11-03T09:0{n}:30Z"));
        let again = p.taken(sent).await;
        assert!(!p.stands().await[0].is_null(), "decided again it stands");
        p.undo(&again, json!({})).await;
    }
}

/// The late request of a group decision that was taken back, when the group is gone too: it is told
/// that it was taken back, not that there is no such group.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_late_group_decision_that_was_taken_back_says_so_when_the_group_is_gone_too() {
    let mut p = Project::new();
    let mut sent = p.window().await.decide_all(&p.group, "ignored", "accepted");
    sent["decided_at"] = json!("2026-11-03T09:00:00Z");
    let id = p.taken(sent.clone()).await;
    p.undo(&id, json!({})).await;
    let mut other = row("src/z.rs", 9, "let z = nine();");
    other.rule_id = "PLAIN-2".to_string();
    p.inspect(vec![other], "2026-11-04T10:00:00Z");
    let (status, said) = p.send(sent.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "already_taken_back", "{said}");
    // The group is gone indeed: the same decision made anew is refused for that.
    sent["decided_at"] = json!("2026-11-03T09:00:30Z");
    assert_eq!(p.send(sent).await.1["code"], "unknown_node");
}

/// What the server says of a group that is gone and of a decision that is gone is for a reviewer.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_names_no_part_of_the_program() {
    let p = Project::new();
    let (_, group) = p
        .send(p.window().await.decide_all("sub:X/0", "confirmed", "all"))
        .await;
    let apply = "decisions/dec-000002/apply-to-kept";
    let (_, apply) = p.call("POST", apply, Some(json!({ "seen": [] }))).await;
    assert_eq!(
        group["message"],
        "This group is not in the latest inspection."
    );
    assert_eq!(apply["message"], "This decision is not there any more.");
}

/// The server restarts between two requests: what a window saw is still compared with what is
/// there, and a decision whose answer was lost with the server is known again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_restart_in_between_loses_no_decision() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::on(AppState::from_data_dir(dir.path()));
    let (first, second) = (p.window().await, p.window().await);
    let mut sent = second.decide_all(&p.group, "tech_debt_later", "next quarter");
    sent["decided_at"] = json!("2026-11-03T09:00:00Z");
    let id = p.taken(sent.clone()).await;
    let p = p.restarted(dir.path());
    assert_eq!(p.taken(sent).await, id, "the same record");
    assert_refused(
        p.send(first.decide_all(&p.group, "confirmed", "all of them"))
            .await,
        &["src/a.rs:1 is Tech debt, later now"],
    );
    assert_refused(
        p.send(first.decide("src/b.rs", "confirmed", "")).await,
        &["src/b.rs:2 is Tech debt, later now"],
    );
    let p = p.restarted(dir.path());
    assert_eq!(p.stands().await, ["tech_debt_later"; 3].map(Value::from));
}

// ── one row, a merge ──────────────────────────────────────────────────────────────────────

/// A decision and a merge on a row that was decided elsewhere, from a window that shows it
/// undecided, and from a caller that says nothing about what it saw.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn no_decision_and_no_merge_is_put_over_one_the_sender_has_not_seen() {
    let p = Project::new();
    let (first, second) = (p.window().await, p.window().await);
    p.taken(second.decide("src/a.rs", "false_positive", "called by reflection"))
        .await;
    let names = ["src/a.rs:1 is False positive now"];
    assert_refused(
        p.send(first.decide("src/a.rs", "confirmed", "")).await,
        &names,
    );
    let mut silent = first.decide("src/a.rs", "confirmed", "");
    silent.as_object_mut().unwrap().remove("seen_decision");
    assert_refused(p.send(silent).await, &names);
    let mut merge = json!({
        "key": first.key("src/a.rs"), "target": first.key("src/b.rs"), "reason": "same cause",
        "seen_decision": "",
    });
    assert_refused(p.call("POST", "merge", Some(merge.clone())).await, &names);
    merge.as_object_mut().unwrap().remove("seen_decision");
    assert_refused(p.call("POST", "merge", Some(merge.clone())).await, &names);
    assert_eq!(p.stands().await[0], "false_positive");

    let looked = p.window().await;
    merge["seen_decision"] = Window::seen(looked.row("src/a.rs"));
    let (status, said) = p.call("POST", "merge", Some(merge)).await;
    assert_eq!(status, StatusCode::OK, "{said}");
}

// ── undo ──────────────────────────────────────────────────────────────────────────────────

/// This window's group decision is undone after another window ruled on one row by name: that
/// ruling stands, and the answer names the row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_undo_leaves_what_was_decided_since_and_says_so() {
    let p = Project::new();
    let first = p.window().await;
    let id = p
        .taken(first.decide_all(&p.group, "confirmed", "all of them"))
        .await;
    let second = p.window().await;
    p.taken(second.decide("src/b.rs", "ignored", "client accepts it"))
        .await;
    let (status, said) = p.undo(&id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(
        p.stands().await,
        [Value::Null, json!("ignored"), Value::Null]
    );
    let since = said["decided_since"].as_array().expect("which rows");
    assert_eq!(since.len(), 1, "{said}");
    assert_eq!(since[0]["place"], "src/b.rs:2");
    assert_eq!(since[0]["state"], "ignored");

    // The same undo again, from the other window: it is told what the row is now.
    let (status, said) = p.undo(&id, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(said["code"], "already_revoked", "{said}");
}

/// Back to Unresolved takes back what this window saw on the row and nothing made since.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn back_to_unresolved_never_takes_back_a_newer_decision() {
    let p = Project::new();
    let first = p.window().await;
    p.taken(first.decide_all(&p.group, "confirmed", "all of them"))
        .await;
    let looked = p.window().await;
    p.taken(looked.decide("src/a.rs", "ignored", "client accepts it"))
        .await;
    let first = p.window().await;
    let shown = Window::seen(first.row("src/a.rs"));
    let shown = shown.as_str().unwrap();
    let newer = p
        .taken(first.decide("src/a.rs", "false_positive", "called by reflection"))
        .await;
    let whole = json!({ "whole_row": true });
    assert_refused(
        p.undo(shown, whole.clone()).await,
        &["src/a.rs:1 is False positive now"],
    );
    assert_eq!(p.stands().await[0], "false_positive");

    // From a window that shows it, the row goes back in one step, and only that row.
    let (status, said) = p.undo(&newer, whole).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said["revoked"].as_array().unwrap().len(), 3, "{said}");
    assert_eq!(
        p.stands().await,
        [Value::Null, json!("confirmed"), json!("confirmed")]
    );
}

// ── the rows that kept their own decision ─────────────────────────────────────────────────

/// "Apply to them too" is about the decision each row had in the offer. Decided again elsewhere
/// since, the row keeps that and nothing is written.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn applying_a_group_decision_to_kept_rows_never_replaces_a_newer_one() {
    let p = Project::new();
    let w = p.window().await;
    p.taken(w.decide("src/a.rs", "ignored", "client accepts it"))
        .await;
    let w = p.window().await;
    let own = p
        .taken(w.decide("src/a.rs", "false_positive", "called by reflection"))
        .await;
    let w = p.window().await;
    let (status, group) = p
        .send(w.decide_all(&p.group, "confirmed", "all of them"))
        .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    let offered = group["kept"].clone();
    assert_eq!(
        offered,
        json!([{ "key": w.key("src/a.rs"), "decision": own }])
    );
    let apply = format!(
        "decisions/{}/apply-to-kept",
        group["decision"]["id"].as_str().unwrap()
    );
    let (status, said) = p.call("POST", &apply, Some(json!({}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");

    // The other window takes the row's last ruling back, and the one before is in force again.
    assert_eq!(p.undo(&own, json!({})).await.0, StatusCode::OK);
    let refused = p
        .call("POST", &apply, Some(json!({ "seen": offered })))
        .await;
    assert_refused(refused, &["src/a.rs:1 is Ignored now"]);
    assert_eq!(p.stands().await[0], "ignored");

    let looked = p.window().await;
    let seen =
        json!([{ "key": w.key("src/a.rs"), "decision": Window::seen(looked.row("src/a.rs")) }]);
    let (status, said) = p.call("POST", &apply, Some(json!({ "seen": seen }))).await;
    assert_eq!(
        (status, &said["replaced"]),
        (StatusCode::OK, &json!(1)),
        "{said}"
    );
    assert_eq!(p.stands().await[0], "confirmed");
}

// ── a new inspection in between ───────────────────────────────────────────────────────────

/// The first inspection's rows, with the first one moved a line and changed.
fn moved_rows() -> Vec<Finding> {
    let mut rows = three_rows();
    rows[0] = row("src/a.rs", 2, "let a = one(true);");
    rows
}

/// A decision waited while a new inspection ended and the row moved. The row it became was decided
/// meanwhile, so the late decision would lie where no screen shows it: it is refused, and says
/// where the row is now. On a row nobody decided it is stored and shown there as the earlier one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_late_decision_on_a_row_that_moved_is_never_dropped_without_a_word() {
    for decided in [false, true] {
        let mut p = Project::new();
        let run = p.state.inspections().latest(&p.id).unwrap().id;
        let mut late = p.window().await.decide("src/a.rs", "confirmed", "");
        late["run_id"] = json!(run);
        p.inspect(moved_rows(), "2026-11-03T10:00:00Z");
        if decided {
            let now = p.window().await;
            p.taken(now.decide("src/a.rs", "ignored", "client accepts it"))
                .await;
            assert_refused(p.send(late).await, &["src/a.rs:2 is Ignored now"]);
            continue;
        }
        p.taken(late).await;
        let now = p.window().await;
        let row = now.row("src/a.rs");
        assert_eq!(row["stale_decision"]["state"], "confirmed", "{row}");

        // A window that read the row before that shows no earlier decision: its own decision
        // would replace one it has not seen.
        let blind = now.decide("src/a.rs", "false_positive", "called by reflection");
        let (status, said) = p.send(blind.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{said}");
        assert_eq!(said["code"], "replaces_changed", "{said}");
        let mut named = blind;
        named["replaces"] = row["stale_decision"]["id"].clone();
        p.taken(named).await;
    }
}

/// The late decision and one on the row it moved to arrive at the same moment. Whichever is first,
/// the other one is refused or names it: never do both stand with one of them on no screen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial(process_env)]
async fn a_late_decision_and_one_on_the_row_it_moved_to_never_pass_each_other() {
    for turn in 0..40 {
        let mut p = Project::new();
        let run = p.state.inspections().latest(&p.id).unwrap().id;
        let mut late = p.window().await.decide("src/a.rs", "confirmed", "");
        late["run_id"] = json!(run);
        p.inspect(moved_rows(), "2026-11-03T10:00:00Z");
        let now = p.window().await;
        let new = match turn % 2 {
            0 => now.decide("src/a.rs", "ignored", "accepted"),
            _ => now.decide_all(&p.group, "ignored", "accepted"),
        };
        let send = |body: Value| {
            let (app, id) = (p.app.clone(), p.id.clone());
            tokio::spawn(async move {
                let req = Request::builder()
                    .method("POST")
                    .uri(format!("/api/projects/{id}/decisions"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap();
                app.oneshot(req).await.unwrap().status()
            })
        };
        let (late, new) = (send(late), send(new));
        let answers = [late.await.unwrap(), new.await.unwrap()];
        let taken = answers.iter().filter(|s| **s == StatusCode::OK).count();
        assert_eq!(taken, 1, "turn {turn}: {answers:?}");
    }
}

/// The same for a group decision over a moved row with an earlier decision on it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_names_the_earlier_decisions_its_screen_showed() {
    let mut p = Project::new();
    p.taken(p.window().await.decide("src/a.rs", "ignored", "accepted"))
        .await;
    p.inspect(moved_rows(), "2026-11-03T10:00:00Z");
    let now = p.window().await;
    let mut all = now.decide_all(&p.group, "confirmed", "all of them");
    let (status, said) = p.send(all.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "replaces_changed", "{said}");
    assert!(
        said["message"].as_str().unwrap().contains("src/a.rs:2"),
        "{said}"
    );
    for m in all["seen_members"].as_array_mut().unwrap() {
        let row = now.rows.iter().find(|r| r["site_key"] == m["key"]).unwrap();
        m["stale"] = json!(row["stale_decision"]["id"].as_str().unwrap_or_default());
    }
    let (status, said) = p.send(all).await;
    assert_eq!(
        (status, &said["replaced"]),
        (StatusCode::OK, &json!(1)),
        "{said}"
    );
}

// ── the old draft ─────────────────────────────────────────────────────────────────────────

/// The decisions of an old saved review are moved into the store once. A row that was decided since
/// keeps that decision.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_old_draft_never_replaces_a_decision_in_the_store() {
    let p = Project::new();
    let w = p.window().await;
    p.taken(w.decide("src/a.rs", "ignored", "client accepts it"))
        .await;
    let old = json!({ "state": "Confirmed", "reason": "" });
    let draft = json!({ "migrated_from_draft": true, "dispositions": {
        w.key("src/a.rs"): old, w.key("src/b.rs"): old } });
    let (status, said) = p.send(draft).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said["migrated"], 1, "{said}");
    assert_eq!(
        p.stands().await,
        [json!("ignored"), json!("confirmed"), Value::Null]
    );
}
