//! `required` names a field that `properties` does not have: a new name that was given at one of
//! two places.

use super::compare_ecma::compared;

/// Certain differences, "can't tell", tools that agree.
type Told = (usize, usize, usize);

fn told(files: &[(&str, &str)]) -> Told {
    let found = compared(files);
    (
        found.differences.len(),
        found.not_compared.len(),
        found.agree,
    )
}

fn ecma(property: &str, more: &str, body: &str) -> Told {
    let code = format!(
        r#"
import {{ tool, jsonSchema }} from "ai";
export const tools = {{ book_berth: tool({{
  description: "d",
  inputSchema: jsonSchema({{ type: "object", properties: {{ {property} }}, required: ["berth"]{more} }}),
  execute: async (input) => {body},
}}) }};
"#
    );
    told(&[("src/tools.ts", &code)])
}

const TAKES: &str = "reserve(input.berth.trim())";

#[test]
fn a_field_renamed_in_its_words_alone_is_not_the_old_one() {
    let text = |name: &str| format!("{name}: {{ type: \"string\" }}");
    assert_eq!(ecma(&text("berth"), "", TAKES), (0, 0, 1));
    assert_eq!(ecma(&text("quay"), "", TAKES), (1, 0, 0));
    let closed = ", additionalProperties: false";
    assert_eq!(ecma(&text("quay"), closed, TAKES), (1, 0, 0));
}

#[test]
fn a_field_without_words_and_no_other_is_not_known() {
    assert_eq!(ecma("", "", TAKES), (0, 1, 0));
    // Nor where the code reads the other one, too.
    let both = "reserve(input.berth.trim(), input.quay ?? 1)";
    assert_eq!(ecma("quay: { type: \"string\" }", "", both), (0, 1, 0));
    // The code can do without it.
    assert_eq!(ecma("", "", "reserve(input.berth ?? \"A1\")"), (0, 0, 1));
}

#[test]
fn a_field_that_other_code_puts_in_is_described() {
    let code = r#"
import OpenAI from "openai";
const client = new OpenAI();
const schema = { type: "object", properties: { quay: { type: "string" } }, required: ["berth", "quay"] };
schema.properties.berth = { type: "string" };
const tools = [{ type: "function", function: { name: "book_berth", description: "d", parameters: schema } }];
export async function go(messages) {
  const answer = await client.chat.completions.create({ model: "m", messages, tools });
  for (const call of answer.choices[0].message.tool_calls) {
    const args = JSON.parse(call.function.arguments);
    if (call.function.name === "book_berth") await reserve(args.berth.trim());
  }
}
"#;
    assert_eq!(told(&[("src/go.ts", code)]).0, 0);
}

fn python(property: &str) -> Told {
    let code = format!(
        r#"import json
from openai import OpenAI

client = OpenAI()
TOOLS = [{{"type": "function", "function": {{"name": "book_berth", "description": "d", "parameters": {{
    "type": "object", "properties": {{{property}}}, "required": ["berth"]}}}}}}]


def go(messages):
    answer = client.chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for call in answer.choices[0].message.tool_calls:
        args = json.loads(call.function.arguments)
        if call.function.name == "book_berth":
            reserve(args["berth"].strip())
"#
    );
    told(&[("go.py", &code)])
}

#[test]
fn the_same_in_python() {
    assert_eq!(python(r#""berth": {"type": "string"}"#), (0, 0, 1));
    assert_eq!(python(r#""quay": {"type": "string"}"#), (1, 0, 0));
    assert_eq!(python(""), (0, 1, 0));
}
