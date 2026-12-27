//! The export route says where it is while it runs, to whoever asks (#1715).

use std::convert::Infallible;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use tokio::task::JoinHandle;
use tower::ServiceExt;

use crate::release_gate::export_size::decide;
use crate::review_view::saved_inspection_tests::saved::Saved;

const PROGRESS: &str = "product-export/progress";

/// An export of the project of `saved`, begun as the app does.
fn begin_export(saved: &Saved, query: &str) -> JoinHandle<Result<Response, Infallible>> {
    let project = &saved.project_id;
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/projects/{project}/product-export?{query}"))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .expect("a request");
    tokio::spawn(saved.app.clone().oneshot(request))
}

/// An inspection with rows nobody has decided: the gate reads the whole package and refuses it.
/// The export and the questions share the one thread of the server, so they are answered only
/// when the export leaves it to them.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_running_export_answers_how_far_it_is_and_then_says_why_it_was_refused() {
    let asked = tokio::spawn(ask_while_it_runs());
    asked.await.expect("it is as it says");
}

async fn ask_while_it_runs() {
    let saved = Saved::in_memory(400);
    let named = json!({ "client_name": "Example Client Ltd" });
    saved.send("client-name", named).await;
    let before = saved.read(PROGRESS).await;
    assert_eq!(before["running"], Value::Null, "none runs yet");
    let id = before["inspection"]
        .as_str()
        .expect("the latest")
        .to_string();
    let of_this_one = format!("{PROGRESS}?inspection={id}&export=mine");

    let export = begin_export(&saved, "export=mine");
    let mut seen: Vec<Value> = Vec::new();
    let mut is_followed = false;
    while !export.is_finished() {
        let now = saved.read(&of_this_one).await["running"].clone();
        if !now.is_null() && seen.last() != Some(&now) {
            seen.push(now);
        }
        // A new inspection is saved while the export runs: it is the latest, and has no export.
        if !is_followed && seen.last().is_some_and(|at| at["step"] == "writing_files") {
            saved.inspect_again();
            is_followed = true;
            let latest = saved.read(PROGRESS).await;
            assert_ne!(latest["inspection"], json!(id), "{latest}");
            assert_eq!(latest["running"], Value::Null, "{latest}");
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    let reply = export.await.expect("it ran").expect("a reply");
    let status = reply.status();
    let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
    let body: Value = serde_json::from_slice(&body.expect("a body")).expect("JSON");
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()));

    let was_at = |step: &str| seen.iter().any(|at| at["step"] == step);
    assert!(is_followed && was_at("checking_package"), "{seen:?}");
    let counted: Vec<(u64, u64)> = seen
        .iter()
        .filter(|at| at["step"] == "checking_package")
        .filter_map(|at| Some((at["done"].as_u64()?, at["of"].as_u64()?)))
        .collect();
    assert!(counted.len() > 1, "the count moves: {seen:?}");
    assert!(counted.iter().all(|(done, of)| done <= of && *of > 10));
    assert!(counted.is_sorted(), "it never goes back: {counted:?}");
    let after = saved.read(&of_this_one).await;
    assert_eq!(
        after,
        json!({ "inspection": id, "running": null }),
        "it is over"
    );
    let unknown = saved.read(&format!("{PROGRESS}?inspection=nobodys")).await;
    assert_eq!(unknown, json!({ "inspection": null, "running": null }));
}

/// A new inspection is saved while the package of the one before is made. The package belongs to
/// the one it was made from, whether the request names it or means the latest.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_package_is_recorded_on_the_inspection_it_was_made_from() {
    if !camerata_test_env::typst_on_path() {
        return;
    }
    for is_named in [true, false] {
        let saved = Saved::in_memory(150);
        let named = json!({ "client_name": "Example Client Ltd" });
        saved.send("client-name", named).await;
        decide(&saved, &[]);
        let latest = || saved.state.inspections.latest(&saved.project_id);
        let old = latest().expect("an inspection").id;
        let query = format!("export=mine&inspection={old}");
        let export = begin_export(&saved, if is_named { &query } else { "export=mine" });
        let mut step = Value::Null;
        while step != "writing_files" && step != "checking_package" {
            assert!(!export.is_finished(), "it ended after {step}");
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            let asked = saved.read(&format!("{PROGRESS}?inspection={old}")).await;
            step = asked["running"]["step"].clone();
        }
        saved.inspect_again();
        assert!(!export.is_finished(), "it runs while the new one is saved");
        let new = latest().expect("the new inspection").id;
        assert_ne!(new, old);

        let reply = export.await.expect("it ran").expect("a reply");
        let status = reply.status();
        let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
        let body = body.expect("a body");
        let said = String::from_utf8_lossy(&body[..body.len().min(2_000)]);
        assert_eq!(status, StatusCode::OK, "{said}");
        let package = |id: &str| {
            let entry = saved.state.inspections.get(&saved.project_id, id);
            entry.expect("it is kept").package
        };
        assert!(package(&old).is_some(), "named: {is_named}");
        assert!(package(&new).is_none(), "nobody exported it: {is_named}");
    }
}
