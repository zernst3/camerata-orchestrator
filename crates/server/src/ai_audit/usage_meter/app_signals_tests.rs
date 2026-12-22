//! The meter's signals to the app's scan job, on a real `UsageMeter` and a real `JobStore` with
//! the app's usage ledger (#195, #197).

use std::sync::Arc;

use crate::ai_audit::usage_meter::UsageMeter;
use crate::cost_checkpoint::CostCheckpoint;
use crate::jobs::JobStore;
use crate::llm::{LlmResponse, ModelRefusal};
use crate::stage_telemetry::Stage;
use crate::usage_ledger::UsageLedger;

fn billed(cost: f64) -> LlmResponse {
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: String::new(),
        model: "acme-model".to_string(),
        backend: "anthropic/api/agentic".to_string(),
        cost_usd: Some(cost),
        input_tokens: Some(2_000),
        output_tokens: Some(50),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    }
}

fn app_job() -> (JobStore, Arc<UsageLedger>, String) {
    let ledger = Arc::new(UsageLedger::new());
    let jobs = JobStore::new().with_usage_ledger(ledger.clone());
    let id = jobs.create("scan", None);
    jobs.set_cost_checkpoint(
        &id,
        CostCheckpoint {
            approved_usd: 100.0,
            ..CostCheckpoint::default()
        },
    );
    (jobs, ledger, id)
}

fn cents(usd: f64) -> i64 {
    (usd * 100.0).round() as i64
}

/// The agent finder posts its own requests, so a turn the model refuses, which is billed, never
/// passes through the shared client that feeds the app's usage meter. The run counts it; the
/// usage meter and the cost panel must count it too.
#[test]
fn a_billed_finder_refusal_reaches_the_usage_meter_and_the_cost_panel() {
    let (jobs, ledger, id) = app_job();
    let meter = UsageMeter::default();
    meter.follow_job(&jobs, &id);
    meter.record_stage(Stage::Finder, &billed(1.25));
    let refusal = anyhow::Error::new(ModelRefusal {
        stop: "refusal",
        billed: Some(Box::new(billed(0.40))),
    });
    meter.record_failed(Stage::Finder, &refusal);

    let run = meter.snapshot();
    assert_eq!(cents(run.cost_usd), 165, "the run counts the refused turn");
    let app = ledger.snapshot();
    assert_eq!(
        (cents(app.total_cost_usd), app.calls),
        (cents(run.cost_usd), run.calls),
        "the usage meter shows ${:.2} over {} calls and the run ${:.2} over {}",
        app.total_cost_usd,
        app.calls,
        run.cost_usd,
        run.calls
    );
    let panel = jobs.get(&id).unwrap().cost_checkpoint.unwrap();
    assert_eq!(
        cents(panel.spent_usd),
        165,
        "the cost panel says spent ${:.2}",
        panel.spent_usd
    );
}

/// A checkpoint built before a later call and published after it must not take the cost panel's
/// "Spent" back below what the job already heard: the reading never goes back.
#[test]
fn a_checkpoint_published_late_never_lowers_the_spent_figure() {
    let (jobs, _ledger, id) = app_job();
    let built_early = CostCheckpoint {
        approved_usd: 100.0,
        spent_usd: 5.0,
        projected_usd: 9.0,
        pieces_done: 1,
        pieces_left: 2,
        ..CostCheckpoint::default()
    };
    // Another piece's call lands between the build and the publish.
    jobs.note_spent(&id, 5.2);
    jobs.set_cost_checkpoint(&id, built_early);
    let panel = jobs.get(&id).unwrap().cost_checkpoint.unwrap();
    assert_eq!(cents(panel.spent_usd), 520, "{panel:?}");
    assert_eq!(
        (
            panel.pieces_done,
            panel.pieces_left,
            cents(panel.projected_usd)
        ),
        (1, 2, 900),
        "the rest of the checkpoint is the one published"
    );
}

/// A local Messages endpoint that streams a reply ending in a refusal, with its usage. Served on
/// a loopback port; nothing reaches the network.
async fn refusing_messages_endpoint() -> String {
    use axum::response::IntoResponse;
    fn event(kind: &str, data: serde_json::Value) -> String {
        format!("event: {kind}\ndata: {data}\n\n")
    }
    let body = [
        event(
            "message_start",
            serde_json::json!({"type":"message_start","message":{"model":"claude-sonnet-5-5",
                "usage":{"input_tokens":2_000,"output_tokens":1}}}),
        ),
        event(
            "message_delta",
            serde_json::json!({"type":"message_delta","delta":{"stop_reason":"refusal"},
                "usage":{"output_tokens":400}}),
        ),
        event("message_stop", serde_json::json!({"type":"message_stop"})),
    ]
    .concat();
    let app = axum::Router::new().route(
        "/v1/messages",
        axum::routing::post(move || {
            let body = body.clone();
            async move { ([("content-type", "text/event-stream")], body).into_response() }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/v1/messages")
}

/// A scan pass asks the shared client, which feeds the app's usage meter itself. A pass the
/// model refuses is billed: the run, the usage meter and the cost panel all count it once.
#[tokio::test]
async fn a_billed_scan_pass_refusal_through_the_shared_client_shows_one_figure() {
    let (jobs, ledger, id) = app_job();
    let llm = crate::llm::Llm::for_backend(crate::llm::Backend::Api, Some("sk-test".to_string()))
        .with_messages_url(refusing_messages_endpoint().await)
        .with_ledger(ledger.clone());
    let meter = UsageMeter::default();
    meter.follow_job(&jobs, &id);
    let err = llm
        .complete(
            crate::llm::LlmRequest::new("scan this")
                .with_model("claude-sonnet-5-5")
                .with_max_tokens(8_000),
        )
        .await
        .expect_err("the pass is refused");
    meter.record_failed(Stage::ScanPass, &err);

    let run = meter.snapshot();
    let app = ledger.snapshot();
    assert_eq!(run.calls, 1, "the run counts the refused pass");
    assert!(run.cost_usd > 0.0, "a refused pass is billed");
    assert_eq!(
        (app.total_cost_usd * 1e6).round() as i64,
        (run.cost_usd * 1e6).round() as i64,
        "the usage meter shows ${} over {} calls and the run ${} over {}",
        app.total_cost_usd,
        app.calls,
        run.cost_usd,
        run.calls
    );
    assert_eq!(
        app.calls, run.calls,
        "one ledger entry per call, no double count"
    );
    let panel = jobs.get(&id).unwrap().cost_checkpoint.unwrap();
    assert_eq!(
        (panel.spent_usd * 1e6).round() as i64,
        (run.cost_usd * 1e6).round() as i64,
        "{panel:?}"
    );
}
