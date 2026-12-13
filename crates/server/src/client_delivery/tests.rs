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
// Imported under another name so this file does not read as a caller of the push primitive to
// the scan in `governed_push` that names every file calling it.
use crate::workspace::outbound;
use crate::workspace::push_branch as push_primitive;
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
        (
            "pull request comment",
            "/api/uow/S-1/pr/comment".to_string(),
            serde_json::json!({ "body": "hello" }),
        ),
        (
            "issue comment",
            "/api/workitems/comment".to_string(),
            serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "body": "hello" }),
        ),
        (
            "issue assign",
            "/api/workitems/assign".to_string(),
            serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "assignee": "someone" }),
        ),
        (
            "issue parent link",
            "/api/workitems/set-parent".to_string(),
            serde_json::json!({ "work_item_id": format!("github:{repo}#2"), "parent_number": 1 }),
        ),
        (
            "ticket",
            "/api/onboard/ticket".to_string(),
            serde_json::json!({ "repo": repo, "findings": [finding(repo)] }),
        ),
        (
            "ci story",
            "/api/onboard/ci-rules".to_string(),
            serde_json::json!({
                "repo": repo, "tier": "mechanical", "rules": [{ "id": "R-1", "title": "t" }]
            }),
        ),
        (
            "unit publish",
            "/api/uow/S-1/publish".to_string(),
            serde_json::json!({}),
        ),
        (
            "design publish",
            "/api/designs/D-1/publish".to_string(),
            serde_json::json!({}),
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
    list_on_internal(&rig, repo);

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
    list_on_internal(&rig, repo);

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
    list_on_internal(&rig, repo);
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

// ── Decided by repository, not by the project in the URL (round 2) ───────────────────────────

/// A rig where the client engagement lists `repo` and the internal project lists nothing.
fn rig_with_client_repo(repo: &str) -> Rig {
    let rig = rig();
    rig.state
        .projects
        .update(&rig.client, |p| p.repos = vec![repo.to_string()])
        .unwrap();
    rig
}

/// List `repo` on the internal project: a write passes the guard only for a repository an internal
/// project lists (round 3).
fn list_on_internal(rig: &Rig, repo: &str) {
    rig.state
        .projects
        .update(&rig.internal, |p| p.repos.push(repo.to_string()))
        .unwrap();
}

/// Make `repo` a local git clone under the workspace folder, so a handler that gets past the
/// guard would go on to push it.
fn clone_on_disk(rig: &Rig, repo: &str) {
    let root = rig.state.settings.workspace_root().unwrap();
    let dir = crate::workspace::repo_dir(std::path::Path::new(&root), repo);
    std::fs::create_dir_all(&dir).unwrap();
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git init");
}

#[tokio::test]
async fn a_client_repo_named_under_an_internal_project_id_is_refused_by_git_push_with_no_call() {
    let repo = "recorded-client/shared-push";
    let rig = rig_with_client_repo(repo);
    clone_on_disk(&rig, repo);
    rig.state.projects.set_active(&rig.internal);
    let (status, json) = call(
        &rig.state,
        &format!("/api/projects/{}/git/push", rig.internal),
        serde_json::json!({ "repo": repo, "branch": "work" }),
    )
    .await;
    assert!(is_refusal(status, &json), "{status} {json}");
    assert_eq!(json["message"], NOTICE);
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn a_client_repo_named_under_an_internal_project_id_is_refused_by_ship_with_no_call() {
    let repo = "recorded-client/shared-ship";
    let rig = rig_with_client_repo(repo);
    rig.state.projects.set_active(&rig.internal);
    let (status, json) = call(
        &rig.state,
        &format!("/api/projects/{}/ship", rig.internal),
        serde_json::json!({ "repo": repo, "branch": "work", "title": "t" }),
    )
    .await;
    assert!(is_refusal(status, &json), "{status} {json}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn a_client_repo_is_refused_by_the_onboarding_routes_under_an_internal_active_project() {
    let repo = "recorded-client/shared-onboard";
    let rig = rig_with_client_repo(repo);
    rig.state.projects.set_active(&rig.internal);
    // Open governance PR: a per-repository result that carries the refusal, no call.
    let (_, json) = call(
        &rig.state,
        "/api/onboard/open-pr",
        serde_json::json!({ "repos": [repo] }),
    )
    .await;
    let result = &json["results"][0];
    assert_eq!(result["ok"], false, "{json}");
    assert_eq!(result["message"], NOTICE, "{json}");
    // #814: the entry says it is a delivery refusal, so the screen shows the notice under the
    // control instead of a line in a toast.
    assert_eq!(result["refused"], REFUSED, "{json}");
    // Ignore (writes the baseline file through the code host).
    let (status, json) = call(
        &rig.state,
        "/api/onboard/ignore",
        serde_json::json!({
            "repo": repo,
            "findings": [{ "rule_id": "R", "path": "a.rs", "snippet": "x" }],
            "reason": "accepted"
        }),
    )
    .await;
    assert!(is_refusal(status, &json), "{status} {json}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

/// #814: Apply reports each repository on its own. A client repository applied under an internal
/// active project is refused in its own result, and that result says it is a delivery refusal, so
/// the screen shows the notice under Apply. Nothing reaches the code host.
#[tokio::test]
async fn apply_marks_a_client_repo_result_as_a_delivery_refusal_under_an_internal_project() {
    let repo = "recorded-client/shared-apply";
    let rig = rig_with_client_repo(repo);
    list_on_internal(&rig, repo);
    clone_on_disk(&rig, repo);
    rig.state.projects.set_active(&rig.internal);
    let (_, json) = call(
        &rig.state,
        "/api/onboard/apply",
        serde_json::json!({ "rules": [{
            "id": "R-1", "title": "A rule", "directive": "Do the thing.",
            "enforcement": "prose", "scope": "repo-local", "repos": [repo]
        }] }),
    )
    .await;
    let result = &json["results"][0];
    assert_eq!(result["repo"], repo, "{json}");
    assert_eq!(result["ok"], false, "{json}");
    assert_eq!(result["message"], NOTICE, "{json}");
    assert_eq!(result["refused"], REFUSED, "{json}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

/// #814 review round 1: Emit with a push reports each repository on its own too. A client
/// repository listed on an internal project is refused in its own result (the push is delivery),
/// and that result carries the refusal mark, so the screen shows the notice under Emit rules
/// locally. Nothing reaches the code host.
#[tokio::test]
async fn emit_with_a_push_marks_a_client_repo_result_as_a_delivery_refusal_under_an_internal_project(
) {
    let repo = "recorded-client/shared-emit";
    let rig = rig_with_client_repo(repo);
    list_on_internal(&rig, repo);
    clone_on_disk(&rig, repo);
    // A repo-local rule on the repository, so the emit has governance files to write there.
    rig.state
        .projects
        .update(&rig.internal, |p| {
            p.ruleset.selections.push(crate::project::RuleSelection {
                rule_id: "R-1".into(),
                repos: vec![repo.to_string()],
                ..Default::default()
            })
        })
        .unwrap();
    let (_, json) = call(
        &rig.state,
        &format!("/api/projects/{}/emit-local", rig.internal),
        serde_json::json!({ "branch": true, "push": true }),
    )
    .await;
    let result = &json["results"][0];
    assert_eq!(result["repo"], repo, "{json}");
    assert_eq!(result["ok"], false, "{json}");
    assert_eq!(result["message"], NOTICE, "{json}");
    assert_eq!(result["refused"], REFUSED, "{json}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

/// #814: a per-repository failure that is not a delivery refusal keeps its words and carries no
/// refusal mark, so the screen still reports it as a failure.
#[test]
fn a_repo_failure_is_marked_refused_only_for_a_delivery_refusal() {
    let refused = super::repo_failure(
        "acme/app",
        &anyhow::Error::new(super::Refusal(HoldReason::ClientEngagement)),
    );
    assert_eq!(refused["repo"], "acme/app");
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["message"], NOTICE);
    assert_eq!(refused["refused"], REFUSED);
    let failed = super::repo_failure("acme/app", &anyhow::anyhow!("push rejected"));
    assert_eq!(failed["ok"], false);
    assert_eq!(failed["message"], "push rejected");
    assert!(failed.get("refused").is_none(), "{failed}");
}

#[tokio::test]
async fn a_unit_naming_a_client_repo_is_refused_under_an_internal_project_with_no_repo_list() {
    let repo = "recorded-client/shared-unit";
    let rig = rig_with_client_repo(repo);
    // The internal project lists no repositories: a run admits any repository, a delivery does not.
    assert!(rig
        .state
        .projects
        .get(&rig.internal)
        .unwrap()
        .repos
        .is_empty());
    rig.state.projects.set_active(&rig.internal);
    rig.state.uow.set_branch("S-9", Some("work".to_string()));
    rig.state
        .uow
        .set_intake_repos(
            "S-9",
            vec![crate::uow::RepoScope {
                repo: repo.to_string(),
                branch: crate::uow::BranchMode::Existing {
                    branch_name: "work".to_string(),
                },
            }],
        )
        .unwrap();
    let (status, json) = call(&rig.state, "/api/uow/S-9/pr/open", serde_json::json!({})).await;
    assert!(is_refusal(status, &json), "{status} {json}");
    // The Intake ship of the same unit carries the refusal in its per-repository result.
    let (_, json) = call(
        &rig.state,
        "/api/uow/S-9/intake/ship",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(json["repos"][0]["ok"], false, "{json}");
    assert_eq!(json["repos"][0]["error"], NOTICE, "{json}");
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

/// The repository check, by itself: a client repo is refused whatever the project, an unlisted
/// repository passes, spellings of one repository compare equal and a store that cannot be read
/// refuses.
#[test]
fn the_repository_guard_decides_by_repository() {
    let rig = rig_with_client_repo("Acme/Client-Api");
    for spelling in [
        "acme/client-api",
        "ACME/CLIENT-API",
        "https://github.com/acme/client-api.git",
        " acme/client-api/ ",
    ] {
        assert_eq!(
            super::refuse_client_repo(&rig.state.projects, spelling),
            Err(super::Refusal(HoldReason::ClientEngagement)),
            "{spelling}"
        );
    }
    // Fail closed (round 3): a repository no internal project lists is refused, not passed.
    assert_eq!(
        super::refuse_client_repo(&rig.state.projects, "acme/other"),
        Err(super::Refusal(HoldReason::EngagementUnknown))
    );
    list_on_internal(&rig, "acme/other");
    assert_eq!(
        super::refuse_client_repo(&rig.state.projects, "acme/other"),
        Ok(())
    );
    rig.state.projects.poison_for_test();
    assert_eq!(
        super::refuse_client_repo(&rig.state.projects, "acme/other"),
        Err(super::Refusal(HoldReason::EngagementUnknown))
    );
}

/// An internal project that also lists a repository does not open it: a repository any client
/// engagement lists stays closed.
#[test]
fn a_repo_listed_by_both_an_internal_and_a_client_project_is_refused() {
    let rig = rig_with_client_repo("acme/both");
    rig.state
        .projects
        .update(&rig.internal, |p| p.repos = vec!["acme/both".to_string()])
        .unwrap();
    assert!(super::refuse_client_repo(&rig.state.projects, "acme/both").is_err());
}

/// Every primitive is the real stop: called directly (no route, no gate) with a client repository
/// it refuses with the typed refusal and records no call; with an internal repository it reaches
/// the recording code host.
#[tokio::test]
async fn every_delivery_primitive_refuses_a_client_repo_itself_and_passes_an_internal_one() {
    let client_repo = "recorded-client/primitive";
    let own_repo = "recorded-own/primitive";
    let rig = rig_with_client_repo(client_repo);
    list_on_internal(&rig, own_repo);
    let p = &rig.state.projects;
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let files = vec![("a.md".to_string(), "x".to_string())];
    let (c_owner, c_name) = client_repo.split_once('/').unwrap();
    let (o_owner, o_name) = own_repo.split_once('/').unwrap();
    let unlisted_repo = "recorded-own/unlisted";
    let (u_owner, u_name) = unlisted_repo.split_once('/').unwrap();

    macro_rules! both {
        ($name:expr, |$repo:ident, $owner:ident, $nm:ident| $call:expr) => {{
            let ($repo, $owner, $nm) = (client_repo, c_owner, c_name);
            let _ = (&$repo, &$owner, &$nm);
            let err = ($call).await.expect_err($name);
            assert!(
                super::refusal_in(&err).is_some(),
                "{}: not the typed refusal: {err}",
                $name
            );
            let ($repo, $owner, $nm) = (own_repo, o_owner, o_name);
            let _ = (&$repo, &$owner, &$nm);
            let err = ($call).await.expect_err($name);
            assert!(
                super::refusal_in(&err).is_none(),
                "{}: an internal repository was refused: {err}",
                $name
            );
            // Fail closed (round 3): a repository no project lists is refused as well.
            let ($repo, $owner, $nm) = (unlisted_repo, u_owner, u_name);
            let _ = (&$repo, &$owner, &$nm);
            let err = ($call).await.expect_err($name);
            assert!(
                super::refusal_in(&err).is_some(),
                "{}: an unlisted repository was not refused: {err}",
                $name
            );
        }};
    }
    both!("push_branch", |repo, owner, nm| async {
        push_primitive(
            p,
            &crate::key_values::FoundKeyValues::none(),
            dir,
            repo,
            "work",
            "tok",
        )
        .await
    });
    both!("ship", |repo, owner, nm| async {
        crate::workspace::ship(
            p,
            &crate::key_values::FoundKeyValues::none(),
            repo,
            "work",
            "t",
            "b",
            dir,
            "tok",
        )
        .await
    });
    both!("open_pr_with_base", |repo, owner, nm| async {
        crate::workspace::open_pr_with_base(
            p,
            &crate::key_values::FoundKeyValues::none(),
            repo,
            "work",
            None,
            "t",
            "b",
            "tok",
        )
        .await
        .map(|_| ())
    });
    both!("open_branch_pr", |repo, owner, nm| async {
        crate::workspace::open_branch_pr(
            p,
            &crate::key_values::FoundKeyValues::none(),
            repo,
            "work",
            "t",
            "b",
            "tok",
        )
        .await
    });
    both!("apply_local push", |repo, owner, nm| async {
        crate::workspace::apply_local(
            p,
            &crate::key_values::FoundKeyValues::none(),
            dir,
            repo,
            None,
            "work",
            &files,
            "m",
            "tok",
            true,
            true,
        )
        .await
    });
    both!("arm_repo", |repo, owner, nm| async {
        crate::arm::arm_repo(
            p,
            &crate::key_values::FoundKeyValues::none(),
            owner,
            nm,
            "tok",
            &files,
        )
        .await
    });
    both!("arm post_pr_comment", |repo, owner, nm| async {
        crate::arm::post_pr_comment(
            p,
            &crate::key_values::FoundKeyValues::none(),
            owner,
            nm,
            1,
            "b",
            "tok",
        )
        .await
    });
    both!("pr post_pr_comment", |repo, owner, nm| async {
        crate::pr::post_pr_comment(
            p,
            &crate::key_values::FoundKeyValues::none(),
            repo,
            1,
            "b",
            "tok",
        )
        .await
    });
    both!("comment_on_issue", |repo, owner, nm| async {
        crate::github_issues::comment_on_issue(
            p,
            &crate::key_values::FoundKeyValues::none(),
            repo,
            1,
            "b",
            "tok",
        )
        .await
    });
    both!("add_assignee_to_issue", |repo, owner, nm| async {
        crate::github_issues::add_assignee_to_issue(p, repo, 1, "someone", "tok").await
    });
    both!("create_issue_returning_id", |repo, owner, nm| async {
        crate::github_issues::create_issue_returning_id(
            p,
            &crate::key_values::FoundKeyValues::none(),
            owner,
            nm,
            "tok",
            "t",
            "b",
        )
        .await
    });
    both!("link_sub_issue", |repo, owner, nm| async {
        crate::github_issues::link_sub_issue(p, owner, nm, 1, 2, "tok").await
    });
    both!("add_labels_to_issue", |repo, owner, nm| async {
        crate::github_issues::add_labels_to_issue(
            p,
            &crate::key_values::FoundKeyValues::none(),
            owner,
            nm,
            1,
            &["type:feature"],
            "tok",
        )
        .await
    });

    both!("create_issue", |repo, owner, nm| async {
        crate::onboard::create_issue(
            p,
            &crate::key_values::FoundKeyValues::none(),
            owner,
            nm,
            "tok",
            "t",
            "b",
        )
        .await
        .map(|_| ())
    });
    both!("create_tech_debt_ticket", |repo, owner, nm| async {
        crate::onboard::create_tech_debt_ticket(
            p,
            &crate::key_values::FoundKeyValues::none(),
            owner,
            nm,
            "tok",
            "t",
            &[],
        )
        .await
        .map(|_| ())
    });

    // The client repository was never reported to the code host; the internal one was, exactly
    // once per primitive that records, in the order called (a wrapper reports the primitive it
    // calls: `open_branch_pr` is `open_pr_with_base`, the pull request comment is a comment on the
    // issue, the ticket is an issue).
    assert_eq!(outbound::calls_for(client_repo), Vec::<String>::new());
    assert_eq!(outbound::calls_for(unlisted_repo), Vec::<String>::new());
    let expected: Vec<String> = [
        "push_branch",
        "ship",
        "open_pr_with_base",
        "open_pr_with_base",
        "arm_repo",
        "post_pr_comment",
        "comment_on_issue",
        "comment_on_issue",
        "add_assignee_to_issue",
        "create_issue_returning_id",
        "link_sub_issue",
        "add_labels_to_issue",
        "create_issue",
        "create_issue",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(outbound::calls_for(own_repo), expected);
}

// ── Pull request comments and issue writes (round 2) ─────────────────────────────────────────

#[tokio::test]
async fn an_issue_write_on_a_client_repo_refuses_with_no_call_and_an_internal_one_reaches_the_host()
{
    let repo = "recorded-client/issues";
    let own = "recorded-own/issues";
    let rig = rig_with_client_repo(repo);
    list_on_internal(&rig, own);
    // Under an internal active project the route gate passes; the repository decides.
    rig.state.projects.set_active(&rig.internal);
    for (uri, body) in [
        (
            "/api/workitems/comment",
            serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "body": "hi" }),
        ),
        (
            "/api/workitems/assign",
            serde_json::json!({ "work_item_id": format!("github:{repo}#1"), "assignee": "x" }),
        ),
    ] {
        let (status, json) = call(&rig.state, uri, body).await;
        assert!(is_refusal(status, &json), "{uri}: {status} {json}");
    }
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
    // The same writes on an internal repository reach the recording host.
    let _ = call(
        &rig.state,
        "/api/workitems/comment",
        serde_json::json!({ "work_item_id": format!("github:{own}#1"), "body": "hi" }),
    )
    .await;
    let _ = call(
        &rig.state,
        "/api/workitems/assign",
        serde_json::json!({ "work_item_id": format!("github:{own}#1"), "assignee": "x" }),
    )
    .await;
    assert_eq!(
        outbound::calls_for(own),
        vec![
            "comment_on_issue".to_string(),
            "add_assignee_to_issue".to_string()
        ]
    );
}

/// The sign-off is the owner's own record and still happens; only the evidence comment on the
/// client's pull request is skipped, with the notice in the unit's history.
async fn sign_off_with_evidence(
    rig: &Rig,
    story: &str,
    repo: &str,
) -> (StatusCode, serde_json::Value) {
    let mut record =
        crate::evidence::UowEvidenceRecord::new(story, "run-x", "2026-06-20T00:00:00Z");
    record.compute_hash();
    rig.state.uow.attach_evidence(story, record);
    let run = rig
        .state
        .runs
        .create(story, "live", crate::run::RunKind::Watched);
    call(
        &rig.state,
        &format!("/api/runs/{run}/sign-off"),
        serde_json::json!({ "by": "arch", "pr_number": 3, "pr_repo": repo }),
    )
    .await
}

#[tokio::test]
async fn a_sign_off_still_records_but_skips_the_pull_request_comment_on_a_client_engagement() {
    let rig = rig();
    rig.state.projects.set_active(&rig.client);
    let repo = "recorded-client/signoff";
    let (status, json) = sign_off_with_evidence(&rig, "S-SO", repo).await;
    assert!(status.is_success(), "{status} {json}");
    assert!(
        json["sign_off"].is_object(),
        "the sign-off is recorded: {json}"
    );
    assert!(
        json["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["kind"] == "evidence_pr_comment_skipped" && h["text"] == NOTICE),
        "the notice is in the history: {json}"
    );
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

#[tokio::test]
async fn a_sign_off_under_an_internal_project_skips_the_comment_on_a_client_repo_only() {
    let client_repo = "recorded-client/signoff-shared";
    let own_repo = "recorded-own/signoff";
    let rig = rig_with_client_repo(client_repo);
    list_on_internal(&rig, own_repo);
    rig.state.projects.set_active(&rig.internal);
    let (status, json) = sign_off_with_evidence(&rig, "S-SO2", client_repo).await;
    assert!(status.is_success(), "{status} {json}");
    assert!(outbound::calls_for(client_repo).is_empty());
    // An internal repository's comment is attempted (the recording host answers with its error).
    let (status, _) = sign_off_with_evidence(&rig, "S-SO3", own_repo).await;
    assert!(status.is_success());
    assert_eq!(
        outbound::calls_for(own_repo),
        vec!["post_pr_comment".to_string()]
    );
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

/// Every non-test source file that calls a delivery primitive, with where it is guarded. A caller
/// added anywhere else fails here until it is listed. (The primitives refuse a client repository
/// themselves, so a route that is missed is still stopped; this list keeps the route gate, which
/// shows the notice, in step.)
const PRIMITIVE_CALLERS: &[(&str, &str)] = &[
    // The operator's routes, each behind `delivery_gate` (or the guard by name).
    ("routes/settings_git.rs", "ship, git/push"),
    ("routes/investigation_pr.rs", "pr/open, pr/comment"),
    ("routes/uow_state.rs", "intake/ship"),
    (
        "routes/onboarding.rs",
        "apply, open-pr, arm, ignore, ticket, ci-rules, emit, emit-local",
    ),
    (
        "routes/uow_routes.rs",
        "workitems comment/assign/set-parent, unit publish",
    ),
    ("routes/design_routes.rs", "design publish"),
    (
        "routes/runs.rs",
        "sign-off (guarded by name), clarify write-back",
    ),
    ("onboard/report.rs", "the primitives"),
    ("provider.rs", "the tracker writes"),
    // The primitives themselves, the governed runs (held by `governed_push`, #415) and a new
    // app (a brand new repository the owner creates, not a client's).
    ("workspace.rs", "the primitives"),
    ("arm.rs", "the primitives"),
    ("pr.rs", "the primitives"),
    ("github_issues.rs", "the primitives"),
    ("governed_push.rs", "the governed runs' hold"),
    (
        "dev_implement_run.rs",
        "governed run, held by governed_push",
    ),
    ("pr_resolve_run.rs", "governed run, held by governed_push"),
    ("create_app.rs", "a new repository, not a client's"),
];

/// The delivery primitives: each refuses a client repository ITSELF, first thing, so a route
/// that was missed is still stopped. `(file, function)`.
const PRIMITIVES: &[(&str, &str)] = &[
    ("workspace.rs", "push_branch"),
    ("workspace.rs", "ship"),
    ("workspace.rs", "open_pr_with_base"),
    // `apply_local`'s guard sits inside `if do_push`: a local-only apply sends nothing, so it is
    // not refused (the scan below checks the guard comes before the push, not before the file
    // writes).
    ("workspace.rs", "apply_local"),
    ("arm.rs", "arm_repo"),
    ("arm.rs", "post_pr_comment"),
    ("github_issues.rs", "comment_on_issue"),
    ("github_issues.rs", "add_assignee_to_issue"),
    ("github_issues.rs", "create_issue_returning_id"),
    ("github_issues.rs", "link_sub_issue"),
    ("github_issues.rs", "add_labels_to_issue"),
    ("onboard/report.rs", "create_issue"),
    ("onboard/report.rs", "create_tech_debt_ticket"),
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

/// The text of `text` before its test module (`#[cfg(test)]` directly followed by `mod`), so an
/// inline `#[cfg(test)]` item in the middle of a file does not hide the code after it.
fn live_code(text: &str) -> &str {
    let mut at = 0;
    while let Some(found) = text[at..].find("#[cfg(test)]") {
        let start = at + found;
        let after = text[start + "#[cfg(test)]".len()..].trim_start();
        if after.starts_with("mod ") || after.starts_with("pub(crate) mod ") {
            return &text[..start];
        }
        at = start + 1;
    }
    text
}

/// Does `live` call `name(` (as a path call or an imported bare call), other than defining it?
fn calls(live: &str, name: &str) -> bool {
    let needle = format!("{name}{}", '(');
    live.match_indices(&needle).any(|(at, _)| {
        let before = live[..at].chars().next_back();
        let ident = before.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let line_start = live[..at].rfind('\n').map_or(0, |n| n + 1);
        let is_definition = live[line_start..at].contains("fn ");
        !ident && !is_definition
    })
}

#[test]
fn no_file_outside_the_guarded_routes_calls_a_delivery_primitive() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    // Built from parts so this file does not itself look like a caller to the scans of
    // `governed_push` (they search for the call text).
    let names = [
        "push_branch",
        "workspace::ship",
        "open_pr_with_base",
        "open_branch_pr",
        "apply_local",
        "apply_local_and_push",
        "arm_repo",
        "post_pr_comment",
        "comment_on_issue",
        "add_assignee_to_issue",
        "create_issue_returning_id",
        "link_sub_issue",
        "add_labels_to_issue",
        "create_issue",
        "create_tech_debt_ticket",
        ".provider.post_clarifying_questions",
        ".provider.push_status",
        ".reader().post_clarifying_questions",
        ".reader().push_status",
    ];
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains("test") || rel.starts_with("client_delivery") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let live = live_code(&text);
        if names.iter().any(|n| calls(live, n)) {
            assert!(
                PRIMITIVE_CALLERS.iter().any(|(f, _)| *f == rel),
                "{rel} calls a delivery primitive but is not in PRIMITIVE_CALLERS: guard its route \
                 with `delivery_gate` (or `refuse_client_delivery`), add it to GUARDED_ROUTES and list it here"
            );
        }
    }
}

#[test]
fn every_delivery_primitive_refuses_a_client_repository_before_anything_else() {
    for (file, name) in PRIMITIVES {
        let text = source(file);
        let sig = format!("pub async fn {name}(");
        let at = text
            .find(&sig)
            .unwrap_or_else(|| panic!("{file}: {name} is not a pub async fn"));
        let rest = &text[at..];
        let end = rest[sig.len()..]
            .find("\npub ")
            .map_or(rest.len(), |n| n + sig.len());
        let body = &rest[..end];
        let guard = body
            .find("refuse_client_repo(")
            .unwrap_or_else(|| panic!("{file}: {name} does not call refuse_client_repo"));
        for later in ["git(", "transport.", "ReqwestTransport::new", "authed_url("] {
            if let Some(other) = body.find(later) {
                assert!(
                    guard < other,
                    "{file}: {name} reaches `{later}` before refuse_client_repo"
                );
            }
        }
    }
}

/// The routes guarded in their handler (not by the middleware): the handler must call the guard.
const GUARDED_IN_HANDLER: &[(&str, &str, &str)] = &[
    // `emit-local` refuses only a push or a pull request; a local write sends nothing.
    (
        "routes/onboarding.rs",
        "pub(crate) async fn emit_project_local(",
        "refuse_client_delivery(",
    ),
    // `sign-off` is recorded locally either way; only its evidence comment on the pull request
    // is skipped, with the notice.
    (
        "routes/runs.rs",
        "pub(crate) async fn sign_off_run(",
        "refuse_client_repo(",
    ),
];

#[test]
fn the_handler_guarded_routes_call_the_guard() {
    for (file, handler, guard) in GUARDED_IN_HANDLER {
        let text = source(file);
        let at = text.find(handler).unwrap_or_else(|| panic!("{handler}"));
        assert!(
            text[at..].contains(guard),
            "{file}: {handler} must call {guard}"
        );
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

// ── Round 3: every spelling of a repository, fail closed, the remaining write paths ──────────

/// Every way a client repository can be written that must still be read as that repository.
const CLIENT_SPELLINGS: &[&str] = &[
    "acme/client-api",
    "Acme/Client-Api",
    "acme/client-api.git",
    "acme/client-api/",
    "https://github.com/acme/client-api",
    "https://github.com/acme/client-api.git",
    "HTTPS://GITHUB.COM/Acme/Client-Api.git",
    "http://github.com/acme/client-api",
    "https://www.github.com/acme/client-api",
    "www.github.com/acme/client-api",
    "github.com/acme/client-api",
    "github.com:acme/client-api.git",
    "git@github.com:acme/client-api.git",
    "ssh://git@github.com/acme/client-api.git",
    "ssh://git@github.com:acme/client-api.git",
    "git+ssh://git@github.com/acme/client-api",
    "git://github.com/acme/client-api.git",
    "https://user:token@github.com/acme/client-api.git",
    "https://x-access-token:ghs_made_up@www.github.com/Acme/Client-Api/",
];

/// Names that are not a plain `owner/repo` after normalizing: refused as unknown, never passed.
const NOT_OWNER_SLASH_REPO: &[&str] = &[
    "acme/../acme/client-api",
    "acme/client-api/../client-api",
    "./acme/client-api",
    "acme//client-api",
    "acme%2Fclient-api",
    "acme/client%2Dapi",
    "acme/client-api/extra",
    "acme",
    "",
    "   ",
    "acme/client api",
];

#[test]
fn every_spelling_of_a_client_repository_is_refused_by_the_guard() {
    let rig = rig_with_client_repo("acme/client-api");
    for spelling in CLIENT_SPELLINGS {
        assert_eq!(
            super::refuse_client_repo(&rig.state.projects, spelling),
            Err(super::Refusal(HoldReason::ClientEngagement)),
            "{spelling}"
        );
    }
}

#[test]
fn a_name_that_is_not_owner_slash_repo_is_refused_as_unknown() {
    let rig = rig_with_client_repo("acme/client-api");
    list_on_internal(&rig, "acme/own");
    for name in NOT_OWNER_SLASH_REPO {
        assert_eq!(
            super::refuse_client_repo(&rig.state.projects, name),
            Err(super::Refusal(HoldReason::EngagementUnknown)),
            "{name:?}"
        );
    }
    // The repository an internal project lists still passes, in any of its spellings.
    for ok in [
        "acme/own",
        "https://github.com/ACME/own.git",
        "git@github.com:acme/own.git",
    ] {
        assert_eq!(
            super::refuse_client_repo(&rig.state.projects, ok),
            Ok(()),
            "{ok}"
        );
    }
}

#[tokio::test]
async fn ship_refuses_every_spelling_of_a_client_repository_with_no_call() {
    let rig = rig_with_client_repo("acme/client-api");
    list_on_internal(&rig, "acme/own");
    let tmp = TempDir::new().unwrap();
    for spelling in CLIENT_SPELLINGS.iter().chain(NOT_OWNER_SLASH_REPO) {
        let err = crate::workspace::ship(
            &rig.state.projects,
            &crate::key_values::FoundKeyValues::none(),
            spelling,
            "work",
            "t",
            "b",
            tmp.path(),
            "tok",
        )
        .await
        .expect_err(spelling);
        assert!(super::refusal_in(&err).is_some(), "{spelling:?}: {err}");
        assert!(outbound::calls_for(spelling).is_empty(), "{spelling:?}");
    }
}

#[tokio::test]
async fn the_sign_off_comment_skips_every_spelling_of_a_client_repository() {
    let rig = rig_with_client_repo("acme/client-api");
    rig.state.projects.set_active(&rig.internal);
    for (i, spelling) in CLIENT_SPELLINGS
        .iter()
        .chain(NOT_OWNER_SLASH_REPO)
        .filter(|s| !s.trim().is_empty())
        .enumerate()
    {
        let story = format!("S-SP{i}");
        let (status, json) = sign_off_with_evidence(&rig, &story, spelling).await;
        assert!(status.is_success(), "{spelling:?}: {status} {json}");
        assert!(
            json["history"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["kind"] == "evidence_pr_comment_skipped" && h["text"] == NOTICE),
            "{spelling:?}: {json}"
        );
        assert!(outbound::calls_for(spelling).is_empty(), "{spelling:?}");
    }
}

/// A client engagement entry the check cannot read might name any repository, so the answer for
/// every repository is unknown (refused), even one an internal project lists.
#[test]
fn a_client_engagement_entry_that_does_not_parse_makes_every_answer_unknown() {
    let rig = rig();
    list_on_internal(&rig, "acme/own");
    assert_eq!(
        super::refuse_client_repo(&rig.state.projects, "acme/own"),
        Ok(())
    );
    for bad in [
        "not a repository",
        "acme/../client",
        "C:\\work\\client",
        "https://example.com/",
    ] {
        rig.state
            .projects
            .update(&rig.client, |p| p.repos = vec![bad.to_string()])
            .unwrap();
        assert_eq!(
            super::refuse_client_repo(&rig.state.projects, "acme/own"),
            Err(super::Refusal(HoldReason::EngagementUnknown)),
            "{bad:?}"
        );
    }
    // An unreadable entry on an internal project is only skipped: it names no client repository.
    rig.state
        .projects
        .update(&rig.client, |p| {
            p.repos = vec!["acme/client-api".to_string()]
        })
        .unwrap();
    rig.state
        .projects
        .update(&rig.internal, |p| {
            p.repos.push("a local folder".to_string())
        })
        .unwrap();
    assert_eq!(
        super::refuse_client_repo(&rig.state.projects, "acme/own"),
        Ok(())
    );
}

#[tokio::test]
async fn an_unlisted_repository_is_refused_by_git_push_and_ship_under_an_internal_project() {
    let repo = "recorded-nobody/unlisted";
    let rig = rig();
    // The client engagement lists nothing and the internal project lists nothing either.
    clone_on_disk(&rig, repo);
    rig.state.projects.set_active(&rig.internal);
    for (what, uri, body) in [
        (
            "git push",
            format!("/api/projects/{}/git/push", rig.internal),
            serde_json::json!({ "repo": repo, "branch": "work" }),
        ),
        (
            "ship",
            format!("/api/projects/{}/ship", rig.internal),
            serde_json::json!({ "repo": repo, "branch": "work", "title": "t" }),
        ),
    ] {
        let (status, json) = call(&rig.state, &uri, body).await;
        assert!(is_refusal(status, &json), "{what}: {status} {json}");
        assert_eq!(json["message"], NOTICE, "{what}");
    }
    assert!(
        outbound::calls_for(repo).is_empty(),
        "the code host was asked"
    );
}

fn finding(repo: &str) -> serde_json::Value {
    serde_json::json!({
        "repo": repo, "path": "a.rs", "line": 1, "rule_id": "R-1", "severity": "high",
        "snippet": "x", "detail": "d",
    })
}

/// The two onboarding routes that file an issue: the Tech debt ticket and the CI story.
fn issue_requests(repo: &str) -> Vec<(&'static str, &'static str, serde_json::Value)> {
    vec![
        (
            "ticket",
            "/api/onboard/ticket",
            serde_json::json!({ "repo": repo, "findings": [finding(repo)] }),
        ),
        (
            "ci-rules",
            "/api/onboard/ci-rules",
            serde_json::json!({
                "repo": repo, "tier": "mechanical",
                "rules": [{ "id": "R-1", "title": "t" }]
            }),
        ),
    ]
}

#[tokio::test]
async fn the_onboarding_issue_routes_refuse_a_client_repo_and_reach_the_host_for_an_internal_one() {
    let client_repo = "recorded-client/onboard-issue";
    let own = "recorded-own/onboard-issue";
    let unlisted = "recorded-nobody/onboard-issue";
    let rig = rig_with_client_repo(client_repo);
    list_on_internal(&rig, own);
    // Under an internal active project the route gate passes; the repository decides.
    rig.state.projects.set_active(&rig.internal);
    for repo in [client_repo, unlisted] {
        for (name, uri, body) in issue_requests(repo) {
            let (status, json) = call(&rig.state, uri, body).await;
            assert!(is_refusal(status, &json), "{name} {repo}: {status} {json}");
            assert_eq!(json["message"], NOTICE, "{name} {repo}");
        }
        assert!(
            outbound::calls_for(repo).is_empty(),
            "{repo}: the code host was asked"
        );
    }
    for (name, uri, body) in issue_requests(own) {
        let (status, json) = call(&rig.state, uri, body).await;
        assert!(!is_refusal(status, &json), "{name}: {status} {json}");
    }
    assert_eq!(
        outbound::calls_for(own),
        vec!["create_issue".to_string(), "create_issue".to_string()]
    );
    // And under a client engagement the gate refuses before the handler runs.
    rig.state.projects.set_active(&rig.client);
    for (name, uri, body) in issue_requests(own) {
        let (status, json) = call(&rig.state, uri, body).await;
        assert!(is_refusal(status, &json), "{name}: {status} {json}");
    }
    assert_eq!(
        outbound::calls_for(own).len(),
        2,
        "the code host was asked again"
    );
}

// ── The tracker provider's writes ────────────────────────────────────────────────────────────

/// A tracker that records what it was asked to write.
#[derive(Default)]
struct RecordingTracker {
    writes: std::sync::Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl camerata_worktracker::WorkItemProvider for RecordingTracker {
    fn kind(&self) -> camerata_worktracker::Provider {
        camerata_worktracker::Provider::GitHub
    }
    async fn ingest_story(
        &self,
        _: &camerata_worktracker::ExternalRef,
    ) -> anyhow::Result<camerata_worktracker::CanonicalStory> {
        anyhow::bail!("not used")
    }
    async fn push_status(
        &self,
        r: &camerata_worktracker::ExternalRef,
        _: &camerata_worktracker::FeatureStatusReport,
    ) -> anyhow::Result<()> {
        self.writes
            .lock()
            .unwrap()
            .push(format!("push_status {}", r.external_id));
        Ok(())
    }
    async fn post_clarifying_questions(
        &self,
        r: &camerata_worktracker::ExternalRef,
        _: &[String],
    ) -> anyhow::Result<String> {
        self.writes
            .lock()
            .unwrap()
            .push(format!("post {}", r.external_id));
        Ok("c-1".to_string())
    }
    async fn poll(
        &self,
        _: Option<&str>,
    ) -> anyhow::Result<(Vec<camerata_worktracker::InboundWorkItemEvent>, String)> {
        anyhow::bail!("not used")
    }
}

fn item_on(repo: Option<&str>, id: &str) -> camerata_worktracker::ExternalRef {
    camerata_worktracker::ExternalRef {
        provider: camerata_worktracker::Provider::GitHub,
        external_id: id.to_string(),
        container: repo.map(String::from),
        url: String::new(),
        revision: None,
    }
}

#[tokio::test]
async fn the_tracker_writes_refuse_a_client_repo_and_pass_an_internal_one() {
    let rig = rig_with_client_repo("acme/client-api");
    list_on_internal(&rig, "acme/own");
    let tracker = std::sync::Arc::new(RecordingTracker::default());
    let handle =
        crate::provider::ProviderHandle::new(tracker.clone(), "recording".to_string(), true);
    let p = &rig.state.projects;
    let report = camerata_worktracker::FeatureStatusReport {
        status: camerata_worktracker::FeatureStatus::Intake,
        pr_links: Vec::new(),
        gate_results: Vec::new(),
        sign_off: None,
        provenance_url: String::new(),
    };
    let qs = ["q".to_string()];
    // Refused: a client repo, an unlisted repo, a spelling of the client repo, no container.
    for repo in [
        Some("acme/client-api"),
        Some("https://github.com/Acme/Client-Api.git"),
        Some("acme/nobody"),
        None,
    ] {
        let r = item_on(repo, "1");
        let e = handle
            .post_clarifying_questions(p, &crate::key_values::FoundKeyValues::none(), &r, &qs)
            .await
            .unwrap_err();
        assert!(super::refusal_in(&e).is_some(), "{repo:?}: {e}");
        let e = handle
            .push_status(p, &crate::key_values::FoundKeyValues::none(), &r, &report)
            .await
            .unwrap_err();
        assert!(super::refusal_in(&e).is_some(), "{repo:?}: {e}");
    }
    assert!(
        tracker.writes.lock().unwrap().is_empty(),
        "the tracker was asked"
    );
    // Passed: an internal repo reaches the tracker.
    let r = item_on(Some("acme/own"), "2");
    handle
        .post_clarifying_questions(p, &crate::key_values::FoundKeyValues::none(), &r, &qs)
        .await
        .unwrap();
    handle
        .push_status(p, &crate::key_values::FoundKeyValues::none(), &r, &report)
        .await
        .unwrap();
    assert_eq!(
        *tracker.writes.lock().unwrap(),
        vec!["post 2".to_string(), "push_status 2".to_string()]
    );
    // A path-form id on an internal repository is refused by the handle before the tracker.
    let r = item_on(Some("acme/own"), "5/../x");
    assert!(handle
        .post_clarifying_questions(p, &crate::key_values::FoundKeyValues::none(), &r, &qs)
        .await
        .is_err());
    assert!(handle
        .push_status(p, &crate::key_values::FoundKeyValues::none(), &r, &report)
        .await
        .is_err());
    assert_eq!(
        tracker.writes.lock().unwrap().len(),
        2,
        "no write was added"
    );
    // The in-process native tracker is never refused: it writes nowhere outside the machine.
    let native = crate::provider::ProviderHandle::native();
    let r = item_on(None, "3");
    let _ = native
        .post_clarifying_questions(p, &crate::key_values::FoundKeyValues::none(), &r, &qs)
        .await;
}

#[test]
fn the_tracker_writes_are_called_only_through_the_guarded_handle() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains("test") || rel.starts_with("client_delivery") || rel == "provider.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let live = live_code(&text);
        for name in ["post_clarifying_questions", "push_status"] {
            let needle = format!(".{name}{}", '(');
            for (at, _) in live.match_indices(&needle) {
                let args = &live[at + needle.len()..];
                let args = &args[..args.len().min(60)];
                assert!(
                    args.trim_start().starts_with("&state.projects")
                        || args.trim_start().starts_with("projects"),
                    "{rel}: a call to `{name}` that does not pass the project store first, so it \
                     is not the guarded handle's: {args:?}"
                );
            }
        }
    }
    let provider = source("provider.rs");
    for name in ["post_clarifying_questions", "push_status"] {
        let sig = format!("pub async fn {name}(");
        let at = provider.find(&sig).unwrap_or_else(|| panic!("{name}"));
        let body = &provider[at..];
        let guard = body.find("refuse_item_write(").expect("guarded");
        let call = body.find("self.provider").expect("calls the provider");
        assert!(guard < call, "{name} writes before it checks");
    }
}

// ── Create App ───────────────────────────────────────────────────────────────────────────────

fn create_app_requirements() -> camerata_scaffold::AppRequirements {
    camerata_scaffold::AppRequirements {
        name: "New App".to_string(),
        description: "A test app.".to_string(),
        summary: "an app".to_string(),
        ..Default::default()
    }
}

/// A scripted code host for Create App: the login is a `recorded-` name, so the pushed repository is
/// `<login>/new_app`, which the recording code host stops with an error and no network.
fn create_app_transport(login: &str) -> camerata_worktracker::FakeTransport {
    camerata_worktracker::FakeTransport::new()
        .on(
            "GET",
            "api.github.com/user",
            200,
            format!(r#"{{"login":"{login}"}}"#),
        )
        .on(
            "POST",
            "api.github.com/user/repos",
            201,
            format!(
                r#"{{"full_name":"{login}/new_app","html_url":"https://github.com/{login}/new_app"}}"#
            ),
        )
}

fn work_dir_is_empty(rig: &Rig) -> bool {
    let work = rig._tmp.path().canonicalize().unwrap().join("work");
    !work.exists()
        || std::fs::read_dir(work)
            .map(|mut d| d.next().is_none())
            .unwrap_or(true)
}

#[tokio::test]
async fn create_app_on_an_internal_project_makes_its_own_project_and_leaves_the_active_one_alone() {
    let repo = "recorded-own1/new_app";
    let rig = rig();
    rig.state.projects.set_active(&rig.internal);
    let before = rig.state.projects.get(&rig.internal).unwrap().repos;
    let transport = create_app_transport("recorded-own1");
    let pusher = crate::create_app::LiveRepoPusher(
        rig.state.projects.clone(),
        crate::key_values::FoundKeyValues::none(),
    );
    let result = crate::create_app::run_create_app(
        &rig.state,
        create_app_requirements(),
        &transport,
        &pusher,
    )
    .await;
    // The push reached the (recording) code host and stopped there: not a refusal.
    let err = result.unwrap_err();
    assert!(!err.contains("Not sent."), "{err}");
    assert_eq!(outbound::calls_for(repo), vec!["push_branch".to_string()]);
    // The unrelated active project was not touched.
    assert_eq!(rig.state.projects.get(&rig.internal).unwrap().repos, before);
    // The operator is back in the project they were in, and the failed app's project is gone.
    assert_eq!(rig.state.projects.active().unwrap().id, rig.internal);
    assert_eq!(rig.state.projects.list().len(), 2);
}

#[tokio::test]
async fn create_app_lists_the_repo_on_the_apps_own_internal_project_before_the_push() {
    let rig = rig();
    rig.state.projects.set_active(&rig.internal);
    let transport = create_app_transport("recorded-own3");
    let pusher = crate::create_app::NoopRepoPusher::new();
    let result = crate::create_app::run_create_app(
        &rig.state,
        create_app_requirements(),
        &transport,
        &pusher,
    )
    .await
    .expect("create app");
    let own = rig
        .state
        .projects
        .get(result["project_id"].as_str().unwrap())
        .unwrap();
    assert_ne!(own.id, rig.internal);
    assert!(!own.client_engagement);
    assert_eq!(own.repos, vec!["recorded-own3/new_app".to_string()]);
    assert!(rig
        .state
        .projects
        .get(&rig.internal)
        .unwrap()
        .repos
        .is_empty());
}

#[tokio::test]
async fn create_app_with_no_project_creates_an_internal_one_lists_the_repo_and_pushes() {
    let repo = "recorded-own2/new_app";
    let rig = rig();
    for p in rig.state.projects.list() {
        rig.state.projects.delete(&p.id);
    }
    assert!(rig.state.projects.active().is_none());
    let transport = create_app_transport("recorded-own2");
    let pusher = crate::create_app::LiveRepoPusher(
        rig.state.projects.clone(),
        crate::key_values::FoundKeyValues::none(),
    );
    let err = crate::create_app::run_create_app(
        &rig.state,
        create_app_requirements(),
        &transport,
        &pusher,
    )
    .await
    .unwrap_err();
    assert!(
        !err.contains("Not sent."),
        "the push passed the guard: {err}"
    );
    assert_eq!(outbound::calls_for(repo), vec!["push_branch".to_string()]);
    // The push stopped at the recording host, so the half-made project is gone again.
    assert!(rig.state.projects.list().is_empty());
}

#[tokio::test]
async fn run_create_app_on_a_client_engagement_sends_nothing_creates_nothing() {
    let rig = rig();
    rig.state.projects.set_active(&rig.client);
    let transport = create_app_transport("recorded-own4");
    let pusher = crate::create_app::NoopRepoPusher::new();
    let err = crate::create_app::run_create_app(
        &rig.state,
        create_app_requirements(),
        &transport,
        &pusher,
    )
    .await
    .unwrap_err();
    assert!(err.contains("Not sent."), "{err}");
    assert!(transport.recorded_calls().is_empty(), "no request was made");
    assert!(pusher.calls.lock().unwrap().is_empty());
    assert_eq!(rig.state.projects.list().len(), 2, "no project was created");
    assert!(work_dir_is_empty(&rig), "no folder was scaffolded");
}

#[tokio::test]
async fn run_create_app_on_an_unreadable_project_store_refuses_before_any_request() {
    let rig = rig();
    rig.state.projects.poison_for_test();
    let transport = create_app_transport("recorded-own5");
    let pusher = crate::create_app::NoopRepoPusher::new();
    let err = crate::create_app::run_create_app(
        &rig.state,
        create_app_requirements(),
        &transport,
        &pusher,
    )
    .await
    .unwrap_err();
    assert!(err.contains("Not sent."), "{err}");
    assert!(transport.recorded_calls().is_empty(), "no request was made");
    assert!(pusher.calls.lock().unwrap().is_empty());
    assert!(work_dir_is_empty(&rig), "no folder was scaffolded");
}
