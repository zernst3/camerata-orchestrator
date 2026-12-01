//! Tier-2 (docs/UI_TESTING.md): the request the viewer sends, and what it makes of the
//! answers. The bodies are the shapes `crates/server/src/onboard/source_file.rs` produces.

use super::*;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_request_carries_repo_path_sha_around_and_project() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("repo", "acme/app"))
        .and(query_param("path", "src/db.rs"))
        .and(query_param("sha", "a".repeat(40)))
        .and(query_param("around", "120"))
        .and(query_param("project", "proj-7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "source": "git", "commit": "a".repeat(40),
            "head_differs": false, "language": "rust", "total_lines": 2,
            "window": {"from": 1, "to": 2, "total_lines": 2}, "highlight": "ok",
            "classes": ["keyword"], "block": {"start_line": 1, "end_line": 2, "kind": "function"},
            "lines": [[[0, "fn"], [null, " f() {"]], [[null, "}"]]]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = fetch_source_file(
        "acme/app",
        "src/db.rs",
        Some(&"a".repeat(40)),
        Some(120),
        Some("proj-7"),
    )
    .await
    .expect("an answer");
    assert_eq!(got.outcome(), SourceOutcome::Code);
    assert_eq!(got.total(), 2);
    assert_eq!(got.line(1).map(|l| l[0].1.as_str()), Some("fn"));
    assert_eq!(got.block.as_ref().map(|b| b.end_line), Some(2));
    // `.expect(1)` asserts on drop that the exact query went out once.
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unknown_commit_and_project_are_left_off_the_query() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param_is_missing("sha"))
        .and(query_param_is_missing("project"))
        .and(query_param_is_missing("around"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "file_missing", "reason": "file not found", "source": "working_tree"
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = fetch_source_file("acme/app", "gone.rs", Some(""), None, Some(""))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        got.outcome(),
        SourceOutcome::FileMissing("file not found".into())
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_400_path_refusal_and_a_deleted_source_are_answers_not_failures() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "../etc/passwd"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "status": "path_traversal", "reason": "requested path escapes the repo directory",
            "source": "git"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .and(query_param("path", "src/db.rs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "source_deleted", "source": "git",
            "reason": "Source deleted on 24 Oct 2026, re-fetch to view",
            "deleted_at": "2026-10-24T17:40:19Z", "record_id": "r1"
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let refused = fetch_source_file("acme/app", "../etc/passwd", None, None, None)
        .await
        .expect("the 400 still carries a body");
    assert!(matches!(refused.outcome(), SourceOutcome::Unavailable(t) if t.contains("escapes")));

    let deleted = fetch_source_file("acme/app", "src/db.rs", None, None, None)
        .await
        .expect("answer");
    assert_eq!(
        deleted.outcome(),
        SourceOutcome::SourceDeleted("Source deleted on 24 Oct 2026, re-fetch to view".into())
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_answer_remembers_which_line_it_was_asked_about() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "source": "git", "total_lines": 1,
            "window": {"from": 1, "to": 1, "total_lines": 1}, "lines": [[[null, "x"]]],
            "block": {"start_line": 1, "end_line": 1, "kind": "function"}
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let asked = fetch_source_file("a/b", "x.rs", None, Some(1), None)
        .await
        .unwrap();
    assert!(block_for(&asked, 1).is_some(), "its block is for line 1");
    assert!(block_for(&asked, 7).is_none(), "and not for line 7");
    let unasked = fetch_source_file("a/b", "x.rs", None, None, None)
        .await
        .unwrap();
    assert!(block_for(&unasked, 1).is_none());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_cached_file_gets_its_blocks_from_the_small_context_endpoint() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .and(query_param("repo", "acme/app"))
        .and(query_param("path", "src/db.rs"))
        .and(query_param("line", "88"))
        .and(query_param("sha", "abc"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "start_line": 80, "end_line": 92, "violation_line": 88,
            "kind": "function", "lines": vec!["l"; 13], "language": "rust",
            "matches_snippet": true
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/finding-context"))
        .and(query_param("line", "5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "line_gone", "reason": "file changed since scan"
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let b = fetch_block("acme/app", "src/db.rs", 88, Some("abc"), None)
        .await
        .unwrap();
    assert_eq!((b.start_line, b.end_line), (80, 92));
    assert!(fetch_block("acme/app", "src/db.rs", 5, None, None)
        .await
        .is_none());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_symbol_request_carries_repo_symbol_sha_and_project() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param("repo", "acme/app"))
        .and(query_param("symbol", "build_sql"))
        .and(query_param("sha", "a".repeat(40)))
        .and(query_param("project", "proj-7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "ok", "source": "git", "commit": "a".repeat(40),
            "head_differs": false, "symbol": "build_sql", "more": true,
            "hits": [{"path": "src/a.rs", "line": 3, "text": "build_sql(x)"}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = fetch_symbol_refs(
        "acme/app",
        "build_sql",
        Some(&"a".repeat(40)),
        Some("proj-7"),
    )
    .await
    .expect("an answer");
    assert_eq!(got.outcome(), RefsOutcome::List);
    assert_eq!(got.hits.len(), 1);
    assert_eq!(
        (got.hits[0].path.as_str(), got.hits[0].line),
        ("src/a.rs", 3)
    );
    assert!(got.more);
    assert_eq!(got.summary(), "1 reference to build_sql (more not shown)");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unknown_commit_and_project_are_left_off_the_symbol_query() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param_is_missing("sha"))
        .and(query_param_is_missing("project"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "commit_unavailable", "source": "working_tree",
            "reason": "Inspected commit not available in this clone; showing the working tree",
            "symbol": "foo", "hits": [], "more": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = fetch_symbol_refs("acme/app", "foo", Some(""), Some(""))
        .await
        .expect("an answer");
    assert!(got
        .banner()
        .unwrap()
        .starts_with("Inspected commit not available"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_deleted_source_and_a_refused_symbol_are_answers_with_their_reasons() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param("symbol", "gone"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "source_deleted", "source": "git",
            "reason": "Source deleted on 24 Oct 2026, re-fetch to view",
            "deleted_at": "2026-10-24T17:40:19Z", "record_id": "r1"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param("symbol", "a b"))
        .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
            "ok": false, "code": "invalid_symbol",
            "message": "A symbol is 1 to 128 letters, digits or _ $ - . : characters."
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let deleted = fetch_symbol_refs("acme/app", "gone", None, None)
        .await
        .unwrap();
    assert_eq!(
        deleted.outcome(),
        RefsOutcome::Note("Source deleted on 24 Oct 2026, re-fetch to view".into())
    );
    let refused = fetch_symbol_refs("acme/app", "a b", None, None)
        .await
        .unwrap();
    assert!(matches!(
        refused.outcome(),
        RefsOutcome::Note(t) if t.starts_with("A symbol is 1 to 128")
    ));
    assert!(refused.hits.is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_deleted_repo_shows_the_servers_dated_reason_and_a_missing_one_its_own_reason() {
    // The shapes the server really sends: `source_deleted` with its dated reason, and
    // `file_missing` with the reason the file reader gives.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param("symbol", "gone"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "source_deleted",
            "reason": "Source deleted on 24 Oct 2026, re-fetch to view",
            "deleted_at": "2026-10-24T17:40:19Z", "record_id": "r1",
            "symbol": "gone", "hits": [], "more": false
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .and(query_param("symbol", "lost"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "status": "file_missing", "reason": "file not found \u{2014} changed since scan?",
            "symbol": "lost", "hits": [], "more": false
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let deleted = fetch_symbol_refs("acme/app", "gone", None, None)
        .await
        .unwrap();
    assert_eq!(
        deleted.outcome(),
        RefsOutcome::Note("Source deleted on 24 Oct 2026, re-fetch to view".into())
    );
    let missing = fetch_symbol_refs("acme/app", "lost", None, None)
        .await
        .unwrap();
    assert_eq!(
        missing.outcome(),
        RefsOutcome::Note("file not found \u{2014} changed since scan?".into())
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_symbol_search_the_server_does_not_answer_is_none() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/symbol-refs"))
        .respond_with(ResponseTemplate::new(502).set_body_string("bad gateway"))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert!(fetch_symbol_refs("a/b", "foo", None, None).await.is_none());
}

#[test]
fn the_permalink_goes_through_the_clipboard_bridge_as_one_escaped_literal() {
    let script = bridge_copy_script("acme/app@abc1234:src/a \"b\".rs:3\nhttps://x/y#L3").unwrap();
    assert!(script.contains("window.__camerataClipboardBridgeSend"));
    assert!(script.contains("op: 'copy'"));
    assert!(script.contains("\\n"), "the newline is escaped: {script}");
    assert!(script.contains("\\\"b\\\""), "quotes are escaped: {script}");
    assert!(script.trim_end().ends_with("return false;"));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_server_that_does_not_answer_with_json_is_none() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/source-file"))
        .respond_with(ResponseTemplate::new(502).set_body_string("bad gateway"))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert!(fetch_source_file("a/b", "x.rs", None, None, None)
        .await
        .is_none());
}
