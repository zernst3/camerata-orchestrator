//! What the Inspection screen says a finished run cost: the server's own meter counts the calls, the
//! saved inspection carries the count, and the words follow the backend the calls went to, not the
//! one the project is set to now.

use camerata_server::ai_audit::UsageMeter;
use camerata_server::llm::LlmResponse;
use camerata_server::scan_ledger::ScanLedger;
use camerata_server::stage_telemetry::Stage;

use super::super::inspection_screen_tests::visible_text;
use super::*;

/// One call of `backend`, with a cache written and read.
fn call(backend: &str) -> LlmResponse {
    LlmResponse {
        text: String::new(),
        model: "claude-opus-5-5".to_string(),
        backend: backend.to_string(),
        cost_usd: Some(1.5),
        input_tokens: Some(90_000),
        output_tokens: Some(3_000),
        cache_read_input_tokens: 60_000,
        cache_creation_input_tokens: 20_000,
        or_cache_discount: None,
        truncated: false,
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
    }
}

/// The words under "Actual cost" for a saved inspection whose calls went to `backends`.
async fn note_of(backends: &[&str]) -> String {
    let meter = UsageMeter::default();
    for backend in backends {
        meter.record_stage(Stage::Finder, &call(backend));
    }
    let mut ledger = ScanLedger::default();
    ledger.record_stage_telemetry(meter.stage_telemetry(100));

    let own = Camerata::on("ours");
    let mut audit = scan("me/a", REPORT);
    audit["actual_usage"] = json!(meter.snapshot());
    audit["ledger"] = json!(ledger);
    let draft = json!({ "scan": scan("me/a", &[]), "audit": audit });
    own.state().drafts.insert("p1".to_string(), draft);
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(cockpit);
    let html = until(&mut screen, "the actual cost", |html| {
        html.contains("Actual cost")
    })
    .await;
    let from = html.find("Actual cost").expect("the label");
    let text = visible_text(&html[from..]);
    let end = text
        .find("floor ran free.")
        .expect("the note under the amount");
    text[..end].split_whitespace().collect::<Vec<_>>().join(" ")
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_through_claude_code_can_be_billed_or_not() {
    let note = note_of(&["cli", "cli"]).await;
    assert!(note.contains("$3.00"), "{note}");
    assert!(
        note.contains(
            "at list prices. It ran through Claude Code. A subscription covers this within its \
             limits. With an API login or usage credits it can be billed."
        ),
        "{note}"
    );
    assert!(!note.contains("Real billed"), "{note}");
    assert!(note.contains("40k tok written (up to 2x)"), "{note}");

    let resumed_on_the_api = note_of(&["cli", "api"]).await;
    assert!(
        resumed_on_the_api.contains("A part of it ran through Claude Code."),
        "{resumed_on_the_api}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_on_the_api_keeps_its_words() {
    let note = note_of(&["api", "api"]).await;
    assert!(
        note.contains("Real billed usage for this run (180k in / 6k out)."),
        "{note}"
    );
    assert!(
        note.contains("Prompt cache: 40k tok written (1.25x), 120k tok read (0.1x)."),
        "{note}"
    );
    let batched = note_of(&["api/batch"]).await;
    assert!(batched.contains("Real billed usage"), "{batched}");
    assert!(batched.contains("tok written (up to 2x)"), "{batched}");
}
