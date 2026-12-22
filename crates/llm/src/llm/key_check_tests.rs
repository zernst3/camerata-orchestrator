//! The key check against a fake Anthropic: one call for each answer, never a retry, and nothing
//! the provider sends back is passed on (#575).

use std::time::{Duration, Instant};

use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

/// A made-up key: never a real credential.
const KEY: &str = "made-up-key-for-the-key-check";

/// A fake Anthropic that answers the token count with `reply`.
async fn anthropic(reply: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages/count_tokens"))
        .and(header("x-api-key", KEY))
        .respond_with(reply)
        .mount(&server)
        .await;
    server
}

async fn asked(server: &MockServer) -> Vec<wiremock::Request> {
    server.received_requests().await.unwrap()
}

#[tokio::test]
async fn each_status_is_one_of_the_four_answers_after_exactly_one_call() {
    for (status, want) in [
        (200, KeyCheck::Works),
        (401, KeyCheck::Rejected),
        (403, KeyCheck::NoPermission),
        (302, KeyCheck::Unreachable),
        (400, KeyCheck::Unreachable),
        (404, KeyCheck::Unreachable),
        (429, KeyCheck::Unreachable),
        (500, KeyCheck::Unreachable),
        (529, KeyCheck::Unreachable),
    ] {
        // The reply repeats the key, as a careless provider's error could.
        let server = anthropic(
            ResponseTemplate::new(status)
                .insert_header("retry-after", "0")
                .insert_header("location", "/v1/messages/count_tokens")
                .set_body_json(serde_json::json!({ "input_tokens": 8, "error": KEY })),
        )
        .await;
        let got = with_key_check_server(server.uri(), check_anthropic_key(KEY)).await;
        assert_eq!(got, want, "status {status}");
        assert_eq!(
            asked(&server).await.len(),
            1,
            "one call for status {status}"
        );
        assert!(!format!("{got:?} {}", got.sentence()).contains(KEY));
    }
}

/// The call is the free token count over the one fixed word. Nothing asks for a completion.
#[tokio::test]
async fn the_call_counts_the_tokens_of_one_fixed_word() {
    let server = anthropic(ResponseTemplate::new(200)).await;
    with_key_check_server(server.uri(), check_anthropic_key(KEY)).await;
    let calls = asked(&server).await;
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].url.path(), "/v1/messages/count_tokens");
    let body: serde_json::Value = calls[0].body_json().unwrap();
    assert_eq!(
        body["messages"],
        serde_json::json!([{ "role": "user", "content": "Hello" }])
    );
    assert!(body.get("max_tokens").is_none(), "{body}");
}

#[tokio::test]
async fn an_answer_past_the_time_limit_is_unreachable_and_is_not_asked_for_again() {
    assert_eq!(KEY_CHECK_TIMEOUT, Duration::from_secs(10));
    let server = anthropic(ResponseTemplate::new(200).set_delay(Duration::from_secs(30))).await;
    let started = Instant::now();
    let got =
        with_key_check_server(server.uri(), check_within(KEY, Duration::from_millis(300))).await;
    assert_eq!(got, KeyCheck::Unreachable);
    assert!(started.elapsed() < Duration::from_secs(10), "it waited on");
    assert!(asked(&server).await.len() <= 1, "never a second call");
}

#[tokio::test]
async fn a_server_that_is_not_there_is_unreachable() {
    // A port that was free a moment ago: nothing listens on it.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let base = format!("http://127.0.0.1:{port}");
    let got = with_key_check_server(base, check_anthropic_key(KEY)).await;
    assert_eq!(got, KeyCheck::Unreachable);
}

/// A saved value no request can carry (a line break in the middle, say) is not a key Anthropic
/// ever gave out. "Check your connection" would send the operator the wrong way.
#[tokio::test]
async fn a_value_that_cannot_be_sent_at_all_is_rejected_without_a_call() {
    let server = anthropic(ResponseTemplate::new(200)).await;
    let got = with_key_check_server(server.uri(), check_anthropic_key("two\nlines")).await;
    assert_eq!(got, KeyCheck::Rejected);
    assert!(asked(&server).await.is_empty());
}
