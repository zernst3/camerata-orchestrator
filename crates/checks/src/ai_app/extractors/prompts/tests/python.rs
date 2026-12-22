//! The prompt kinds in Python, each with a negative twin.

use super::*;

const ANTHROPIC: &str = "import anthropic\n\nclient = anthropic.Anthropic()\n\n";

fn with_client(body: &str) -> String {
    format!("{ANTHROPIC}{body}")
}

/// AC1 in Python: the `system` keyword as an inline literal.
#[test]
fn an_inline_system_keyword_gives_place_kind_and_size() {
    let source = with_client(
        r#"def triage(ticket):
    return client.messages.create(
        model="acme-large-1",
        max_tokens=300,
        system="You triage Acme billing tickets.",  # system-line
        messages=[{"role": "user", "content": ticket}],
    )
"#,
    );
    let inv = inventory(&[("app/triage.py", &source)]);
    let site = inv.map.call_sites()[0].clone();
    let instruction = in_role(&site.prompts.items, PromptRole::Instruction);
    let line = line_of(&source, "system-line");
    assert_eq!(
        (instruction.span.start_line, instruction.span.end_line),
        (line, line)
    );
    assert_eq!(kind(&instruction), PromptKind::InlineLiteral);
    assert_eq!(size(&instruction), Some(PromptSize::Short));
    assert_eq!(includes_input(&instruction), Some(false));
    let messages = in_role(&site.prompts.items, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::BuiltFromVariables);
    assert_eq!(messages.note, not_traced());
    assert!(!inv.map.to_json().unwrap().contains("Acme billing tickets"));
}

/// AC2 in Python: `open(...).read()` and `Path(...).read_text()` of a template file.
#[test]
fn open_and_read_text_of_a_template_file_give_its_path() {
    for read in [
        "open(\"prompts/summarize.txt\").read()",
        "Path(\"prompts/summarize.txt\").read_text()",
    ] {
        let source = format!(
            "from pathlib import Path\n{}",
            with_client(&format!(
                "def summarize(thread):\n    template = {read}\n    return client.messages.create(\n        model=\"acme-large-1\",\n        max_tokens=300,\n        system=template,\n        messages=[{{\"role\": \"user\", \"content\": \"Summarize.\"}}],\n    )\n"
            ))
        );
        let prompts = complete_prompts(&[
            ("svc/app/summarize.py", &source),
            ("prompts/summarize.txt", "Summarize the thread."),
        ]);
        let instruction = in_role(&prompts, PromptRole::Instruction);
        assert_eq!(
            kind(&instruction),
            template("prompts/summarize.txt"),
            "{read}"
        );
    }
}

/// A template read inside a `with open(...)` block, then formatted with request input.
#[test]
fn a_with_open_template_formatted_with_input_is_a_template_that_includes_input() {
    let source = format!(
        "from flask import Flask, request\napp = Flask(__name__)\n{}",
        with_client(
            r#"@app.post("/draft")
def draft():
    with open("prompts/draft.jinja") as handle:
        template = handle.read()
    return client.messages.create(
        model="acme-large-1",
        max_tokens=300,
        system=template.format(customer=request.json["customer_name"]),
        messages=[{"role": "user", "content": "Draft it."}],
    )
"#
        )
    );
    let prompts = complete_prompts(&[("app/draft.py", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), template("prompts/draft.jinja"));
    assert_eq!(includes_input(&instruction), Some(true));
}

/// AC3 in Python: an f-string with a Flask request value includes input; a fixed one does not.
#[test]
fn an_f_string_with_a_request_value_includes_input() {
    let source = format!(
        "from flask import Flask, request\napp = Flask(__name__)\n{}",
        with_client(
            r#"@app.post("/ask")
def ask():
    question = request.get_json()["question"]
    return client.messages.create(
        model="acme-large-1",
        max_tokens=300,
        messages=[{"role": "user", "content": f"Answer the customer: {question}"}],
    )
"#
        )
    );
    let prompts = complete_prompts(&[("app/ask.py", &source)]);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::InlineLiteral);
    assert_eq!(includes_input(&messages), Some(true));

    let fixed = source.replace("f\"Answer the customer: {question}\"", "\"Say hello.\"");
    let prompts = complete_prompts(&[("app/ask.py", &fixed)]);
    assert_eq!(
        includes_input(&in_role(&prompts, PromptRole::Messages)),
        Some(false)
    );
}

/// A FastAPI route's body parameter is request input.
#[test]
fn a_fastapi_body_parameter_is_request_input() {
    let source = format!(
        "from fastapi import FastAPI\napp = FastAPI()\n{}",
        with_client(
            r#"@app.post("/reply")
async def reply(body: ReplyRequest):
    return client.messages.create(
        model="acme-large-1",
        max_tokens=300,
        messages=[{"role": "user", "content": "Reply to: " + body.text}],
    )
"#
        )
    );
    let prompts = complete_prompts(&[("app/reply.py", &source)]);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(includes_input(&messages), Some(true));
    assert_eq!(messages.note, None);
}

/// AC4 in Python: an imported builder gives built from variables, not traced; an imported
/// constant gives a constant in another file; an environment lookup is loaded at runtime.
#[test]
fn imported_builders_constants_and_environment_prompts() {
    let source = format!(
        "import os\nfrom .prompts import SYSTEM_PROMPT, build_prompt\n{}",
        with_client(
            r#"def answer(ticket):
    return client.messages.create(
        model="acme-large-1",
        max_tokens=300,
        system=SYSTEM_PROMPT,
        messages=[
            {"role": "assistant", "content": os.environ["ACME_PRIMER"]},
            {"role": "user", "content": build_prompt(ticket)},
        ],
    )
"#
        )
    );
    let prompts = complete_prompts(&[("app/answer.py", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::ConstantInOtherFile);
    let messages: Vec<&PromptRef> = prompts
        .iter()
        .filter(|p| p.role == PromptRole::Messages)
        .collect();
    assert_eq!(messages.len(), 2, "{prompts:#?}");
    assert!(messages
        .iter()
        .any(|p| kind(p) == PromptKind::LoadedAtRuntime));
    assert!(messages
        .iter()
        .any(|p| kind(p) == PromptKind::BuiltFromVariables && p.note == not_traced()));
}

/// The OpenAI Responses API's `instructions` and `input` keywords.
#[test]
fn the_responses_instructions_and_input_keywords_are_read() {
    let source = r#"from openai import OpenAI

client = OpenAI()

GUIDE = "Answer in one sentence."


def short_answer():
    return client.responses.create(
        model="acme-chat-small-1",
        instructions=GUIDE,
        input="What are Acme's opening hours?",
    )
"#;
    let prompts = complete_prompts(&[("app/short.py", source)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Instruction)),
        PromptKind::InlineLiteral
    );
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Messages)),
        PromptKind::InlineLiteral
    );
}
