//! Opus 5.6 and Sonnet 5.6 (#1613 part 1) on the server's side: the agentic loop's request, the
//! effort a run records for them, the spend limit and the built-in defaults. No model call.

use serde_json::json;

use super::build_anthropic_request_body;
use crate::stage_telemetry::{effort_key_of, Stage, EFFORT_CLI_DEFAULT};

const BOTH: [&str; 2] = ["claude-opus-5-6", "claude-sonnet-5-6"];

/// The loop is multi turn: it sends the earlier thinking blocks back untouched and it never
/// forces a tool, which both models answer with HTTP 400.
#[test]
fn the_agentic_request_is_one_the_models_accept() {
    for model in BOTH {
        let messages = vec![
            json!({ "role": "user", "content": "Read the file." }),
            json!({ "role": "assistant", "content": [
                { "type": "thinking", "thinking": "", "signature": "s" },
                { "type": "tool_use", "id": "toolu_1", "name": "read", "input": {} }
            ]}),
            json!({ "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "toolu_1", "content": "text" }
            ]}),
        ];
        let tools = vec![json!({ "name": "read", "input_schema": { "type": "object" } })];
        let (body, _) = build_anthropic_request_body(model, Some("system"), &messages, &tools);
        assert_eq!(body["output_config"]["effort"], "high", "{model}");
        assert_eq!(body["tool_choice"], json!({ "type": "auto" }), "{model}");
        assert!(body.get("thinking").is_none(), "{model}");
        assert!(body.get("temperature").is_none(), "{model}");
        assert_eq!(
            body["messages"][1], messages[1],
            "{model}: history untouched"
        );
    }
}

#[test]
fn a_run_records_the_effort_a_5_6_call_carried_on_every_backend() {
    for model in BOTH {
        for backend in ["api", "api/batch", "cli"] {
            assert_eq!(effort_key_of(Stage::Calibration, model, backend), "medium");
            assert_eq!(effort_key_of(Stage::ScanPass, model, backend), "high");
            assert_eq!(effort_key_of(Stage::Finder, model, backend), "high");
        }
    }
    // The clean twin: an older model's CLI call still runs at the CLI's own default.
    for model in ["claude-opus-5-5", "claude-sonnet-5-5"] {
        assert_eq!(
            effort_key_of(Stage::Calibration, model, "cli"),
            EFFORT_CLI_DEFAULT
        );
    }
}

#[test]
fn no_built_in_default_is_a_5_6_model() {
    for defaults in [
        crate::model_lock::InspectionDefaults::built_in(),
        crate::model_lock::InspectionDefaults::before_the_lock(),
    ] {
        for model in [
            &defaults.finder,
            &defaults.audit,
            &defaults.calibration,
            &defaults.group_review,
            &defaults.fix_on_haiku,
            &defaults.rule_fit,
            &defaults.duplicate_check,
            &defaults.clone_judge,
        ] {
            assert!(!model.ends_with("-5-6"), "{model}");
        }
    }
}
