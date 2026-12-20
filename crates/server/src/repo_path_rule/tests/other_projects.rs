//! #1160: a project counts as sharing a repository when its `repos` list holds it, or when it has
//! the repository in its onboarding draft or in any inspection (a project made on the Inspection
//! screen keeps `repos` empty). The change of a saved folder is never silent for any of them.

use super::*;
use crate::client_source::test_support::report_at;
use crate::inspections::{InspectionEntry, InspectionKind};

const REPO: &str = "acme/widgets";

fn link_uri(project: &str) -> String {
    format!("/api/projects/{project}/repos/acme%2Fwidgets/link")
}

/// A second clone of `acme/widgets` to pick.
fn other_clone(fx: &Fixture) -> PathBuf {
    let other = fx.root.path().join("elsewhere/acme-widgets");
    repo_at(&other, "https://github.com/acme/widgets.git");
    other
}

/// A project with no `repos`, the way the Inspection screen leaves it.
fn empty_project(fx: &Fixture, name: &str) -> String {
    fx.state.projects.create(name, vec![]).unwrap().id
}

fn inspect(fx: &Fixture, project: &str, repo: &str) {
    fx.state
        .inspections
        .append(InspectionEntry::from_report(
            project,
            report_at(repo, "0123456789abcdef0123456789abcdef01234567"),
            InspectionKind::Full,
        ))
        .unwrap();
}

fn draft_with(fx: &Fixture, project: &str, repos: &[&str]) {
    fx.state.draft.save(
        project,
        json!({ "scan": { "repos": repos }, "audit": null }),
    );
}

/// The link for the fixture's project to `other`, unconfirmed; the status and body.
async fn link(fx: &Fixture, other: &Path) -> (StatusCode, Value) {
    post(
        &fx.state,
        &link_uri(&fx.project),
        json!({ "path": other.to_string_lossy() }),
    )
    .await
}

fn assert_asks_about(status: StatusCode, body: &Value, name: &str) {
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    assert_eq!(body["projects"], json!([name]), "{body}");
    assert_eq!(
        body["error"],
        format!("This changes the local folder of acme/widgets for: {name}."),
        "{body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_draft_project_listing_the_repository_is_asked_about() {
    let fx = known_repository();
    let draft = empty_project(&fx, "Draft Only");
    draft_with(&fx, &draft, &[REPO]);
    let before = saved(&fx);
    let (status, body) = link(&fx, &other_clone(&fx)).await;
    assert_asks_about(status, &body, "Draft Only");
    assert_eq!(saved(&fx), before, "an unconfirmed link changed the folder");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_project_with_a_finished_inspection_and_empty_repos_is_asked_about() {
    let fx = known_repository();
    let inspected = empty_project(&fx, "Inspected Only");
    inspect(&fx, &inspected, REPO);
    let before = saved(&fx);
    let (status, body) = link(&fx, &other_clone(&fx)).await;
    assert_asks_about(status, &body, "Inspected Only");
    assert_eq!(saved(&fx), before, "an unconfirmed link changed the folder");

    // **Change for all**: the same link, confirmed.
    let other = other_clone_path(&fx);
    let (status, body) = post(
        &fx.state,
        &link_uri(&fx.project),
        json!({ "path": other.to_string_lossy(), "confirm": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(saved(&fx), Some(other.to_string_lossy().into_owned()));
}

fn other_clone_path(fx: &Fixture) -> PathBuf {
    fx.root.path().join("elsewhere/acme-widgets")
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_settings_save_asks_about_a_project_that_only_inspected_the_repository() {
    let fx = known_repository();
    let inspected = empty_project(&fx, "Inspected Only");
    inspect(&fx, &inspected, "Acme/Widgets");
    let other = other_clone(&fx);
    let (status, body) = post(
        &fx.state,
        "/api/repo-path",
        json!({ "repo": REPO, "path": other.to_string_lossy() }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["code"], CONFIRM_CHANGE, "{body}");
    // The fixture's own project has the repository too; the pick named no project.
    assert_eq!(
        body["projects"],
        json!(["Acme Portal", "Inspected Only"]),
        "{body}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_project_that_never_touched_the_repository_is_not_asked_about() {
    let fx = known_repository();
    // Another repository in its draft and in an inspection; this one in neither.
    let bystander = empty_project(&fx, "Bystander");
    draft_with(&fx, &bystander, &["acme/gauges"]);
    inspect(&fx, &bystander, "acme/gauges");
    empty_project(&fx, "Empty");
    let other = other_clone(&fx);
    let (status, body) = link(&fx, &other).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(saved(&fx), Some(other.to_string_lossy().into_owned()));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_project_the_pick_is_for_is_not_another_project() {
    let fx = known_repository();
    // The picking project's own draft and inspection do not make it "another project".
    draft_with(&fx, &fx.project, &[REPO]);
    inspect(&fx, &fx.project, REPO);
    let (status, body) = link(&fx, &other_clone(&fx)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_new_repository_name_taken_only_by_another_projects_inspection_is_refused() {
    let fx = known_repository();
    let inspected = empty_project(&fx, "Inspected Only");
    inspect(&fx, &inspected, "acme/fresh");
    // Making a project opens it; the scaffold runs from the fixture's own project.
    assert!(fx.state.projects.set_active(&fx.project));
    assert!(greenfield_name_in_use(&fx.state, "acme/fresh").is_some());
    assert!(greenfield_name_in_use(&fx.state, "acme/other-name").is_none());
}
