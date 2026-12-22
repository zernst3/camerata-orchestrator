//! Opus 5.6 and Sonnet 5.6 (#1613 part 1): list prices and sizes, the Claude Code they need, and
//! the shape of every request Camerata sends them. No test here makes a model call.
//!
//! Figures from platform.claude.com (models overview, pricing, the two model pages and their
//! migration guides) and code.claude.com (model configuration), read 2026-12-22.

use super::part_a_tests::rt;
use super::*;
use crate::model_registry::{
    conform_messages_body, max_output_for, min_claude_code_version, rates_for, registry_entry_for,
};

const OPUS: &str = "claude-opus-5-6";
const SONNET: &str = "claude-sonnet-5-6";
const BOTH: [&str; 2] = [OPUS, SONNET];

#[test]
fn both_models_carry_the_published_prices_sizes_and_weights() {
    // (id, name, in, out, cache read, 5 minute write, 1 hour write, the 5.5 sibling)
    for (id, name, pin, pout, read, w5m, w1h, sibling) in [
        (
            OPUS,
            "Opus 5.6",
            4.0,
            20.0,
            0.20,
            5.0,
            8.0,
            "claude-opus-5-5",
        ),
        (
            SONNET,
            "Sonnet 5.6",
            2.0,
            10.0,
            0.10,
            2.5,
            4.0,
            "claude-sonnet-5-5",
        ),
    ] {
        let e = registry_entry_for(id).unwrap_or_else(|| panic!("{id} is not listed"));
        assert_eq!(e.display, name);
        assert_eq!((e.price_in, e.price_out), (pin, pout), "{id}");
        assert_eq!(e.context, 1_000_000, "{id}");
        assert_eq!(max_output_for(id), Some(128_000), "{id}");
        assert_eq!(
            e.weight,
            registry_entry_for(sibling).unwrap().weight,
            "{id}"
        );
        let r = rates_for(id, 1000).expect("priced");
        for (got, want) in [
            (r.cache_read, read),
            (r.cache_write_5m, w5m),
            (r.cache_write_1h, w1h),
        ] {
            assert!((got * 1e6 - want).abs() < 1e-9, "{id}: {got} vs {want}");
        }
        assert!(is_priced(id), "{id}: a spend limit must accept it");
        assert!(models().iter().any(|m| m.id == id), "{id}: offered");
    }
}

#[test]
fn both_models_need_claude_code_2_1_354_and_the_5_5_models_need_nothing() {
    for id in BOTH {
        let min = Some((2, 1, 354));
        assert_eq!(min_claude_code_version(id), min, "{id}");
        assert_eq!(min_claude_code_version(&format!(" {id} ")), min, "{id}");
        assert_eq!(
            min_claude_code_version(&format!("{id}-20261101")),
            min,
            "{id}"
        );
    }
    assert_eq!(min_claude_code_version("claude-opus-5-5"), None);
    assert_eq!(min_claude_code_version("claude-sonnet-5-5"), None);
}

#[test]
fn a_request_that_names_no_effort_still_sends_one() {
    for id in BOTH {
        let req = LlmRequest::new("q").with_temperature(0.2);
        let body = messages_request_body(&req, id, CacheTtl::FiveMinutes);
        assert_eq!(body["output_config"]["effort"], "high", "{id}");
        assert!(body.get("temperature").is_none(), "{id}");
        assert_eq!(body["thinking"]["type"], "adaptive", "{id}");
        assert_eq!(sent_effort(id, None).as_deref(), Some("high"), "{id}");
        let item = build_batch_item("c0-b0", &req, id, CacheTtl::OneHour);
        assert_eq!(item.params.output_config.unwrap()["effort"], "high", "{id}");
        assert_eq!(item.params.temperature, None, "{id}");
    }
}

#[test]
fn the_effort_a_stage_asked_for_is_the_effort_sent() {
    for id in BOTH {
        for effort in ["low", "medium", "high"] {
            let req = LlmRequest::new("q").with_effort(effort);
            let body = messages_request_body(&req, id, CacheTtl::FiveMinutes);
            assert_eq!(body["output_config"]["effort"], effort, "{id}");
            let item = build_batch_item("c0-b0", &req, id, CacheTtl::OneHour);
            assert_eq!(item.params.output_config.unwrap()["effort"], effort, "{id}");
        }
    }
}

#[test]
fn no_request_asks_for_more_output_than_the_model_writes() {
    for id in BOTH {
        let mut req = LlmRequest::new("q");
        req.max_tokens = 300_000;
        let body = messages_request_body(&req, id, CacheTtl::FiveMinutes);
        assert_eq!(body["max_tokens"], 128_000, "{id}");
        let item = build_batch_item("c0-b0", &req, id, CacheTtl::OneHour);
        assert_eq!(item.params.max_tokens, 128_000, "{id}: a batch item too");
    }
}

/// Every shape the two models answer with HTTP 400 is removed before a body leaves.
#[test]
fn every_shape_the_models_reject_is_removed() {
    for id in BOTH {
        for thinking in [
            serde_json::json!({"type": "disabled"}),
            serde_json::json!({"type": "between_tools"}),
            serde_json::json!({"type": "enabled", "budget_tokens": 2000}),
        ] {
            for forced in ["any", "tool"] {
                let mut body = serde_json::json!({
                    "thinking": thinking,
                    "tool_choice": {"type": forced},
                    "temperature": 1.0,
                    "top_p": 0.9,
                    "top_k": 40,
                    "messages": [
                        {"role": "user", "content": "q"},
                        {"role": "assistant", "content": "{"}
                    ]
                });
                conform_messages_body(id, &mut body);
                assert!(body.get("thinking").is_none(), "{id}: {thinking}");
                assert_eq!(body["tool_choice"], serde_json::json!({"type": "auto"}));
                for k in ["temperature", "top_p", "top_k"] {
                    assert!(body.get(k).is_none(), "{id}: {k}");
                }
                assert_eq!(body["messages"].as_array().unwrap().len(), 1, "{id}");
            }
        }
    }
}

/// The `--effort` of a `claude` command, and whether the command clears the variable that would
/// override it.
fn cli_effort_of(req: &LlmRequest, model: &str) -> (Option<String>, bool) {
    let call = build_cli_command(req, model, "sid").unwrap();
    let cmd = call.cmd.as_std();
    let args: Vec<String> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let effort = args
        .iter()
        .position(|a| a == "--effort")
        .map(|at| args[at + 1].clone());
    let cleared = cmd
        .get_envs()
        .any(|(k, v)| k == "CLAUDE_CODE_EFFORT_LEVEL" && v.is_none());
    (effort, cleared)
}

#[test]
fn a_cli_call_of_a_5_6_model_names_its_effort() {
    for id in BOTH {
        assert_eq!(
            cli_effort_of(&LlmRequest::new("q"), id),
            (Some("high".to_string()), true),
            "{id}"
        );
        assert_eq!(
            cli_effort_of(&LlmRequest::new("q").with_effort("medium"), id),
            (Some("medium".to_string()), true),
            "{id}"
        );
    }
}

/// The clean twin: the command for an older model is what it was, whatever the request asks.
#[test]
fn a_cli_call_of_an_older_model_is_unchanged() {
    for id in [
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-4-5",
        "claude-next",
    ] {
        assert_eq!(
            cli_effort_of(&LlmRequest::new("q").with_effort("low"), id),
            (None, false),
            "{id}"
        );
        assert_eq!(cli_effort(id, Some("low")), None, "{id}");
    }
}

fn reply(model: &str, stop: &str) -> serde_json::Value {
    serde_json::json!({
        "model": model,
        "content": [{"type": "text", "text": "{\"findings\": []"}],
        "stop_reason": stop,
        "usage": {"input_tokens": 1000, "output_tokens": 7}
    })
}

/// A reply the API could not fit to the schema is billed and thrown away, never read as "no
/// findings".
#[test]
fn a_reply_that_broke_its_schema_fails_the_call_and_is_still_billed() {
    for id in BOTH {
        let ledger = std::sync::Arc::new(crate::usage_ledger::UsageLedger::new());
        let llm = Llm {
            vendor: Vendor::Anthropic,
            backend: Backend::Api,
            api_key: Some("k".to_string()),
            ledger: Some(ledger.clone()),
            sessions: None,
            sleeper: None,
            messages_url: None,
        };
        let err = llm
            .api_response_or_refusal(&reply(id, "schema_enforcement_failed"), id, rt())
            .expect_err("the reply is unusable");
        let said = err.to_string();
        assert!(said.contains("schema_enforcement_failed"), "{said}");
        assert!(!said.contains("refused"), "{said}");
        assert_eq!(ledger.snapshot().calls, 1, "{id}: billed once");
        assert_eq!(refusal_billed(&err).unwrap().output_tokens, Some(7));
        llm.api_response_or_refusal(&reply(id, "end_turn"), id, rt())
            .expect("a normal reply is read");
    }
}

#[test]
fn a_batch_row_that_broke_its_schema_is_a_failed_item_with_its_usage() {
    let row = |stop: &str| {
        serde_json::json!({
            "custom_id": stop,
            "result": {"type": "succeeded", "message": reply(SONNET, stop)}
        })
        .to_string()
    };
    let jsonl = format!(
        "{}\n{}\n",
        row("schema_enforcement_failed"),
        row("end_turn")
    );
    let rows = parse_batch_results_jsonl(&jsonl, BATCH_CACHE_TTL).unwrap();
    assert!(rows[0].response.is_none(), "never an empty answer");
    assert!(rows[0]
        .error
        .as_deref()
        .unwrap()
        .contains("schema_enforcement_failed"));
    assert!(rows[0].billed.is_some());
    assert!(rows[1].response.is_some() && rows[1].error.is_none());
}
