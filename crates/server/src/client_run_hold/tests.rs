//! Client engagements run only the development run until the governed path lands (#913).
//!
//! One test per entry point: each route that starts PR feedback resolution, the branch update or
//! the investigation refuses a client engagement first thing (409, the refusal body, no run, no
//! stage change). Each run's executor refuses at its start (before its live-mode check, its first
//! git command and its driver), and so does the resume of an investigation after a clarification.
//! An internal project is unchanged.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

use super::{notice, HeldRun, HoldCause, RunEngagement, REFUSED};
use crate::run::{RunStatus, RunStore};
use crate::uow::UowStore;
use crate::AppState;

const UNIT: &str = "S-1";
const CLIENT_REPO: &str = "acme/client-shop";
const OWN_REPO: &str = "acme/own-tools";

struct Rig {
    _tmp: TempDir,
    state: AppState,
    client: String,
    internal: String,
}

/// A state with one client engagement listing [`CLIENT_REPO`] and one internal project listing
/// [`OWN_REPO`], the client engagement active, and unit [`UNIT`] on branch `work` in `repo`. No
/// GitHub token is set, so a handler that got past the guard stops on its own checks and never
/// reaches the network.
fn rig(repo: &str) -> Rig {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let state = AppState::from_data_dir(&root.join("data"));
    let internal = state.projects.create("Own project", Vec::new()).unwrap();
    state
        .projects
        .update(&internal.id, |p| {
            p.client_engagement = false;
            p.repos = vec![OWN_REPO.to_string()];
        })
        .unwrap();
    let client = state
        .projects
        .create("Example Client Ltd", Vec::new())
        .unwrap();
    state
        .projects
        .update(&client.id, |p| p.repos = vec![CLIENT_REPO.to_string()])
        .unwrap();
    assert!(state.projects.get(&client.id).unwrap().client_engagement);
    state.projects.set_active(&client.id);
    state.uow.set_branch(UNIT, Some("work".to_string()));
    state
        .uow
        .set_intake_repos(
            UNIT,
            vec![crate::uow::RepoScope {
                repo: repo.to_string(),
                branch: crate::uow::BranchMode::Existing {
                    branch_name: "work".to_string(),
                },
            }],
        )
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

/// The three runs' start routes, each with a body that would get past its own validation.
fn starts() -> Vec<(HeldRun, String, serde_json::Value, &'static str)> {
    vec![
        (
            HeldRun::PrResolve,
            format!("/api/uow/{UNIT}/pr/resolve"),
            serde_json::json!({}),
            "pr-resolve",
        ),
        (
            HeldRun::UpdateBranch,
            format!("/api/uow/{UNIT}/update-branch"),
            serde_json::json!({ "source_branch": "main", "source": "local" }),
            "update-branch",
        ),
        (
            HeldRun::Investigation,
            format!("/api/uow/{UNIT}/begin-investigation"),
            serde_json::json!({}),
            "investigation",
        ),
        (
            HeldRun::Investigation,
            format!("/api/uow/{UNIT}/rerun-investigation"),
            serde_json::json!({}),
            "investigation",
        ),
    ]
}

/// Assert `status` and `body` are the refusal of `run` for `cause`, and that no run of `mode`
/// was created for the unit and its stage did not move.
fn assert_refused(
    state: &AppState,
    uri: &str,
    status: StatusCode,
    body: &serde_json::Value,
    run: HeldRun,
    cause: HoldCause,
    mode: &str,
) {
    assert_eq!(status, StatusCode::CONFLICT, "{uri}: {body}");
    assert_eq!(body["ok"], false, "{uri}: {body}");
    assert_eq!(body["refused"], REFUSED, "{uri}: {body}");
    assert_eq!(body["message"], notice(run, cause), "{uri}: {body}");
    assert_eq!(body["error"], notice(run, cause), "{uri}: {body}");
    assert_eq!(body["reason"], cause.wire(), "{uri}: {body}");
    assert_eq!(body["run"], run.wire(), "{uri}: {body}");
    assert!(
        state
            .runs
            .latest_run_for_story_and_mode(UNIT, mode)
            .is_none(),
        "{uri}: a run was created"
    );
    assert_eq!(
        state.uow.get(UNIT).map(|u| u.stage),
        Some(crate::lifecycle::UowStage::Intake),
        "{uri}: the unit's stage moved"
    );
}

#[tokio::test]
async fn every_start_route_refuses_a_client_engagement_first() {
    for (run, uri, body, mode) in starts() {
        let rig = rig(CLIENT_REPO);
        let (status, json) = call(&rig.state, &uri, body).await;
        assert_refused(
            &rig.state,
            &uri,
            status,
            &json,
            run,
            HoldCause::ClientEngagement,
            mode,
        );
    }
}

/// The repository decides as well as the project: a unit in a client engagement's repository is
/// refused under an internal project.
#[tokio::test]
async fn a_client_repository_under_an_internal_project_is_refused() {
    for (run, uri, body, mode) in starts() {
        let rig = rig(CLIENT_REPO);
        rig.state.projects.set_active(&rig.internal);
        let (status, json) = call(&rig.state, &uri, body).await;
        assert_refused(
            &rig.state,
            &uri,
            status,
            &json,
            run,
            HoldCause::ClientEngagement,
            mode,
        );
    }
}

/// A tracked story of a client engagement's repository (`OWNER/REPO#N`) that is not stored yet
/// names its repository in its key. Under an internal project every start route refuses it
/// before the stage moves or a run is made (EM ruling, round 1 on PR 938).
#[tokio::test]
async fn a_client_repository_story_not_stored_yet_is_refused_before_anything_starts() {
    const STORY: &str = "acme/client-shop#7";
    const SEGMENT: &str = "acme%2Fclient-shop%237";
    for (run, uri, body, mode) in starts() {
        let rig = rig(OWN_REPO);
        rig.state.projects.set_active(&rig.internal);
        assert!(
            rig.state.uow.get(STORY).is_none(),
            "the story is not stored"
        );
        let uri = uri.replace(UNIT, SEGMENT);
        let (status, json) = call(&rig.state, &uri, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{uri}: {json}");
        assert_eq!(json["refused"], REFUSED, "{uri}: {json}");
        assert_eq!(
            json["message"],
            notice(run, HoldCause::ClientEngagement),
            "{uri}: {json}"
        );
        assert_eq!(
            json["reason"],
            HoldCause::ClientEngagement.wire(),
            "{uri}: {json}"
        );
        assert!(
            rig.state
                .runs
                .latest_run_for_story_and_mode(STORY, mode)
                .is_none(),
            "{uri}: a run was created"
        );
        let stage = rig.state.uow.get(STORY).map(|u| u.stage);
        assert!(
            matches!(stage, None | Some(crate::lifecycle::UowStage::Intake)),
            "{uri}: the story's stage moved to {stage:?}"
        );
    }
}

/// A unit keeps the engagement of the project that made it (EM ruling, round 2 on PR 938). A
/// client engagement that lists no repository makes a native unit with no repository; the
/// operator then switches to an internal project (a stale tab, a direct call). Every start route
/// and the clarification resume still refuse it: no run, the stage still Intake.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_unit_made_under_a_client_engagement_is_refused_under_an_internal_project() {
    if camerata_test_env::own_process(
        a_unit_made_under_a_client_engagement_is_refused_under_an_internal_project,
    ) {
        return;
    }
    let empty = TempDir::new().unwrap();
    let _path = camerata_test_env::EnvGuard::set("PATH", empty.path().to_str().unwrap());
    for (run, uri, body, mode) in starts() {
        let rig = rig(OWN_REPO);
        let p = &rig.state.projects;
        p.update(&rig.client, |p| p.repos.clear()).unwrap();
        p.set_active(&rig.client);
        let unit = rig
            .state
            .uow
            .create_native(None, Some(rig.client.clone()))
            .unwrap();
        let key = unit.story_id.clone();
        assert_eq!(
            rig.state.uow.repo_for(&key),
            None,
            "the unit names no repository"
        );
        p.set_active(&rig.internal);
        let uri = uri.replace(UNIT, &key);
        let (status, json) = call(&rig.state, &uri, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{uri}: {json}");
        assert_eq!(json["refused"], REFUSED, "{uri}: {json}");
        assert_eq!(
            json["message"],
            notice(run, HoldCause::ClientEngagement),
            "{uri}: {json}"
        );
        assert!(
            rig.state
                .runs
                .latest_run_for_story_and_mode(&key, mode)
                .is_none(),
            "{uri}: a run was created"
        );
        assert_eq!(
            rig.state.uow.get(&key).map(|u| u.stage),
            Some(crate::lifecycle::UowStage::Intake),
            "{uri}: the unit's stage moved"
        );
    }

    // The clarification resume: an investigation of that unit parked on a question.
    let rig = rig(OWN_REPO);
    let p = &rig.state.projects;
    p.update(&rig.client, |p| p.repos.clear()).unwrap();
    p.set_active(&rig.client);
    let key = rig
        .state
        .uow
        .create_native(None, Some(rig.client.clone()))
        .unwrap()
        .story_id;
    p.set_active(&rig.internal);
    let run_id = rig
        .state
        .runs
        .create(&key, "investigation", crate::run::RunKind::Watched);
    let asked = rig.state.clarifications.post(&key, "Which one?", "agent");
    rig.state.clarify_resume.put(
        &asked.id,
        crate::clarify_resume::ClarifyResumeContext {
            run_id: run_id.clone(),
            story_id: key.clone(),
            story_title: "A story".to_string(),
            story_desc: String::new(),
            model: "claude-sonnet-5".to_string(),
            phase: crate::clarify_resume::PausedPhase::Investigation,
            original_task: "Investigate.".to_string(),
            asked_question: "Which one?".to_string(),
        },
    );
    let uri = format!("/api/clarifications/{}/answer", asked.id);
    let (status, json) = call(
        &rig.state,
        &uri,
        serde_json::json!({ "answer": "The first one.", "answered_by": "me" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{uri}: {json}");
    // The resume runs in a spawned task: wait for it to end the run.
    for _ in 0..500 {
        if rig.state.runs.get(&run_id).is_some_and(|r| r.done) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let got = rig.state.runs.get(&run_id).expect("the run exists");
    assert!(got.done, "the resume ended the run");
    assert_eq!(
        got.failure_reason.as_deref(),
        Some(notice(HeldRun::Investigation, HoldCause::ClientEngagement).as_str()),
        "the resume was not refused: {:?}",
        got.events.iter().map(|e| &e.detail).collect::<Vec<_>>()
    );
    assert_eq!(
        rig.state.uow.get(&key).map(|u| u.stage),
        Some(crate::lifecycle::UowStage::Intake),
        "the resume moved the stage"
    );
}

/// A unit whose making project was deleted cannot be placed, so it refuses; a scope repository a
/// client engagement lists refuses under an internal project; the unit of an internal project
/// passes (EM ruling, round 2 on PR 938).
#[test]
fn the_decision_reads_the_unit_project_and_its_scope() {
    let rig = rig(OWN_REPO);
    let p = &rig.state.projects;
    p.set_active(&rig.internal);
    let refuse = |story: &str| {
        RunEngagement::for_unit(p, &rig.state.uow, story)
            .refuse(HeldRun::Investigation)
            .map_err(|r| r.cause)
    };
    let own = rig
        .state
        .uow
        .create_native(None, Some(rig.internal.clone()))
        .unwrap()
        .story_id;
    assert_eq!(refuse(&own), Ok(()));
    let gone = rig
        .state
        .uow
        .create_native(None, Some("proj-gone".to_string()))
        .unwrap()
        .story_id;
    assert_eq!(refuse(&gone), Err(HoldCause::EngagementUnknown));
    // An Intake scope over two repositories names no single repository, so `repo()` is `None`;
    // the client engagement's one still refuses.
    rig.state
        .uow
        .set_intake_repos(
            &own,
            [OWN_REPO, CLIENT_REPO]
                .into_iter()
                .map(|r| crate::uow::RepoScope {
                    repo: r.to_string(),
                    branch: crate::uow::BranchMode::Existing {
                        branch_name: "work".to_string(),
                    },
                })
                .collect(),
        )
        .unwrap();
    assert_eq!(rig.state.uow.repo_for(&own), None);
    assert_eq!(refuse(&own), Err(HoldCause::ClientEngagement));
}

/// An internal project that also lists a client engagement's repository is refused for the
/// investigation, which reads every repository of the project.
#[tokio::test]
async fn an_internal_project_listing_a_client_repository_is_refused() {
    let rig = rig(OWN_REPO);
    rig.state
        .projects
        .update(&rig.internal, |p| p.repos.push(CLIENT_REPO.to_string()))
        .unwrap();
    rig.state.projects.set_active(&rig.internal);
    let uri = format!("/api/uow/{UNIT}/begin-investigation");
    let (status, json) = call(&rig.state, &uri, serde_json::json!({})).await;
    assert_refused(
        &rig.state,
        &uri,
        status,
        &json,
        HeldRun::Investigation,
        HoldCause::ClientEngagement,
        "investigation",
    );
}

#[tokio::test]
async fn no_active_project_refuses_every_start_route() {
    for (run, uri, body, mode) in starts() {
        let tmp = TempDir::new().unwrap();
        let state = AppState::from_data_dir(&tmp.path().join("data"));
        assert!(state.projects.active().is_none());
        state.uow.set_branch(UNIT, Some("work".to_string()));
        let (status, json) = call(&state, &uri, body).await;
        assert_refused(
            &state,
            &uri,
            status,
            &json,
            run,
            HoldCause::NoActiveProject,
            mode,
        );
    }
}

#[tokio::test]
async fn a_project_store_that_cannot_be_read_refuses_every_start_route() {
    for (run, uri, body, mode) in starts() {
        let rig = rig(OWN_REPO);
        rig.state.projects.set_active(&rig.internal);
        rig.state.projects.poison_for_test();
        let (status, json) = call(&rig.state, &uri, body).await;
        assert_refused(
            &rig.state,
            &uri,
            status,
            &json,
            run,
            HoldCause::EngagementUnknown,
            mode,
        );
    }
}

/// An internal project in its own repository is unchanged: each route goes on to its own checks
/// (no token, no local clone, live mode off) and never answers with this refusal.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_internal_project_is_not_refused() {
    let _env = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    for (_, uri, body, _) in starts() {
        let rig = rig(OWN_REPO);
        rig.state.projects.set_active(&rig.internal);
        let (_, json) = call(&rig.state, &uri, body).await;
        assert_ne!(json["refused"], REFUSED, "{uri}: {json}");
    }
    // The investigation starts its run (which then stops on live mode being off).
    let rig = rig(OWN_REPO);
    rig.state.projects.set_active(&rig.internal);
    let (status, json) = call(
        &rig.state,
        &format!("/api/uow/{UNIT}/begin-investigation"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert!(json["run_id"].is_string(), "{json}");
}

/// The decision by itself, for each cause.
#[test]
fn the_decision_reads_the_project_and_the_repositories() {
    let rig = rig(CLIENT_REPO);
    let p = &rig.state.projects;
    let refuse = |project: Option<&str>, repo: Option<&str>| {
        RunEngagement::of(p, project, repo)
            .refuse(HeldRun::PrResolve)
            .map_err(|r| r.cause)
    };
    assert_eq!(
        refuse(Some(&rig.client), Some(CLIENT_REPO)),
        Err(HoldCause::ClientEngagement)
    );
    assert_eq!(
        refuse(Some(&rig.internal), Some(CLIENT_REPO)),
        Err(HoldCause::ClientEngagement)
    );
    // Other spellings of the client's repository are the same repository.
    assert_eq!(
        refuse(
            Some(&rig.internal),
            Some("https://github.com/Acme/Client-Shop.git")
        ),
        Err(HoldCause::ClientEngagement)
    );
    assert_eq!(refuse(None, None), Err(HoldCause::NoActiveProject));
    assert_eq!(
        refuse(Some("no-such-project"), None),
        Err(HoldCause::EngagementUnknown)
    );
    // A unit repository that is not a plain owner/repo cannot be checked, so it refuses.
    assert_eq!(
        refuse(Some(&rig.internal), Some("acme/../acme/client-shop")),
        Err(HoldCause::EngagementUnknown)
    );
    assert_eq!(refuse(Some(&rig.internal), Some(OWN_REPO)), Ok(()));
    assert_eq!(refuse(Some(&rig.internal), None), Ok(()));
    // A repository no project lists: the internal project decides (a run admits any repository).
    assert_eq!(refuse(Some(&rig.internal), Some("acme/scratch")), Ok(()));
    // The project's own setting decides even when it lists no repository.
    let bare = p.create("Example Client Ltd intake", Vec::new()).unwrap();
    p.update(&bare.id, |p| p.client_engagement = true).unwrap();
    assert_eq!(
        refuse(Some(&bare.id), None),
        Err(HoldCause::ClientEngagement)
    );
    // A client engagement entry that does not parse makes every repository unknown.
    rig.state
        .projects
        .update(&rig.client, |p| {
            p.repos.push("not a repository".to_string())
        })
        .unwrap();
    assert_eq!(
        refuse(Some(&rig.internal), Some(OWN_REPO)),
        Err(HoldCause::EngagementUnknown)
    );
}

/// The notice names the run, says client engagements run only the development run until the
/// governed path lands and names the way on, in the house style (no em dash).
#[test]
fn each_notice_names_the_run_and_the_way_on() {
    for run in [
        HeldRun::Investigation,
        HeldRun::UpdateBranch,
        HeldRun::PrResolve,
    ] {
        for cause in [
            HoldCause::ClientEngagement,
            HoldCause::NoActiveProject,
            HoldCause::EngagementUnknown,
        ] {
            let text = notice(run, cause);
            assert!(text.starts_with("Not run. "), "{text}");
            assert!(text.contains(run.name()), "{text}");
            assert!(
                text.contains("client engagements run only the development run"),
                "{text}"
            );
            assert!(text.contains("governed path"), "{text}");
            assert!(text.contains("To go on, "), "{text}");
            assert!(!text.contains('\u{2014}'), "{text}");
        }
    }
}

// ── The run starts themselves ────────────────────────────────────────────────────────────────

/// A client engagement's run engagement, as a route hands it to an executor.
fn client_engagement() -> (Rig, RunEngagement) {
    let rig = rig(CLIENT_REPO);
    let eng = RunEngagement::of(&rig.state.projects, Some(&rig.client), Some(CLIENT_REPO));
    (rig, eng)
}

fn assert_run_refused(runs: &RunStore, uow: &UowStore, run_id: &str, run: HeldRun) {
    let got = runs.get(run_id).expect("the run exists");
    assert!(got.done, "the run ended");
    assert!(
        matches!(got.status, RunStatus::Failed { .. }),
        "{:?}",
        got.status
    );
    let expected = notice(run, HoldCause::ClientEngagement);
    assert_eq!(
        got.failure_reason.as_deref(),
        Some(expected.as_str()),
        "{:?}",
        got.events.iter().map(|e| &e.detail).collect::<Vec<_>>()
    );
    assert!(
        got.events.iter().all(|e| !e.detail.contains("live mode")),
        "the refusal comes before the live-mode check: {:?}",
        got.events.iter().map(|e| &e.detail).collect::<Vec<_>>()
    );
    let history: Vec<String> = uow
        .get_or_create(UNIT)
        .history
        .into_iter()
        .map(|h| h.text)
        .collect();
    assert!(
        history.iter().any(|h| h.contains(&expected)),
        "the unit's history records the refusal: {history:?}"
    );
}

/// PR feedback resolution refuses at its start: before the live-mode check, the branch checkout
/// and the driver.
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn the_pr_resolve_run_refuses_at_its_start() {
    let _env = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let (rig, _eng) = client_engagement();
    let runs = RunStore::new();
    let uow = UowStore::new();
    let run_id = runs.create(UNIT, "pr-resolve", crate::run::RunKind::Watched);
    crate::pr_resolve_run::execute_pr_resolve_run(
        runs.clone(),
        uow.clone(),
        run_id.clone(),
        UNIT.to_string(),
        CLIENT_REPO.to_string(),
        rig._tmp.path().join("no-such-worktree"),
        "work".to_string(),
        7,
        vec!["fix this".to_string()],
        Vec::new(),
        None,
        "claude-sonnet-5".to_string(),
        None,
        Vec::new(),
        camerata_checks::vcs_action::ProcessRuleConfig::default(),
        rig.state.projects.clone(),
        Some(rig.client.clone()),
    )
    .await;
    assert_run_refused(&runs, &uow, &run_id, HeldRun::PrResolve);
}

/// A clean local merge needs no model, so the branch update would commit it. On a client
/// engagement it refuses first: the branch does not move.
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn the_update_branch_run_refuses_before_any_git_write() {
    let _env = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let (rig, eng) = client_engagement();
    let base = rig._tmp.path().join("clone");
    std::fs::create_dir_all(&base).unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(&base)
            .args(args)
            .output()
            .expect("git runs");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    g(&["init", "-q", "-b", "work"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "Test"]);
    std::fs::write(base.join("f.txt"), "base\n").unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "init"]);
    g(&["checkout", "-q", "-b", "main"]);
    std::fs::write(base.join("other.txt"), "new\n").unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "add other"]);
    g(&["checkout", "-q", "work"]);
    let head_before = g(&["rev-parse", "HEAD"]);

    let runs = RunStore::new();
    let uow = UowStore::new();
    let run_id = runs.create(UNIT, "update-branch", crate::run::RunKind::Watched);
    crate::update_branch_run::execute_update_branch_run(
        runs.clone(),
        uow.clone(),
        run_id.clone(),
        UNIT.to_string(),
        CLIENT_REPO.to_string(),
        base.clone(),
        "work".to_string(),
        "main".to_string(),
        crate::update_branch_run::MergeSourceKind::Local,
        None,
        String::new(),
        None,
        Vec::new(),
        camerata_checks::vcs_action::ProcessRuleConfig::default(),
        eng,
    )
    .await;

    assert_run_refused(&runs, &uow, &run_id, HeldRun::UpdateBranch);
    assert_eq!(
        g(&["rev-parse", "HEAD"]),
        head_before,
        "a merge was committed"
    );
    assert!(!base.join("other.txt").exists(), "the source was merged in");
}

/// The investigation refuses at its start, before the live-mode check and the driver.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_investigation_run_refuses_at_its_start() {
    let _env = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let (_rig, eng) = client_engagement();
    let runs = RunStore::new();
    let uow = UowStore::new();
    let run_id = runs.create(UNIT, "investigation", crate::run::RunKind::Watched);
    crate::investigation_run::execute_investigation_run(
        runs.clone(),
        uow.clone(),
        crate::clarify::ClarificationStore::new(),
        crate::clarify_resume::ClarifyResumeStore::new(),
        run_id.clone(),
        UNIT.to_string(),
        "A story".to_string(),
        "Some description.".to_string(),
        "claude-sonnet-5".to_string(),
        None,
        None,
        Vec::new(),
        eng,
    )
    .await;
    assert_run_refused(&runs, &uow, &run_id, HeldRun::Investigation);
}

/// Answering a clarification resumes a parked investigation; on a client engagement the resume
/// refuses before the driver. `PATH` is emptied so that, were the resume to get past the check,
/// no `claude` command could start.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_investigation_resume_refuses_before_the_driver() {
    if camerata_test_env::own_process(the_investigation_resume_refuses_before_the_driver) {
        return;
    }
    let empty = TempDir::new().unwrap();
    let _path = camerata_test_env::EnvGuard::set("PATH", empty.path().to_str().unwrap());
    let (_rig, eng) = client_engagement();
    let runs = RunStore::new();
    let uow = UowStore::new();
    let run_id = runs.create(UNIT, "investigation", crate::run::RunKind::Watched);
    let ctx = crate::clarify_resume::ClarifyResumeContext {
        run_id: run_id.clone(),
        story_id: UNIT.to_string(),
        story_title: "A story".to_string(),
        story_desc: String::new(),
        model: "claude-sonnet-5".to_string(),
        phase: crate::clarify_resume::PausedPhase::Investigation,
        original_task: "Investigate.".to_string(),
        asked_question: "Which one?".to_string(),
    };
    crate::investigation_run::resume_investigation_after_clarification(
        runs.clone(),
        uow.clone(),
        crate::clarify::ClarificationStore::new(),
        crate::clarify_resume::ClarifyResumeStore::new(),
        ctx,
        "The first one.".to_string(),
        None,
        Vec::new(),
        eng,
    )
    .await;
    assert_run_refused(&runs, &uow, &run_id, HeldRun::Investigation);
}

/// The docs say what the code does: the User Guide quotes the investigation's notice word for word
/// and lists the refused controls, TECHNICAL has the section and DATA_HANDLING names the guard.
#[test]
fn the_docs_say_what_the_code_does() {
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let guide = flat(include_str!("../../../../docs/USER_GUIDE.md"));
    assert!(
        guide.contains("## Runs a client engagement does not start yet"),
        "the User Guide section"
    );
    assert!(
        guide.contains(&notice(HeldRun::Investigation, HoldCause::ClientEngagement)),
        "the User Guide quotes the notice"
    );
    for control in [
        "**Begin investigation**",
        "**Re-run investigation**",
        "**Update branch (AI-assisted)**",
        "**Resolve with agent (gated)**",
    ] {
        assert!(guide.contains(control), "{control}");
    }
    let technical = include_str!("../../../../docs/TECHNICAL.md");
    assert!(technical.contains("### Client engagement run hold (#913)"));
    assert!(technical.contains(REFUSED));
    let data = include_str!("../../../../DATA_HANDLING.md");
    assert!(data.contains("crates/server/src/client_run_hold.rs: RunEngagement::refuse"));
    assert!(!data.contains("cli_only_run_client_lock_refusal"));
}
