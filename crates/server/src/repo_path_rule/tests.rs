//! #788: a folder inside a known repository is refused, and a repository's saved local folder is
//! never changed for another project without the operator's say-so. The route tests go through
//! the app's own router, so they hold for every caller of `/api/git/detect-repo` and
//! `/api/repo-path`, not only the onboarding picker.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::http::StatusCode;
use camerata_test_env::EnvGuard;
use camerata_worktracker::InMemoryStoryStore;
use serde_json::{json, Value};

use super::*;

/// A git repository at `dir` (no commits needed) whose origin is `origin`.
fn repo_at(dir: &Path, origin: &str) {
    std::fs::create_dir_all(dir).unwrap();
    gix::init(dir).unwrap();
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join(".git/config"))
        .unwrap();
    writeln!(config, "[remote \"origin\"]\n\turl = {origin}").unwrap();
}

struct Fixture {
    state: AppState,
    /// The clone of `acme/widgets` saved for it, with an `src/api` folder inside.
    clone: PathBuf,
    /// The project that has `acme/widgets`.
    project: String,
    root: tempfile::TempDir,
    _env: EnvGuard,
}

/// `acme/widgets` cloned at `<tmp>/acme-widgets` and saved as its local folder; the project
/// "Acme Portal" has it.
fn known_repository() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let env = EnvGuard::set("CAMERATA_STATE_DIR", root.path().join("state"));
    let clone = root.path().join("acme-widgets");
    repo_at(&clone, "https://github.com/acme/widgets.git");
    std::fs::create_dir_all(clone.join("src/api")).unwrap();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme Portal", vec!["acme/widgets".to_string()])
        .unwrap();
    state.settings.set_repo_path(
        "acme/widgets",
        Some(
            std::fs::canonicalize(&clone)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        ),
    );
    Fixture {
        state,
        clone: std::fs::canonicalize(&clone).unwrap(),
        project: project.id,
        root,
        _env: env,
    }
}

/// `POST` `body` to `uri` through the app's router; the status and the JSON body.
async fn post(state: &AppState, uri: &str, body: Value) -> (StatusCode, Value) {
    use tower::ServiceExt;
    let resp = crate::router(state.clone())
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn saved(fx: &Fixture) -> Option<String> {
    fx.state.settings.repo_path("acme/widgets")
}

// ── Rule 1: a folder inside a repository is refused ─────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn browsing_to_a_subfolder_of_a_known_repository_is_refused_naming_the_repository() {
    let fx = known_repository();
    let picked = fx.clone.join("src/api");
    let (status, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": picked.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], false, "a subfolder is refused: {body}");
    assert_eq!(body["code"], INSIDE_REPOSITORY, "{body}");
    assert_eq!(body["repo"], "acme/widgets", "{body}");
    assert_eq!(body["root"], fx.clone.to_string_lossy().as_ref(), "{body}");
    assert_eq!(
        body["message"],
        format!(
            "This folder is inside the repository acme/widgets ({}). Pick the repository's own folder.",
            fx.clone.display()
        ),
        "{body}"
    );
    assert_eq!(saved(&fx), Some(fx.clone.to_string_lossy().into_owned()));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_repositorys_own_folder_is_identified_as_before() {
    let fx = known_repository();
    let (_, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": fx.clone.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(body["repo"], "acme/widgets", "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repository_nested_in_another_is_its_own_root() {
    let fx = known_repository();
    let nested = fx.clone.join("vendor/acme-gauges");
    repo_at(&nested, "https://github.com/acme/gauges.git");
    let (_, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": nested.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(body["repo"], "acme/gauges", "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_subfolder_of_a_repository_not_on_github_is_refused_too() {
    let fx = known_repository();
    let local = fx.root.path().join("acme-notes");
    gix::init(&local).unwrap();
    std::fs::create_dir_all(local.join("drafts")).unwrap();
    let (_, body) = post(
        &fx.state,
        "/api/git/detect-repo",
        json!({ "path": local.join("drafts").to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["code"], INSIDE_REPOSITORY, "{body}");
    assert_eq!(
        body["root"],
        std::fs::canonicalize(&local)
            .unwrap()
            .to_string_lossy()
            .as_ref(),
        "{body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn saving_a_subfolder_as_a_repositorys_folder_is_refused_and_nothing_changes() {
    let fx = known_repository();
    let before = saved(&fx);
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": fx.clone.join("src/api").to_string_lossy(), "confirm": true }),
    )
    .await;
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["code"], INSIDE_REPOSITORY, "{body}");
    assert_eq!(
        saved(&fx),
        before,
        "a refused save changed the saved folder"
    );
}

// ── Rule 2: changing a saved folder is never silent ─────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_browse_never_changes_the_saved_folder_of_a_repository_in_another_project() {
    let fx = known_repository();
    let before = saved(&fx);
    // Every pick the onboarding browse can make: the subfolder, then the repository's root.
    for picked in [
        fx.clone.join("src/api"),
        fx.clone.join("src"),
        fx.clone.clone(),
    ] {
        let (_, found) = post(
            &fx.state,
            "/api/git/detect-repo",
            json!({ "path": picked.to_string_lossy() }),
        )
        .await;
        if found["ok"] == true {
            let (_, set) = post(
                &fx.state,
                "/api/repo-path",
                json!({ "repo": found["repo"], "path": picked.to_string_lossy() }),
            )
            .await;
            assert_eq!(
                set["ok"], true,
                "the same folder again needs no confirm: {set}"
            );
        }
        assert_eq!(
            saved(&fx),
            before,
            "browsing to {} changed acme/widgets' saved folder",
            picked.display()
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_second_clone_needs_a_confirm_naming_the_projects_and_cancel_changes_nothing() {
    let fx = known_repository();
    let before = saved(&fx);
    let other = fx.root.path().join("elsewhere/acme-widgets");
    repo_at(&other, "git@github.com:acme/widgets.git");
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": other.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(body["projects"], json!(["Acme Portal"]), "{body}");
    assert_eq!(
        body["message"], "This changes the local folder of acme/widgets for: Acme Portal.",
        "{body}"
    );
    assert_eq!(saved(&fx), before, "an unconfirmed change was saved");

    // **Change for all**: the same request, confirmed.
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": other.to_string_lossy(), "confirm": true }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(saved(&fx), Some(other.to_string_lossy().into_owned()));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn clearing_a_saved_folder_another_project_uses_needs_the_confirm_too() {
    let fx = known_repository();
    let before = saved(&fx);
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": "" }),
    )
    .await;
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(saved(&fx), before);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_project_the_pick_is_for_is_not_another_project() {
    let fx = known_repository();
    let other = fx.root.path().join("elsewhere/acme-widgets");
    repo_at(&other, "https://github.com/acme/widgets");
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": other.to_string_lossy(), "project": fx.project }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");

    // A second project with the repository is named, the one the pick is for is not.
    let second = fx
        .state
        .projects
        .create(
            "Example Client Ltd Portal",
            vec!["acme/widgets".to_string()],
        )
        .unwrap();
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": fx.clone.to_string_lossy(), "project": second.id }),
    )
    .await;
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(body["projects"], json!(["Acme Portal"]), "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_first_save_with_nothing_saved_needs_no_confirm() {
    let fx = known_repository();
    let gauges = fx.root.path().join("acme-gauges");
    repo_at(&gauges, "https://github.com/acme/gauges.git");
    fx.state
        .projects
        .create("Acme Gauges", vec!["acme/gauges".to_string()])
        .unwrap();
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/gauges", "path": gauges.to_string_lossy() }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
}

// ── The pieces ──────────────────────────────────────────────────────────────────────────────

#[test]
fn the_notices_are_the_po_wording() {
    let inside = InsideRepository {
        name: "acme/widgets".to_string(),
        root: PathBuf::from("/work/acme-widgets"),
    };
    assert_eq!(
        inside.notice(),
        "This folder is inside the repository acme/widgets (/work/acme-widgets). Pick the repository's own folder."
    );
    assert_eq!(
        change_notice(
            "acme/widgets",
            &["Acme Portal".to_string(), "Acme Gauges".to_string()]
        ),
        "This changes the local folder of acme/widgets for: Acme Portal, Acme Gauges."
    );
}

#[test]
fn a_trailing_separator_is_the_same_folder() {
    assert!(same_folder("/work/acme-widgets/", "/work/acme-widgets"));
    assert!(!same_folder("/work/acme-widgets", "/work/acme-widgets/src"));
}

#[test]
fn a_folder_in_no_repository_is_left_to_the_normal_identification() {
    let root = tempfile::tempdir().unwrap();
    let plain = root.path().join("plain/folder");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(enclosing_root_blocking(&plain), Ok(None));
}

mod confirm;
mod edges;
mod other_projects;
mod saved_subfolder;
