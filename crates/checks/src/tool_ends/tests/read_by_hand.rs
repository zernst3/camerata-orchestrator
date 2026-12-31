//! Servers of the Model Context Protocol that read its messages without a package:
//! `if (message.method === "tools/call") ..`.

use super::compare_ecma::compared;

const TOOLS: &str = r#"
const TOOLS = [
  { name: "book_berth", description: "d", inputSchema: { type: "object", properties: { berth: { type: "string" } }, required: ["berth"] } },
  { name: "list_boats", description: "d", inputSchema: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } },
];
async function runTool(name, args) {
  switch (name) {
    case "book_berth": return reserve(args.berth.trim());
    case "list_boats": return boats(args.harbour.trim());
    default: throw new Error(`Unknown tool: ${name}`);
  }
}
"#;

const TOOLS_IN_PYTHON: &str = r#"
import json, sys
TOOLS = [
    {"name": "book_berth", "description": "d", "inputSchema": {"type": "object", "properties": {"berth": {"type": "string"}}, "required": ["berth"]}},
    {"name": "list_boats", "description": "d", "inputSchema": {"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]}},
]
def run_tool(name, args):
    if name == "book_berth":
        return reserve(args["berth"].strip())
    if name == "list_boats":
        return boats(args["harbour"].strip())
    raise ValueError(f"Unknown tool: {name}")
"#;

/// Reports for certain, and places not compared: as it is, with a tool of another name in its
/// description, and with a field of another name there.
type Three = [(usize, usize); 3];

const FOUND: Three = [(0, 0), (1, 0), (1, 0)];

fn three(tools: &str, count: impl Fn(&str) -> (usize, usize)) -> Three {
    let renamed = |from: &str, to: &str| {
        let (list, code) = tools.split_at(tools.find("run").unwrap());
        assert!(list.contains(from));
        count(&format!("{}{code}", list.replace(from, to)))
    };
    [
        count(tools),
        renamed("list_boats", "list_ships"),
        renamed("harbour", "port"),
    ]
}

fn ecma(server: &str) -> Three {
    three(TOOLS, |tools| {
        let found = compared(&[("src/a.js", &format!("{tools}{server}"))]);
        (found.differences.len(), found.not_compared.len())
    })
}

fn python(server: &str) -> Three {
    three(TOOLS_IN_PYTHON, |tools| {
        let found = compared(&[("app/a.py", &format!("{tools}{server}"))]);
        (found.differences.len(), found.not_compared.len())
    })
}

#[test]
fn a_server_that_reads_the_messages_itself_is_compared() {
    for server in [
        // The answer is made where the message comes in.
        r#"async function handle(method, params) {
          switch (method) {
            case "tools/list": return { tools: TOOLS };
            case "tools/call": return await runTool(params.name, params.arguments ?? {});
          }
        }
        app.post("/", async (c) => { const message = await c.req.json(); return c.json({ jsonrpc: "2.0", id: message.id, result: await handle(message.method, message.params) }); });"#,
        r#"app.post("/mcp", async (req, res) => {
          const { id, method, params } = req.body;
          if (method === "tools/list") return res.json({ jsonrpc: "2.0", id, result: { tools: TOOLS } });
          if (id && method === "tools/call") { const { name, arguments: args } = params; const out = await runTool(name, args); return res.json({ jsonrpc: "2.0", id, result: { content: [{ type: "text", text: out }] } }); }
        });"#,
        r#"const ok = (id, result) => Response.json({ jsonrpc: "2.0", id, result });
        export async function POST(request) {
          const body = await request.json();
          if (body.method === "tools/list") return ok(body.id, { tools: TOOLS });
          if (!body.id || body.method !== "tools/call") return new Response(null);
          const call = body["params"];
          return ok(body.id, await runTool(call.name, call.arguments));
        }"#,
        r#"export async function POST(request) {
          const body = await request.json();
          if (body.method === "tools/list") return new Response(JSON.stringify({ jsonrpc: "2.0", id: body.id, result: { tools: TOOLS } }));
          return body.method === "tools/call" ? new Response(JSON.stringify({ jsonrpc: "2.0", id: body.id, result: await runTool(body.params.name, body.params.arguments) })) : null;
        }"#,
    ] {
        assert_eq!(ecma(server), FOUND, "{server}");
    }
}

#[test]
fn a_python_server_that_reads_the_messages_itself_is_compared() {
    for server in [
        r#"
@app.post("/mcp")
async def mcp(request):
    body = await request.json()
    method = body.get("method")
    params = body.get("params", {})
    if method == "tools/list":
        return JSONResponse({"jsonrpc": "2.0", "id": body.get("id"), "result": {"tools": TOOLS}})
    if method == "tools/call":
        result = run_tool(params.get("name"), params.get("arguments", {}))
        return JSONResponse({"jsonrpc": "2.0", "id": body.get("id"), "result": result})
"#,
        r#"
def handle(message):
    if message["method"] == "tools/list":
        return {"jsonrpc": "2.0", "id": message["id"], "result": {"tools": TOOLS}}
    if message["method"] != "tools/call":
        return None
    asked = message.get("params") or {}
    return {"jsonrpc": "2.0", "id": message["id"], "result": run_tool(asked["name"], asked["arguments"])}
for line in sys.stdin:
    print(json.dumps(handle(json.loads(line))))
"#,
        r#"
def handle(message):
    match message.method:
        case "tools/list":
            return {"jsonrpc": "2.0", "id": message.id, "result": {"tools": TOOLS}}
        case "tools/call":
            return {"jsonrpc": "2.0", "id": message.id, "result": run_tool(message.params["name"], message.params["arguments"])}
for line in sys.stdin:
    print(json.dumps(handle(json.loads(line))))
"#,
    ] {
        assert_eq!(python(server), FOUND, "{server}");
    }
}

/// `params` of another message is no call of a tool: what is read there says nothing.
#[test]
fn the_params_of_another_message_are_not_a_call() {
    let server = r#"async function handle(method, params) {
      if (method === "tools/list") return { tools: TOOLS };
      if (method === "tools/call") return await runTool(params.name, params.arguments);
      if (method === "prompts/get" && params.name === "greet") return hello(params.arguments.captain.trim());
    }
    app.post("/", async (c) => { const m = await c.req.json(); return c.json({ jsonrpc: "2.0", id: m.id, result: await handle(m.method, m.params) }); });"#;
    assert_eq!(ecma(server), FOUND);
}

/// Code that only passes the call on, or writes it down, runs no tool: nothing is certain, and
/// what is described is not passed over.
#[test]
fn a_call_that_is_passed_on_is_no_difference() {
    let described = TOOLS.split("async function").next().unwrap();
    let server = r#"async function handle(method, params) {
      if (method === "tools/list") return { tools: TOOLS };
      if (method === "tools/call") return await fetch(url, { method: "POST", body: JSON.stringify(params) });
    }
    app.post("/", async (c) => { const m = await c.req.json(); return c.json({ jsonrpc: "2.0", id: m.id, result: await handle(m.method, m.params) }); });"#;
    let found = compared(&[("src/a.js", &format!("{described}{server}"))]);
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 2));
}
