//! Project learnings (#112, Layer 3) as a registered chat source (#1136).

use super::*;
use camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET as BUDGET;

fn learning(id: &str, kind: &str, text: &str) -> Learning {
    Learning {
        id: id.into(),
        kind: kind.into(),
        text: text.into(),
    }
}

fn ctx(client: bool, backend: &str, learnings: Vec<Learning>) -> ChatContext {
    ChatContext {
        rules_catalog: "- RULE-1 [security \u{b7} repo-local \u{b7} prose]: no secrets\n".into(),
        project_open: true,
        context_resolved: true,
        project: Some(OpenProject {
            id: "proj-1".into(),
            name: "Seeded".into(),
            client_engagement: client,
            backend: backend.into(),
            ..OpenProject::default()
        }),
        learnings,
        ..ChatContext::default()
    }
}

#[test]
fn a_learning_shows_up_in_the_directory_and_the_panel() {
    let c = ctx(
        false,
        "api",
        vec![learning(
            "mem-1",
            "gotcha",
            "The staging DB resets nightly.",
        )],
    );
    let r = c.registry();
    assert!(r.sources().iter().any(|s| s.id() == "learnings"));
    let dir = r.directory_for_budget(true, BUDGET);
    assert!(dir.contains("- learning:mem-1 |"), "{dir}");
    assert!(dir.contains("The staging DB resets nightly."));
    let rows: Vec<String> = c.rows().into_iter().map(|r| r.label).collect();
    assert!(
        rows.iter().any(|l| l.starts_with("Project learnings (1")),
        "{rows:?}"
    );
}

#[test]
fn a_fetched_learning_reaches_the_prompt() {
    let c = ctx(
        false,
        "api",
        vec![
            learning("mem-1", "gotcha", "The staging DB resets nightly."),
            learning("mem-2", "decision", "We chose Postgres over MySQL."),
        ],
    );
    let s = c
        .routed_prompt(&["learning:mem-2".to_string()], "why postgres", BUDGET)
        .system;
    assert!(s.contains("=== learning:mem-2 ("));
    assert!(s.contains("We chose Postgres over MySQL."));
    assert!(!s.contains("=== learning:mem-1 ("));
}

#[test]
fn naming_the_learnings_source_fetches_the_best_match() {
    let c = ctx(
        false,
        "api",
        vec![
            learning("mem-1", "gotcha", "The staging DB resets nightly."),
            learning("mem-2", "decision", "We chose Postgres over MySQL."),
        ],
    );
    let s = c
        .routed_prompt(&["learnings".to_string()], "which postgres", BUDGET)
        .system;
    assert!(s.contains("We chose Postgres over MySQL."));
}

#[test]
fn with_no_learnings_there_is_no_source_and_no_panel_row() {
    let c = ctx(false, "api", vec![]);
    assert!(!c.registry().sources().iter().any(|s| s.id() == "learnings"));
    assert!(!c
        .rows()
        .iter()
        .any(|r| r.label.contains("Project learnings")));
    let blank = ctx(false, "api", vec![learning("mem-1", "gotcha", "  \n ")]);
    assert!(!blank
        .registry()
        .sources()
        .iter()
        .any(|s| s.id() == "learnings"));
}

#[test]
fn client_project_learnings_are_withheld_when_the_backend_forbids_sending() {
    let l = vec![learning(
        "mem-1",
        "gotcha",
        "Client X keeps keys in vault Y.",
    )];
    let c = ctx(true, "cli", l.clone());
    assert!(!c.client_allowed());
    let dir = c.registry().directory_for_budget(false, BUDGET);
    assert!(!dir.contains("learning:mem-1"));
    let s = c
        .routed_prompt(&["learning:mem-1".to_string()], "q", BUDGET)
        .system;
    assert!(!s.contains("Client X keeps keys"));
    // On the API the same pick is fetched.
    let c = ctx(true, "api", l);
    let s = c
        .routed_prompt(&["learning:mem-1".to_string()], "q", BUDGET)
        .system;
    assert!(s.contains("Client X keeps keys in vault Y."));
}

#[test]
fn two_hundred_learnings_keep_the_first_question_under_the_budget() {
    let many: Vec<Learning> = (0..200)
        .map(|i| {
            learning(
                &format!("mem-{i}"),
                ["decision", "pattern", "gotcha", "constraint"][i % 4],
                &format!(
                    "Learning number {i}: a fact about how this project works, in a sentence."
                ),
            )
        })
        .collect();
    let c = ctx(false, "api", many);
    let r = c.registry();
    let dir = r.directory_for_budget(true, BUDGET);
    assert!(
        !camerata_ui_core::chat_router::directory_over_share(&dir, BUDGET),
        "directory is {} tokens",
        camerata_ui_core::chat_router::estimate_tokens(&dir)
    );
    let all: Vec<String> = r
        .sources()
        .iter()
        .find(|s| s.id() == "learnings")
        .unwrap()
        .pieces()
        .iter()
        .map(|p| p.id().to_string())
        .collect();
    let a = c.routed_prompt(&all, "what have we learned", BUDGET);
    assert!(camerata_ui_core::chat_router::estimate_tokens(&a.system) <= BUDGET);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn only_approved_learnings_are_read_from_the_active_project() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "project_id": "p-1", "project_name": "n"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p-1", "name": "n",
            "memory": [
                {"id": "mem-1", "kind": "gotcha", "text": "kept", "status": "approved"},
                {"id": "mem-2", "kind": "gotcha", "text": "proposed only", "status": "proposed"},
                {"id": "mem-3", "kind": "gotcha", "text": "archived", "status": "archived"}
            ]
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = super::fetch_project_context().await.expect("ok context");
    assert_eq!(got.learnings, vec![learning("mem-1", "gotcha", "kept")]);
}

/// If the active project changed between the two reads, the learnings belong to another project
/// than the context's id and client flag: none are sent (#1136 round 2).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn learnings_of_a_different_active_project_are_refused() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "project_id": "p-1", "project_name": "n"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p-2", "name": "other",
            "memory": [{"id": "mem-9", "kind": "gotcha", "text": "B's", "status": "approved"}]
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = super::fetch_project_context().await.expect("ok context");
    assert!(got.learnings.is_empty(), "{:?}", got.learnings);
}
