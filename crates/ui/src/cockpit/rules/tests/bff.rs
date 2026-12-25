use super::{ArmRuleReq, RuleEditScope};
use camerata_ui::app_folder::AppFolder;

#[tokio::test]
#[serial_test::serial(process_env)]
async fn emit_project_local_posts_cascade_flags_and_summarizes_results() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-1/emit-local"))
        .and(body_json(serde_json::json!({
            "branch": true, "push": false, "open_pr": false
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": [
                { "repo": "me/api", "ok": true, "branch": "camerata/governance" },
                { "repo": "me/web", "ok": true }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let answer =
        super::emit_project_local(&AppFolder::default(), "proj-1", true, false, false).await;
    assert_eq!(answer.notice, None);
    let (ok, summary) = answer.summary.expect("a summary line");

    assert!(ok, "all repos ok");
    assert!(
        summary.contains("me/api: committed to branch"),
        "summary={summary}"
    );
    assert!(
        summary.contains("me/web: emitted locally"),
        "summary={summary}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn emit_project_local_returns_top_level_message_on_early_return() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-9/emit-local"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": false,
            "message": "No local path configured for this project."
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let answer =
        super::emit_project_local(&AppFolder::default(), "proj-9", false, false, false).await;
    assert_eq!(answer.notice, None);
    let (ok, summary) = answer.summary.expect("a summary line");

    assert!(!ok);
    assert_eq!(summary, "No local path configured for this project.");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn emit_project_local_empty_results_reports_nothing_emitted() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-2/emit-local"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": []
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let answer =
        super::emit_project_local(&AppFolder::default(), "proj-2", false, false, false).await;
    assert_eq!(answer.notice, None);
    let (ok, summary) = answer.summary.expect("a summary line");

    assert!(!ok, "empty results is treated as a failure");
    assert!(summary.contains("Nothing emitted"), "summary={summary}");
}

/// #814: a push refused on a client engagement is the notice for under Emit, never a toast line.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn emit_project_local_reads_a_refused_push_as_the_notice() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    // emit-local answers a refusal with 200 and the refusal body, like its other errors.
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-3/emit-local"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(crate::delivery_notice::click_support::refusal_body()),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let answer =
        super::emit_project_local(&AppFolder::default(), "proj-3", true, true, false).await;
    assert_eq!(
        answer.notice.as_deref(),
        Some(crate::delivery_notice::NOTICE)
    );
    assert_eq!(answer.summary, None, "nothing else to say");
}

/// #814: one repository refused among others: its notice goes under Emit, the others still
/// summarize into the toast line.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn emit_project_local_reads_one_refused_repo_as_the_notice_and_summarizes_the_rest() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-4/emit-local"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": [
                { "repo": "acme/client", "ok": false, "refused": "client_delivery",
                  "message": crate::delivery_notice::NOTICE },
                { "repo": "acme/own", "ok": true, "branch": "camerata/governance" }
            ]
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let answer =
        super::emit_project_local(&AppFolder::default(), "proj-4", true, true, false).await;
    assert_eq!(
        answer.notice.as_deref(),
        Some(crate::delivery_notice::NOTICE)
    );
    let (ok, summary) = answer.summary.expect("the other repository");
    assert!(ok, "the other repository went");
    assert_eq!(summary, "acme/own: committed to branch");
    assert!(!summary.contains("Not sent"), "{summary}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn add_custom_rule_posts_name_body_and_repos() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-1/custom"))
        .and(body_json(serde_json::json!({
            "name": "house-style",
            "body": "Prefer explicit error types.",
            "repos": ["me/api"]
        })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::add_custom_rule(
        &AppFolder::default(),
        "proj-1",
        "house-style",
        "Prefer explicit error types.",
        &["me/api".to_string()],
    )
    .await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn delete_custom_rule_posts_name() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-1/custom/delete"))
        .and(body_json(serde_json::json!({ "name": "house-style" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::delete_custom_rule(&AppFolder::default(), "proj-1", "house-style").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn import_ruleset_posts_raw_json_body() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-1/ruleset"))
        .and(body_json(
            serde_json::json!({ "selections": [], "custom": [] }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::import_ruleset(
        &AppFolder::default(),
        "proj-1",
        r#"{"selections":[],"custom":[]}"#.to_string(),
    )
    .await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_ruleset_posts_json_value() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    let ruleset = serde_json::json!({
        "selections": [{ "rule_id": "RUST-FMT-1", "chosen_option": "a", "repos": [] }],
        "cross_repo": [], "process": [], "custom": []
    });
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-1/ruleset"))
        .and(body_json(ruleset.clone()))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_ruleset(&AppFolder::default(), "proj-1", ruleset).await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_corpus_rules_parses_rule_array() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/corpus-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "RUST-FMT-1", "title": "Format", "kind": "mechanical" }
        ])))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let rules = super::fetch_corpus_rules().await;

    let rules = rules.expect("valid array parses");
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].id, "RUST-FMT-1");
    // Missing optional fields fall back to their serde defaults (e.g. draft provenance).
    assert_eq!(rules[0].verification, "draft");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_suppressions_parses_view_array() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-1/suppressions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "source_deleted": true,
            "deleted_at": "2026-10-24T17:40:19Z",
            "entries": [
                {
                    "rule_id": "SEC-NO-HARDCODED-SECRETS-1",
                    "path": "src/main.rs",
                    "line": 12,
                    "source": "inline",
                    "stale": false,
                    "repo": "me/api"
                }
            ]
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let sups = super::fetch_suppressions("proj-1").await;

    let listing = sups.expect("a valid envelope parses");
    let sups = listing.entries;
    assert_eq!(sups.len(), 1);
    assert_eq!(sups[0].rule_id, "SEC-NO-HARDCODED-SECRETS-1");
    assert_eq!(sups[0].line, Some(12));
    assert!(!sups[0].stale);
    assert_eq!(sups[0].repo, "me/api");
    assert_eq!(listing.deleted_at.as_deref(), Some("2026-10-24T17:40:19Z"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_rules_posts_rules_custom_findings_and_parses_results() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    // `option: None` is skipped in serialization, so the expected body omits it.
    Mock::given(method("POST"))
        .and(path("/api/onboard/apply"))
        .and(body_json(serde_json::json!({
            "rules": [{
                "id": "RUST-FMT-1",
                "title": "Format",
                "directive": "Run rustfmt.",
                "enforcement": "mechanical",
                "scope": "repo-local",
                "repos": ["me/api"]
            }],
            "custom": [],
            "findings": []
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "message": "applied",
            "results": [
                { "repo": "me/api", "ok": true, "branch": "camerata/governance", "path": "/tmp/api" }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let rules = vec![ArmRuleReq {
        id: "RUST-FMT-1".to_string(),
        title: "Format".to_string(),
        directive: "Run rustfmt.".to_string(),
        option: None,
        enforcement: "mechanical".to_string(),
        scope: "repo-local".to_string(),
        repos: vec!["me/api".to_string()],
    }];

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let res = super::apply_rules(&AppFolder::default(), &rules, &[], &[]).await;

    let (ok, message, results) = res.done().expect("Done on 2xx");
    assert!(ok);
    assert_eq!(message, "applied");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].repo, "me/api");
    assert_eq!(results[0].branch.as_deref(), Some("camerata/governance"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn preflight_apply_returns_repos_when_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/apply/preflight"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "repos": [
                { "repo": "me/api", "existing_files": ["AGENTS.md", "CONVENTIONS.md"] }
            ]
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let repos = super::preflight_apply(&[], &[], &[]).await;

    let repos = repos.expect("Some when ok=true");
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].repo, "me/api");
    assert_eq!(repos[0].existing_files, vec!["AGENTS.md", "CONVENTIONS.md"]);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn preflight_apply_returns_none_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/apply/preflight"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let repos = super::preflight_apply(&[], &[], &[]).await;

    assert!(
        repos.is_none(),
        "ok=false yields None so the caller falls through"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn open_governance_pr_posts_repos_and_parses_results() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/open-pr"))
        .and(body_json(serde_json::json!({ "repos": ["me/api"] })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "results": [
                { "repo": "me/api", "ok": true, "url": "https://github.com/me/api/pull/1" }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let res = super::open_governance_pr(&AppFolder::default(), &["me/api".to_string()])
        .await
        .done();

    let results = res.expect("Some when ok=true");
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].url.as_deref(),
        Some("https://github.com/me/api/pull/1")
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn create_ticket_posts_repo_findings_title_and_returns_url() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ticket"))
        .and(body_json(serde_json::json!({
            "repo": "me/api",
            "findings": [],
            "title": "Tech debt: resolve later"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "url": "https://github.com/me/api/issues/7"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let url = super::create_ticket(
        &AppFolder::default(),
        "me/api",
        &[],
        Some("Tech debt: resolve later"),
    )
    .await
    .done();

    assert_eq!(url.as_deref(), Some("https://github.com/me/api/issues/7"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn create_ticket_returns_none_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ticket"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let url = super::create_ticket(&AppFolder::default(), "me/api", &[], None)
        .await
        .done();

    assert!(url.is_none());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_rule_drift_returns_entries_when_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-1/rule-drift"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "drift": [
                {
                    "rule_id": "RUST-DIOXUS-12",
                    "title": "Icons render as inline SVG",
                    "applied_directive": "old",
                    "corpus_directive": "new",
                    "repos": ["me/ui"]
                }
            ]
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let drift = super::fetch_rule_drift("proj-1").await;

    let drift = drift.expect("Some when ok=true");
    assert_eq!(drift.len(), 1);
    assert_eq!(drift[0].rule_id, "RUST-DIOXUS-12");
    assert_eq!(drift[0].corpus_directive, "new");
    assert_eq!(drift[0].repos, vec!["me/ui"]);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_rule_drift_returns_none_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-1/rule-drift"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let drift = super::fetch_rule_drift("proj-1").await;

    assert!(drift.is_none());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_rule_drift_update_posts_to_accept_endpoint() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(
            "/api/projects/proj-1/rule-drift/RUST-DIOXUS-12/accept",
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok =
        super::apply_rule_drift_update(&AppFolder::default(), "proj-1", "RUST-DIOXUS-12").await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_single_rule_parses_json_body() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-1/rules/RUST-FMT-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "chosen_option": "a",
            "overrides": []
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let v = super::fetch_single_rule("proj-1", "RUST-FMT-1").await;

    let v = v.expect("valid json parses");
    assert_eq!(v["chosen_option"], "a");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_single_rule_edit_project_scope_posts_null_repo() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-1/rules/RUST-FMT-1"))
        .and(body_json(serde_json::json!({ "chosen_option": "a" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_single_rule_edit(
        &AppFolder::default(),
        "proj-1",
        "RUST-FMT-1",
        "a",
        RuleEditScope::Project,
        None,
    )
    .await;

    assert!(ok);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_single_rule_edit_repo_scope_posts_repo() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    // BUG C regression: repo-scoped edits MUST hit the repo-level route with a
    // body of just `{ chosen_option }` (scope carried by URL, not body). Before
    // the fix this POSTed to the project-level path with `{scope,repo}` — which
    // `set_rule_override` ignores, silently landing the override at project level.
    Mock::given(method("POST"))
        // `repo` is percent-encoded into a single path segment (owner%2Frepo).
        .and(path("/api/projects/proj-1/repos/me%2Fapi/rules/RUST-FMT-1"))
        .and(body_json(serde_json::json!({ "chosen_option": "b" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_single_rule_edit(
        &AppFolder::default(),
        "proj-1",
        "RUST-FMT-1",
        "b",
        RuleEditScope::Repo,
        Some("me/api"),
    )
    .await;

    assert!(ok);
}
