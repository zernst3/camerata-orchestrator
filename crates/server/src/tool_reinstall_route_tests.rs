//! #1115: `POST /api/tools/:tool/reinstall`, the app's "Reinstall <tool>" button. It moves the
//! changed install aside under `changed/` and installs the pin fresh; offline it refuses with the
//! offline sentence and touches nothing. Fake tools and temporary folders only.

use super::*;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use crate::pinned_tools::fixtures::FakeTools;
use crate::pinned_tools::{fetch, Artifact, ToolEnv};

async fn post(state: &AppState, tool: &str) -> (StatusCode, serde_json::Value) {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(camerata_api_types::tool_reinstall::route_for(tool))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// A ruff install with a file added next to its binary, refused on the next use.
async fn changed_ruff(tools: &FakeTools) {
    let ruff = tools.env.ensure_ruff().await.expect("provisions");
    std::fs::write(ruff.with_file_name("ruff-plugin.so"), b"planted\n").unwrap();
    tools.env.ensure_ruff().await.expect_err("refused");
}

fn kept_copies(tooling: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(tooling.join("changed"))
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn the_route_reinstalls_a_changed_tool_and_answers_the_sentence() {
    let tools = FakeTools::new();
    changed_ruff(&tools).await;
    let state = AppState::new(Arc::new(InMemoryStoryStore::new())).with_tool_env(tools.env.clone());

    let (status, body) = post(&state, "ruff").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let kept = kept_copies(tools.tooling());
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        body["sentence"],
        format!(
            "ruff was installed again. The changed copy is kept at changed/{}; you may delete it.",
            kept[0]
        )
    );
    tools
        .env
        .ensure_ruff()
        .await
        .expect("the fresh install runs");
}

#[tokio::test]
async fn offline_the_route_refuses_with_the_offline_sentence_and_touches_nothing() {
    let tools = FakeTools::new();
    changed_ruff(&tools).await;
    let offline = ToolEnv::new(
        tools.tooling().to_path_buf(),
        Some(tools.platform),
        Arc::new(crate::pinned_tools::OfflineSource),
    )
    .with_pins({
        let env = tools.env.clone();
        move |a| env.pins(a)
    });
    let state = AppState::new(Arc::new(InMemoryStoryStore::new())).with_tool_env(offline);
    let dir = fetch::install_dir(tools.tooling(), tools.env.pins(Artifact::Ruff));
    let before: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();

    let (status, body) = post(&state, "ruff").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        format!("{}.", fetch::offline("ruff", tools.tooling()))
    );
    let after: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(after, before, "the changed install is where it was");
    assert!(kept_copies(tools.tooling()).is_empty());
}

#[tokio::test]
async fn the_route_refuses_a_name_that_is_not_a_pinned_tool() {
    let tools = FakeTools::new();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new())).with_tool_env(tools.env.clone());
    let (status, body) = post(&state, "acme-lint").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(body["error"]
        .as_str()
        .unwrap()
        .starts_with("there is no pinned tool named acme-lint"));
}

#[tokio::test]
async fn a_reinstall_whose_fresh_fetch_fails_answers_502_with_the_kept_path() {
    let tools = FakeTools::new();
    changed_ruff(&tools).await;
    tools.source.fail_everything("the network is down");
    let state = AppState::new(Arc::new(InMemoryStoryStore::new())).with_tool_env(tools.env.clone());

    let (status, body) = post(&state, "ruff").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    let kept = kept_copies(tools.tooling());
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        body["error"],
        format!(
            "ruff could not be installed again: downloading ruff failed: the network is down. \
             The changed copy is kept at changed/{}.",
            kept[0]
        )
    );
}
