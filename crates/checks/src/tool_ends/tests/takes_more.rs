//! A description that openly lets the model give other fields: `additionalProperties: true`.

use super::compare_ecma::compared;

fn told(fields: &str, reads: &str) -> Vec<String> {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
const tools = [{{ name: "tides", description: "d", input_schema: {{ type: "object", {fields}, additionalProperties: true }} }}];
export async function turn(messages) {{
  const answer = await new Anthropic().messages.create({{ model: "m", max_tokens: 9, messages, tools }});
  for (const block of answer.content) if (block.type === "tool_use" && block.name === "tides") {{ look({reads}); }}
}}
"#
    );
    compared(&[("a.ts", &source)]).lines()
}

#[test]
fn all_that_is_read_is_described() {
    let fields = "properties: { port: { type: \"string\" } }, required: [\"port\"]";
    assert_eq!(told(fields, "block.input.port.trim()"), [""; 0]);
}

/// The model must give one that nobody reads, and the code needs one that nobody describes.
#[test]
fn a_field_with_another_name_is_a_fault() {
    let fields = "properties: { port: { type: \"string\" } }, required: [\"port\"]";
    let lines = told(fields, "block.input.harbour.trim()");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("`tides` needs `harbour`"), "{lines:?}");
}

/// The model may give it all the same.
#[test]
fn a_field_more_that_the_code_reads_stays_open() {
    let fields = "properties: { port: { type: \"string\" } }, required: [\"port\"]";
    let lines = told(fields, "block.input.port, block.input.day.trim()");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("lets the model give fields that it does not name"));
}
