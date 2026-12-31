//! `if (isOwnTool(name)) return runOwn(name, args)`: a function of the app says for which names the
//! code goes on. And two kinds of code that have nothing to do with a tool.

use super::compare_ecma::compared;

/// Reports for certain, and places not compared.
fn counts(files: &[(&str, &str)]) -> (usize, usize) {
    let found = compared(files);
    (found.differences.len(), found.not_compared.len())
}

fn ecma(name: &str, asks: &str, default: &str) -> (usize, usize) {
    let server = format!(
        r#"
import {{ OWN_TOOLS, isOwnTool, runOwnTool }} from "./own";
const TOOLS = [
  {{ name: "{name}", description: "d", inputSchema: {{ type: "object", properties: {{ berth: {{ type: "string" }} }}, required: ["berth"] }} }},
  {{ name: "list_boats", description: "d", inputSchema: {{ type: "object", properties: {{ harbour: {{ type: "string" }} }}, required: ["harbour"] }} }},
];
async function callApi(path, query) {{
  const url = new URL(path);
  for (const [key, value] of Object.entries(query ?? {{}})) url.searchParams.append(key, String(value));
  return await fetch(url);
}}
const host = {{ call: (path, query) => callApi(path, query) }};
export async function runTool(name, input) {{
  switch (name) {{
    case "book_berth": return callApi("/berths", {{ id: input.berth.trim() }});
    case "list_boats": return callApi("/boats/" + input.harbour.trim());
    default:
      if (isOwnTool(name)) return runOwnTool(name, input, host);
      throw new Error(`Unknown tool: ${{name}}`);
  }}
}}
export async function POST(request) {{
  const body = await request.json();
  if (body.method === "tools/list") return Response.json({{ jsonrpc: "2.0", id: body.id, result: {{ tools: [...TOOLS, ...OWN_TOOLS] }} }});
  if (body.method === "tools/call") return Response.json({{ jsonrpc: "2.0", id: body.id, result: await runTool(body.params.name, body.params.arguments) }});
}}
"#
    );
    let own = format!(
        r#"
export const OWN_TOOLS = [
  {{ name: "list_ropes", description: "d", inputSchema: {{ type: "object", properties: {{ kind: {{ type: "string" }} }}, required: ["kind"] }} }},
];
const NAMES = new Set(OWN_TOOLS.map((tool) => tool.name));
{asks}
export async function runOwnTool(name, input, host) {{
  switch (name) {{
    case "list_ropes": return host.call("/ropes", {{ kind: input.kind.trim() }});
    {default}
  }}
}}
"#
    );
    counts(&[("src/server.ts", &server), ("src/own.ts", &own)])
}

#[test]
fn a_function_that_asks_a_list_of_names_is_read() {
    for asks in [
        "export const isOwnTool = (name) => NAMES.has(name);",
        "export function isOwnTool(name) { return NAMES.has(name); }",
        "export function isOwnTool(name) { const known = NAMES.has(name); return known; }",
        "export function isOwnTool(name) { if (ready()) { return NAMES.has(name); } return false; }",
        "export const isOwnTool = (name) => name === \"list_ropes\";",
        "export function isOwnTool(name) { return !!name && name === \"list_ropes\"; }",
    ] {
        assert_eq!(ecma("book_berth", asks, ""), (0, 0), "{asks}");
        assert_eq!(ecma("book_quay", asks, ""), (1, 0), "{asks}");
    }
}

/// One that may say yes to other names as well keeps the tool open.
#[test]
fn a_function_with_more_than_one_answer_stays_open() {
    let any = "default: return host.run(name, input);";
    for asks in [
        "export function isOwnTool(name) { if (extra(name)) return true; return NAMES.has(name); }",
        "export function isOwnTool(name) { if (ready()) { return NAMES.has(name); } return true; }",
        "export const isOwnTool = (name) => NAMES.has(name) || extra(name);",
    ] {
        assert_eq!(ecma("book_berth", asks, any), (0, 0), "{asks}");
        assert_eq!(ecma("book_quay", asks, any), (0, 1), "{asks}");
    }
}

fn python(name: &str, asks: &str) -> (usize, usize) {
    let source = format!(
        r#"
import json
from openai import OpenAI
client = OpenAI()
TOOLS = [
    {{"type": "function", "function": {{"name": "{name}", "description": "d", "parameters": {{"type": "object", "properties": {{"berth": {{"type": "string"}}}}, "required": ["berth"]}}}}}},
    {{"type": "function", "function": {{"name": "list_boats", "description": "d", "parameters": {{"type": "object", "properties": {{"harbour": {{"type": "string"}}}}, "required": ["harbour"]}}}}}},
]
FAR = {{"far_sail", "far_land"}}
{asks}
def run_tool(name, args):
    if name == "book_berth":
        return reserve(args["berth"].strip())
    if name == "list_boats":
        return boats(args["harbour"].strip())
    if is_far(name):
        return far.run(name, args)
    raise ValueError(f"Unknown tool: {{name}}")
def turn(messages):
    message = client.chat.completions.create(model="m", tools=TOOLS, messages=messages).choices[0].message
    for call in message.tool_calls:
        messages.append({{"role": "tool", "tool_call_id": call.id, "content": run_tool(call.function.name, json.loads(call.function.arguments))}})
"#
    );
    counts(&[("app/a.py", &source)])
}

#[test]
fn a_python_function_that_asks_a_list_of_names_is_read() {
    let asks = "def is_far(name):\n    return name in FAR\n";
    assert_eq!(python("book_berth", asks), (0, 0));
    assert_eq!(python("book_quay", asks), (1, 0));
    let asks = "def is_far(name):\n    if late():\n        return True\n    return name in FAR\n";
    assert_eq!(python("book_berth", asks), (0, 0));
    assert_eq!(python("book_quay", asks), (0, 1));
}

fn beside(name: &str, path: &str, more: &str) -> (usize, usize) {
    let app = format!(
        r#"
import OpenAI from "openai";
const client = new OpenAI();
export const TOOLS = [
  {{ type: "function", function: {{ name: "{name}", description: "d", parameters: {{ type: "object", properties: {{ berth: {{ type: "string" }} }}, required: ["berth"] }} }} }},
  {{ type: "function", function: {{ name: "list_boats", description: "d", parameters: {{ type: "object", properties: {{ harbour: {{ type: "string" }} }}, required: ["harbour"] }} }} }},
];
export async function turn(messages) {{
  const answer = await client.chat.completions.create({{ model: "m", tools: TOOLS, messages }});
  for (const call of answer.choices[0].message.tool_calls) {{
    const args = JSON.parse(call.function.arguments);
    if (call.function.name === "book_berth") reserve(args.berth.trim());
    else if (call.function.name === "list_boats") boats(args.harbour.trim());
    else throw new Error("Unknown tool: " + call.function.name);
  }}
}}
"#
    );
    let script = format!(
        r#"
{more}
const TOOL = [{{ type: "function", function: {{ name: "get_weather", description: "d", parameters: {{ type: "object", properties: {{ city: {{ type: "string" }} }}, required: ["city"] }} }} }}];
async function ask(body) {{
  let toolName = "", toolArgs = "";
  for await (const part of pieces(await fetch(url, {{ method: "POST", body: JSON.stringify(body) }}))) {{
    for (const call of part.choices?.[0]?.delta?.tool_calls ?? []) {{
      if (call.function?.name) toolName = call.function.name;
      toolArgs += call.function?.arguments ?? "";
    }}
  }}
  return {{ toolName, toolArgs }};
}}
write(await ask({{ tools: TOOL }}));
"#
    );
    counts(&[("src/app.ts", &app), (path, &script)])
}

/// What a script does with the answers to its own question says nothing about the app's tools.
#[test]
fn a_script_apart_from_the_app_keeps_no_tool_open() {
    // The script's own tool is open, in every case.
    assert_eq!(beside("book_berth", "scripts/measure.ts", ""), (0, 1));
    assert_eq!(beside("book_quay", "scripts/measure.ts", ""), (1, 1));
    // It takes the app's tools, or it is code of the app.
    let takes = "import { TOOLS } from \"../src/app\";";
    assert_eq!(beside("book_quay", "scripts/measure.ts", takes), (0, 2));
    assert_eq!(beside("book_quay", "src/measure.ts", ""), (0, 2));
}

/// A yes or no under a name from a list is no field that gets another name.
#[test]
fn a_switch_for_each_tool_renames_no_field() {
    let renamed = |value: &str, more: &str| {
        let app = r#"
import OpenAI from "openai";
import { prepared } from "tool-kit";
import { toolFlags } from "./flags";
const client = new OpenAI();
const TOOLS = [{ type: "function", function: { name: "book_berth", description: "d", parameters: { type: "object", properties: { quay: { type: "string" } }, required: ["quay"] } } }];
export async function turn(messages) {
  const answer = await client.chat.completions.create({ model: "m", tools: prepared(TOOLS, toolFlags(TOOLS)), messages });
  for (const call of answer.choices[0].message.tool_calls) {
    const args = JSON.parse(call.function.arguments);
    if (call.function.name === "book_berth") reserve(args.berth.trim());
  }
}
"#;
        let flags = format!(
            r#"
export function toolFlags(rules) {{
  const toggles = new Map();
  for (const rule of rules) for (const tool of rule.tools) {{
    toggles.set(tool, {value});
    {more}
  }}
  const config = {{}};
  for (const [toolName, enabled] of toggles.entries()) {{
    config[flagOf(toolName)] = enabled;
  }}
  return config;
}}
"#
        );
        counts(&[("src/app.ts", app), ("src/flags.ts", &flags)])
    };
    assert_eq!(renamed("true", ""), (1, 0));
    assert_eq!(renamed("rule.schema", ""), (0, 1));
    assert_eq!(renamed("true", "toggles.set(tool, rule.schema);"), (0, 1));
}
