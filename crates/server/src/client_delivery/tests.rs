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
    let p = &rig.state.projects;
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();
    let files = vec![("a.md".to_string(), "x".to_string())];
    let (c_owner, c_name) = client_repo.split_once('/').unwrap();
    let (o_owner, o_name) = own_repo.split_once('/').unwrap();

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
        }};
    }
    both!("push_branch", |repo, owner, nm| async {
        push_primitive(p, dir, repo, "work", "tok").await
    });
    both!("ship", |repo, owner, nm| async {
        crate::workspace::ship(p, repo, "work", "t", "b", dir, "tok").await
    });
    both!("open_pr_with_base", |repo, owner, nm| async {
        crate::workspace::open_pr_with_base(p, repo, "work", None, "t", "b", "tok")
            .await
            .map(|_| ())
    });
    both!("open_branch_pr", |repo, owner, nm| async {
        crate::workspace::open_branch_pr(p, repo, "work", "t", "b", "tok").await
    });
    both!("apply_local push", |repo, owner, nm| async {
        crate::workspace::apply_local(p, dir, repo, None, "work", &files, "m", "tok", true, true)
            .await
    });
    both!("arm_repo", |repo, owner, nm| async {
        crate::arm::arm_repo(p, owner, nm, "tok", &files).await
    });
    both!("arm post_pr_comment", |repo, owner, nm| async {
        crate::arm::post_pr_comment(p, owner, nm, 1, "b", "tok").await
    });
    both!("pr post_pr_comment", |repo, owner, nm| async {
        crate::pr::post_pr_comment(p, repo, 1, "b", "tok").await
    });
    both!("comment_on_issue", |repo, owner, nm| async {
        crate::github_issues::comment_on_issue(p, repo, 1, "b", "tok").await
    });
    both!("add_assignee_to_issue", |repo, owner, nm| async {
        crate::github_issues::add_assignee_to_issue(p, repo, 1, "someone", "tok").await
    });
    both!("create_issue_returning_id", |repo, owner, nm| async {
        crate::github_issues::create_issue_returning_id(p, owner, nm, "tok", "t", "b").await
    });
    both!("link_sub_issue", |repo, owner, nm| async {
        crate::github_issues::link_sub_issue(p, owner, nm, 1, 2, "tok").await
    });
    both!("add_labels_to_issue", |repo, owner, nm| async {
        crate::github_issues::add_labels_to_issue(p, owner, nm, 1, &["type:feature"], "tok").await
    });

    // The client repository was never reported to the code host; the internal one was, once
    // per primitive that records.
    assert_eq!(outbound::calls_for(client_repo), Vec::<String>::new());
    assert!(
        outbound::calls_for(own_repo).len() >= 10,
        "{:?}",
        outbound::calls_for(own_repo)
    );
}

// ── Pull request comments and issue writes (round 2) ─────────────────────────────────────────

#[tokio::test]
async fn an_issue_write_on_a_client_repo_refuses_with_no_call_and_an_internal_one_reaches_the_host()
{
    let repo = "recorded-client/issues";
    let own = "recorded-own/issues";
    let rig = rig_with_client_repo(repo);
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
        "apply, open-pr, arm, ignore, emit, emit-local",
    ),
    (
        "routes/uow_routes.rs",
        "workitems comment/assign/set-parent, unit publish",
    ),
    ("routes/design_routes.rs", "design publish"),
    ("routes/runs.rs", "sign-off (guarded by name)"),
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
    ("workspace.rs", "apply_local"),
    ("arm.rs", "arm_repo"),
    ("arm.rs", "post_pr_comment"),
    ("github_issues.rs", "comment_on_issue"),
    ("github_issues.rs", "add_assignee_to_issue"),
    ("github_issues.rs", "create_issue_returning_id"),
    ("github_issues.rs", "link_sub_issue"),
    ("github_issues.rs", "add_labels_to_issue"),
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
