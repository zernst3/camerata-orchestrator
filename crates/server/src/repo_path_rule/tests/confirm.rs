//! #788 round 2: rule 2 everywhere a folder is saved. The readiness gate's **Select existing
//! clone…** (`POST /api/projects/:id/repos/:repo/link`) asks before it changes a folder another
//! project uses, the way **Resolve…** does. A first save asks too when another project currently
//! reads the repository from a different folder (the workspace default checkout): with nothing
//! resolving, no confirm.

use super::*;

/// `acme/widgets` gets a second project, "Example Client Ltd Portal", besides "Acme Portal".
fn second_project(fx: &Fixture) -> String {
    fx.state
        .projects
        .create(
            "Example Client Ltd Portal",
            vec!["acme/widgets".to_string()],
        )
        .unwrap()
        .id
}

fn link_uri(project: &str) -> String {
    format!("/api/projects/{project}/repos/acme%2Fwidgets/link")
}

// ── The link endpoint ───────────────────────────────────────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn linking_another_clone_asks_first_naming_only_the_other_projects() {
    let fx = known_repository();
    second_project(&fx);
    let before = saved(&fx);
    let other = fx.root.path().join("elsewhere/acme-widgets");
    repo_at(&other, "https://github.com/acme/widgets.git");

    let (status, body) = post(
        &fx.state,
        &link_uri(&fx.project),
        json!({ "path": other.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(
        body["projects"],
        json!(["Example Client Ltd Portal"]),
        "the project the link is for is not another project: {body}"
    );
    assert_eq!(
        body["error"],
        "This changes the local folder of acme/widgets for: Example Client Ltd Portal.",
        "{body}"
    );
    assert_eq!(
        saved(&fx),
        before,
        "an unconfirmed link changed the saved folder"
    );

    // **Change for all**: the same link, confirmed.
    let (status, body) = post(
        &fx.state,
        &link_uri(&fx.project),
        json!({ "path": other.to_string_lossy(), "confirm": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(saved(&fx), Some(other.to_string_lossy().into_owned()));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn linking_a_clone_no_other_project_uses_needs_no_confirm() {
    let fx = known_repository();
    let other = fx.root.path().join("elsewhere/acme-widgets");
    repo_at(&other, "https://github.com/acme/widgets.git");
    let (status, body) = post(
        &fx.state,
        &link_uri(&fx.project),
        json!({ "path": other.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(saved(&fx), Some(other.to_string_lossy().into_owned()));
}

// ── A first save, with nothing saved yet ────────────────────────────────────────────────────

/// `acme/gauges` with nothing saved, listed by "Acme Gauges", and a workspace root whose default
/// checkout `<ws>/acme/gauges` is a clone of it (or, with `origin: None`, an empty folder).
fn default_checkout(fx: &Fixture, origin: Option<&str>) -> PathBuf {
    let ws = fx.root.path().join("ws");
    let default = ws.join("acme/gauges");
    match origin {
        Some(origin) => repo_at(&default, origin),
        None => std::fs::create_dir_all(&default).unwrap(),
    }
    fx.state
        .settings
        .set_workspace_root(Some(ws.to_string_lossy().into_owned()));
    fx.state
        .projects
        .create("Acme Gauges", vec!["acme/gauges".to_string()])
        .unwrap();
    default
}

async fn save_gauges(fx: &Fixture, path: &Path) -> Value {
    post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/gauges", "path": path.to_string_lossy() }),
    )
    .await
    .1
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_first_save_asks_when_another_project_reads_the_default_checkout() {
    let fx = known_repository();
    default_checkout(&fx, Some("https://github.com/acme/gauges.git"));
    let picked = fx.root.path().join("elsewhere/acme-gauges");
    repo_at(&picked, "https://github.com/acme/gauges.git");

    let body = save_gauges(&fx, &picked).await;
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(body["projects"], json!(["Acme Gauges"]), "{body}");
    assert_eq!(fx.state.settings.repo_path("acme/gauges"), None);

    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/gauges", "path": picked.to_string_lossy(), "confirm": true }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_first_save_of_the_default_checkout_itself_needs_no_confirm() {
    let fx = known_repository();
    let default = default_checkout(&fx, Some("https://github.com/acme/gauges.git"));
    let body = save_gauges(&fx, &default).await;
    assert_eq!(body["ok"], true, "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_first_save_where_the_default_is_no_checkout_of_the_repository_needs_no_confirm() {
    for origin in [None, Some("https://github.com/acme/widgets.git")] {
        let fx = known_repository();
        default_checkout(&fx, origin);
        let picked = fx.root.path().join("elsewhere/acme-gauges");
        repo_at(&picked, "https://github.com/acme/gauges.git");
        let body = save_gauges(&fx, &picked).await;
        assert_eq!(body["ok"], true, "default {origin:?}: {body}");
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_first_save_for_the_only_project_that_reads_the_default_needs_no_confirm() {
    let fx = known_repository();
    default_checkout(&fx, Some("https://github.com/acme/gauges.git"));
    let gauges = fx
        .state
        .projects
        .list()
        .into_iter()
        .find(|p| p.name == "Acme Gauges")
        .unwrap();
    let picked = fx.root.path().join("elsewhere/acme-gauges");
    repo_at(&picked, "https://github.com/acme/gauges.git");
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/gauges", "path": picked.to_string_lossy(), "project": gauges.id }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn clearing_when_nothing_is_saved_needs_no_confirm() {
    let fx = known_repository();
    default_checkout(&fx, Some("https://github.com/acme/gauges.git"));
    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/gauges", "path": "" }),
    )
    .await;
    assert_eq!(body["ok"], true, "nothing saved changes nothing: {body}");
}
