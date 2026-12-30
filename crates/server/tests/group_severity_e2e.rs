#![allow(clippy::unwrap_used)]
//! One severity for a whole group, through the server's own routes over a made-up project on disk:
//! which rows it covers, that it is written whole or not at all, that one undo takes it back, and
//! what the client package says of it.

#[path = "common/triaged.rs"]
mod triaged;

use axum::http::StatusCode;
use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::SiteRow;
use serde_json::{json, Value};
use triaged::{json_row, row, triaged, Triaged, PLAIN_RULE};

const WHY: &str = "Only staff can reach these.";

/// The rows as a form shows them now, with the severity edit each one has.
async fn seen(t: &Triaged, paths: &[&str]) -> Vec<Value> {
    let table = t.table().await;
    paths
        .iter()
        .map(|p| shown(table.iter().find(|r| r.path == *p).unwrap()))
        .collect()
}

fn shown(row: &SiteRow) -> Value {
    json!({ "key": row.site_key, "severity": row.severity, "edit": own_edit(row) })
}

fn own_edit(row: &SiteRow) -> String {
    let own = row.edits.iter().rev();
    let mut own = own.filter(|e| e.field == EditField::Severity && !e.stale);
    own.next().map(|e| e.id.clone()).unwrap_or_default()
}

async fn send(t: &Triaged, node: &str, severity: &str, rows: Vec<Value>) -> (StatusCode, Value) {
    let body = json!({ "node": node, "severity": severity, "reason": WHY, "rows": rows });
    let (status, bytes) = t.bytes("POST", "/edits/group-severity", Some(body)).await;
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn severity_of(t: &Triaged, path: &str) -> String {
    t.row_at(path).await.severity
}

async fn groups_of(t: &Triaged, path: &str) -> [String; 2] {
    let row = t.row_at(path).await;
    [row.group_path[1].clone(), row.group_path[2].clone()]
}

async fn edits_of(t: &Triaged) -> Vec<Value> {
    t.get("/edits").await["edits"].as_array().unwrap().clone()
}

/// The owner's example: one cause, rows of several severities. The rows that change get the
/// severity and the reason, one that is decided keeps its decision, one undo takes all of it back,
/// and the package has both on each row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_gets_one_severity_ships_it_and_one_undo_takes_it_back() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 4, "high"),
        row(PLAIN_RULE, "src/c.rs", 4, "low"),
        row(PLAIN_RULE, "src/d.rs", 4, "medium"),
    ]);
    let b = t.row_at("src/b.rs").await.site_key;
    t.decide(json!("site"), &b, "confirmed", "").await;
    let [_, group] = groups_of(&t, "src/a.rs").await;
    assert_eq!(t.gate().await.held.len(), 1, "src/a.rs waits");

    let rows = seen(&t, &["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"]).await;
    let (status, done) = send(&t, &group, "medium", rows.clone()).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let edits = done["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 3, "src/d.rs has it already: {done}");
    let id = done["group"].as_str().unwrap();
    assert!(edits
        .iter()
        .all(|e| e["group"] == id && e["reason"] == WHY && e["field"] == "severity"));
    for path in ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"] {
        assert_eq!(severity_of(&t, path).await, "medium", "{path}");
    }
    let decided = t.row_at("src/b.rs").await.decision.expect("still decided");
    assert_eq!(
        decided.state,
        camerata_api_types::decisions::DecisionState::Confirmed
    );
    assert!(
        t.gate().await.held.is_empty(),
        "as after an edit of the row"
    );

    let files = t.package().await.unwrap();
    for path in ["src/a.rs", "src/b.rs", "src/c.rs"] {
        let r = json_row(&files, path);
        assert_eq!(r["severity"], "medium", "{r}");
        assert_eq!(r["severity_adjustments"], WHY, "{r}");
    }
    let d = json_row(&files, "src/d.rs");
    assert!(
        d["severity_adjustments"].as_str().unwrap_or("").is_empty(),
        "{d}"
    );
    assert!(
        files
            .values()
            .all(|f| !String::from_utf8_lossy(f).contains(id)),
        "the tie between the edits is no text for a client"
    );

    let undone = t
        .post(&format!("/edits/groups/{id}/discard"), json!({}))
        .await;
    assert_eq!(undone["edits"].as_array().unwrap().len(), 3);
    for (path, was) in [("a", "high"), ("b", "high"), ("c", "low"), ("d", "medium")] {
        assert_eq!(
            severity_of(&t, &format!("src/{path}.rs")).await,
            was,
            "{path}"
        );
    }
    let again = t
        .bytes(
            "POST",
            &format!("/edits/groups/{id}/discard"),
            Some(json!({})),
        )
        .await;
    assert_eq!(again.0, StatusCode::CONFLICT);
}

/// A person set the severity of one row. It is changed only by a request that names that edit, and
/// the undo gives the row its own severity back.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_severity_a_person_set_is_replaced_only_by_name() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/own.rs", 4, "medium"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let before = seen(&t, &["src/a.rs", "src/own.rs"]).await;
    let own = t.row_at("src/own.rs").await.site_key;
    let edit = json!({ "key": own, "field": "severity", "new": "high", "reason": "seen it", "by": "reviewer" });
    t.post("/edits", edit).await;

    let (status, said) = send(&t, &group, "low", before).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "group_changed");
    let words = said["message"].as_str().unwrap();
    assert!(words.contains("src/own.rs:4 is high now"), "{words}");
    assert_eq!(severity_of(&t, "src/a.rs").await, "medium", "none of it");
    assert_eq!(edits_of(&t).await.len(), 1);

    let mut unnamed = seen(&t, &["src/a.rs", "src/own.rs"]).await;
    unnamed[1]["edit"] = json!("");
    assert_eq!(
        send(&t, &group, "low", unnamed).await.0,
        StatusCode::CONFLICT
    );

    let now = seen(&t, &["src/a.rs", "src/own.rs"]).await;
    let (status, done) = send(&t, &group, "low", now).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(severity_of(&t, "src/own.rs").await, "low");

    // Edited again since: that stays when the group is taken back, and the answer names it.
    let edit = json!({ "key": t.row_at("src/a.rs").await.site_key, "field": "severity",
                       "new": "medium", "reason": "no", "by": "reviewer" });
    t.post("/edits", edit).await;
    let id = done["group"].as_str().unwrap();
    let undone = t
        .post(&format!("/edits/groups/{id}/discard"), json!({}))
        .await;
    assert_eq!(undone["edited_since"], json!(["src/a.rs:4"]));
    assert_eq!(
        severity_of(&t, "src/own.rs").await,
        "high",
        "their own again"
    );
}

/// A rule or an area never changes a critical or high row and never makes one: the row waits for
/// its own decision, which a severity would be.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_covers_no_high_row_and_makes_none() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/high.rs", 4, "high"),
    ]);
    let [rule, group] = groups_of(&t, "src/a.rs").await;
    let rows = seen(&t, &["src/a.rs", "src/high.rs"]).await;
    let (status, said) = send(&t, &rule, "low", rows.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    let words = said["message"].as_str().unwrap();
    assert!(
        words.contains("src/high.rs:4 is critical, high or unsure"),
        "{words}"
    );
    let (status, said) = send(&t, &rule, "high", rows[..1].to_vec()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
    assert_eq!(said["code"], "raise_needs_its_group");
    assert!(edits_of(&t).await.is_empty());
    assert_eq!(t.gate().await.held.len(), 1);

    assert_eq!(
        send(&t, &rule, "low", rows[..1].to_vec()).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send(&t, &group, "low", rows[1..].to_vec()).await.0,
        StatusCode::OK
    );
    assert_eq!(severity_of(&t, "src/high.rs").await, "low");
}

/// A held row, a merged row and a high outlier stay out of their own group's severity too, however
/// the request names them. An outlier that is neither is taken when it is named.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn held_merged_and_major_outlier_rows_stay_out() {
    let mut held = row(PLAIN_RULE, "src/held.rs", 4, "medium");
    held.captures.insert(
        "evidence_unverified".to_string(),
        "The quoted code is not at that line.".to_string(),
    );
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/merged.rs", 4, "medium"),
        row(PLAIN_RULE, "src/odd.rs", 4, "medium"),
        row(PLAIN_RULE, "src/odd_high.rs", 4, "high"),
        held,
    ]);
    let t = t.reopened(|report| {
        let key = |path: &str| {
            let rows = report["findings"].as_array().unwrap();
            let row = rows.iter().find(|f| f["path"] == path).unwrap();
            row["site_key"].clone()
        };
        let odd = ["src/odd.rs", "src/odd_high.rs"].map(|p| {
            json!({ "key": key(p), "reason": "different_object", "by": "model", "why": "another" })
        });
        let nodes = report["tree"]["nodes"].as_array_mut().unwrap();
        let group = nodes.iter_mut().find(|n| n["level"] == "subgroup").unwrap();
        group["outliers"] = json!(odd);
    });
    let into = t.row_at("src/a.rs").await.site_key;
    let merged = t.row_at("src/merged.rs").await.site_key;
    let state = json!({ "merged_into": into });
    t.post(
        "/decisions",
        json!({ "scope": "site", "key": merged, "state": state, "reason": "the same" }),
    )
    .await;
    let [_, group] = groups_of(&t, "src/a.rs").await;
    for (path, why) in [
        ("src/held.rs", "is held now"),
        ("src/merged.rs", "is merged into another row now"),
        ("src/odd_high.rs", "and an outlier now"),
    ] {
        let rows = seen(&t, &["src/a.rs", path]).await;
        let (status, said) = send(&t, &group, "low", rows).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}: {said}");
        let words = said["message"].as_str().unwrap();
        assert!(words.contains(path) && words.contains(why), "{words}");
    }
    assert!(edits_of(&t).await.is_empty());
    let rows = seen(&t, &["src/a.rs", "src/odd.rs"]).await;
    assert_eq!(send(&t, &group, "low", rows).await.0, StatusCode::OK);
    assert_eq!(severity_of(&t, "src/odd.rs").await, "low");
}

/// The file cannot be written: no row has the severity, in memory or on disk, and the same request
/// works once it can.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_failed_write_leaves_nothing_half_done() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let rows = seen(&t, &["src/a.rs", "src/b.rs"]).await;
    let file = t.state.edits().file_for(&t.project_id).unwrap();
    let blocker = file.with_extension("json.tmp");
    std::fs::create_dir_all(&blocker).unwrap();
    let (status, said) = send(&t, &group, "low", rows.clone()).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{said}");
    assert!(edits_of(&t).await.is_empty());
    assert_eq!(severity_of(&t, "src/a.rs").await, "medium");

    std::fs::remove_dir(&blocker).unwrap();
    let (_, done) = send(&t, &group, "low", rows).await;
    let id = done["group"].as_str().unwrap().to_string();
    std::fs::create_dir_all(&blocker).unwrap();
    let undo = format!("/edits/groups/{id}/discard");
    let (status, _) = t.bytes("POST", &undo, Some(json!({}))).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        severity_of(&t, "src/a.rs").await,
        "low",
        "none of it is undone"
    );
    assert_eq!(severity_of(&t, "src/b.rs").await, "low");
}

/// After a restart the edits are still one write. The code of one row has changed since: its edit
/// is stale as a single one would be, and the others stay.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_restart_keeps_the_tie_and_a_changed_row_goes_stale_alone() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let rows = seen(&t, &["src/a.rs", "src/b.rs"]).await;
    let (_, done) = send(&t, &group, "low", rows).await;
    let id = done["group"].as_str().unwrap().to_string();
    let t = t.reopened(|report| {
        let rows = report["findings"].as_array_mut().unwrap();
        let row = rows.iter_mut().find(|f| f["path"] == "src/a.rs").unwrap();
        row["snippet"] = json!("something_else()");
    });
    assert_eq!(severity_of(&t, "src/a.rs").await, "medium");
    assert_eq!(severity_of(&t, "src/b.rs").await, "low");
    let stale = t.get("/edits").await["stale"].clone();
    assert_eq!(stale.as_array().unwrap().len(), 1, "{stale}");
    t.post(&format!("/edits/groups/{id}/discard"), json!({}))
        .await;
    assert_eq!(severity_of(&t, "src/b.rs").await, "medium");
    let stale = t.get("/edits").await["stale"].clone();
    assert!(stale.as_array().unwrap().is_empty(), "{stale}");
}

// ── A decision on the same group ──────────────────────────────────────────────────────────

/// `rows` as a screen shows them now, for a decision on their group.
fn members(rows: &[SiteRow]) -> Vec<Value> {
    let member = |r: &SiteRow| {
        json!({ "key": r.site_key, "held": r.held.is_some(), "severity": r.severity,
                "decision": r.decision.as_ref().map(|d| d.id.clone()).unwrap_or_default() })
    };
    rows.iter().map(member).collect()
}

/// Confirm `node` without a reason, with the rows as `seen`.
async fn confirm(t: &Triaged, node: &str, seen: Vec<Value>) -> (StatusCode, Value) {
    confirm_at(t, node, seen, "").await
}

async fn confirm_at(t: &Triaged, node: &str, seen: Vec<Value>, at: &str) -> (StatusCode, Value) {
    let body = json!({
        "scope": { "node": node }, "key": node, "state": "confirmed", "reason": "",
        "except": [], "decided_at": at, "seen_members": seen,
    });
    let (status, bytes) = t.bytes("POST", "/decisions", Some(body)).await;
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn undo_severity(t: &Triaged, done: &Value) -> (StatusCode, Value) {
    let path = format!("/edits/groups/{}/discard", done["group"].as_str().unwrap());
    let (status, bytes) = t.bytes("POST", &path, Some(json!({}))).await;
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// What the pane of `node` says was set on its rows together.
async fn together(t: &Triaged, node: &str) -> Value {
    let tree = t.get("/review/tree").await;
    let mut nodes = tree["nodes"].as_array().unwrap().iter();
    nodes.find(|n| n["id"] == node).unwrap()["severity_together"].clone()
}

fn is_confirmed(row: &SiteRow) -> bool {
    let confirmed = camerata_api_types::decisions::DecisionState::Confirmed;
    row.decision.as_ref().is_some_and(|d| d.state == confirmed)
}

/// The owner's order: a high group is set to medium, then confirmed. Every row reads confirmed,
/// medium, with the reason, in the table and in the package. A row with a severity of its own stays
/// out, also one that got it after the group's. The decision is undone first, then the severity.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_set_to_medium_is_confirmed_on_top_and_ships_both() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 4, "high"),
        row(PLAIN_RULE, "src/c.rs", 4, "medium"),
        row(PLAIN_RULE, "src/later.rs", 4, "high"),
        row(PLAIN_RULE, "src/decided.rs", 4, "low"),
    ]);
    let known = t.row_at("src/decided.rs").await.site_key;
    let why = "after the release";
    t.decide(json!("site"), &known, "tech_debt_later", why)
        .await;
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let named = ["src/a.rs", "src/b.rs", "src/later.rs", "src/decided.rs"];
    let rows = seen(&t, &named).await;
    let (status, done) = send(&t, &group, "medium", rows).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert!(done["edits"][0]["group_node"] == group.as_str(), "{done}");
    let set_on = t.row_at("src/a.rs").await.severity_set_on;
    assert_eq!(set_on.as_deref(), Some(group.as_str()));
    let later = t.row_at("src/later.rs").await.site_key;
    let own =
        json!({ "key": later, "field": "severity", "new": "low", "reason": "mine", "by": "" });
    t.post("/edits", own).await;
    assert_eq!(t.row_at("src/later.rs").await.severity_set_on, None);

    let (status, decided) = confirm(&t, &group, members(&t.table().await)).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(decided["inherited_count"], 3, "{decided}");
    let except = decided["decision"]["except"].as_array().unwrap();
    assert!(except.len() == 2 && except.contains(&json!(later)));
    assert_eq!(decided["decision"]["kept_own"], json!([known]));
    for path in ["src/a.rs", "src/b.rs", "src/c.rs"] {
        let row = t.row_at(path).await;
        assert!(is_confirmed(&row), "{path}: {:?}", row.decision);
        assert_eq!(row.severity, "medium", "{path}");
    }
    assert!(t.row_at("src/later.rs").await.decision.is_none());
    let own = t.row_at("src/decided.rs").await;
    assert!(
        !is_confirmed(&own) && own.severity == "medium",
        "its own decision"
    );
    assert!(t.gate().await.held.is_empty());

    let files = t.package().await.unwrap();
    for path in ["src/a.rs", "src/b.rs"] {
        let r = json_row(&files, path);
        assert_eq!(r["severity"], "medium", "{r}");
        assert_eq!(r["severity_adjustments"], WHY, "{r}");
        assert_eq!(r["disposition_kind"], "Confirmed", "{r}");
    }

    // Without the severity the rows were high again, and nobody confirmed them like that.
    let (status, said) = undo_severity(&t, &done).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "decided_since");
    let words = said["message"].as_str().unwrap();
    assert!(
        words.contains("src/a.rs:4 is high, src/b.rs:4 is high again"),
        "{words}"
    );
    let what = "press Take the group decision back, then Take the severity back.";
    assert!(words.contains(what), "{words}");
    let one = done["edits"][0]["id"].as_str().unwrap();
    let path = format!("/edits/{one}/discard");
    let (status, _) = t.bytes("POST", &path, Some(json!({}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "nor on one row");
    assert_eq!(severity_of(&t, "src/a.rs").await, "medium");

    // The decision goes and the severity stays, then the severity goes.
    let id = decided["decision"]["id"].as_str().unwrap();
    t.post(&format!("/decisions/{id}/revoke"), json!({})).await;
    let a = t.row_at("src/a.rs").await;
    assert!(a.decision.is_none() && a.severity == "medium", "{a:?}");
    let still = together(&t, &group).await;
    assert_eq!(still["group"], done["group"], "the group still offers it");
    assert_eq!(still["severity"], "medium");
    assert_eq!(still["rows"], 3, "one row got another one since");
    assert_eq!(undo_severity(&t, &done).await.0, StatusCode::OK);
    assert_eq!(severity_of(&t, "src/a.rs").await, "high");
    assert_eq!(t.gate().await.held.len(), 2, "a and b wait again");
    assert!(together(&t, &group).await.is_null());
}

/// The severity was given on the Fix, so a decision on the Fix covers the rows, and one on its rule
/// group leaves them. A row that stays below high keeps the decision when the severity is undone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn only_a_decision_on_the_same_group_covers_the_rows() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "low"),
        row(PLAIN_RULE, "src/c.rs", 4, "low"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let report = t.get("/reviewed-report").await;
    let fix = report["tree"]["fixes"][0]["id"].as_str().unwrap();
    let fix = format!("fix:{}", fix.trim_start_matches("fix:"));
    let rows = seen(&t, &["src/a.rs"]).await;
    let (status, done) = send(&t, &fix, "low", rows).await;
    assert_eq!(status, StatusCode::OK, "{done}");

    let (status, decided) = confirm(&t, &group, members(&t.table().await)).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert!(t.row_at("src/a.rs").await.decision.is_none());

    let (status, decided) = confirm(&t, &fix, members(&t.table().await)).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert!(is_confirmed(&t.row_at("src/a.rs").await));

    let (status, said) = undo_severity(&t, &done).await;
    assert_eq!(status, StatusCode::OK, "medium was never held: {said}");
    let a = t.row_at("src/a.rs").await;
    assert!(is_confirmed(&a) && a.severity == "medium", "{a:?}");
}

/// Several rules at one place: a severity given on the place is covered by a decision there.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_decision_on_a_place_covers_a_severity_given_there() {
    let mut other = row(triaged::WORDED_RULE, "src/a.rs", 4, "medium");
    other.snippet = row(PLAIN_RULE, "src/a.rs", 4, "medium").snippet;
    let t = triaged(vec![row(PLAIN_RULE, "src/a.rs", 4, "medium"), other]);
    let table = t.table().await;
    let head = table.iter().find(|r| !r.carries.is_empty()).unwrap();
    let place = head.place_id.clone();
    let rows = table.iter().map(shown).collect();
    let (status, done) = send(&t, &place, "low", rows).await;
    assert_eq!(status, StatusCode::OK, "{done}");

    let table = t.table().await;
    let head = table.iter().find(|r| !r.carries.is_empty()).unwrap();
    assert_eq!(head.severity_set_on.as_ref(), Some(&place));
    assert_eq!(head.carries[0].severity_set_on.as_ref(), Some(&place));
    let (status, decided) = confirm(&t, &place, members(&table)).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(decided["inherited_count"], 2, "{decided}");
    assert!(t.table().await.iter().all(is_confirmed));
}

/// Another window made the rows critical since this one showed them as medium. The severity stays a
/// decision nobody covers unseen: the group decision is refused and names the rows. A screen that
/// says nothing about severities leaves them out, as before.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_severity_set_elsewhere_since_is_never_covered_unseen() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "low"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let before = members(&t.table().await);
    let rows = seen(&t, &["src/a.rs"]).await;
    let (status, done) = send(&t, &group, "critical", rows).await;
    assert_eq!(status, StatusCode::OK, "{done}");

    let (status, said) = confirm(&t, &group, before.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "members_changed");
    let words = said["message"].as_str().unwrap();
    assert!(
        words.contains("src/a.rs:4 is critical now and was medium"),
        "{words}"
    );
    assert!(t.table().await.iter().all(|r| r.decision.is_none()));

    let silent = before.into_iter().map(|mut m| {
        m.as_object_mut().unwrap().remove("severity");
        m
    });
    let (status, said) = confirm(&t, &group, silent.collect()).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert!(t.row_at("src/a.rs").await.decision.is_none());
    assert!(is_confirmed(&t.row_at("src/b.rs").await));
}

/// The other order as it was: confirmed first, as high, then set to medium. The undo of the severity
/// leaves the decision, which was made on a high row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_confirmed_before_its_severity_keeps_the_decision() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 4, "high"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let table = members(&t.table().await);
    let (status, said) = confirm_at(&t, &group, table, "2026-12-01T10:00:00Z").await;
    assert_eq!(status, StatusCode::OK, "{said}");
    let rows = seen(&t, &["src/a.rs", "src/b.rs"]).await;
    let (status, done) = send(&t, &group, "medium", rows).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (status, said) = undo_severity(&t, &done).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    let a = t.row_at("src/a.rs").await;
    assert!(is_confirmed(&a) && a.severity == "high", "{a:?}");
    assert!(t.gate().await.held.is_empty());
}

/// A decided critical group shown as low: the severity is taken back in another window, for the
/// group or for one row, and the group is decided from the screen that still shows it. Nothing is
/// written, and the answer names the rows. Decided again on the rows as they are, it counts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_is_not_decided_over_rows_that_were_shown_less_severe() {
    for one_row in [false, true] {
        let t = triaged(vec![
            row(PLAIN_RULE, "src/a.rs", 4, "critical"),
            row(PLAIN_RULE, "src/b.rs", 4, "critical"),
        ]);
        let [_, group] = groups_of(&t, "src/a.rs").await;
        let (status, _) = confirm(&t, &group, members(&t.table().await)).await;
        assert_eq!(status, StatusCode::OK);
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        let rows = seen(&t, &["src/a.rs", "src/b.rs"]).await;
        let (_, done) = send(&t, &group, "low", rows).await;
        let screen = members(&t.table().await);
        if one_row {
            let id = done["edits"][0]["id"].as_str().unwrap();
            t.post(&format!("/edits/{id}/discard"), json!({})).await;
        } else {
            assert_eq!(undo_severity(&t, &done).await.0, StatusCode::OK);
        }
        let before = t.get("/decisions").await;
        let rule_out = |seen: Vec<Value>| {
            json!({ "scope": { "node": group }, "key": group, "state": "false_positive",
                    "reason": "test code", "except": [], "seen_members": seen })
        };
        let body = Some(rule_out(screen));
        let (status, said) = t.bytes("POST", "/decisions", body).await;
        let said: Value = serde_json::from_slice(&said).unwrap();
        assert_eq!(status, StatusCode::CONFLICT, "{said}");
        assert_eq!(said["code"], "members_changed");
        let words = said["message"].as_str().unwrap();
        let path = done["edits"][0]["key"].as_str().unwrap();
        let path = path.split('\0').nth(1).unwrap();
        let named = format!("{path}:4 is critical now and was low");
        assert!(words.contains(&named), "{words}");
        assert_eq!(
            words.matches("is critical now").count(),
            2 - usize::from(one_row)
        );
        assert_eq!(t.get("/decisions").await, before, "nothing was written");

        let now = members(&t.table().await);
        t.post("/decisions", rule_out(now)).await;
        assert!(!is_confirmed(&t.row_at(path).await));
    }
}

/// The next inspection numbers its groups anew, so a severity set on group 0 of the last one was
/// not set on group 0 of this one. The rows keep it as their own, and a decision leaves them alone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_severity_counts_for_its_group_only_in_the_inspection_it_was_set_in() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "high"),
        row(PLAIN_RULE, "src/b.rs", 4, "high"),
        row(PLAIN_RULE, "src/c.rs", 4, "medium"),
    ]);
    let [_, group] = groups_of(&t, "src/a.rs").await;
    let rows = seen(&t, &["src/a.rs", "src/b.rs"]).await;
    // Whatever run the sender names: the group is one of the latest inspection.
    let body =
        json!({ "node": group, "severity": "low", "reason": WHY, "rows": rows, "run_id": "x" });
    let done = t.post("/edits/group-severity", body).await;
    assert_eq!(together(&t, &group).await["rows"], 2);
    let set_on = t.row_at("src/a.rs").await.severity_set_on;
    assert_eq!(set_on.as_deref(), Some(group.as_str()));

    let store = t.state.inspections();
    store.append(store.latest(&t.project_id).unwrap()).unwrap();
    let a = t.row_at("src/a.rs").await;
    assert_eq!(a.group_path[2], group, "another group with the same number");
    assert_eq!(a.severity, "low", "the severity stays");
    assert_eq!(a.severity_set_on, None);
    assert!(together(&t, &group).await.is_null());
    let (status, decided) = confirm(&t, &group, members(&t.table().await)).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(decided["inherited_count"], 1, "{decided}");
    assert!(t.row_at("src/a.rs").await.decision.is_none());
    assert!(is_confirmed(&t.row_at("src/c.rs").await));
    assert_eq!(undo_severity(&t, &done).await.0, StatusCode::OK);
    // A second press says what is so, with no number of ours.
    let (status, said) = undo_severity(&t, &done).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(said["message"], "This severity was taken back already.");
}

/// A row shown as medium becomes critical in another window, and then it is decided from the screen
/// that still shows medium. Nothing is written and the answer says what the row is now. Seen as it
/// is, it is decided. A decision that was stored before the change and is sent again, because its
/// answer was lost, is answered with its record.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_is_not_decided_on_a_screen_that_showed_it_less_severe() {
    let t = triaged(vec![
        row(PLAIN_RULE, "src/a.rs", 4, "medium"),
        row(PLAIN_RULE, "src/b.rs", 4, "medium"),
    ]);
    let rule_out = |key: &str, severity: &str| {
        json!({ "scope": "site", "key": key, "state": "false_positive", "reason": "test code",
                "seen_severity": severity, "decided_at": "2026-12-29T10:00:00Z" })
    };
    let [a, b] = [t.row_at("src/a.rs").await, t.row_at("src/b.rs").await];
    let stored = t.post("/decisions", rule_out(&b.site_key, "medium")).await;
    for row in [&a, &b] {
        let worse = json!({ "key": row.site_key, "field": "severity", "new": "critical",
                            "reason": "Anyone can call it.", "by": "reviewer" });
        t.post("/edits", worse).await;
    }

    let before = t.get("/decisions").await;
    let old = Some(rule_out(&a.site_key, "medium"));
    let (status, said) = t.bytes("POST", "/decisions", old).await;
    let said: Value = serde_json::from_slice(&said).unwrap();
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "members_changed");
    let words = said["message"].as_str().unwrap();
    assert!(
        words.contains("src/a.rs:4 is critical now and was medium"),
        "{words}"
    );
    assert_eq!(t.get("/decisions").await, before, "nothing was written");
    assert!(t.row_at("src/a.rs").await.decision.is_none());

    t.post("/decisions", rule_out(&a.site_key, "critical"))
        .await;
    assert!(t.row_at("src/a.rs").await.decision.is_some());
    let again = t.post("/decisions", rule_out(&b.site_key, "medium")).await;
    assert_eq!(again["decision"]["id"], stored["decision"]["id"]);
}

/// The row was decided by someone else and became critical, and then a decision arrives from a
/// screen that saw neither. The answer says that the row is decided, so the late one gives way.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_that_was_decided_and_raised_elsewhere_is_answered_as_decided() {
    let t = triaged(vec![row(PLAIN_RULE, "src/a.rs", 4, "medium")]);
    let key = t.row_at("src/a.rs").await.site_key;
    let worse = json!({ "key": key, "field": "severity", "new": "critical",
                        "reason": "Anyone can call it.", "by": "reviewer" });
    t.post("/edits", worse).await;
    let theirs = json!({ "scope": "site", "key": key, "state": "confirmed",
                         "seen_severity": "critical", "decided_at": "2026-12-29T10:05:00Z" });
    t.post("/decisions", theirs).await;

    let before = t.get("/decisions").await;
    let late = json!({ "scope": "site", "key": key, "state": "false_positive",
                       "reason": "test code", "seen_severity": "medium",
                       "seen_decision": "", "decided_at": "2026-12-29T10:00:00Z" });
    let (status, said) = t.bytes("POST", "/decisions", Some(late)).await;
    let said: Value = serde_json::from_slice(&said).unwrap();
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert_eq!(said["code"], "decision_changed", "{said}");
    assert_eq!(t.get("/decisions").await, before, "nothing was written");
}
