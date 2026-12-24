//! Tier-2 network-helper tests (wiremock): branches, PRs, persistence, phase chat, and runs.

// ════════════════════════════════════════════════════════════════════════════════
// Tier-2 — network-helper tests (wiremock). Each helper that issues a BFF request now
// reads `crate::bff_base()` (the `CAMERATA_BFF_URL` seam), so a mock server can stand in
// for the real BFF. Every test that sets that process-global env var carries
// `#[serial_test::serial(process_env)]` so the env-mutating tests never overlap (the doc's
// REQUIRED rule). The mounted mocks assert the request CONTRACT (method + path, and for
// mutations the exact body via `body_json` + `.expect(1)`); the assertions on the return
// value verify the response is parsed/mapped correctly.
// ════════════════════════════════════════════════════════════════════════════════

use super::*;

// ── fetch_uow_branches: POST /api/uow/:id/branches → MergeSourceBranchesView ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uow_branches_parses_local_and_origin() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/branches"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "local": ["feature/a", "feature/b"],
            "origin": ["main"],
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_uow_branches("CAM-1").await;

    assert_eq!(out.local, vec!["feature/a", "feature/b"]);
    assert_eq!(out.origin, vec!["main"]);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uow_branches_defaults_empty_on_non_json() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/branches"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_uow_branches("CAM-1").await;

    assert!(out.local.is_empty() && out.origin.is_empty());
}

// ── start_update_branch_run: POST /api/uow/:id/update-branch ──────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_update_branch_run_sends_body_and_returns_run_id() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-9/update-branch"))
        .and(body_json(serde_json::json!({
            "source_branch": "main",
            "source": "origin",
            "model": "claude-opus-5",
        })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "run_id": "run-42" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::start_update_branch_run(
        &AppFolder::default(),
        "CAM-9",
        "main",
        "origin",
        "claude-opus-5",
    )
    .await;

    match out {
        StartRunOutcome::Started(id) => assert_eq!(id, "run-42"),
        _ => panic!("expected Started(run-42)"),
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_update_branch_run_maps_400_to_blocked_reason() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-9/update-branch"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(serde_json::json!({ "error": "no branch yet" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::start_update_branch_run(&AppFolder::default(), "CAM-9", "main", "origin", "m").await;

    match out {
        StartRunOutcome::Blocked(reason) => assert_eq!(reason, "no branch yet"),
        _ => panic!("a 400 must map to Blocked(reason)"),
    }
}

// ── fetch_uow_pr: GET /api/uow/:id/pr → PrInfoResult ─────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uow_pr_parses_full_payload() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/uow/CAM-3/pr"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "pr": { "number": 7, "state": "open", "url": "http://gh/7", "mergeable": true },
            "comments": [{ "author": "alice", "body": "lgtm", "review": true }],
            "checks": { "passed": 3, "failed": 1, "pending": 0, "failing": ["build"] },
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_uow_pr("CAM-3").await;

    assert!(out.ok);
    let pr = out.pr.expect("pr present");
    assert_eq!(pr.number, 7);
    assert_eq!(pr.state, "open");
    assert_eq!(pr.mergeable, Some(true));
    assert_eq!(out.comments.len(), 1);
    assert_eq!(out.comments[0].author, "alice");
    let checks = out.checks.expect("checks present");
    assert_eq!(checks.passed, 3);
    assert_eq!(checks.failing, vec!["build"]);
}

// ── open_uow_pr: POST /api/uow/:id/pr/open ───────────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn open_uow_pr_sends_base_branch_and_returns_opened() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-3/pr/open"))
        .and(body_json(serde_json::json!({ "base_branch": "develop" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "pr_number": 11, "pr_url": "http://gh/11"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::open_uow_pr("CAM-3", "develop").await;

    match out {
        OpenPrOutcome::Opened(n, url) => {
            assert_eq!(n, 11);
            assert_eq!(url, "http://gh/11");
        }
        _ => panic!("expected Opened"),
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn open_uow_pr_maps_400_to_blocked() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-3/pr/open"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(serde_json::json!({ "error": "branch not pushed" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::open_uow_pr("CAM-3", "").await;

    match out {
        OpenPrOutcome::Blocked(r) => assert_eq!(r, "branch not pushed"),
        _ => panic!("a 400 must map to Blocked"),
    }
}

// ── fire-and-forget bool savers (intake/context, intake/repos, chats, etc.) ───
#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_intake_context_posts_context_body() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/intake/context"))
        .and(body_json(serde_json::json!({ "context": "some context" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_intake_context("CAM-1", "some context").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_intake_context_reports_false_on_non_2xx() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/intake/context"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_intake_context("CAM-1", "x").await;

    assert!(!ok, "a 500 must be reported as failure");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_intake_repos_posts_repos_envelope() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let repos = serde_json::json!([
        { "repo": "o/r", "branch": { "mode": "existing", "branch_name": "main" } }
    ]);
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/intake/repos"))
        .and(body_json(serde_json::json!({ "repos": repos.clone() })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let saved = super::save_intake_repos("CAM-1", repos).await;

    assert_eq!(saved, Ok(()));
}

/// A refused scope save returns the server's own reason (what the console toasts), for the
/// 400 invalid-branch and 409 outside-the-project refusals, and a status fallback when the
/// body carries no message.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_intake_repos_returns_the_servers_refusal_message() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/BAD-1/intake/repos"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "error": "invalid branch name",
            "reason": "Repo `o/r`: `..` is not a valid branch name: it contains `..`."
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/uow/OUT-1/intake/repos"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "error": "repository not in the active project",
            "reason": "This unit's Repos in scope include `other/web`, which is not one of the active project's repositories."
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/uow/EMPTY-1/intake/repos"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let repos = serde_json::json!([]);

    let err = super::save_intake_repos("BAD-1", repos.clone())
        .await
        .unwrap_err();
    assert!(err.contains("not a valid branch name"), "{err}");
    let err = super::save_intake_repos("OUT-1", repos.clone())
        .await
        .unwrap_err();
    assert!(
        err.contains("other/web") && err.contains("active project"),
        "{err}"
    );
    let err = super::save_intake_repos("EMPTY-1", repos)
        .await
        .unwrap_err();
    assert!(err.contains("not saved") && err.contains("500"), "{err}");
}

/// The branch record returns the server's message on a 400/409 too.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_uow_branch_returns_the_servers_refusal_message() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-9/branch"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "reason": "This unit of work belongs to `other/web`, which is not one of the active project's repositories."
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let err = super::set_uow_branch("CAM-9", "camerata/x")
        .await
        .unwrap_err();
    assert!(err.contains("other/web"), "{err}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn append_investigation_chat_posts_role_and_text() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/investigation/chat"))
        .and(body_json(
            serde_json::json!({ "role": "user", "text": "hi" }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::append_investigation_chat("CAM-1", "user", "hi").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn append_development_chat_posts_role_and_text() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/development/chat"))
        .and(body_json(
            serde_json::json!({ "role": "agent", "text": "done" }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::append_development_chat("CAM-1", "agent", "done").await;

    assert!(ok);
}

// ── Phase chat: real LLM plumbing (GAP-4) ─────────────────────────────────

#[test]
fn phase_history_normalizes_agent_role_to_assistant() {
    let msgs = vec![
        ("user".to_string(), "why?".to_string()),
        ("assistant".to_string(), "because".to_string()),
        // The persisted transcript uses "agent"; it must map to "assistant".
        ("agent".to_string(), "still because".to_string()),
    ];
    let hist = super::phase_history_from_messages(&msgs);
    assert_eq!(hist.len(), 3);
    assert_eq!(hist[0].role, "user");
    assert_eq!(hist[0].content, "why?");
    assert_eq!(hist[1].role, "assistant");
    assert_eq!(hist[2].role, "assistant", "agent -> assistant");
    assert_eq!(hist[2].content, "still because");
}

#[test]
fn investigation_prompt_grounds_in_story_note_and_decisions() {
    let sys = super::investigation_chat_system_prompt(
        "CAM-42",
        Some("The auth token is not refreshed."),
        &["Use rotating refresh tokens".to_string()],
    );
    assert!(sys.contains("CAM-42"), "story id grounded");
    assert!(sys.contains("investigation & refinement agent"));
    assert!(
        sys.contains("The auth token is not refreshed."),
        "note grounded"
    );
    assert!(
        sys.contains("Use rotating refresh tokens"),
        "decision grounded"
    );
}

#[test]
fn investigation_prompt_marks_empty_note_and_decisions() {
    let sys = super::investigation_chat_system_prompt("CAM-1", None, &[]);
    assert!(sys.contains("no investigation note recorded yet"));
    assert!(sys.contains("no decisions approved yet"));
    // A blank note string is treated as absent, not echoed as an empty section.
    let sys2 = super::investigation_chat_system_prompt("CAM-1", Some("   "), &[]);
    assert!(sys2.contains("no investigation note recorded yet"));
}

#[test]
fn development_prompt_grounds_in_story_and_approved_decisions() {
    let sys =
        super::development_chat_system_prompt("CAM-7", &["Ship behind a feature flag".to_string()]);
    assert!(sys.contains("CAM-7"), "story id grounded");
    assert!(sys.contains("development agent"));
    assert!(sys.contains("bound to the approved decisions"));
    assert!(
        sys.contains("Ship behind a feature flag"),
        "decision grounded"
    );
}

#[test]
fn development_prompt_marks_no_decisions() {
    let sys = super::development_chat_system_prompt("CAM-1", &[]);
    assert!(sys.contains("no decisions approved yet"));
}

#[test]
fn phase_chat_body_matches_api_chat_wire_shape() {
    let hist = vec![super::PhaseChatHistoryTurn {
        role: "user".to_string(),
        content: "earlier".to_string(),
    }];
    let body = super::phase_chat_body("hello", "claude-sonnet-5", "SYS", Some("p-1"), &hist);
    assert_eq!(body["prompt"], "hello");
    assert_eq!(body["model"], "claude-sonnet-5");
    assert_eq!(body["system"], "SYS");
    assert_eq!(
        body["project_id"], "p-1",
        "the phase chat names its project"
    );
    assert_eq!(body["history"][0]["role"], "user");
    assert_eq!(body["history"][0]["content"], "earlier");
}

#[test]
fn approved_decision_lines_includes_only_approved_and_formats_rationale() {
    use super::{
        DecisionOutcomeView, DecisionRecordView, InvestigationReviewView, RevisionProvenanceView,
    };
    let mk = |label: &str, rationale: &str, outcome: DecisionOutcomeView| DecisionRecordView {
        artifact_id: "a".to_string(),
        story_id: "CAM-1".to_string(),
        label: label.to_string(),
        question: String::new(),
        rationale: rationale.to_string(),
        alternatives_considered: vec![],
        option_descriptions: Vec::new(),
        outcome,
        provenance: RevisionProvenanceView::default(),
    };
    let review = InvestigationReviewView {
        story_id: "CAM-1".to_string(),
        note_present: false,
        note: None,
        decisions: vec![
            mk(
                "Use Postgres",
                "matches existing infra",
                DecisionOutcomeView::Approved,
            ),
            mk("Use SQLite", "", DecisionOutcomeView::Pending),
            mk(
                "Skip caching",
                "",
                DecisionOutcomeView::Rejected {
                    reason: "no".to_string(),
                },
            ),
            mk("Add index", "", DecisionOutcomeView::Approved),
        ],
        last_run_failed_reason: None,
        live_mode_enabled: false,
    };
    let lines = super::approved_decision_lines(&review);
    assert_eq!(lines.len(), 2, "only Approved decisions included");
    assert_eq!(lines[0], "Use Postgres: matches existing infra");
    assert_eq!(lines[1], "Add index", "no rationale -> label only");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_phase_chat_posts_to_api_chat_and_returns_text() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let hist = vec![super::PhaseChatHistoryTurn {
        role: "user".to_string(),
        content: "prior".to_string(),
    }];
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_json(serde_json::json!({
            "prompt": "hi",
            "model": "m",
            "system": "SYS",
            "project_id": "p-1",
            "history": [ { "role": "user", "content": "prior" } ],
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "text": "grounded reply",
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out =
        super::send_phase_chat(&AppFolder::default(), "hi", "m", "SYS", Some("p-1"), hist).await;

    assert_eq!(out.unwrap(), "grounded reply");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_phase_chat_surfaces_backend_error() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(500).set_body_string("claude cli failed"))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::send_phase_chat(&AppFolder::default(), "hi", "m", "SYS", None, vec![]).await;

    let err = out.unwrap_err();
    assert!(err.contains("500"), "status surfaced: {err}");
    assert!(err.contains("claude cli failed"), "body preserved: {err}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_phase_chat_rejects_empty_model_reply() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "text": "  " })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::send_phase_chat(&AppFolder::default(), "hi", "m", "SYS", None, vec![]).await;

    assert!(out.unwrap_err().contains("empty response"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_contract_posts_contract_and_boundary_flag() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/contract"))
        .and(body_json(
            serde_json::json!({ "contract": "fn foo()", "crosses_boundary": true }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_contract("CAM-1", "fn foo()", true).await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_meta_posts_arbitrary_body() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let body = serde_json::json!({ "viewed_phase": "development", "done": true });
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/meta"))
        .and(body_json(body.clone()))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_meta("CAM-1", body).await;

    assert!(ok);
}

// ── comment_on_uow_pr: POST /api/uow/:id/pr/comment → Option<url> ────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn comment_on_uow_pr_returns_url_on_success() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/pr/comment"))
        .and(body_json(serde_json::json!({ "body": "ship it" })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "url": "http://gh/c/1" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let url = super::comment_on_uow_pr("CAM-1", "ship it").await.done();

    assert_eq!(url.as_deref(), Some("http://gh/c/1"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn comment_on_uow_pr_returns_none_on_non_2xx() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/pr/comment"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let url = super::comment_on_uow_pr("CAM-1", "x").await.done();

    assert!(url.is_none());
}

// ── start_pr_resolve_run: POST /api/uow/:id/pr/resolve ───────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_pr_resolve_run_sends_model_and_returns_started() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/CAM-1/pr/resolve"))
        .and(body_json(serde_json::json!({ "model": "claude-sonnet-4" })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "run_id": "run-7" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::start_pr_resolve_run(&AppFolder::default(), "CAM-1", "claude-sonnet-4").await;

    match out {
        StartRunOutcome::Started(id) => assert_eq!(id, "run-7"),
        _ => panic!("expected Started"),
    }
}

// ── fetch_run: GET /api/runs/:id → Option<RunView> ──────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_run_parses_run_view() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/runs/run-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "run-1",
            "story_id": "CAM-1",
            "status": "executing",
            "events": [],
            "done": false,
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_run("run-1").await;

    let run = out.expect("a valid RunView parses");
    assert_eq!(run.story_id, "CAM-1");
    assert_eq!(run.status, "executing");
    assert!(!run.done);
}

// ── fetch_provenance: GET /api/runs/:id/provenance ──────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_provenance_parses_summary() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/runs/run-1/provenance"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "run_id": "run-1",
            "story_id": "CAM-1",
            "mode": "development",
            "rules_in_force": ["ARCH-1"],
            "deny_count": 2,
            "allow_count": 5,
            "total_bounces": 1,
            "rules_fired": ["ARCH-1"],
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::fetch_provenance("run-1").await;

    let prov = out.expect("valid provenance parses");
    assert_eq!(prov.deny_count, 2);
    assert_eq!(prov.allow_count, 5);
    assert_eq!(prov.rules_in_force, vec!["ARCH-1"]);
}

// ── cancel_run / cancel_audit_job: 204 = success, else false ─────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn cancel_run_true_only_on_204() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/runs/run-1/cancel"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::cancel_run("run-1").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn cancel_run_false_on_200() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/runs/run-1/cancel"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::cancel_run("run-1").await;

    assert!(!ok, "only 204 counts as a successful cancel");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn cancel_audit_job_true_on_204() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/audit/job/job-1/cancel"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::cancel_audit_job("job-1").await;

    assert!(ok);
}

// ── sign_off_run: POST /api/runs/:id/sign-off ────────────────────────────────
#[tokio::test]
#[serial_test::serial(process_env)]
async fn sign_off_run_sends_body_and_returns_ok_uow() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/runs/run-1/sign-off"))
        .and(body_json(serde_json::json!({
            "by": "zach", "note": "looks good", "waive_reason": null
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "story_id": "CAM-1"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::sign_off_run("run-1", "zach", Some("looks good"), None).await;

    match out {
        SignOffOutcome::Ok(uow) => assert_eq!(uow.story_id, "CAM-1"),
        _ => panic!("expected Ok(uow)"),
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn sign_off_run_maps_409_to_blocked_reason() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/runs/run-1/sign-off"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "reason": "Critical finding open"
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let out = super::sign_off_run("run-1", "zach", None, None).await;

    match out {
        SignOffOutcome::Blocked(r) => assert_eq!(r, "Critical finding open"),
        _ => panic!("a 409 must map to Blocked(reason)"),
    }
}
