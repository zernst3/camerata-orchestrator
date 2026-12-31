//! `def cut(text: str, limit)`: what takes a text gets one. Where a list of calls may go in all the
//! same, the call of `cut` is the place that isn't read, and not what `cut` does with its text.

use super::compare_ecma::{compared, open};

/// The place that keeps a tool open which nothing is seen to run.
fn python(kind: &str) -> String {
    let source = format!(
        r#"
import json
from openai import OpenAI
client = OpenAI()
TOOLS = [{{"type": "function", "function": {{"name": "book_quay", "description": "d", "parameters": {{"type": "object", "properties": {{"berth": {{"type": "string"}}}}, "required": ["berth"]}}}}}}]
def cut(text{kind}, limit):
    kept = text[:limit].rstrip()
    return kept + "..."
def turn(messages):
    message = client.chat.completions.create(model="m", tools=TOOLS, messages=messages).choices[0].message
    save(cut(message.tool_calls, 200))
    for call in message.tool_calls:
        args = json.loads(call.function.arguments)
        if call.function.name == "book_berth":
            reserve(args["berth"].strip())
"#
    );
    open(&compared(&[("app/a.py", &source)])).join("\n")
}

fn ecma(kind: &str) -> String {
    let source = format!(
        r#"
import OpenAI from "openai";
const client = new OpenAI();
const tools = [{{ type: "function", function: {{ name: "book_quay", description: "d", parameters: {{ type: "object", properties: {{ berth: {{ type: "string" }} }}, required: ["berth"] }} }} }}];
function cut(text{kind}, limit: number) {{
  const kept = squeezed(text, limit);
  return kept + "...";
}}
export async function turn(messages) {{
  const message = (await client.chat.completions.create({{ model: "m", tools, messages }})).choices[0].message;
  save(cut(message.tool_calls, 200));
  for (const call of message.tool_calls) {{
    const args = JSON.parse(call.function.arguments);
    if (call.function.name === "book_berth") reserve(args.berth.trim());
  }}
}}
"#
    );
    open(&compared(&[("src/a.ts", &source)])).join("\n")
}

#[test]
fn a_parameter_that_is_a_text_holds_no_calls() {
    for kind in [": str", ": str | None", ": Optional[str]"] {
        assert!(python(kind).contains("`cut`"), "{kind}: {}", python(kind));
    }
    for kind in [": string", "?: string", ": string | undefined"] {
        assert!(ecma(kind).contains("`cut`"), "{kind}: {}", ecma(kind));
    }
}

/// Without a word about it, or with another one, the calls go on there.
#[test]
fn a_parameter_that_may_hold_calls_is_followed() {
    for kind in ["", ": list", ": str | list"] {
        assert!(python(kind).contains("rstrip`"), "{kind}: {}", python(kind));
    }
    for kind in ["", ": unknown", ": string | Block[]"] {
        assert!(ecma(kind).contains("`squeezed`"), "{kind}: {}", ecma(kind));
    }
}
