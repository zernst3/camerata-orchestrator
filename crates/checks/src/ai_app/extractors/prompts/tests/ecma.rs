//! The prompt kinds in JavaScript and TypeScript, each with a negative twin.

use super::*;

const OPENAI: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\n";

fn with_client(body: &str) -> String {
    format!("{OPENAI}{body}")
}

/// AC1: a prompt as an inline literal gives the file, the line range, the kind and a size
/// class, and no prompt text.
#[test]
fn an_inline_literal_gives_its_place_kind_and_size_and_no_text() {
    let source = with_client(
        r#"export async function tagTicket(ticket) {
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [
      { role: "system", content: "You sort Acme support tickets by topic." }, // system-line
      { role: "user", content: ticket },
    ],
  });
}
"#,
    );
    let inv = inventory(&[("src/tag.ts", &source)]);
    let site = inv.map.call_sites()[0].clone();
    let instruction = in_role(&site.prompts.items, PromptRole::Instruction);
    let line = line_of(&source, "system-line");
    assert_eq!(instruction.span.file.as_str(), "src/tag.ts");
    assert_eq!(
        (instruction.span.start_line, instruction.span.end_line),
        (line, line)
    );
    assert_eq!(kind(&instruction), PromptKind::InlineLiteral);
    assert_eq!(size(&instruction), Some(PromptSize::Short));
    assert_eq!(includes_input(&instruction), Some(false));
    assert_eq!(instruction.note, None);
    let json = inv.map.to_json().unwrap();
    assert!(!json.contains("sort Acme support tickets"), "{json}");
}

/// An instruction argument written across lines gives the whole line range.
#[test]
fn a_multi_line_instruction_argument_gives_its_line_range() {
    let source = "import Anthropic from \"@anthropic-ai/sdk\";\nconst anthropic = new Anthropic();\n\
export async function answer() {\n  return anthropic.messages.create({\n    model: \"acme-large-1\",\n    max_tokens: 300,\n    system: `You answer questions about Acme orders.\n      Keep answers short.`, // starts-here\n    messages: [{ role: \"user\", content: \"Where is my order?\" }],\n  });\n}\n";
    let prompts = complete_prompts(&[("src/answer.js", source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let start = line_of(source, "You answer questions");
    assert_eq!(
        (instruction.span.start_line, instruction.span.end_line),
        (start, start + 1)
    );
    assert_eq!(kind(&instruction), PromptKind::InlineLiteral);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::InlineLiteral);
}

/// A literal held in a variable of the same function, or a constant of the same file, is still
/// fixed text in the code: inline literal, with the line of the literal.
#[test]
fn a_literal_in_a_local_variable_or_a_same_file_constant_is_inline() {
    let source = with_client(
        r#"const HOUSE_STYLE = "Write in plain words."; // const-line
export async function draft() {
  const task = "Draft a reply to the customer."; // local-line
  return client.responses.create({
    model: "acme-chat-small-1",
    instructions: HOUSE_STYLE,
    input: task,
  });
}
"#,
    );
    let prompts = complete_prompts(&[("src/draft.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::InlineLiteral);
    assert_eq!(instruction.span.start_line, line_of(&source, "const-line"));
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::InlineLiteral);
    assert_eq!(messages.span.start_line, line_of(&source, "local-line"));
}

/// AC2: a prompt read from `prompts/summarize.txt` is a template file with that path.
#[test]
fn a_prompt_read_from_a_text_file_is_a_template_file_with_its_path() {
    let source = format!(
        "import fs from \"node:fs\";\n{}",
        with_client(
            r#"export async function summarize() {
  const template = fs.readFileSync("prompts/summarize.txt", "utf8");
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "system", content: template }],
  });
}
"#
        )
    );
    let prompts = complete_prompts(&[
        ("src/summarize.ts", &source),
        (
            "prompts/summarize.txt",
            "Summarize the thread in three lines.",
        ),
    ]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), template("prompts/summarize.txt"));
    assert_eq!(size(&instruction), Some(PromptSize::Short));
    assert_eq!(includes_input(&instruction), Some(false));
}

/// A template path joined to the file's own folder resolves to the repo path of the file.
#[test]
fn a_template_path_joined_to_the_files_folder_resolves_in_the_repo() {
    let source = format!(
        "import {{ readFile }} from \"node:fs/promises\";\nimport path from \"node:path\";\n{}",
        with_client(
            r#"export async function brief() {
  const text = await readFile(path.join(__dirname, "prompts", "brief.md"), "utf8");
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "system", content: text }],
  });
}
"#
        )
    );
    let prompts = complete_prompts(&[
        ("svc/src/brief.ts", &source),
        ("svc/src/prompts/brief.md", "Brief the agent."),
    ]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), template("svc/src/prompts/brief.md"));
}

/// The twin of AC2: a file read with an extension that is not a template type is not called a
/// template file; its kind is not determined and the reason names the file.
#[test]
fn a_file_read_that_is_not_a_template_type_is_not_determined() {
    let source = format!(
        "import fs from \"node:fs\";\n{}",
        with_client(
            r#"export async function faq() {
  const faq = fs.readFileSync("data/faq.json", "utf8");
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "system", content: faq }],
  });
}
"#
        )
    );
    let prompts = complete_prompts(&[("src/faq.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    let reason = reason_of(&instruction.kind);
    assert!(reason.contains("data/faq.json"), "{reason}");
}

/// AC3: user input interpolated into the prompt in the same function gives `includes_input`
/// true; a fixed prompt gives false.
#[test]
fn user_input_interpolated_in_the_same_function_includes_input() {
    let source = format!(
        "import express from \"express\";\nconst app = express();\n{}",
        with_client(
            r#"app.post("/ask", async (req, res) => {
  const answer = await client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "user", content: `Answer the customer: ${req.body.question}` }],
  });
  res.json(answer);
});
"#
        )
    );
    let prompts = complete_prompts(&[("src/ask.js", &source)]);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::InlineLiteral);
    assert_eq!(includes_input(&messages), Some(true));
    assert_eq!(messages.note, None);

    let fixed = source.replace("Answer the customer: ${req.body.question}", "Say hello.");
    let prompts = complete_prompts(&[("src/ask.js", &fixed)]);
    assert_eq!(
        includes_input(&in_role(&prompts, PromptRole::Messages)),
        Some(false)
    );
}

/// A database read placed in the prompt in the same function is input too.
#[test]
fn a_database_read_in_the_prompt_includes_input() {
    let source = with_client(
        r#"import { db } from "./db";
export async function recap(id) {
  const order = await db.order.findUnique({ where: { id } });
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "user", content: `Recap order ${order.number}` }],
  });
}
"#,
    );
    let prompts = complete_prompts(&[("src/recap.ts", &source)]);
    assert_eq!(
        includes_input(&in_role(&prompts, PromptRole::Messages)),
        Some(true)
    );
}

/// AC4: a prompt assembled in another function is built from variables, with the note "not
/// traced".
#[test]
fn a_prompt_assembled_in_another_function_is_built_from_variables_not_traced() {
    let source = with_client(
        r#"import { buildPrompt } from "./prompt-builder";
export async function reply(ticket) {
  const prompt = buildPrompt(ticket);
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "user", content: prompt }],
  });
}
"#,
    );
    let prompts = complete_prompts(&[("src/reply.ts", &source)]);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::BuiltFromVariables);
    assert_eq!(messages.note, not_traced());
    assert_eq!(not_traced().unwrap().display_text(), "not traced");
    assert!(messages.size.reason().is_some(), "{:?}", messages.size);
    assert!(
        messages.includes_input.reason().is_some(),
        "{:?}",
        messages.includes_input
    );
}

/// A helper in the same file is still another function: built from variables, not traced.
#[test]
fn a_prompt_from_a_same_file_helper_is_not_traced_either() {
    let source = with_client(
        r#"function buildPrompt(ticket) {
  return `Classify: ${ticket}`;
}
export async function classify(ticket) {
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "user", content: buildPrompt(ticket) }],
  });
}
"#,
    );
    let prompts = complete_prompts(&[("src/classify.ts", &source)]);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::BuiltFromVariables);
    assert_eq!(messages.note, not_traced());
}

/// The twin of AC4: a prompt built in the same function from a request value is built from
/// variables with no note, since nothing was left unfollowed.
#[test]
fn a_prompt_built_in_the_same_function_has_no_note() {
    let source = format!(
        "import express from \"express\";\nconst app = express();\n{}",
        with_client(
            r#"app.post("/echo", async (req, res) => {
  const question = req.body.question;
  const answer = await client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "user", content: question }],
  });
  res.json(answer);
});
"#
        )
    );
    let prompts = complete_prompts(&[("src/echo.js", &source)]);
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::BuiltFromVariables);
    assert_eq!(messages.note, None);
    assert_eq!(includes_input(&messages), Some(true));
}

/// A prompt imported from another module is a constant in another file.
#[test]
fn an_imported_prompt_is_a_constant_in_another_file() {
    let source = with_client(
        r#"import { SYSTEM_PROMPT } from "./prompts";
export async function chat(text) {
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [{ role: "system", content: SYSTEM_PROMPT }, { role: "user", content: text }],
  });
}
"#,
    );
    let prompts = complete_prompts(&[("src/chat.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::ConstantInOtherFile);
    assert!(instruction.size.reason().is_some());
}

/// A prompt read from the environment or the network is loaded at runtime.
#[test]
fn a_prompt_from_the_environment_or_a_fetch_is_loaded_at_runtime() {
    let source = with_client(
        r#"export async function tone(text) {
  const remote = await (await fetch("https://prompts.example.com/tone")).text();
  return client.chat.completions.create({
    model: "acme-chat-small-1",
    messages: [
      { role: "system", content: process.env.ACME_SYSTEM_PROMPT },
      { role: "developer", content: remote },
      { role: "user", content: text },
    ],
  });
}
"#,
    );
    let prompts = complete_prompts(&[("src/tone.ts", &source)]);
    let instructions: Vec<&PromptRef> = prompts
        .iter()
        .filter(|p| p.role == PromptRole::Instruction)
        .collect();
    assert_eq!(instructions.len(), 2, "{prompts:#?}");
    for p in instructions {
        assert_eq!(kind(p), PromptKind::LoadedAtRuntime, "{p:?}");
    }
}

/// The Vercel AI SDK's `system` and `prompt` keys are the two positions.
#[test]
fn the_ai_sdk_system_and_prompt_keys_are_read() {
    let source = r#"import { generateText } from "ai";
import { openai } from "@ai-sdk/openai";
export async function title(text) {
  return generateText({
    model: openai("acme-chat-small-1"),
    system: "You write titles.",
    prompt: `Title for: ${text}`,
  });
}
"#;
    let prompts = complete_prompts(&[("src/title.ts", source)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Instruction)),
        PromptKind::InlineLiteral
    );
    let messages = in_role(&prompts, PromptRole::Messages);
    assert_eq!(kind(&messages), PromptKind::InlineLiteral);
    assert_eq!(messages.note, not_traced(), "the parameter is not traced");
    assert!(messages.includes_input.reason().is_some());
}

/// Options built in a local object in the same function are read there.
#[test]
fn options_in_a_local_object_are_read() {
    let source = with_client(
        r#"export async function triage() {
  const params = {
    model: "acme-chat-small-1",
    messages: [{ role: "system", content: "Triage the alert." }],
  };
  return client.chat.completions.create(params);
}
"#,
    );
    let prompts = complete_prompts(&[("src/triage.ts", &source)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Instruction)),
        PromptKind::InlineLiteral
    );
}
