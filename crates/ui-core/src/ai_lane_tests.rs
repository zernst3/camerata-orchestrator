//! The AI lane's words and rows (#759), over made-up call sites.

use camerata_api_types::ai_inventory::{
    AiCallSite, AiFinding, AiFindingAtCall, AiPrompt, AiSection, MODEL_ENV_DEFAULT,
    MODEL_FROM_CONSTANT, MODEL_LITERAL, MODEL_NOT_DETERMINED, NOT_DETERMINED,
};

use super::*;

fn call(model: &str, status: &str, note: &str) -> AiCallSite {
    AiCallSite {
        entry_id: "call-0001".to_string(),
        repo: "acme/portal".to_string(),
        file: "web/src/assistant.ts".to_string(),
        line: 6,
        function: "suggestReply".to_string(),
        start_line: 4,
        end_line: 10,
        provider: "acme-llm".to_string(),
        library: "acme-llm".to_string(),
        operation: "generation".to_string(),
        model: model.to_string(),
        model_status: status.to_string(),
        model_note: note.to_string(),
        prompt: NOT_DETERMINED.to_string(),
        prompts_note: "not extracted by this inspection".to_string(),
        inputs_note: "not extracted by this inspection".to_string(),
        outputs_note: "not extracted by this inspection".to_string(),
        runs_as: NOT_DETERMINED.to_string(),
        runs_as_note: "not extracted by this inspection".to_string(),
        tools_note: "not extracted by this inspection".to_string(),
        stores_note: "not extracted by this inspection".to_string(),
        ..AiCallSite::default()
    }
}

#[test]
fn the_row_says_each_model_status_in_the_lane_words() {
    let literal = call_site_row(&call("acme-chat-small-3", MODEL_LITERAL, ""));
    assert_eq!(literal.model, "acme-chat-small-3");
    assert_eq!(literal.model_tip, "literal");

    let constant = call_site_row(&call(
        "acme-summary-medium-1",
        MODEL_FROM_CONSTANT,
        "SUMMARY_MODEL",
    ));
    assert_eq!(constant.model_tip, "from a constant (SUMMARY_MODEL)");

    let env = call_site_row(&call(
        "acme-chat-small-3",
        MODEL_ENV_DEFAULT,
        "ACME_TITLE_MODEL",
    ));
    assert_eq!(
        env.model_tip,
        "default of an environment variable (ACME_TITLE_MODEL)"
    );

    let unknown = call_site_row(&call(
        NOT_DETERMINED,
        MODEL_NOT_DETERMINED,
        "the model id is a parameter of the function",
    ));
    assert_eq!(unknown.model, "not determined");
    assert_eq!(
        unknown.model_tip,
        "the model id is a parameter of the function"
    );
}

#[test]
fn the_row_places_the_call_and_counts_what_it_can() {
    let mut c = call("acme-chat-small-3", MODEL_LITERAL, "");
    c.finding_count = 2;
    let row = call_site_row(&c);
    assert_eq!(row.file_line, "web/src/assistant.ts:6");
    assert_eq!(row.function, "suggestReply");
    assert_eq!(row.findings, 2);
    // A list the inspection did not extract is not determined, never a zero.
    assert_eq!(row.tools, "not determined");
    assert_eq!(row.stores, "not determined");
    c.tools_note.clear();
    c.stores = vec!["vector store at web/src/db.ts:3".to_string()];
    c.stores_note.clear();
    let row = call_site_row(&c);
    assert_eq!(row.tools, "0");
    assert_eq!(row.stores, "1");
}

#[test]
fn the_summary_counts_the_calls_and_the_not_determined_models() {
    let mut section = AiSection {
        call_sites: vec![
            call("a", MODEL_LITERAL, ""),
            call(NOT_DETERMINED, MODEL_NOT_DETERMINED, "x"),
        ],
        model_not_determined: 1,
        ..AiSection::default()
    };
    assert_eq!(
        summary_line(&section),
        "2 call sites, 1 with the model not determined. Same rows as the ai-inventory files in \
         the client package."
    );
    section.call_sites.truncate(1);
    section.model_not_determined = 0;
    assert!(summary_line(&section).starts_with("1 call site, 0 with the model not determined."));
}

#[test]
fn the_pane_lists_the_facts_and_never_reads_a_list_it_could_not_extract_as_none() {
    let c = call(
        NOT_DETERMINED,
        MODEL_NOT_DETERMINED,
        "the model id is a parameter of the function",
    );
    let lines = detail_lines(&c);
    let text = |label: &str| {
        lines
            .iter()
            .find(|l| l.label == label)
            .unwrap_or_else(|| panic!("{label}"))
            .text
            .clone()
    };
    assert_eq!(text("Entry"), "call-0001");
    assert_eq!(text("Provider"), "acme-llm");
    assert_eq!(text("Library"), "acme-llm");
    assert_eq!(
        text("Model status"),
        "not determined: the model id is a parameter of the function"
    );
    for label in ["Prompts", "Inputs", "Output", "Tools", "Stores"] {
        assert_eq!(text(label), "not extracted by this inspection", "{label}");
    }
    assert_eq!(
        text("Runs as"),
        "not determined: not extracted by this inspection"
    );
}

#[test]
fn the_pane_names_where_a_prompt_is_and_how_big_never_its_text() {
    let mut c = call("a", MODEL_LITERAL, "");
    c.prompts = vec![AiPrompt {
        role: "user".to_string(),
        kind: "built from variables".to_string(),
        note: String::new(),
        location: "web/src/assistant.ts:8-8".to_string(),
        size: "small".to_string(),
        includes_input: "yes".to_string(),
    }];
    c.prompts_note.clear();
    let prompts = detail_lines(&c)
        .into_iter()
        .find(|l| l.label == "Prompts")
        .expect("prompts")
        .text;
    assert_eq!(
        prompts,
        "user, built from variables, at web/src/assistant.ts:8-8, size small, includes input yes"
    );
}

#[test]
fn the_pane_gives_the_reason_a_prompt_is_not_settled() {
    let mut c = call("a", MODEL_LITERAL, "");
    c.prompts = vec![AiPrompt {
        role: "messages".to_string(),
        kind: NOT_DETERMINED.to_string(),
        note: "the text has more than one kind".to_string(),
        location: "web/src/assistant.ts:8-8".to_string(),
        size: "small".to_string(),
        includes_input: "yes".to_string(),
    }];
    c.prompts_note.clear();
    let prompts = detail_lines(&c)
        .into_iter()
        .find(|l| l.label == "Prompts")
        .expect("prompts")
        .text;
    assert_eq!(
        prompts,
        "messages, not determined (the text has more than one kind), at \
         web/src/assistant.ts:8-8, size small, includes input yes"
    );
}

#[test]
fn copy_entry_holds_the_id_the_facts_and_the_findings() {
    let mut c = call("acme-chat-small-3", MODEL_LITERAL, "");
    c.finding_count = 1;
    c.findings = vec![AiFindingAtCall {
        rule_id: "AI-APP-NO-BROWSER-PROVIDER-CALLS-1".to_string(),
        rule_title: "Browser code never calls a model provider".to_string(),
        severity: "high".to_string(),
        file: "web/src/assistant.ts".to_string(),
        line: 5,
        decision: "Undecided".to_string(),
        ..AiFindingAtCall::default()
    }];
    let text = copy_text(&c);
    assert!(text.starts_with("Entry: call-0001\n"), "{text}");
    assert!(text.contains("Model: acme-chat-small-3\n"), "{text}");
    assert!(text.contains("Findings at this call: 1\n"), "{text}");
    assert!(
        text.contains(
            "- AI-APP-NO-BROWSER-PROVIDER-CALLS-1: Browser code never calls a model provider \
             (high, Undecided) at web/src/assistant.ts:5\n"
        ),
        "{text}"
    );
}

#[test]
fn a_finding_row_names_its_call_or_says_it_sits_at_none() {
    let f = AiFinding {
        finding: AiFindingAtCall {
            rule_id: "AI-APP-NO-BROWSER-PROVIDER-CALLS-1".to_string(),
            rule_title: "Browser rule".to_string(),
            severity: "high".to_string(),
            file: "web/src/assistant.ts".to_string(),
            line: 5,
            decision: "Confirmed".to_string(),
            key: "k1".to_string(),
            node_id: "n1".to_string(),
        },
        repo: "acme/portal".to_string(),
        entry_id: "call-0001".to_string(),
    };
    let row = finding_row(&f);
    assert_eq!(row.call, "call-0001");
    assert_eq!(row.file_line, "web/src/assistant.ts:5");
    assert_eq!(row.rule, "AI-APP-NO-BROWSER-PROVIDER-CALLS-1: Browser rule");
    let none = finding_row(&AiFinding {
        entry_id: String::new(),
        ..f
    });
    assert_eq!(none.call, "no call");
}

#[test]
fn the_views_are_in_button_order_and_only_two_are_built() {
    let labels: Vec<&str> = AiView::ALL.iter().map(|v| v.label()).collect();
    assert_eq!(
        labels,
        vec![
            "Findings",
            "Call sites",
            "Tools",
            "Vector stores",
            "Framework items",
            "Coverage"
        ]
    );
    let built: Vec<AiView> = AiView::ALL.into_iter().filter(|v| v.is_built()).collect();
    assert_eq!(built, vec![AiView::Findings, AiView::CallSites]);
    assert_eq!(AiView::DEFAULT, AiView::CallSites);
}

#[test]
fn j_and_k_move_the_cursor_within_the_rows() {
    assert_eq!(step_cursor(None, 1, 3), Some(0));
    assert_eq!(step_cursor(Some(0), 1, 3), Some(1));
    assert_eq!(step_cursor(Some(2), 1, 3), Some(2));
    assert_eq!(step_cursor(Some(0), -1, 3), Some(0));
    assert_eq!(step_cursor(Some(2), -1, 3), Some(1));
    assert_eq!(step_cursor(Some(1), 1, 0), None);
}
