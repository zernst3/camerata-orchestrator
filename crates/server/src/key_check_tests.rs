//! The API key check in the app (#575), over a fake Anthropic that answers the free token count:
//! **Test key**, Start, a resume and "Start again on this build" for each of the four answers. A
//! refused start leaves no saved run, and the key is in nothing the server answers.
//!
//! The inspection is the synthetic three-piece repository of [`crate::cockpit_stop_resume_tests`]
//! under a $5 limit, which the run's own checkpoint pauses before its first piece. So a start that
//! passes the check saves its run and calls no model.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::PieceAgent;
use crate::cockpit_resume_tests::{body_json, finished};
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig, Rig};
use crate::jobs::JobState;
use crate::project::ProjectBackend;

/// The planted key: made up, and searched for in everything the server says.
const KEY: &str = "made-up-key-planted-by-the-key-check-tests";

/// What the fake Anthropic answers, and what each start that is not `works` must say.
const REFUSALS: [(u16, KeyCheck, &str); 3] = [
    (
        401,
        KeyCheck::Rejected,
        "The inspection did not start. The key was rejected. Replace it in Settings, Credentials.",
    ),
    (
        403,
        KeyCheck::NoPermission,
        "The inspection did not start. The key is valid but has no permission for this. Check it \
         in the Anthropic console.",
    ),
    (
        503,
        KeyCheck::Unreachable,
        "The inspection did not start. Could not reach Anthropic. Check your connection and try \
         again.",
    ),
];

/// A fake Anthropic on a local port. It answers every call and counts them.
struct FakeAnthropic {
    base: String,
    calls: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl FakeAnthropic {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Drop for FakeAnthropic {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A fake Anthropic whose token count answers `status`, with a body that repeats the key.
async fn anthropic(status: u16) -> FakeAnthropic {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let answer = move |request: Request<Body>| {
        let seen = seen.clone();
        async move {
            seen.fetch_add(1, Ordering::SeqCst);
            let sent = request.headers().get("x-api-key").cloned();
            assert_eq!(sent.unwrap(), KEY, "the saved key is the one asked about");
            assert_eq!(request.uri().path(), "/v1/messages/count_tokens");
            let body = Json(serde_json::json!({ "input_tokens": 8, "error": KEY }));
            (StatusCode::from_u16(status).unwrap(), body)
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new().fallback(answer);
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    FakeAnthropic { base, calls, task }
}

/// The rig's project on `backend`, with the planted key saved.
fn keyed_rig(backend: ProjectBackend) -> Rig {
    let rig = rig();
    rig.state
        .projects
        .set_backend(&rig.project_id, backend)
        .unwrap();
    rig.state
        .credential_store
        .set(ANTHROPIC_API_KEY, KEY)
        .unwrap();
    rig
}

/// POST `body` to `uri` on the real router; the reply.
async fn post(rig: &Rig, uri: &str, body: Option<serde_json::Value>) -> axum::response::Response {
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    let request = Request::post(uri)
        .header("content-type", "application/json")
        .body(body)
        .unwrap();
    crate::router(rig.state.clone())
        .oneshot(request)
        .await
        .unwrap()
}

/// Ask for a start as the screen does, with the fake Anthropic and the rig's finder in place, and
/// wait for its job to end.
async fn start(
    rig: &Rig,
    anthropic: &FakeAnthropic,
    uri: &str,
    body: Option<serde_json::Value>,
) -> JobState {
    let agent = Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>;
    let resp = with_key_check_server(
        anthropic.base.clone(),
        with_agent_override(agent, post(rig, uri, body)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK, "{uri}");
    let body = body_json(resp).await;
    let id = body["job_id"].as_str().expect("a job").to_string();
    finished(&rig.state, &id).await
}

const START: &str = "/api/onboard/audit/start";

fn start_body() -> serde_json::Value {
    serde_json::to_value(request(Some(5.0))).unwrap()
}

/// Every saved run's id, with the bytes of its record.
fn saved_runs() -> Vec<(String, Vec<u8>)> {
    let dir = crate::run_store::runs_dir();
    let mut runs: Vec<_> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().into_owned(),
                        std::fs::read(e.path().join("run.json")).unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    runs.sort();
    runs
}

/// The job was refused by the check with exactly `sentence`, sent nothing to a model, and says
/// nothing of the key.
fn assert_refused(rig: &Rig, job: &JobState, sentence: &str) {
    assert_eq!(job.status, "failed");
    assert_eq!(job.message.as_deref(), Some(sentence));
    assert!(rig.agent.seen().is_empty(), "no piece was sent");
    let wire = serde_json::to_string(job).unwrap();
    assert!(!wire.contains(KEY), "the key is in the job: {wire}");
}

#[test]
#[serial_test::serial(process_env)]
fn a_start_whose_key_does_not_pass_is_refused_and_leaves_no_saved_run() {
    on_runtime_workers(async {
        for (status, answer, sentence) in REFUSALS {
            let rig = keyed_rig(ProjectBackend::Api);
            let server = anthropic(status).await;
            let mut body = start_body();
            body["max_cost_usd"] = serde_json::json!(50.0);
            let job = start(&rig, &server, START, Some(body.clone())).await;
            assert_refused(&rig, &job, sentence);
            assert_eq!(server.calls(), 1, "one free call for {status}");
            assert!(saved_runs().is_empty(), "{:?}", saved_runs());
            // Try again is offered only where trying again can help, and is the same start.
            if answer == KeyCheck::Unreachable {
                let again = job.start_again.expect("the same start again");
                assert_eq!(again.path, START);
                let again = again.body.unwrap();
                for field in ["repos", "rules", "max_cost_usd", "run_ai_review"] {
                    assert_eq!(again[field], body[field], "{field}");
                }
            } else {
                assert_eq!(job.start_again, None, "{status}");
            }
        }
    });
}

/// The other side: a key that works is asked about once, and the inspection starts and is saved.
#[test]
#[serial_test::serial(process_env)]
fn a_start_whose_key_works_asks_once_and_saves_its_run() {
    on_runtime_workers(async {
        let rig = keyed_rig(ProjectBackend::Api);
        let server = anthropic(200).await;
        let agent = Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>;
        // Started the way a rescan is, with no start spend check, so the $5 limit pauses it.
        let id = with_key_check_server(
            server.base.clone(),
            with_agent_override(
                agent,
                crate::start_audit_job(
                    &rig.state,
                    request(Some(5.0)),
                    crate::AuditJobOptions::default(),
                ),
            ),
        )
        .await;
        let job = finished(&rig.state, &id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(server.calls(), 1);
        assert_eq!(saved_runs().len(), 1);
    });
}

/// "Run what remains" and "Start again on this build" make the check too. A refusal changes
/// nothing on the saved run and saves no other; asked again once the key works, the same request
/// is no longer refused by the check.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_and_a_restart_are_refused_the_same_way_and_leave_the_saved_run_as_it_was() {
    on_runtime_workers(async {
        let rig = keyed_rig(ProjectBackend::Api);
        // The saved run: paused by its limit before the first piece.
        let works = anthropic(200).await;
        let agent = Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>;
        let id = with_key_check_server(
            works.base.clone(),
            with_agent_override(
                agent,
                crate::start_audit_job(
                    &rig.state,
                    request(Some(5.0)),
                    crate::AuditJobOptions::default(),
                ),
            ),
        )
        .await;
        finished(&rig.state, &id).await;
        let before = saved_runs();
        assert_eq!(before.len(), 1);
        let run = before[0].0.clone();

        for uri in [
            format!("/api/inspections/{run}/resume"),
            format!("/api/inspections/{run}/resume?max_cost_usd=60"),
            format!("/api/inspections/{run}/restart"),
        ] {
            for (status, answer, sentence) in REFUSALS {
                // The restart's own spend check comes first and would refuse the $5 limit.
                if uri.ends_with("restart") {
                    raise_saved_limit(&run);
                }
                let before = saved_runs();
                let server = anthropic(status).await;
                let job = start(&rig, &server, &uri, None).await;
                assert_refused(&rig, &job, sentence);
                assert_eq!(server.calls(), 1, "{uri} {status}");
                assert_eq!(saved_runs(), before, "{uri} {status}");
                let again = (answer == KeyCheck::Unreachable).then(|| StartAgain {
                    path: uri.clone(),
                    body: None,
                });
                assert_eq!(job.start_again, again, "{uri} {status}");
            }
        }

        let job = start(
            &rig,
            &works,
            &format!("/api/inspections/{run}/resume"),
            None,
        )
        .await;
        let said = job.message.unwrap_or_default();
        assert!(!said.starts_with(KEY_CHECK_NOT_STARTED), "{said}");
        assert_eq!(works.calls(), 2, "the start and this resume");
    });
}

/// Rewrite the saved request's spend limit to one over the projection.
fn raise_saved_limit(run: &str) {
    let path = crate::run_store::runs_dir().join(run).join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    record["args"]["max_cost_usd"] = serde_json::json!(50.0);
    std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// A run that sends nothing to the Anthropic API asks nothing: the AI review off, and the Claude
/// Code backend with a key saved.
#[test]
#[serial_test::serial(process_env)]
fn a_run_with_the_ai_review_off_or_on_claude_code_makes_no_check() {
    on_runtime_workers(async {
        for (backend, ai) in [(ProjectBackend::Api, false), (ProjectBackend::Cli, true)] {
            let rig = keyed_rig(backend);
            let server = anthropic(401).await;
            let mut body = start_body();
            body["run_ai_review"] = serde_json::json!(ai);
            body["run_deterministic"] = serde_json::json!(!ai);
            let job = start(&rig, &server, START, Some(body)).await;
            let said = job.message.unwrap_or_default();
            assert!(!said.starts_with(KEY_CHECK_NOT_STARTED), "{said}");
            assert_eq!(server.calls(), 0, "{backend:?}");
        }
    });
}

/// **Test key**: the four answers in their exact words, and the key in none of them.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn test_key_answers_one_of_the_four_and_never_shows_the_key() {
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let state = crate::AppState::new(Arc::new(crate::InMemoryStoryStore::new()));
    let ask = |name: &'static str| {
        let state = state.clone();
        async move {
            let resp = crate::router(state)
                .oneshot(
                    Request::post(format!("/api/credentials/{name}/test"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };

    // No key: nothing to ask, and Anthropic is not asked.
    let server = anthropic(200).await;
    let (status, body) = with_key_check_server(server.base.clone(), ask("anthropic_api_key")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains(NO_KEY_TO_CHECK), "{body}");
    assert_eq!(server.calls(), 0);

    state.credential_store.set(ANTHROPIC_API_KEY, KEY).unwrap();
    for (code, answer) in [
        (200, KeyCheck::Works),
        (401, KeyCheck::Rejected),
        (403, KeyCheck::NoPermission),
        (500, KeyCheck::Unreachable),
    ] {
        let server = anthropic(code).await;
        let (status, body) =
            with_key_check_server(server.base.clone(), ask("anthropic_api_key")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let said: KeyCheckResp = serde_json::from_str(&body).unwrap();
        assert_eq!(said, KeyCheckResp::from(answer));
        assert!(!body.contains(KEY), "{body}");
        assert_eq!(server.calls(), 1);
    }
    // The other keys have no check.
    let (status, _) = ask("github_token").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
