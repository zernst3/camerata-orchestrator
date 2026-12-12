//! Cases found reviewing the first build, each pinned so it stays fixed.

use super::*;

const OPENAI: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\n";

/// The OpenAI SDK's second argument is request options (headers, a signal): never a prompt.
#[test]
fn a_second_options_argument_is_not_a_prompt() {
    let source = format!(
        "{OPENAI}export async function f(signal) {{\n  return client.chat.completions.create(\n    {{ model: \"acme-chat-small-1\", messages: [{{ role: \"user\", content: \"Hi.\" }}] }},\n    {{ signal, headers: {{ \"x-acme\": \"1\" }} }},\n  );\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    assert_eq!(prompts.len(), 1, "{prompts:#?}");
}

/// A separator joined into text is not the text: a prompt joined from values is built from
/// variables, in both languages.
#[test]
fn a_join_separator_is_not_inline_text() {
    let js = format!(
        "{OPENAI}export async function f(lines) {{\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"user\", content: lines.join(\"\\n\") }}],\n  }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &js)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Messages)),
        PromptKind::BuiltFromVariables
    );
    let py = "from openai import OpenAI\n\nclient = OpenAI()\n\n\ndef f(lines):\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": \"\\n\".join(lines)}],\n    )\n";
    let prompts = complete_prompts(&[("app/f.py", py)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Messages)),
        PromptKind::BuiltFromVariables
    );
}

/// An imported template filled in with `.format(...)` is still the constant in the other file.
#[test]
fn an_imported_template_formatted_here_is_a_constant_in_another_file() {
    let py = "from flask import Flask, request\nfrom openai import OpenAI\nfrom .prompts import REPLY_TEMPLATE\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n@app.post(\"/r\")\ndef r():\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"system\", \"content\": REPLY_TEMPLATE.format(name=request.json[\"name\"])}],\n    )\n";
    let prompts = complete_prompts(&[("app/r.py", py)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::ConstantInOtherFile);
    assert_eq!(includes_input(&instruction), Some(true));
}

/// A prompt that starts empty and is added to is one kind, not two.
#[test]
fn an_empty_start_then_appended_text_is_one_kind() {
    let source = format!(
        "{OPENAI}export async function f(items) {{\n  let prompt = \"\";\n  for (const item of items) {{\n    prompt += item.label;\n  }}\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"user\", content: prompt }}],\n  }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Messages)),
        PromptKind::BuiltFromVariables
    );
}

/// An interpolation with no text around it is not inline text.
#[test]
fn an_f_string_with_only_a_value_is_built_from_variables() {
    let py = "from openai import OpenAI\n\nclient = OpenAI()\n\n\ndef f(question):\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": f\"{question}\"}],\n    )\n";
    let prompts = complete_prompts(&[("app/f.py", py)]);
    assert_eq!(
        kind(&in_role(&prompts, PromptRole::Messages)),
        PromptKind::BuiltFromVariables
    );
}

/// The Vercel AI SDK's `value` (embeddings) and `text` (speech) carry the text sent.
#[test]
fn the_ai_sdk_value_and_text_keys_are_read() {
    let source = "import { embed, experimental_generateSpeech as generateSpeech } from \"ai\";\nimport { openai } from \"@ai-sdk/openai\";\nexport async function f() {\n  await embed({ model: openai.embedding(\"acme-embed-1\"), value: \"Acme sofa\" });\n  return generateSpeech({ model: openai.speech(\"acme-voice-1\"), text: \"Hello.\" });\n}\n";
    let inv = inventory(&[("src/f.ts", source)]);
    let sites = inv.map.call_sites();
    assert_eq!(sites.len(), 2, "{sites:#?}");
    for site in sites {
        assert!(site.prompts.is_complete(), "{:#?}", site.prompts);
        assert_eq!(site.prompts.items.len(), 1, "{:#?}", site.prompts);
    }
}

/// A prompt a helper of the same file returns is assembled in another function, so it carries
/// the note even when everything the helper returns is fixed text.
#[test]
fn a_helper_returning_only_fixed_text_still_carries_the_note() {
    let source = format!(
        "{OPENAI}function persona() {{\n  return \"You answer questions about Acme orders.\";\n}}\nexport async function f() {{\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: persona() }}],\n  }});\n}}\n"
    );
    let prompts = complete_prompts(&[("src/f.ts", &source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::BuiltFromVariables);
    assert_eq!(instruction.note, not_traced(), "{instruction:#?}");
    assert_eq!(includes_input(&instruction), Some(false));
}

/// An uploaded file's content in the prompt is input (#459 default: an upload is request input).
#[test]
fn an_uploaded_file_in_the_prompt_includes_input() {
    let py = "from fastapi import FastAPI, UploadFile\nfrom openai import OpenAI\n\napp = FastAPI()\nclient = OpenAI()\n\n\n@app.post(\"/summarize\")\nasync def summarize(doc: UploadFile):\n    text = (await doc.read()).decode()\n    return client.chat.completions.create(\n        model=\"acme-chat-small-1\",\n        messages=[{\"role\": \"user\", \"content\": f\"Summarize: {text}\"}],\n    )\n";
    let prompts = complete_prompts(&[("app/summarize.py", py)]);
    let message = in_role(&prompts, PromptRole::Messages);
    assert_eq!(includes_input(&message), Some(true));
    assert_eq!(message.note, None);
}

/// An imported prompt is text from another file, which is not read: whether input reaches it is
/// not determined, never `false`.
#[test]
fn an_imported_prompt_leaves_includes_input_not_determined() {
    let source = "import OpenAI from \"openai\";\nimport { REPLY_PROMPT } from \"./prompts\";\nconst client = new OpenAI();\nexport async function f() {\n  return client.chat.completions.create({\n    model: \"acme-chat-small-1\",\n    messages: [{ role: \"system\", content: REPLY_PROMPT }],\n  });\n}\n";
    let prompts = complete_prompts(&[("src/f.ts", source)]);
    let instruction = in_role(&prompts, PromptRole::Instruction);
    assert_eq!(kind(&instruction), PromptKind::ConstantInOtherFile);
    assert_eq!(includes_input(&instruction), None, "{instruction:#?}");
    // The kind already says the text is in another file; the note is for text put together in
    // another function or from a value the trace did not follow.
    assert_eq!(instruction.note, None);
}
