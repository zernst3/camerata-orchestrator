//! `POST /api/git/clone` and `GET /api/git/clone/:id` through the real router (#1186), against a
//! remote the test serves. The token is saved the way the app saves it (the credential store)
//! and every body the routes answer is searched for it.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_test_env::EnvGuard;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::test_remote::{Access, TestRemote};
use super::token_guard::{contains_token, Token};
use crate::client_source::remote::GitRemotes;
use crate::AppState;

const FILES: [(&str, &str); 1] = [("README.md", "# Portal\n")];

fn made_up_token() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "ghp_{:032x}",
        nanos ^ (u128::from(std::process::id()) << 64)
    )
}

struct Rig {
    state: AppState,
    _data: tempfile::TempDir,
}

fn rig(remote: &TestRemote, token: Option<&str>, workspace: Option<&Path>) -> Rig {
    let data = tempfile::tempdir().unwrap();
    let state = AppState::from_data_dir(&data.path().join("camerata")).with_git_remotes(
        GitRemotes::default().with_url("acme/portal", &remote.url("acme", "portal")),
    );
    if let Some(token) = token {
        state
            .credential_store
            .set(crate::credentials::GITHUB_TOKEN, token)
            .unwrap();
    }
    if let Some(workspace) = workspace {
        state
            .settings
            .set_workspace_root(Some(workspace.to_string_lossy().into_owned()));
    }
    Rig { state, _data: data }
}

async fn call(
    state: &AppState,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(match body {
            Some(b) => Body::from(b.to_string()),
            None => Body::empty(),
        })
        .unwrap();
    let response = crate::router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let text = String::from_utf8(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
    )
}

/// Poll until the clone is no longer running; returns its last reading.
async fn until_ended(state: &AppState, id: &str, seen: &mut Vec<String>) -> Value {
    loop {
        let (status, body, _) = call(state, "GET", &format!("/api/git/clone/{id}"), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        if body["state"] != "running" {
            return body;
        }
        seen.push(body["label"].as_str().unwrap_or_default().to_string());
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_clone_started_by_address_runs_to_its_end_and_is_read_once() {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    let workspace = tempfile::tempdir().unwrap();
    let rig = rig(&remote, Some(&token), Some(workspace.path()));

    let (status, started, text) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": "https://github.com/acme/portal" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(started["repo"], "acme/portal");
    let id = started["id"].as_str().unwrap().to_string();

    let mut seen = Vec::new();
    let ended = until_ended(&rig.state, &id, &mut seen).await;
    assert_eq!(ended["state"], "done", "{ended}");
    assert_eq!(ended["repo"], "acme/portal");
    assert_eq!(ended["branch"], "main");
    let path = workspace.path().join("acme").join("portal");
    assert_eq!(ended["path"], path.to_string_lossy().as_ref());
    assert_eq!(
        std::fs::read_to_string(path.join("README.md")).unwrap(),
        "# Portal\n"
    );

    // The end was read: the clone is gone.
    let (status, gone, _) = call(&rig.state, "GET", &format!("/api/git/clone/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(gone["code"], "unknown_clone");

    // The token is in no answer the routes gave.
    let secret = Token::new(&token).unwrap();
    for body in [text, ended.to_string(), gone.to_string()] {
        assert!(!contains_token(body.as_bytes(), &secret), "{body}");
    }
}

#[tokio::test]
async fn an_address_that_is_not_a_github_repository_is_refused_with_a_sentence_and_no_echo() {
    let remote = TestRemote::start(Access::Public);
    let rig = rig(&remote, None, None);
    let typed = format!(
        "https://x-access-token:{}@github.com/acme/portal",
        made_up_token()
    );

    let (status, body, text) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": typed })),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "bad_address");
    assert!(
        body["error"].as_str().unwrap().contains("Remove that part"),
        "{text}"
    );
    assert!(!text.contains("ghp_"), "the typed token was echoed: {text}");
    assert!(remote.requests().is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn with_no_workspace_folder_the_route_suggests_one_and_makes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let _home = EnvGuard::set("HOME", home.path());
    let remote = TestRemote::start(Access::Public);
    let rig = rig(&remote, None, None);

    let (status, body, _) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": "https://github.com/acme/portal" })),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "needs_folder");
    let suggested = home.path().join("Camerata").join("repos");
    assert_eq!(
        body["suggested_folder"],
        suggested.to_string_lossy().as_ref()
    );
    assert!(
        !home.path().join("Camerata").exists(),
        "the suggestion made a folder"
    );
    assert_eq!(
        rig.state.settings.workspace_root(),
        None,
        "the suggestion was saved"
    );
    assert!(remote.requests().is_empty());
}

#[tokio::test]
async fn an_accepted_folder_is_made_only_when_the_request_says_so() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let rig = rig(&remote, None, None);
    let base = tempfile::tempdir().unwrap();
    let folder = base.path().join("Camerata").join("repos");
    let url = "https://github.com/acme/portal";

    let (_, started, _) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": url, "folder": folder })),
    )
    .await;
    let refused = until_ended(&rig.state, started["id"].as_str().unwrap(), &mut Vec::new()).await;
    assert_eq!(refused["state"], "failed");
    assert_eq!(refused["code"], "folder_missing");
    assert!(
        !folder.exists(),
        "a folder was made without the operator accepting it"
    );

    let (_, started, _) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": url, "folder": folder, "create_folder": true })),
    )
    .await;
    let done = until_ended(&rig.state, started["id"].as_str().unwrap(), &mut Vec::new()).await;
    assert_eq!(done["state"], "done", "{done}");
    assert!(folder.join("acme/portal/README.md").is_file());
}

/// The screen's own steps on a first run (#1186): the suggested folder is accepted and saved, the
/// first clone fails, the reason is fixed and **Clone from GitHub** is pressed again. The saved
/// folder is still there after the failure, and one that went missing is made again.
#[tokio::test]
async fn a_failed_first_clone_leaves_the_saved_folder_usable_for_the_next_press() {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    let base = tempfile::tempdir().unwrap();
    let folder = base.path().join("Camerata").join("repos");
    let rig = rig(&remote, None, Some(&folder));
    let url = "https://github.com/acme/portal";
    let accepted = json!({ "url": url, "create_folder": true });
    let pressed = json!({ "url": url, "create_folder": false });

    let (_, started, _) = call(&rig.state, "POST", "/api/git/clone", Some(accepted)).await;
    let failed = until_ended(&rig.state, started["id"].as_str().unwrap(), &mut Vec::new()).await;
    assert_eq!(failed["code"], "no_token", "{failed}");
    assert!(folder.is_dir(), "the saved folder was taken away");
    assert_eq!(
        std::fs::read_dir(&folder).unwrap().count(),
        0,
        "the failed clone left something in it"
    );

    // The operator, or a tidy-up, removes the empty folder before the next press.
    std::fs::remove_dir(&folder).unwrap();
    rig.state
        .credential_store
        .set(crate::credentials::GITHUB_TOKEN, &token)
        .unwrap();
    let (status, started, _) = call(&rig.state, "POST", "/api/git/clone", Some(pressed)).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let done = until_ended(&rig.state, started["id"].as_str().unwrap(), &mut Vec::new()).await;
    assert_eq!(done["state"], "done", "{done}");
    assert!(folder.join("acme/portal/README.md").is_file());
}

#[tokio::test]
async fn a_relative_folder_is_refused() {
    let remote = TestRemote::start(Access::Public);
    let rig = rig(&remote, None, None);
    let (status, body, _) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": "https://github.com/acme/portal", "folder": "repos" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "bad_folder");
}

#[tokio::test]
async fn each_clone_failure_reaches_the_screen_as_its_code_and_a_sentence_with_no_token() {
    let token = made_up_token();
    let remote = TestRemote::start(Access::Token(token.clone()));
    remote.add_repo("acme", "portal", &FILES);
    let secret = Token::new(&token).unwrap();
    let url = json!({ "url": "https://github.com/acme/portal" });

    // No token saved: GitHub asks and there is nothing to answer with.
    let workspace = tempfile::tempdir().unwrap();
    let rig_no_token = rig(&remote, None, Some(workspace.path()));
    let (_, started, _) = call(
        &rig_no_token.state,
        "POST",
        "/api/git/clone",
        Some(url.clone()),
    )
    .await;
    let ended = until_ended(
        &rig_no_token.state,
        started["id"].as_str().unwrap(),
        &mut Vec::new(),
    )
    .await;
    assert_eq!(
        (ended["state"].as_str(), ended["code"].as_str()),
        (Some("failed"), Some("no_token"))
    );
    assert!(
        ended["error"].as_str().unwrap().contains("Settings"),
        "{ended}"
    );

    // A token GitHub does not accept.
    let bad = made_up_token() + "x";
    let workspace_b = tempfile::tempdir().unwrap();
    let rig_bad = rig(&remote, Some(&bad), Some(workspace_b.path()));
    let (_, started, _) = call(&rig_bad.state, "POST", "/api/git/clone", Some(url.clone())).await;
    let ended = until_ended(
        &rig_bad.state,
        started["id"].as_str().unwrap(),
        &mut Vec::new(),
    )
    .await;
    assert_eq!(ended["code"], "token_rejected");
    assert!(!ended.to_string().contains(&bad), "{ended}");

    // A destination that is already there.
    let workspace_c = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(workspace_c.path().join("acme/portal")).unwrap();
    let rig_exists = rig(&remote, Some(&token), Some(workspace_c.path()));
    let (_, started, _) = call(
        &rig_exists.state,
        "POST",
        "/api/git/clone",
        Some(url.clone()),
    )
    .await;
    let ended = until_ended(
        &rig_exists.state,
        started["id"].as_str().unwrap(),
        &mut Vec::new(),
    )
    .await;
    assert_eq!(ended["code"], "already_exists");
    assert!(
        ended["error"]
            .as_str()
            .unwrap()
            .contains("nothing was changed"),
        "{ended}"
    );

    // The saved token is in none of those answers.
    assert!(!contains_token(ended.to_string().as_bytes(), &secret));
}

#[tokio::test]
async fn a_repository_already_onboarded_in_a_project_is_refused_before_any_request() {
    let remote = TestRemote::start(Access::Public);
    remote.add_repo("acme", "portal", &FILES);
    let workspace = tempfile::tempdir().unwrap();
    let rig = rig(&remote, None, Some(workspace.path()));
    let project = rig
        .state
        .projects
        .create("Example Client Ltd", vec![])
        .unwrap();
    rig.state
        .projects
        .update(&project.id, |p| p.onboarded.push("acme/portal".to_string()))
        .unwrap();

    let (status, body, _) = call(
        &rig.state,
        "POST",
        "/api/git/clone",
        Some(json!({ "url": "https://github.com/acme/portal" })),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "already_onboarded");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("Example Client Ltd"),
        "{body}"
    );
    assert!(remote.requests().is_empty());
    assert!(!workspace.path().join("acme").exists());
}
