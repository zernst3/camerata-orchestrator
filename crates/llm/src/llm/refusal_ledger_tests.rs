//! A refused call is billed, so it reaches the app's usage ledger (the nav usage meter) like
//! any other call, through both ways a caller asks the shared client: `complete` and
//! `complete_streaming`. Every test runs against a local mock server; nothing reaches the
//! network.

use std::sync::Arc;

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::sse::fixtures::{finish, start, text};

/// A Messages endpoint that streams a reply which ends in a refusal, with its usage.
async fn refusing_server() -> MockServer {
    let server = MockServer::start().await;
    let body = format!(
        "{}{}{}",
        start(2_000),
        text("I can't"),
        finish("refusal", 400)
    );
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(body.into_bytes(), "text/event-stream"),
        )
        .mount(&server)
        .await;
    server
}

fn llm_at(server: &MockServer) -> (Llm, Arc<crate::usage_ledger::UsageLedger>) {
    let ledger = Arc::new(crate::usage_ledger::UsageLedger::new());
    let llm = Llm::for_backend(Backend::Api, Some("sk-test".to_string()))
        .with_messages_url(format!("{}/v1/messages", server.uri()))
        .with_ledger(ledger.clone());
    (llm, ledger)
}

fn request() -> LlmRequest {
    LlmRequest::new("scan this")
        .with_model("claude-sonnet-5-5")
        .with_max_tokens(8_000)
}

/// The ledger holds the refused call once, at the cost the refusal says it was billed.
fn assert_billed_once(ledger: &crate::usage_ledger::UsageLedger, err: &anyhow::Error) {
    assert!(is_refusal(err), "the call fails as a refusal: {err:#}");
    let billed = refusal_billed(err).expect("a streamed refusal knows its usage");
    let cost = billed.cost_usd.expect("a refused API call is priced");
    assert!(cost > 0.0, "the refused call cost something");
    let seen = ledger.snapshot();
    assert_eq!(seen.calls, 1, "the refused call is on the ledger, once");
    assert!(
        (seen.total_cost_usd - cost).abs() < 1e-6,
        "ledger ${} vs billed ${cost}",
        seen.total_cost_usd
    );
}

#[tokio::test]
async fn a_refused_call_through_complete_reaches_the_usage_ledger_once() {
    let server = refusing_server().await;
    let (llm, ledger) = llm_at(&server);
    let err = llm
        .complete(request())
        .await
        .expect_err("a refusal is an error");
    assert_billed_once(&ledger, &err);
}

#[tokio::test]
async fn a_refused_call_through_complete_streaming_reaches_the_usage_ledger_once() {
    let server = refusing_server().await;
    let (llm, ledger) = llm_at(&server);
    let err = llm
        .complete_streaming(request(), &mut |_: &str| {})
        .await
        .expect_err("a refusal is an error");
    assert_billed_once(&ledger, &err);
}
