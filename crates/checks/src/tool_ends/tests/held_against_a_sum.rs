//! A field that the code only holds against a number it works out: `one.line + 1 === line`. Without
//! the field nothing is ever found, and the type says that it is always there.

use super::compare_ecma::{compared, lines};

fn script(needed: &str, test: &str) -> Vec<String> {
    let source = format!(
        r#"
import OpenAI from "openai";
const TOOLS = [{{ type: "function", function: {{ name: "berths_on_line", description: "b", parameters: {{ type: "object", properties: {{ line: {{ type: "integer" }} }}, required: [{needed}] }} }} }}];
function find(rows, line: number) {{ return rows.filter((one) => {test}); }}
export async function turn(messages, rows) {{
  const reply = await new OpenAI().chat.completions.create({{ model: "m", messages, tools: TOOLS }});
  for (const call of reply.choices[0].message.tool_calls) {{
    const args = JSON.parse(call.function.arguments) as {{ line: number }};
    if (call.function.name === "berths_on_line") return find(rows, args.line);
  }}
}}
"#
    );
    lines(&compared(&[("src/turn.ts", &source)]))
}

fn python(needed: &str, test: &str) -> Vec<String> {
    let source = format!(
        r#"
import json
from openai import OpenAI
TOOLS = [{{"type": "function", "function": {{"name": "berths_on_line", "description": "b", "parameters": {{"type": "object", "properties": {{"line": {{"type": "integer"}}}}, "required": [{needed}]}}}}}}]
def find(rows, line):
    return [one for one in rows if {test}]
def turn(messages, rows):
    reply = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for call in reply.choices[0].message.tool_calls:
        args = json.loads(call.function.arguments)
        if call.function.name == "berths_on_line":
            return find(rows, args.get("line"))
"#
    );
    lines(&compared(&[("src/turn.py", &source)]))
}

#[test]
fn a_field_that_may_be_missing_is_a_fault() {
    let found = script("", "one.line + 1 === line");
    assert!(found.len() == 1 && found[0].contains("line"), "{found:?}");
    let given = r#""line""#;
    assert_eq!(script(given, "one.line + 1 === line"), Vec::<String>::new());
    assert_eq!(python(given, "one.line + 1 == line"), Vec::<String>::new());
}

#[test]
fn a_question_whether_it_is_there_is_none() {
    for test in [
        "line === undefined || one.line + 1 === line",
        "line == null || one.line + 1 === line",
    ] {
        assert_eq!(script("", test), Vec::<String>::new(), "{test}");
    }
    let test = "line is None or one.line + 1 == line";
    assert_eq!(python("", test), Vec::<String>::new());
}
