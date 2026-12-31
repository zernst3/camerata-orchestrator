//! Readers that are given the names a field may have: `text(args, "port", "portId")`.

use super::compare_ecma::compared;

const TEXT: &str = "function text(args, ...keys) { for (const key of keys) { const value = args[key]; if (typeof value === \"string\") return value; } return undefined; }";
const NEEDED: &str = "function needed(args, ...keys) { const value = text(args, ...keys); if (value === undefined) throw new Error(`${keys[0]} is required`); return value; }";
const NUMBER: &str = "function number(args, keys, most) { for (const key of keys) { const value = args[key]; if (value !== undefined) return Math.min(Number(value), most); } return undefined; }";
const ID: &str = "function id(args, ...keys) { return needed(args, ...(keys.length ? keys : [\"port\", \"portId\"])).trim(); }";

/// What is said about `tides`, whose one field is `field`, and about `winds`, which reads `port`.
fn told(field: &str, reads: &str) -> Vec<String> {
    let source = format!(
        r#"
import Anthropic from "@anthropic-ai/sdk";
const schema = (field) => ({{ type: "object", properties: {{ [field]: {{ type: "string" }} }}, required: [field] }});
const tools = [
  {{ name: "tides", description: "d", input_schema: {{ type: "object", properties: {{ {field}: {{ type: "string" }} }}, required: ["{field}"] }} }},
  {{ name: "winds", description: "d", input_schema: {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }} }},
];
{TEXT}
{NEEDED}
{NUMBER}
{ID}
export async function turn(messages) {{
  const answer = await new Anthropic().messages.create({{ model: "m", max_tokens: 9, messages, tools }});
  for (const block of answer.content) {{
    if (block.type !== "tool_use") continue;
    const args = block.input;
    switch (block.name) {{
      case "tides": return look({reads});
      case "winds": return look(needed(args, "port"));
    }}
  }}
}}
"#
    );
    compared(&[("a.ts", &source)]).lines()
}

#[test]
fn one_of_the_names_is_enough() {
    for reads in [
        "text(args, \"port\", \"portId\")",
        "text(args, \"portId\", \"port\")",
        "needed(args, \"port\", \"portId\")",
        "number(args, [\"portId\", \"port\"], 9)",
        "id(args)",
        "id(args, \"port\")",
    ] {
        assert_eq!(told("port", reads), [""; 0], "{reads}");
    }
}

/// The first name stands for all of them, and one that is needed is a fault for certain.
#[test]
fn none_of_the_names_is_described() {
    for reads in [
        "needed(args, \"port\", \"portId\")",
        "needed(args, \"port\")",
        "id(args)",
    ] {
        let lines = told("harbour", reads);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("`tides` needs `port`"), "{lines:?}");
    }
    // This reader does without it.
    let lines = told("harbour", "text(args, \"port\", \"portId\")");
    assert!(lines[0].starts_with("Likely a fault"), "{lines:?}");
}

/// Only the tool whose names are not shown stays open.
#[test]
fn names_that_are_not_shown_leave_one_tool_open() {
    let lines = told("port", "text(args, ...NAMES)");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("Can't tell whether both ends of `tides`"));
    assert!(lines[0].contains("keys of the arguments are read that the code does not show"));
}
