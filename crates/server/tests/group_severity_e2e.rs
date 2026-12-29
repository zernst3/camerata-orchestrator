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
