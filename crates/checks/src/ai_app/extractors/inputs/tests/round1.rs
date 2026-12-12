//! The EM's round 1 must-fixes (PR 1093) as the inputs read them.

use super::*;
use crate::ai_app::inventory::InputSource;

const OPENAI: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\n";

/// A user message pushed after the list is written is listed.
#[test]
fn a_pushed_user_message_is_an_input() {
    let source = format!(
        "{OPENAI}export async function reply(req, res) {{\n  const messages = [{{ role: \"system\", content: \"You help.\" }}];\n  messages.push({{ role: \"user\", content: req.body.question }});\n  return client.chat.completions.create({{ model: \"acme-chat-small-1\", messages }});\n}}\n"
    );
    let inputs = inputs_of(&[("src/reply.ts", &source)]);
    assert!(
        summary(&inputs).contains(&input(InputSource::UserMessage, "req.body.question")),
        "{inputs:#?}"
    );
}

/// The same with Python's `append`.
#[test]
fn an_appended_user_message_is_an_input() {
    let source = "from flask import Flask, request\nfrom openai import OpenAI\n\napp = Flask(__name__)\nclient = OpenAI()\n\n\n@app.post(\"/reply\")\ndef reply():\n    question = request.json[\"question\"]\n    messages = [{\"role\": \"system\", \"content\": \"You help.\"}]\n    messages.append({\"role\": \"user\", \"content\": question})\n    return client.chat.completions.create(model=\"acme-chat-small-1\", messages=messages)\n";
    let inputs = inputs_of(&[("app/reply.py", source)]);
    assert!(
        summary(&inputs).contains(&input(InputSource::UserMessage, "question")),
        "{inputs:#?}"
    );
}

/// Text added in a callback, or built in one, leaves the list not traced.
#[test]
fn callbacks_leave_the_inputs_not_traced() {
    let for_each = format!(
        "{OPENAI}export async function answer(docs) {{\n  let context = \"\";\n  docs.forEach((d) => {{\n    context += d.text;\n  }});\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: `Use: ${{context}}` }}],\n  }});\n}}\n"
    );
    assert_not_traced(&inputs_of(&[("src/a.ts", &for_each)]));
    let map = format!(
        "{OPENAI}export async function answer(req) {{\n  const docs = [\"Acme returns.\", \"Acme shipping.\"];\n  const context = docs.map((d) => d + req.body.q).join(\"\\n\");\n  return client.chat.completions.create({{\n    model: \"acme-chat-small-1\",\n    messages: [{{ role: \"system\", content: context }}],\n  }});\n}}\n"
    );
    assert_not_traced(&inputs_of(&[("src/b.ts", &map)]));
}

/// A positional prompt held in a local gives its request field.
#[test]
fn a_positional_prompt_in_a_local_gives_its_request_field() {
    let source = "import { GoogleGenAI } from \"@google/genai\";\nconst ai = new GoogleGenAI({});\nexport async function f(req) {\n  const prompt = `Answer: ${req.body.q}`;\n  return ai.models.generateContent(prompt);\n}\n";
    let inputs = inputs_of(&[("src/f.ts", source)]);
    assert_complete(&inputs);
    assert!(
        summary(&inputs).contains(&input(InputSource::RequestField, "req.body.q")),
        "{inputs:#?}"
    );
}
