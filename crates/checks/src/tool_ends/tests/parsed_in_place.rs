//! `call.arguments = parsedJson(call.arguments)`: a call that came in pieces is parsed where it is
//! kept, and the code reads its fields somewhere else.

use super::compare_ecma::compared;

fn ecma(then: &str, reads: &str, parse: &str) -> (usize, usize) {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
import {{ safeJsonParse, load }} from "./parse";
const client = new Anthropic();
const tools = [{{ name: "book_berth", description: "d", input_schema: {{ type: "object", properties: {{ berth: {{ type: "string" }} }}, required: ["berth"] }} }}];
async function ask(messages) {{
  const response = await client.messages.create({{ tools, messages }});
  const block = response.content.find((one) => one.type === "tool_use");
  return {{ call: {{ name: block.name, arguments: block.input }} }};
}}
async function pieces(response) {{
  const result = {{ call: null }};
  for await (const chunk of response) {{
    if (chunk.type === "content_block_start") result.call = {{ name: chunk.content_block.name, arguments: "" }};
    if (chunk.type === "content_block_delta") result.call.arguments += chunk.delta.partial_json;
  }}
  {then}
  return {{ call: {{ name: result.call.name, arguments: result.call.arguments }} }};
}}
export async function turn(call) {{
  if (call.name === "book_berth") return reserve(call.arguments.{reads}.trim());
}}
"#
    );
    let found = compared(&[("src/a.js", &source), ("src/parse.js", parse)]);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn a_text_that_is_parsed_in_its_place_sets_no_field() {
    for then in [
        "result.call.arguments = safeJsonParse(result.call.arguments, {});",
        "result.call.arguments = JSON.parse(result.call.arguments);",
        "result.call.arguments = \"\";",
        "result.call.arguments = result.call.arguments.trim() ? safeJsonParse(result.call.arguments, 1) : {};",
        "result.call.arguments = safeJsonParse(result.call.arguments) ?? result.call.arguments;",
    ] {
        assert_eq!(ecma(then, "berth", ""), (0, 0), "{then}");
        assert_eq!(ecma(then, "quay", ""), (1, 0), "{then}");
    }
}

/// A function of the app that only parses is shown in the usual form.
#[test]
fn a_function_of_the_app_that_only_parses_is_read() {
    let own = "result.call.arguments = safeJsonParse(result.call.arguments, {});";
    let parses = "export function safeJsonParse(text, other = null) { try { return JSON.parse(text); } catch {} let cut = text; cut = repaired(text); return JSON.parse(cut) ?? other; }";
    assert_eq!(ecma(own, "berth", parses), (0, 0));
    assert_eq!(ecma(own, "quay", parses), (1, 0));
    let own = "call.arguments = safe_json_loads(call.arguments)";
    let parses = "import json\ndef safe_json_loads(text):\n    try:\n        return json.loads(text)\n    except ValueError:\n        return {}\n";
    assert_eq!(python(own, "berth", parses), (0, 0));
    assert_eq!(python(own, "quay", parses), (1, 0));
}

/// Code that is not read, and a function that sets a field itself, may give what is missing.
#[test]
fn what_else_takes_the_place_of_the_arguments_may_set_the_field() {
    let load = "result.call.arguments = load(result.call.arguments);";
    assert_eq!(ecma(load, "quay", ""), (0, 1));
    let either = "result.call.arguments = ready ? {} : load(result.call.arguments);";
    assert_eq!(ecma(either, "quay", ""), (0, 1));
    let own = "result.call.arguments = safeJsonParse(result.call.arguments);";
    let sets = "export function safeJsonParse(text) { const made = JSON.parse(text); made.quay = nearest(); return made; }";
    assert_eq!(ecma(own, "quay", sets).0, 0);
    let spreads =
        "export const safeJsonParse = (text) => ({ ...JSON.parse(text), quay: nearest() });";
    assert_eq!(ecma(own, "quay", spreads).0, 0);
}

fn python(then: &str, reads: &str, parse: &str) -> (usize, usize) {
    let source = format!(
        r#"
import json
import anthropic
from dataclasses import dataclass
from .parse import safe_json_loads, load
client = anthropic.Anthropic()
TOOLS = [{{"name": "book_berth", "description": "d", "input_schema": {{"type": "object", "properties": {{"berth": {{"type": "string"}}}}, "required": ["berth"]}}}}]

@dataclass
class ToolCall:
    name: str
    arguments: dict

def ask(messages):
    response = client.messages.create(tools=TOOLS, messages=messages)
    for block in response.content:
        if block.type == "tool_use":
            call = ToolCall(name=block.name, arguments=block.input)
            return call

def pieces(call):
    print(call.name)
    {then}
    return call

def turn(call):
    if call.name == "book_berth":
        return reserve(call.arguments["{reads}"].strip())
"#
    );
    let found = compared(&[("app/main.py", &source), ("app/parse.py", parse)]);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn the_same_in_python() {
    for then in [
        "call.arguments = safe_json_loads(call.arguments)",
        "call.arguments = json.loads(call.arguments)",
        "call.arguments = \"\"",
        "call.arguments = safe_json_loads(call.arguments) if call.arguments else {}",
        "call.arguments = (json.loads(call.arguments) or call.arguments)",
    ] {
        assert_eq!(python(then, "berth", ""), (0, 0), "{then}");
        assert_eq!(python(then, "quay", ""), (1, 0), "{then}");
    }
    let load = "call.arguments = load(call.arguments)";
    assert_eq!(python(load, "quay", ""), (0, 1));
    let either = "call.arguments = {} if ready else load(call.arguments)";
    assert_eq!(python(either, "quay", ""), (0, 1));
    let own = "call.arguments = safe_json_loads(call.arguments)";
    let sets = "import json\ndef safe_json_loads(text):\n    made = json.loads(text)\n    made[\"quay\"] = nearest()\n    return made\n";
    assert_eq!(python(own, "quay", sets).0, 0);
}
