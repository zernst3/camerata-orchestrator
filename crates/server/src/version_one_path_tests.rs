//! Version 1 from a new project to the client package, over the real router, with every part of
//! [`crate::feature_gate::Feature`] switched off as the installed app has them. (A test's own
//! [`AppState`] has them on, so the walk switches them off itself.) No address the walk calls may
//! answer with the switched-off refusal, and each one does its work.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::cockpit_resume_tests::{app_rig, finished, use_engine_finder, AppRig};
use crate::feature_flags::FeatureFlags;
use crate::feature_gate::{Feature, SWITCHED_OFF_SENTENCE};
use crate::test_git::git;
use crate::AppState;

const REPOS: [&str; 2] = ["acme/one", "acme/two"];

/// The rig's fake model and fixture repository, and the server state with every part off.
fn rig_with_every_part_off() -> (AppRig, AppState) {
    // No stage is called "none": nothing is down.
    let rig = app_rig("drop:none", false);
    let mut state = rig.state.clone();
    state.feature_flags = FeatureFlags::default();
    for feature in Feature::ALL {
        assert!(!state.feature_flags.is_on(feature), "{feature:?}");
    }
    (rig, state)
}

/// One request through the whole router: `200`, and never the switched-off refusal.
async fn call(state: &AppState, method: &str, uri: &str, body: Value) -> Vec<u8> {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("a request");
    let response = crate::router(state.clone())
        .oneshot(request)
        .await
        .expect("an answer");
    let status = response.status();
    let bytes = response.into_body().collect().await.expect("a body");
    let bytes = bytes.to_bytes().to_vec();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        status != StatusCode::FORBIDDEN && !text.contains(SWITCHED_OFF_SENTENCE),
        "{method} {uri} is refused as switched off"
    );
    assert_eq!(status, StatusCode::OK, "{method} {uri}: {text}");
    bytes
}

async fn get(state: &AppState, uri: &str) -> Value {
    let bytes = call(state, "GET", uri, Value::Null).await;
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{uri}: {e}"))
}

async fn post(state: &AppState, uri: &str, body: Value) -> Value {
    let bytes = call(state, "POST", uri, body).await;
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{uri}: {e}"));
    assert_ne!(answer["ok"], json!(false), "{uri}: {answer}");
    answer
}

/// Start an inspection over HTTP and wait for its end; the finished job as the app polls it.
async fn inspect(state: &AppState, request: &Value) -> Value {
    let started = post(state, "/api/onboard/audit/start", request.clone()).await;
    let job = started["job_id"].as_str().expect("a job id").to_string();
    finished(state, &job).await;
    let answer = get(state, &format!("/api/onboard/audit/job/{job}")).await;
    assert_eq!(answer["job"]["status"], "done", "{answer}");
    answer["job"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn version_one_runs_from_a_new_project_to_the_client_package_with_every_part_off() {
    if !camerata_test_env::python3_on_path_for("version_one_runs_with_every_part_off") {
        return;
    }
    let (rig, state) = rig_with_every_part_off();
    let one = rig.root.path().join("repo");
    git(&one, &["branch", "release"]);
    let two = rig.root.path().join("repo-two");
    git(
        rig.root.path(),
        &["clone", "-q", "repo", &two.to_string_lossy()],
    );

    git(
        &one,
        &["remote", "add", "origin", "https://github.com/acme/one.git"],
    );
    git(
        &two,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/acme/two.git",
        ],
    );

    // A project of two repositories, each pointed at its folder.
    let made = post(
        &state,
        "/api/projects",
        json!({ "name": "Version one", "repos": REPOS }),
    )
    .await;
    let id = made["project"]["id"].as_str().expect("an id").to_string();
    post(&state, "/api/projects/active", json!({ "id": id })).await;
    for (repo, dir) in REPOS.iter().zip([&one, &two]) {
        post(
            &state,
            "/api/repo-path",
            json!({ "repo": repo, "path": dir, "project": id, "confirm": true }),
        )
        .await;
    }
    post(
        &state,
        &format!("/api/projects/{id}/client-engagement"),
        json!({ "client_engagement": false }),
    )
    .await;
    post(
        &state,
        &format!("/api/projects/{id}/client-name"),
        json!({ "client_name": "Example Client" }),
    )
    .await;
    // The fake model plays the engine's passes; a new project runs the agent finder.
    use_engine_finder(&state, &id);

    // Choose the branch to inspect.
    let branches = get(
        &state,
        &format!("/api/projects/{id}/git/branches?repo=acme%2Fone"),
    )
    .await;
    assert!(branches["branches"]
        .as_array()
        .is_some_and(|b| b.contains(&json!("release"))));
    post(
        &state,
        &format!("/api/projects/{id}/git/checkout"),
        json!({ "repo": "acme/one", "branch": "release", "create": false }),
    )
    .await;
    assert_eq!(git(&one, &["rev-parse", "--abbrev-ref", "HEAD"]), "release");

    // The scan proposes rules; pick one the scan proposed and keep the draft.
    let scan = post(&state, "/api/onboard/scan", json!({ "repos": REPOS })).await;
    let proposed = scan["proposed_rules"].as_array().expect("proposed rules");
    let picked = &proposed.first().expect("a proposed rule")["id"];
    post(
        &state,
        "/api/onboard/draft",
        json!({ "scan": scan, "audit": null, "repo_selection": { "acme/one": [picked] } }),
    )
    .await;
    post(&state, "/api/onboard/preflight", json!({ "repos": REPOS })).await;

    // Inspect. A saved request may still ask for the pass that is off: it does not run.
    let request = json!({
        "repos": REPOS,
        "rules": [
            { "id": picked, "directive": "Keep to it.", "repos": [] },
            { "id": "unchecked-input", "directive": "Every input must be checked before it is used." },
        ],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": true,
        "deep": true,
    });
    let job = inspect(&state, &request).await;
    let report = &job["report"];
    assert!(report["deep"].is_null(), "the extra review did not run");
    assert!(
        !report["proposed_rules"]
            .as_array()
            .expect("the engine's proposals")
            .iter()
            .any(|r| r["id"] == camerata_api_types::features::INTEGRATION_CONTRACT_RULE_ID),
        "the integration contract belongs to governed development"
    );

    // Finish onboarding.
    post(&state, "/api/onboard/complete", json!({})).await;

    // The pass that is off is not in the saved request either, so a resume does not price it.
    let run = report["run_id"].as_str().expect("the run is saved");
    let runs = get(&state, "/api/inspections").await;
    assert!(runs.to_string().contains(run), "{runs}");
    let saved = crate::run_store::read_record_in(&crate::run_store::runs_dir().join(run));
    assert_eq!(saved.expect("the saved run").args["deep"], false);

    // List the findings and decide one.
    get(&state, &format!("/api/projects/{id}/review")).await;
    get(&state, &format!("/api/projects/{id}/review/queue")).await;
    let tree = get(&state, &format!("/api/projects/{id}/review/tree")).await;
    let node = tree["nodes"][0]["id"].as_str().expect("a group");
    let node = node.replace(':', "%3A").replace('/', "%2F");
    let sites = get(
        &state,
        &format!("/api/projects/{id}/review/sites?node={node}"),
    )
    .await;
    let key = sites["rows"][0]["site_key"].as_str().expect("a finding");
    post(
        &state,
        &format!("/api/projects/{id}/decisions"),
        json!({
            "scope": "site", "key": key, "state": "false_positive",
            "reason": "The input is checked by the caller.", "decided_by": "Reviewer",
        }),
    )
    .await;
    let decisions = get(&state, &format!("/api/projects/{id}/decisions")).await;
    assert!(
        decisions["decisions"]
            .as_array()
            .is_some_and(|d| d.iter().any(|d| d["key"] == key)),
        "the decision is kept: {decisions}"
    );
    get(&state, &format!("/api/projects/{id}/review/export-gate")).await;

    // Export what the client gets.
    export(&state, &id).await;

    // Inspect again after a commit, and export again.
    crate::test_git::write_file(&one, "src/added.rs", "pub fn added() {}\n");
    crate::test_git::commit_all(&one, "one more file");
    let again = post(
        &state,
        &format!("/api/projects/{id}/repos/acme%2Fone/rescan-changes"),
        json!({}),
    )
    .await;
    let job = again["job_id"].as_str().expect("a rescan starts");
    assert_eq!(finished(&state, job).await.status, "done");
    export(&state, &id).await;
}

/// The client package, when the machine has the program that makes its PDF.
async fn export(state: &AppState, id: &str) {
    if !camerata_test_env::typst_on_path_for("the client package of the version one walk") {
        return;
    }
    let package = call(
        state,
        "POST",
        &format!("/api/projects/{id}/product-export"),
        json!({}),
    )
    .await;
    assert!(package.starts_with(b"PK"), "a zip");
}
