//! #834: a local folder saved before #788 can be a folder inside the repository rather than its
//! root. Repo health flags it as needing attention and names the root, the readiness gate stops
//! treating it as linked, an inspection refuses it in a sentence that names the root, and
//! **Resolve…** to the root follows the #788 rules (the confirm when another project has the
//! repository). The folders are saved straight into the settings, the way a build before #788
//! left them: the routes that save a folder refuse a subfolder now.

use super::*;

/// GET `uri` through the app's router; the JSON body.
async fn get(state: &AppState, uri: &str) -> Value {
    use tower::ServiceExt;
    let resp = crate::router(state.clone())
        .oneshot(
            axum::http::Request::builder()
                .method("GET")
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// The known repository with its `src/api` folder saved as its local folder, as a build before
/// #788 could save it. Returns the subfolder.
fn saved_subfolder(fx: &Fixture) -> PathBuf {
    let sub = fx.clone.join("src/api");
    fx.state
        .settings
        .set_repo_path("acme/widgets", Some(sub.to_string_lossy().into_owned()));
    sub
}

fn health_row(body: &Value) -> Value {
    body["repos"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["repo"] == "acme/widgets"))
        .cloned()
        .unwrap_or_else(|| panic!("no acme/widgets row: {body}"))
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn repo_health_flags_a_saved_subfolder_and_names_the_root() {
    let fx = known_repository();
    let sub = saved_subfolder(&fx);

    let body = get(
        &fx.state,
        &format!("/api/projects/{}/repo-health", fx.project),
    )
    .await;
    let row = health_row(&body);
    assert_eq!(
        row["resolved"], false,
        "a saved subfolder must need attention: {row}"
    );
    assert_eq!(row["code"], NOT_REPO_ROOT, "{row}");
    assert_eq!(
        row["root"],
        fx.clone.to_string_lossy().as_ref(),
        "the root is named: {row}"
    );
    assert_eq!(row["path"], sub.to_string_lossy().as_ref(), "{row}");
    assert_eq!(
        row["reason"],
        format!(
            "the saved folder {} is inside the repository at {}, not its root. Resolve it to {}.",
            sub.display(),
            fx.clone.display(),
            fx.clone.display()
        ),
        "{row}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_saved_root_itself_still_resolves() {
    let fx = known_repository();
    let body = get(
        &fx.state,
        &format!("/api/projects/{}/repo-health", fx.project),
    )
    .await;
    let row = health_row(&body);
    assert_eq!(row["resolved"], true, "{row}");
    assert_eq!(row["root"], Value::Null, "{row}");
    assert_eq!(row["code"], Value::Null, "{row}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_subfolder_of_a_repository_outside_github_is_flagged_too() {
    let fx = known_repository();
    let clone = fx.root.path().join("acme-tools");
    repo_at(&clone, "https://git.example.com/acme/tools.git");
    std::fs::create_dir_all(clone.join("lib")).unwrap();
    let clone = std::fs::canonicalize(&clone).unwrap();
    let project = fx
        .state
        .projects
        .create("Acme Tools", vec!["non_github/acme-tools".to_string()])
        .unwrap();
    fx.state.settings.set_repo_path(
        "non_github/acme-tools",
        Some(clone.join("lib").to_string_lossy().into_owned()),
    );

    let body = get(
        &fx.state,
        &format!("/api/projects/{}/repo-health", project.id),
    )
    .await;
    let row = &body["repos"][0];
    assert_eq!(row["resolved"], false, "{row}");
    assert_eq!(row["code"], NOT_REPO_ROOT, "{row}");
    assert_eq!(row["root"], clone.to_string_lossy().as_ref(), "{row}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_readiness_gate_does_not_count_a_saved_subfolder_as_linked() {
    let fx = known_repository();
    saved_subfolder(&fx);
    let body = get(
        &fx.state,
        &format!("/api/projects/{}/readiness", fx.project),
    )
    .await;
    assert_ne!(body["readiness"], "ready", "{body}");
    assert_eq!(
        body["repos"][0]["root"],
        fx.clone.to_string_lossy().as_ref(),
        "{body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_of_a_saved_subfolder_is_refused_naming_the_root() {
    let fx = known_repository();
    let sub = saved_subfolder(&fx);
    fx.state.projects.set_active(&fx.project);

    let (_, body) = post(
        &fx.state,
        "/api/onboard/scan",
        json!({ "repos": ["acme/widgets"] }),
    )
    .await;
    assert_eq!(body["blocked"], true, "the scan must not run: {body}");
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(&format!(
            "{} is inside the repository at {}, not its root. Resolve it to {}",
            sub.display(),
            fx.clone.display(),
            fx.clone.display()
        )),
        "the refusal names the root and the fix: {message}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_partial_inspection_lists_the_saved_subfolder_as_not_inspected_naming_the_root() {
    let fx = known_repository();
    saved_subfolder(&fx);
    fx.state.projects.set_active(&fx.project);

    let (_, body) = post(
        &fx.state,
        "/api/onboard/scan",
        json!({ "repos": ["acme/widgets"], "allow_partial": true }),
    )
    .await;
    let text = body.to_string();
    assert!(
        text.contains(&format!("inside the repository at {}", fx.clone.display())),
        "the report says why the repository was not inspected: {body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn resolving_to_the_root_asks_first_when_another_project_has_the_repository() {
    let fx = known_repository();
    let sub = saved_subfolder(&fx);
    fx.state
        .projects
        .create(
            "Example Client Ltd Portal",
            vec!["acme/widgets".to_string()],
        )
        .unwrap();
    fx.state.projects.set_active(&fx.project);
    let root = fx.clone.to_string_lossy().into_owned();

    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": root, "project": fx.project }),
    )
    .await;
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(
        body["projects"],
        json!(["Example Client Ltd Portal"]),
        "{body}"
    );
    assert_eq!(
        saved(&fx).as_deref(),
        Some(sub.to_string_lossy().as_ref()),
        "nothing changes before the confirm"
    );

    let (_, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": "acme/widgets", "path": root, "project": fx.project, "confirm": true }),
    )
    .await;
    assert_eq!(body["ok"], true, "{body}");
    let health = get(
        &fx.state,
        &format!("/api/projects/{}/repo-health", fx.project),
    )
    .await;
    assert_eq!(health_row(&health)["resolved"], true, "{health}");
}

/// A folder inside a different repository (`other/thing`, with a `docs` folder) saved as the
/// known repository's local folder. Returns the subfolder.
fn saved_subfolder_of_another_repository(fx: &Fixture) -> PathBuf {
    let other = fx.root.path().join("other-thing");
    repo_at(&other, "https://github.com/other/thing.git");
    std::fs::create_dir_all(other.join("docs")).unwrap();
    let sub = std::fs::canonicalize(&other).unwrap().join("docs");
    fx.state
        .settings
        .set_repo_path("acme/widgets", Some(sub.to_string_lossy().into_owned()));
    sub
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_folder_inside_a_different_repository_is_named_as_a_different_repo() {
    let fx = known_repository();
    let sub = saved_subfolder_of_another_repository(&fx);

    let body = get(
        &fx.state,
        &format!("/api/projects/{}/repo-health", fx.project),
    )
    .await;
    let row = health_row(&body);
    assert_eq!(row["resolved"], false, "{row}");
    assert_eq!(row["path"], sub.to_string_lossy().as_ref(), "{row}");
    assert_eq!(
        row["reason"], "that folder is a different repo (origin: other/thing)",
        "another repository's root is never offered as this one's: {row}"
    );
    assert_eq!(row["code"], Value::Null, "{row}");
    assert_eq!(row["root"], Value::Null, "{row}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_of_a_folder_inside_a_different_repository_names_the_other_repo() {
    let fx = known_repository();
    let sub = saved_subfolder_of_another_repository(&fx);
    fx.state.projects.set_active(&fx.project);

    let (_, body) = post(
        &fx.state,
        "/api/onboard/scan",
        json!({ "repos": ["acme/widgets"] }),
    )
    .await;
    assert_eq!(body["blocked"], true, "the scan must not run: {body}");
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(&format!(
            "{}: that folder is a different repo (origin: other/thing)",
            sub.display()
        )),
        "the refusal names the other repository: {message}"
    );
    assert!(
        !message.contains("Resolve it to"),
        "another repository's root is never offered as the fix: {message}"
    );
}
