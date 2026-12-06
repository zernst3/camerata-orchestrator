//! The client-delivery guard (#785): every route that can send code to a repository refuses on a
//! client engagement before any call to the code host, and an internal project is unchanged.
//!
//! The code host is the recording fake in [`crate::workspace::outbound`]: every delivery
//! primitive reports itself to it before it touches git or the network, and a repository whose
//! owner starts with `recorded-` stops there. A client route that reached a primitive would show
//! up as a recorded call, so "no recorded call" is the proof that the code host was never asked.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

use super::{refuse_client_delivery, GUARDED_ROUTES, NOTICE, REFUSED};
use crate::governed_push::HoldReason;
use crate::workspace::outbound;
use crate::AppState;

struct Rig {
    _tmp: TempDir,
    state: AppState,
    client: String,
    internal: String,
}

/// A state with a GitHub token set (so a handler that gets past the guard would go on to the code
/// host), a workspace folder, one client engagement and one internal project.
fn rig() -> Rig {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let state = AppState::from_data_dir(&root.join("data"));
    state
        .credential_store
        .set(crate::credentials::GITHUB_TOKEN, "made-up-test-token")
        .expect("memory credential store");
    state
        .settings
        .set_workspace_root(Some(root.join("work").to_string_lossy().into_owned()));
    let client = state
        .projects
        .create("Client engagement", Vec::new())
        .unwrap();
    assert!(
        client.client_engagement,
        "a new project is a client engagement"
    );
    let internal = state.projects.create("Own project", Vec::new()).unwrap();
    state
        .projects
        .update(&internal.id, |p| p.client_engagement = false)
        .unwrap();
    Rig {
        _tmp: tmp,
        state,
        client: client.id,
        internal: internal.id,
    }
}

async fn call(
    state: &AppState,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| serde_json::json!({ "raw": String::from_utf8_lossy(&bytes) }));
    (status, json)
}

fn is_refusal(status: StatusCode, body: &serde_json::Value) -> bool {
    status == StatusCode::CONFLICT && body["refused"] == REFUSED
}

/// One request per guarded route, aimed at a recorded test repository `repo`. Each is a request
/// that, past the guard, either reaches a delivery primitive or stops on its own validation: it
/// never touches the network either way.
fn requests(pid: &str, repo: &str) -> Vec<(&'static str, String, serde_json::Value)> {
    vec![
        (
            "ship",
            format!("/api/projects/{pid}/ship"),
            serde_json::json!({ "repo": repo, "branch": "work", "title": "t" }),
        ),
        (
            "git push",
            format!("/api/projects/{pid}/git/push"),
            serde_json::json!({ "repo": repo, "branch": "work" }),
        ),
        (
            "emit",
            format!("/api/projects/{pid}/emit"),
            serde_json::json!({}),
        ),
        (
            "open pull request",
            "/api/uow/S-1/pr/open".to_string(),
            serde_json::json!({}),
        ),
        (
            "investigation pull request ship",
            "/api/uow/S-1/intake/ship".to_string(),
            serde_json::json!({}),
        ),
        (
            "arm",
            "/api/onboard/arm".to_string(),
            serde_json::json!({ "rules": [] }),
        ),
        (
            "apply",
            "/api/onboard/apply".to_string(),
            serde_json::json!({ "rules": [] }),
        ),
        (
            "onboarding pull request",
            "/api/onboard/open-pr".to_string(),
            serde_json::json!({ "repos": [repo] }),
        ),
        (
            "ignore",
            "/api/onboard/ignore".to_string(),
            serde_json::json!({ "repo": repo, "findings": [], "reason": "" }),
        ),
    ]
}

#[tokio::test]
async fn every_guarded_route_refuses_a_client_engagement_with_no_call_to_the_code_host() {
    let rig = rig();
    rig.state.projects.set_active(&rig.client);
    let repo = "recorded-client/refused-all";
    let sent = requests(&rig.client, repo);
    assert_eq!(
        sent.len(),
        GUARDED_ROUTES.len(),
        "one request per guarded route"
    );
    for (name, uri, body) in sent {
        let (status, json) = call(&rig.state, &uri, body).await;
        assert!(
            is_refusal(status, &json),
            "{name} ({uri}) was not refused: {status} {json}"
        );
        assert_eq!(json["message"], NOTICE, "{name}");
        assert_eq!(json["error"], NOTICE, "{name}");
    }
    assert_eq!(
        outbound::calls_for(repo),
        Vec::<String>::new(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn the_client_ship_route_refuses_where_an_internal_project_reaches_the_code_host() {
    let rig = rig();
    let repo = "recorded-client/ship-twin";
    let body = serde_json::json!({ "repo": repo, "branch": "work", "title": "t" });

    let (status, json) = call(
        &rig.state,
        &format!("/api/projects/{}/ship", rig.client),
        body.clone(),
    )
    .await;
    assert!(is_refusal(status, &json), "{status} {json}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "client ship reached the code host"
    );

    // The same request on an internal project is NOT refused and reaches the code host (the
    // recording fake answers with its error), so the empty record above means something.
    let (status, json) = call(
        &rig.state,
        &format!("/api/projects/{}/ship", rig.internal),
        body,
    )
    .await;
    assert!(!is_refusal(status, &json), "{status} {json}");
    assert_eq!(outbound::calls_for(repo), vec!["ship".to_string()]);
}

#[tokio::test]
async fn the_client_onboarding_pull_request_refuses_where_an_internal_project_reaches_the_code_host(
) {
    let rig = rig();
    let repo = "recorded-client/onboard-pr-twin";
    let body = serde_json::json!({ "repos": [repo] });

    rig.state.projects.set_active(&rig.client);
    let (status, json) = call(&rig.state, "/api/onboard/open-pr", body.clone()).await;
    assert!(is_refusal(status, &json), "{status} {json}");
    assert!(outbound::calls_for(repo).is_empty());

    rig.state.projects.set_active(&rig.internal);
    let (status, json) = call(&rig.state, "/api/onboard/open-pr", body).await;
    assert!(!is_refusal(status, &json), "{status} {json}");
    assert_eq!(
        outbound::calls_for(repo),
        vec!["open_pr_with_base".to_string()]
    );
}

#[tokio::test]
async fn an_internal_project_passes_every_guarded_route() {
    let rig = rig();
    rig.state.projects.set_active(&rig.internal);
    let repo = "recorded-own/passes-all";
    for (name, uri, body) in requests(&rig.internal, repo) {
        let (status, json) = call(&rig.state, &uri, body).await;
        assert!(
            !is_refusal(status, &json),
            "{name} ({uri}) was refused: {status} {json}"
        );
    }
}

#[tokio::test]
async fn emit_local_refuses_a_push_or_a_pull_request_but_not_a_local_write() {
    let rig = rig();
    let uri = format!("/api/projects/{}/emit-local", rig.client);
    for body in [
        serde_json::json!({ "branch": true, "push": true }),
        serde_json::json!({ "branch": true, "push": true, "open_pr": true }),
        // A pull request asks for a push, so it is a push.
        serde_json::json!({ "open_pr": true }),
    ] {
        let (status, json) = call(&rig.state, &uri, body.clone()).await;
        assert_eq!(json["refused"], REFUSED, "{body}: {status} {json}");
        assert_eq!(json["message"], NOTICE);
    }
    // Writing the files into the working copy sends nothing: not refused.
    for body in [
        serde_json::json!({}),
        serde_json::json!({ "branch": false, "push": false, "open_pr": false }),
        serde_json::json!({ "branch": true }),
    ] {
        let (_, json) = call(&rig.state, &uri, body.clone()).await;
        assert_ne!(json["refused"], REFUSED, "{body}: {json}");
    }
    // An internal project may push: the request is not refused.
    let internal = format!("/api/projects/{}/emit-local", rig.internal);
    let (_, json) = call(&rig.state, &internal, serde_json::json!({ "push": true })).await;
    assert_ne!(json["refused"], REFUSED, "{json}");
}

// ── Fail closed ──────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_engagement_lookup_that_errors_refuses_every_route() {
    let rig = rig();
    rig.state.projects.set_active(&rig.internal);
    // The project store cannot be read from now on: the engagement kind is unknown.
    rig.state.projects.poison_for_test();
    assert!(rig.state.projects.active().is_none(), "the lookup fails");
    let repo = "recorded-own/fail-closed";
    for (name, uri, body) in requests(&rig.internal, repo) {
        let (status, json) = call(&rig.state, &uri, body).await;
        assert!(
            is_refusal(status, &json),
            "{name} ({uri}) went through: {status} {json}"
        );
    }
    let (_, json) = call(
        &rig.state,
        &format!("/api/projects/{}/emit-local", rig.internal),
        serde_json::json!({ "push": true }),
    )
    .await;
    assert_eq!(json["refused"], REFUSED, "{json}");
    assert!(outbound::calls_for(repo).is_empty());
}

#[test]
fn the_guard_refuses_an_unknown_project_and_no_active_project() {
    let rig = rig();
    let unknown = refuse_client_delivery(&rig.state.projects, Some("no-such-project"));
    assert_eq!(unknown, Err(super::Refusal(HoldReason::EngagementUnknown)));

    let store = crate::project::ProjectStore::new();
    let none = refuse_client_delivery(&store, None);
    assert_eq!(none, Err(super::Refusal(HoldReason::EngagementUnknown)));
}

#[test]
fn the_guard_names_the_client_engagement_and_passes_an_internal_project() {
    let rig = rig();
    assert_eq!(
        refuse_client_delivery(&rig.state.projects, Some(&rig.client)),
        Err(super::Refusal(HoldReason::ClientEngagement))
    );
    assert_eq!(
        refuse_client_delivery(&rig.state.projects, Some(&rig.internal)),
        Ok(())
    );
    // None is the active project.
    rig.state.projects.set_active(&rig.client);
    assert!(refuse_client_delivery(&rig.state.projects, None).is_err());
    rig.state.projects.set_active(&rig.internal);
    assert_eq!(refuse_client_delivery(&rig.state.projects, None), Ok(()));
}

#[test]
fn the_notice_is_the_owners_sentence_word_for_word() {
    assert_eq!(
        NOTICE,
        "Not sent. On a client engagement, delivery to the client's repository waits for the approval step, which is not built yet. Nothing left this machine."
    );
}

// ── The list of routes cannot drift from the router ──────────────────────────────────────────

fn source(rel: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The text of the `.route(...)` registration of `path` in the router.
fn registration(lib: &str, path: &str) -> String {
    let at = lib
        .find(&format!("\"{path}\""))
        .unwrap_or_else(|| panic!("{path} is not registered in the router"));
    let rest = &lib[at..];
    let end = rest.find("\n        .route(").unwrap_or(rest.len());
    rest[..end].to_string()
}

#[test]
fn every_guarded_route_is_layered_with_the_gate_in_the_router() {
    let lib = source("lib.rs");
    for (method, path) in GUARDED_ROUTES {
        assert_eq!(*method, "POST", "{path}");
        let reg = registration(&lib, path);
        assert!(
            reg.contains("delivery_gate"),
            "{path} is on the guarded list but the router does not layer the gate on it:\n{reg}"
        );
    }
}

#[test]
fn only_guarded_routes_carry_the_gate() {
    let lib = source("lib.rs");
    let gated = lib.matches(".layer(delivery_gate.clone())").count();
    assert_eq!(
        gated,
        GUARDED_ROUTES.len(),
        "the router layers the gate on {gated} routes; GUARDED_ROUTES lists {}",
        GUARDED_ROUTES.len()
    );
}

/// Every non-test source file that calls a delivery primitive, with the guarded route handler
/// that calls it. A caller added anywhere else fails here until it is guarded and listed.
const PRIMITIVE_CALLERS: &[(&str, &str)] = &[
    // The operator's routes, each behind `delivery_gate` (or the guard by name for emit-local).
    ("routes/settings_git.rs", "ship, git/push"),
    ("routes/investigation_pr.rs", "pr/open"),
    ("routes/uow_state.rs", "intake/ship"),
    (
        "routes/onboarding.rs",
        "apply, open-pr, arm, ignore, emit, emit-local",
    ),
    // The primitives themselves, the governed runs (held by `governed_push`, #415) and a new
    // app (a brand new repository the owner creates, not a client's).
    ("workspace.rs", "the primitives"),
    ("arm.rs", "the primitives"),
    ("governed_push.rs", "the governed runs' hold"),
    (
        "dev_implement_run.rs",
        "governed run, held by governed_push",
    ),
    ("pr_resolve_run.rs", "governed run, held by governed_push"),
    ("create_app.rs", "a new repository, not a client's"),
];

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_file_outside_the_guarded_routes_calls_a_delivery_primitive() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    // Built from parts so this file does not itself look like a caller to the scans of
    // `governed_push` (they search for the call text).
    let needles: Vec<String> = [
        "workspace::push_branch",
        "workspace::ship",
        "workspace::open_pr_with_base",
        "workspace::open_branch_pr",
        "workspace::apply_local",
        "workspace::apply_local_and_push",
        "arm::arm_repo",
    ]
    .iter()
    .map(|n| format!("{n}{}", '('))
    .collect();
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // Tests are not delivery routes: only the code before a file's test module counts.
        let text = std::fs::read_to_string(&file).unwrap();
        let live = text.split("#[cfg(test)]").next().unwrap_or("");
        if rel.contains("test") || rel.starts_with("client_delivery") {
            continue;
        }
        let calls = needles.iter().any(|n| live.contains(n));
        if calls {
            assert!(
                PRIMITIVE_CALLERS.iter().any(|(f, _)| *f == rel),
                "{rel} calls a delivery primitive but is not in PRIMITIVE_CALLERS: guard its route \
                 with `delivery_gate` (or `refuse_client_delivery`), add it to GUARDED_ROUTES and list it here"
            );
        }
    }
}

#[test]
fn the_routes_that_call_the_guard_by_name_do_so_before_any_other_work() {
    let onboarding = source("routes/onboarding.rs");
    let at = onboarding
        .find("pub(crate) async fn emit_project_local(")
        .expect("emit_project_local exists");
    let body = &onboarding[at..];
    let guard = body
        .find("refuse_client_delivery(")
        .expect("emit-local calls the guard");
    let token = body
        .find("state.github_token()")
        .expect("emit-local reads the token");
    assert!(
        guard < token,
        "emit-local must refuse before it reads the token"
    );
}
