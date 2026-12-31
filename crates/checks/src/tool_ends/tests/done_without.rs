//! A check inside a function that is done when there is no value: it refuses only a wrong kind.

use super::compare_ecma::compared;

/// How many things are for a person to decide or for certain.
fn told(before: &str) -> usize {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
const tools = [{{ name: "pay", description: "d", input_schema: {{ type: "object", properties: {{ port: {{ type: "string" }}, address: {{ type: "object" }} }}, required: ["port"] }} }}];
function parsed(value) {{
  {before}
  if (typeof value !== "object") throw new Error("address is an object");
  return value.city;
}}
export async function turn(messages) {{
  const answer = await new Anthropic().messages.create({{ model: "m", max_tokens: 9, messages, tools }});
  for (const block of answer.content) if (block.type === "tool_use" && block.name === "pay") {{ look(block.input.port, parsed(block.input.address)); }}
}}
"#
    );
    let found = compared(&[("a.ts", &source)]);
    found.held.len() + found.differences.len()
}

#[test]
fn it_goes_back_before_the_check() {
    assert_eq!(
        told("if (value === undefined || value === null) return null;"),
        0
    );
    assert_eq!(told("if (!value) { return null; }"), 0);
    assert_eq!(told("if (value == null || value === \"\") return null;"), 0);
}

#[test]
fn it_does_not_go_back() {
    assert_eq!(told(""), 1);
    assert_eq!(told("if (value === undefined) log(\"none\");"), 1);
    assert_eq!(told("if (value === \"\") return null;"), 1);
    assert_eq!(told("if (value === undefined) throw new Error(\"x\");"), 1);
}
