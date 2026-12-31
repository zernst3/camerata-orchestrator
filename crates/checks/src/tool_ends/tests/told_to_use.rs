//! `tool_choice` names the tool that the model must use. It has to be one that the model gets.

use super::compare_ecma::{compared, lines};

fn python(name: &str, tools: &str, choice: &str) -> (Vec<String>, usize) {
    let source = format!(
        r#"
import anthropic, os
POINT = {{"name": "{name}", "description": "p", "input_schema": {{"type": "object", "properties": {{"x": {{"type": "integer"}}}}, "required": ["x"]}}}}
def locate(messages):
    reply = anthropic.Anthropic().messages.create(model="m", messages=messages, tools={tools}, tool_choice={choice})
    block = next(b for b in reply.content if b.type == "tool_use")
    return go(block.input["x"] + 1)
"#
    );
    let found = compared(&[("app/locate.py", &source)]);
    (lines(&found), found.not_compared.len())
}

fn script(name: &str, choice: &str) -> Vec<String> {
    let source = format!(
        r#"
import OpenAI from "openai";
const POINT = {{ type: "function", function: {{ name: "{name}", description: "p", parameters: {{ type: "object", properties: {{ x: {{ type: "number" }} }}, required: ["x"] }} }} }};
export async function locate(messages) {{
  const reply = await new OpenAI().chat.completions.create({{ model: "m", messages, tools: [POINT], tool_choice: {choice} }});
  const args = JSON.parse(reply.choices[0].message.tool_calls[0].function.arguments);
  return go(args.x.toFixed());
}}
"#
    );
    lines(&compared(&[("src/locate.ts", &source)]))
}

#[test]
fn a_tool_that_the_model_does_not_get_is_a_fault() {
    let choice = r#"{"type": "tool", "name": "point_at"}"#;
    let found = python("point_to", "[POINT]", choice).0;
    assert!(
        found.len() == 1 && found[0].contains("point_at"),
        "{found:?}"
    );
    assert_eq!(
        python("point_at", "[POINT]", choice).0,
        Vec::<String>::new()
    );

    let choice = r#"{ type: "function", function: { name: "point_at" } }"#;
    let found = script("point_to", choice);
    assert!(
        found.len() == 1 && found[0].contains("point_at"),
        "{found:?}"
    );
    assert_eq!(script("point_at", choice), Vec::<String>::new());
}

#[test]
fn a_list_or_a_choice_that_is_not_shown_is_no_fault() {
    let choice = r#"{"type": "tool", "name": "point_at"}"#;
    for (tools, choice) in [
        ("[POINT, *MORE]", choice),
        ("[POINT, make()]", choice),
        ("load()", choice),
        ("[POINT]", r#"{"type": "auto"}"#),
        ("[POINT]", r#"{"type": "tool", "name": os.environ["TOOL"]}"#),
        (
            "[POINT]",
            r#"{"type": "mcp", "server_label": "s", "name": "point_at"}"#,
        ),
    ] {
        let found = python("point_to", tools, choice).0;
        assert_eq!(found, Vec::<String>::new(), "{tools} {choice}");
    }
    for choice in [
        "\"auto\"",
        "{ type: \"mcp\", server_label: \"s\", name: \"point_at\" }",
        "chosen",
    ] {
        assert_eq!(script("point_to", choice), Vec::<String>::new(), "{choice}");
    }
}

#[test]
fn a_list_that_gets_more_later_is_not_all() {
    let head = r#"
import anthropic
from more import point_at
POINT = {"name": "point_to", "description": "p", "input_schema": {"type": "object", "properties": {"x": {"type": "integer"}}, "required": ["x"]}}
"#;
    let call = r#"
    reply = anthropic.Anthropic().messages.create(model="m", messages=messages, tools=tools, tool_choice={"type": "tool", "name": "point_at"})
    block = next(b for b in reply.content if b.type == "tool_use")
    return go(block.input["x"] + 1)
"#;
    for more in [
        "tools.append(point_at)",
        "tools.extend([point_at])",
        "tools.insert(0, point_at)",
        "tools += [point_at]",
        "add_more(tools)",
    ] {
        let source =
            format!("{head}\ndef locate(messages):\n    tools = [POINT]\n    {more}{call}");
        let found = compared(&[("app/locate.py", &source)]);
        assert_eq!(lines(&found), Vec::<String>::new(), "{more}");
    }
    for more in [
        "tools.push(pointAt);",
        "tools.unshift(pointAt);",
        "tools.splice(0, 0, pointAt);",
        "tools[1] = pointAt;",
        "addMore(tools);",
    ] {
        let source = format!(
            r#"
import OpenAI from "openai";
import {{ pointAt, addMore }} from "more";
export async function locate(messages) {{
  const tools = [{{ type: "function", function: {{ name: "point_to", description: "p", parameters: {{ type: "object", properties: {{ x: {{ type: "number" }} }}, required: ["x"] }} }} }}];
  {more}
  const reply = await new OpenAI().chat.completions.create({{ model: "m", messages, tools, tool_choice: {{ type: "function", function: {{ name: "point_at" }} }} }});
  const args = JSON.parse(reply.choices[0].message.tool_calls[0].function.arguments);
  return go(args.x.toFixed());
}}
"#
        );
        let found = compared(&[("src/locate.ts", &source)]);
        assert_eq!(lines(&found), Vec::<String>::new(), "{more}");
    }
}
