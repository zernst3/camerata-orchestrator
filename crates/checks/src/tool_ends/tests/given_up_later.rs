//! Code that knows some names by a list hands them on to code that gives up at the ones it does
//! not know.

use super::compare_ecma::compared;

/// How many differences are certain, how many are for a person, and how many are open.
type Told = (usize, usize, usize);

fn ecma(name: &str, before: &str, hands: &str) -> Told {
    let own = format!(
        r#"
export const OWN = [
  {{ name: "{name}", description: "d", inputSchema: {{ type: "object", properties: {{ line: {{ type: "string" }}, berth: {{ type: "string" }} }}, required: ["line", "berth"] }} }},
  {{ name: "list_ropes", description: "d", inputSchema: {{ type: "object", properties: {{ line: {{ type: "string" }} }}, required: ["line"] }} }},
];
const NAMES = new Set(OWN.map((tool) => tool.name));
export const isOwnTool = (name) => NAMES.has(name);
export async function runOwnTool(name, input, host) {{
  {before}
  switch (name) {{
    case "book_berth": return host.call("/lines/" + input.line.trim(), {{ berth: input.berth.trim() }});
    case "list_ropes": return host.call("/lines/" + input.line.trim(), {{}});
    default: throw new Error("Unknown own tool: " + name);
  }}
}}
"#
    );
    let server = format!(
        r#"
import {{ OWN, isOwnTool, runOwnTool }} from "./own";
const TOOLS = [
  {{ name: "show_tide", description: "d", inputSchema: {{ type: "object", properties: {{ hour: {{ type: "string" }} }}, required: ["hour"] }} }},
];
const hostOf = (ctx) => ({{ call: (path, body) => ask(ctx, path, body) }});
async function ask(ctx, path, body) {{ return ctx.send(new Request(new URL(path, ctx.origin), {{ method: "POST", body: JSON.stringify(body) }})); }}
export async function runTool(ctx, name, input) {{
  switch (name) {{
    case "show_tide": return ask(ctx, "/tide/" + input.hour.trim(), {{}});
    default:
      if (isOwnTool(name)) {{ {hands} }}
      throw new Error("Unknown tool: " + name);
  }}
}}
app.post("/", async (c) => {{
  const message = await c.req.json();
  switch (message.method) {{
    case "tools/list": return c.json({{ jsonrpc: "2.0", id: message.id, result: {{ tools: [...TOOLS, ...OWN] }} }});
    case "tools/call": return c.json({{ jsonrpc: "2.0", id: message.id, result: await runTool(c, message.params.name, message.params.arguments ?? {{}}) }});
  }}
}});
"#
    );
    let found = compared(&[("src/server.ts", &server), ("src/own.ts", &own)]);
    let (certain, held) = (found.differences.len(), found.held.len());
    (certain, held, found.not_compared.len())
}

const HANDS: &str = "return runOwnTool(name, input, hostOf(ctx));";

#[test]
fn a_name_that_comes_to_code_which_gives_up_is_run_by_nobody() {
    for before in ["", "const line = input.line.trim();"] {
        assert_eq!(ecma("book_berth", before, HANDS), (0, 0, 0), "{before}");
        assert_eq!(ecma("book_quay", before, HANDS), (1, 0, 0), "{before}");
    }
}

#[test]
fn a_name_that_may_go_elsewhere_stays_open() {
    for hands in [
        "if (ready) return host.run(name, input); return runOwnTool(name, input, hostOf(ctx));",
        "try { return await runOwnTool(name, input, hostOf(ctx)); } catch { return host.run(name, input); }",
    ] {
        assert_eq!(ecma("book_berth", "", hands).0, 0, "{hands}");
        assert_eq!(ecma("book_quay", "", hands), (0, 0, 1), "{hands}");
    }
    let before = "if (input.line === \"all\") return host.run(name, input);";
    assert_eq!(ecma("book_quay", before, HANDS), (0, 0, 1));
}

fn python(name: &str, before: &str, hands: &str) -> Told {
    let source = format!(
        r#"import json
from openai import OpenAI

client = OpenAI()
OWN = [
    {{"type": "function", "function": {{"name": "{name}", "description": "d", "parameters": {{"type": "object", "properties": {{"line": {{"type": "string"}}, "berth": {{"type": "string"}}}}, "required": ["line", "berth"]}}}}}},
    {{"type": "function", "function": {{"name": "list_ropes", "description": "d", "parameters": {{"type": "object", "properties": {{"line": {{"type": "string"}}}}, "required": ["line"]}}}}}},
]
TOOLS = [
    {{"type": "function", "function": {{"name": "show_tide", "description": "d", "parameters": {{"type": "object", "properties": {{"hour": {{"type": "string"}}}}, "required": ["hour"]}}}}}},
]
NAMES = {{tool["function"]["name"] for tool in OWN}}


def is_own_tool(name):
    return name in NAMES


def run_own_tool(name, data):
    {before}
    if name == "book_berth":
        return reserve(data["line"].strip(), data["berth"].strip())
    if name == "list_ropes":
        return ropes(data["line"].strip())
    raise ValueError(f"Unknown own tool: {{name}}")


def run_tool(name, data):
    if name == "show_tide":
        return tide(data["hour"].strip())
    if is_own_tool(name):
        {hands}
    raise ValueError(f"Unknown tool: {{name}}")


def turn(messages):
    answer = client.chat.completions.create(model="m", tools=TOOLS + OWN, messages=messages)
    for call in answer.choices[0].message.tool_calls:
        run_tool(call.function.name, json.loads(call.function.arguments))
"#
    );
    let found = compared(&[("a.py", &source)]);
    let (certain, held) = (found.differences.len(), found.held.len());
    (certain, held, found.not_compared.len())
}

const PYTHON_HANDS: &str = "return run_own_tool(name, data)";

#[test]
fn the_same_in_python() {
    for before in ["pass", "line = data[\"line\"].strip()"] {
        let hands = PYTHON_HANDS;
        assert_eq!(python("book_berth", before, hands), (0, 0, 0), "{before}");
        assert_eq!(python("book_quay", before, hands), (1, 0, 0), "{before}");
    }
    let hands =
        "if ready:\n            return host.run(name, data)\n        return run_own_tool(name, data)";
    assert_eq!(python("book_quay", "pass", hands), (0, 0, 1));
    let before = "if data[\"line\"] == \"all\":\n        return host.run(name, data)";
    assert_eq!(python("book_quay", before, PYTHON_HANDS), (0, 0, 1));
}

/// Another server of the same repository, with tools that are not shown.
fn beside_another(name: &str, first: &str, list: &str) -> Told {
    let server = |list: &str, run: &str| {
        format!(
            r#"
app.post("/", async (c) => {{
  const message = await c.req.json();
  switch (message.method) {{
    case "tools/list": return c.json({{ jsonrpc: "2.0", id: message.id, result: {{ tools: {list} }} }});
    case "tools/call": return c.json({{ jsonrpc: "2.0", id: message.id, result: await {run}(message.params.name, message.params.arguments ?? {{}}) }});
  }}
}});
"#
        )
    };
    let own = format!(
        r#"
import {{ toolsOf }} from "./kit";
export const TOOLS = [
  {{ name: "{name}", description: "d", inputSchema: {{ type: "object", properties: {{ berth: {{ type: "string" }} }}, required: ["berth"] }} }},
  {{ name: "list_ropes", description: "d", inputSchema: {{ type: "object", properties: {{ kind: {{ type: "string" }} }}, required: ["kind"] }} }},
];
async function runTool(name, input) {{
  {first}
  switch (name) {{
    case "book_berth": return reserve(input.berth.trim());
    case "list_ropes": return ropes(input.kind.trim());
    default: throw new Error("Unknown tool: " + name);
  }}
}}
{}"#,
        server(list, "runTool")
    );
    let other = format!(
        r#"
import {{ toolsOf }} from "./kit";
async function callTool(name, input) {{
  const tool = toolsOf("other").find((one) => one.name === name);
  if (!tool) throw new Error("Unknown tool: " + name);
  return tool.run(input);
}}
{}"#,
        server("toolsOf(\"other\")", "callTool")
    );
    let kit =
        "import { makeAll } from \"tool-kit\";\nexport const toolsOf = (kind) => makeAll(kind);";
    let files = [
        ("src/server.ts", own.as_str()),
        ("src/other.ts", &other),
        ("src/kit.ts", kit),
    ];
    let found = compared(&files);
    let (certain, held) = (found.differences.len(), found.held.len());
    (certain, held, found.not_compared.len())
}

/// What a server lists and does not run is a fault, whatever another server runs.
#[test]
fn another_server_keeps_no_tool_of_this_one_open() {
    assert_eq!(beside_another("book_berth", "", "TOOLS"), (0, 0, 0));
    assert_eq!(beside_another("book_quay", "", "TOOLS"), (1, 0, 0));
    // This one asks the code of the other before.
    let first = "const other = toolsOf(\"other\").find((one) => one.name === name); if (other) return other.run(input);";
    assert_eq!(beside_another("book_quay", first, "TOOLS").0, 0);
    // The list that this one gives is not shown.
    let list = "toolsOf(\"first\")";
    assert_eq!(beside_another("book_quay", "", list).0, 0);
}

fn beside_another_python(name: &str, first: &str) -> Told {
    let serves = |list: &str, run: &str| {
        format!(
            r#"

@app.post("/")
async def answer(request):
    message = await request.json()
    method = message.get("method")
    if method == "tools/list":
        return {{"jsonrpc": "2.0", "id": message["id"], "result": {{"tools": {list}}}}}
    if method == "tools/call":
        params = message["params"]
        return {{"jsonrpc": "2.0", "id": message["id"], "result": {run}(params["name"], params.get("arguments") or {{}})}}
    return None
"#
        )
    };
    let own = format!(
        r#"from kit import tools_of

TOOLS = [
    {{"name": "{name}", "description": "d", "inputSchema": {{"type": "object", "properties": {{"berth": {{"type": "string"}}}}, "required": ["berth"]}}}},
    {{"name": "list_ropes", "description": "d", "inputSchema": {{"type": "object", "properties": {{"kind": {{"type": "string"}}}}, "required": ["kind"]}}}},
]


def run_tool(name, data):
    {first}
    if name == "book_berth":
        return reserve(data["berth"].strip())
    if name == "list_ropes":
        return ropes(data["kind"].strip())
    raise ValueError("Unknown tool: " + name)
{}"#,
        serves("TOOLS", "run_tool")
    );
    let other = format!(
        r#"from kit import tools_of


def call_tool(name, data):
    tool = next((one for one in tools_of("other") if one["name"] == name), None)
    if tool is None:
        raise ValueError("Unknown tool: " + name)
    return tool["run"](data)
{}"#,
        serves("tools_of(\"other\")", "call_tool")
    );
    let kit = "from tool_kit import make_all\n\n\ndef tools_of(kind):\n    return make_all(kind)\n";
    let files = [
        ("server.py", own.as_str()),
        ("other.py", &other),
        ("kit.py", kit),
    ];
    let found = compared(&files);
    let (certain, held) = (found.differences.len(), found.held.len());
    (certain, held, found.not_compared.len())
}

#[test]
fn another_server_keeps_no_tool_open_in_python() {
    assert_eq!(beside_another_python("book_berth", "pass"), (0, 0, 0));
    assert_eq!(beside_another_python("book_quay", "pass"), (1, 0, 0));
    let first = "other = next((one for one in tools_of(\"other\") if one[\"name\"] == name), None)\n    if other:\n        return other[\"run\"](data)";
    assert_eq!(beside_another_python("book_quay", first).0, 0);
}
