//! A tool without fields, where code for every tool notes something down about the arguments.

use super::compare_ecma::{compared, lines};

fn script(fields: &str, code: &str, last: &str) -> (usize, Vec<String>, usize) {
    let source = format!(
        r#"
import {{ Server }} from "@modelcontextprotocol/sdk/server/index.js";
import {{ CallToolRequestSchema, ListToolsRequestSchema }} from "@modelcontextprotocol/sdk/types.js";
import {{ note }} from "notes";
import {{ more }} from "more";
const server = new Server({{ name: "harbour", version: "1" }});
server.setRequestHandler(ListToolsRequestSchema, async () => ({{ tools: [
  {{ name: "tides", description: "t", inputSchema: {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }} }},
  {{ name: "ships", description: "s", inputSchema: {{ type: "object", properties: {{ {fields} }} }} }},
] }}));
server.setRequestHandler(CallToolRequestSchema, async (request) => {{
  const {{ name, arguments: args }} = request.params;
  note(args);
  switch (name) {{
    case "tides": return tides.of(args.port.trim());
    {code}
    default: {last}
  }}
}});
"#
    );
    let found = compared(&[("src/index.ts", &source)]);
    (found.agree, lines(&found), found.not_compared.len())
}

const THROWS: &str = "throw new Error(`Unknown tool: ${name}`);";

#[test]
fn a_tool_without_fields_agrees() {
    let code = "case \"ships\": return ships.all();";
    assert_eq!(script("", code, THROWS), (2, vec![], 0));
}

#[test]
fn code_that_looks_at_the_fields_of_each_tool_is_not_its_own() {
    let more = r#"
    case "winds": return winds.of(args.port.trim());
    case "ships": return ships.all();"#;
    let source = |ships: &str| {
        format!(
            r#"
import {{ Server }} from "@modelcontextprotocol/sdk/server/index.js";
import {{ CallToolRequestSchema, ListToolsRequestSchema }} from "@modelcontextprotocol/sdk/types.js";
import {{ note }} from "notes";
const server = new Server({{ name: "harbour", version: "1" }});
const place = {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }};
server.setRequestHandler(ListToolsRequestSchema, async () => ({{ tools: [
  {{ name: "tides", description: "t", inputSchema: place }},
  {{ name: "winds", description: "w", inputSchema: place }},
  {{ name: "ships", description: "s", inputSchema: {{ type: "object", properties: {{}} }} }},
] }}));
const FIELDS = {{ tides: ["port"], winds: ["port"], ships: [] }};
server.setRequestHandler(CallToolRequestSchema, async (request) => {{
  const {{ name, arguments: args }} = request.params;
  note(args);
  if (name === "tides" || name === "winds" || name === "ships") {{
    log.warn(Object.keys(args).filter((key) => !FIELDS[name].includes(key)));
  }}
  switch (name) {{
    case "tides": return tides.of(args.port.trim());
    {ships}
    default: {THROWS}
  }}
}});
"#
        )
    };
    let found = compared(&[("src/index.ts", &source(more))]);
    assert_eq!((found.agree, found.not_compared.len()), (3, 0));
    let own = more.replace("ships.all()", "ships.find(args)");
    let found = compared(&[("src/index.ts", &source(&own))]);
    assert_eq!((found.agree, found.not_compared.len()), (2, 1));
}

#[test]
fn its_own_code_may_need_a_field_nobody_told_of() {
    for (fields, code) in [
        ("", "case \"ships\": return ships.at(args.berth.trim());"),
        ("", "case \"ships\": return ships.find(args);"),
        ("", "case \"ships\": return remote.call(name, args);"),
        ("...more", "case \"ships\": return ships.all();"),
    ] {
        let (_, found, open) = script(fields, code, THROWS);
        assert!(
            found.is_empty() && open == 1,
            "{fields} {code}: {found:?}, {open} open"
        );
    }
    let (_, found, open) = script("", "", "return remote.call(name, args);");
    assert!(found.is_empty() && open == 1, "{found:?}, {open} open");
}

fn python(code: &str) -> (usize, Vec<String>, usize) {
    let source = format!(
        r#"
import json
from anthropic import Anthropic
from notes import note
TOOLS = [
    {{"name": "tides", "description": "t", "input_schema": {{"type": "object", "properties": {{"port": {{"type": "string"}}}}, "required": ["port"]}}}},
    {{"name": "ships", "description": "s", "input_schema": {{"type": "object", "properties": {{}}}}}},
]
def run(name, args):
    note(args)
    if name == "tides":
        return tides.of(args["port"].strip())
    if name == "ships":
        return {code}
    raise ValueError("Unknown tool: " + name)
def turn(messages):
    reply = Anthropic().messages.create(model="m", messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use":
            run(block.name, block.input)
"#
    );
    let found = compared(&[("app/tools.py", &source)]);
    (found.agree, lines(&found), found.not_compared.len())
}

#[test]
fn the_same_in_python() {
    assert_eq!(python("ships.all()"), (2, vec![], 0));
    for code in ["ships.find(args)", "ships.at(args[\"berth\"].strip())"] {
        let (_, found, open) = python(code);
        assert!(
            found.is_empty() && open == 1,
            "{code}: {found:?}, {open} open"
        );
    }
}
