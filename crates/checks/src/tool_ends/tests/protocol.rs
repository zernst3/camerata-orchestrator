//! Servers of the Model Context Protocol that answer the two messages themselves: one that asks
//! for the list of tools, and one that calls a tool. Each app has the correct code first, then a
//! fault, then one that must stay open.

use super::compare_ecma::compared;

/// How many tools differ for certain, are open, and agree.
fn counted(files: &[(&str, &str)]) -> (usize, usize, usize) {
    let found = compared(files);
    let open = found.held.len() + found.not_compared.len();
    (found.differences.len(), open, found.agree)
}

/// `files` with `old` replaced by `new` in all of them.
fn with(files: &[(&str, &str)], old: &str, new: &str) -> (usize, usize, usize) {
    let is_there = files.iter().any(|(_, source)| source.contains(old));
    assert!(is_there, "{old}");
    let changed: Vec<(&str, String)> = files
        .iter()
        .map(|(path, source)| (*path, source.replace(old, new)))
        .collect();
    let changed: Vec<(&str, &str)> = changed.iter().map(|(p, s)| (*p, s.as_str())).collect();
    counted(&changed)
}

const HEAD: &str = r#"
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { CallToolRequestSchema, ListToolsRequestSchema } from "@modelcontextprotocol/sdk/types.js";
const server = new Server({ name: "harbour", version: "1.0.0" }, { capabilities: { tools: {} } });
const TOOLS = [
  { name: "find_ship", description: "f", inputSchema: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } },
  { name: "book_berth", description: "b", inputSchema: { type: "object", properties: { shipId: { type: "string" }, nights: { type: "number" } }, required: ["shipId", "nights"] } },
];
server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: TOOLS }));
"#;

/// The ways to pick the code of a tool.
const PICKS: [&str; 5] = [
    r#"
server.setRequestHandler(CallToolRequestSchema, async (request) => {
  switch (request.params.name) {
    case "find_ship": return find(String(request.params.arguments?.harbour));
    case "book_berth": {
      const { shipId, nights } = request.params.arguments as { shipId: string; nights: number };
      return book(shipId.trim(), nights);
    }
    default: throw new Error("Unknown tool");
  }
});
"#,
    r#"
async function run(name: string, args: Record<string, any>) {
  if (name === "find_ship") return find(args.harbour.trim());
  if (name === "book_berth") return book(args.shipId.trim(), args.nights);
  return { isError: true };
}
server.setRequestHandler(CallToolRequestSchema, async (request) => {
  const { name, arguments: args } = request.params;
  if (!args) throw new Error("No arguments");
  return await run(name, args);
});
"#,
    r#"
const handlers = {
  find_ship: async (args) => find(args.harbour.trim()),
  book_berth: async ({ shipId, nights }) => book(shipId.trim(), nights),
};
server.setRequestHandler(CallToolRequestSchema, async (request) => {
  const handler = handlers[request.params.name];
  if (!handler) throw new Error("Unknown tool");
  return handler(request.params.arguments);
});
"#,
    r#"
class Harbour {
  async find(args: any) { return find(args.harbour.trim()); }
  async book(args: any) { return book(args.shipId.trim(), args.nights); }
  setup() {
    server.setRequestHandler(CallToolRequestSchema, async (request) => {
      switch (request.params.name) {
        case "find_ship": return this.find(request.params.arguments);
        case "book_berth": return this.book(request.params.arguments);
        default: throw new Error("Unknown tool");
      }
    });
  }
}
"#,
    r#"
server.setRequestHandler("tools/call", async ({ params }) => {
  if (params.name === "find_ship") return find(params.arguments.harbour.trim());
  if (params.name === "book_berth") return book(params.arguments.shipId.trim(), params.arguments.nights);
  throw new Error("Unknown tool");
});
"#,
];

#[test]
fn a_server_in_typescript_is_compared_whatever_way_it_picks() {
    for pick in PICKS {
        let files = [("src/index.ts", &*format!("{HEAD}{pick}"))];
        assert_eq!(counted(&files), (0, 0, 2), "{pick}");
        assert_eq!(with(&files, "harbour", "port"), (0, 0, 2), "{pick}");
        // The code reads a field that the description names otherwise.
        let source = files[0].1.replace(
            r#"properties: { harbour: { type: "string" } }, required: ["harbour"]"#,
            r#"properties: { port: { type: "string" } }, required: ["port"]"#,
        );
        assert_eq!(counted(&[("src/index.ts", &source)]), (1, 0, 1), "{pick}");
        // No code for a tool that is described.
        let gone = with(&files, "name: \"book_berth\"", "name: \"book_quay\"");
        assert_eq!(gone, (1, 0, 1), "{pick}");
    }
}

#[test]
fn a_server_whose_code_is_not_shown_says_so() {
    let source = format!(
        "{HEAD}\nimport {{ run }} from \"harbour-tools\";\nserver.setRequestHandler(CallToolRequestSchema, run);"
    );
    let found = compared(&[("src/index.ts", &source)]);
    assert!(found.differences.is_empty(), "{:#?}", found.lines());
    assert_eq!(found.not_compared.len(), 2, "{:#?}", found.lines());
    let lines = found.lines();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("the code a server runs its tools with")),
        "{lines:#?}"
    );
}

/// The code of one server says nothing about the tools of another.
#[test]
fn two_servers_in_one_repository_are_two() {
    let one = format!("{HEAD}{}", PICKS[0]);
    let other = one
        .replace("find_ship", "find_crane")
        .replace("harbour", "yard");
    let files = [("ships/index.ts", &*one), ("cranes/index.ts", &*other)];
    let found = counted(&files);
    assert_eq!((found.0, found.1), (0, 0));
    // The code for a tool of the first stands in the second only.
    let without = one.replace("case \"find_ship\"", "case \"look_up\"");
    let with_it = other.replace(
        "case \"find_crane\"",
        "case \"find_ship\":\n    case \"find_crane\"",
    );
    let files = [
        ("ships/index.ts", &*without),
        ("cranes/index.ts", &*with_it),
    ];
    assert_eq!(counted(&files).0, 1);
}

/// `inputSchema` alone does not make an object a tool of the server.
#[test]
fn an_object_far_from_the_server_is_no_tool_of_it() {
    let server = format!("{HEAD}{}", PICKS[0]);
    let hosted = r#"
import { make } from "./make";
export const search = () => make({ name: "web_search", description: "s", inputSchema: { type: "object", properties: {} } });
"#;
    let files = [("server/index.ts", &*server), ("ai/search.ts", hosted)];
    assert_eq!(counted(&files), (0, 0, 2));
}

/// Two tools go through one function, each with a field of its own.
#[test]
fn a_shared_function_reads_for_each_tool_what_that_tool_gives() {
    let source = r#"
import Anthropic from "@anthropic-ai/sdk";
const tools = [
  { name: "open_mail", description: "o", input_schema: { type: "object", properties: { mailId: { type: "string" } }, required: ["mailId"] } },
  { name: "write_mail", description: "w", input_schema: { type: "object", properties: { address: { type: "string" } }, required: ["address"] } },
];
async function audit({ id, address }: { id?: string; address?: string }) {
  if (id) await store.see(id.trim());
  if (address) await store.write(address.trim());
}
async function run(name: string, args: any) {
  if (name === "open_mail") return audit({ id: args.mailId });
  if (name === "write_mail") return audit({ address: args.address });
}
export async function turn(messages: any) {
  const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
  for (const block of reply.content) if (block.type === "tool_use") await run(block.name, block.input);
}
"#;
    let found = compared(&[("a.ts", source)]);
    assert_eq!((found.differences.len(), found.agree), (0, 2));
    assert!(found.notes.is_empty(), "{:#?}", found.lines());
    let fault = source.replace(
        "audit({ id: args.mailId })",
        "audit({ id: args.letterId.trim() })",
    );
    assert_eq!(counted(&[("a.ts", &fault)]), (1, 0, 1));
}

/// Every branch only says which of the fields must be there.
#[test]
fn one_field_or_another_must_be_there() {
    let any = r#"properties: { harbour: { type: "string" }, port: { type: "string" } }, anyOf: [{ required: ["harbour"] }, { required: ["port"] }]"#;
    let source = format!("{HEAD}{}", PICKS[1]).replace(
        r#"properties: { harbour: { type: "string" } }, required: ["harbour"]"#,
        any,
    );
    assert_eq!(counted(&[("a.ts", &source)]).0, 0);
    let fault = source.replace("args.harbour", "args.quay");
    assert_eq!(counted(&[("a.ts", &fault)]).0, 1);
}

const PYTHON: &str = r#"
import mcp.types as types
from mcp.server import Server
server = Server("harbour")
TOOLS = [
    types.Tool(name="find_ship", description="f", inputSchema={"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]}),
    types.Tool(name="book_berth", description="b", inputSchema={"type": "object", "properties": {"ship_id": {"type": "string"}, "nights": {"type": "integer"}}, "required": ["ship_id", "nights"]}),
]
"#;

const PYTHON_PICKS: [&str; 2] = [
    r#"
@server.list_tools()
async def list_tools():
    return TOOLS

@server.call_tool()
async def call_tool(name: str, arguments: dict):
    if name == "find_ship":
        return await find(arguments["harbour"])
    elif name == "book_berth":
        return await book(arguments["ship_id"], arguments.get("nights", 1))
    raise ValueError(f"Unknown tool: {name}")
"#,
    r#"
async def list_tools(ctx, params):
    return types.ListToolsResult(tools=TOOLS)

async def call_tool(ctx, params):
    if params.name == "find_ship":
        return await find(params.arguments["harbour"])
    if params.name == "book_berth":
        return await book(params.arguments["ship_id"], params.arguments.get("nights", 1))
    raise ValueError(params.name)

app = Server("harbour", on_list_tools=list_tools, on_call_tool=call_tool)
"#,
];

#[test]
fn a_server_in_python_is_compared() {
    for pick in PYTHON_PICKS {
        let source = format!("{PYTHON}{pick}");
        let files = [("server.py", &*source)];
        assert_eq!(counted(&files), (0, 0, 2), "{pick}");
        let fault = with(&files, "[\"harbour\"])", "[\"port\"])");
        assert_eq!(fault, (1, 0, 1), "{pick}");
        // What it hands on to code that is not shown may be read there.
        let open = with(&files, "raise ValueError(", "return await pool.dispatch(");
        assert_eq!(open.0, 0, "{pick}");
    }
}

/// A decorator that only passes the call on changes nothing. One that adds a value may.
#[test]
fn a_decorator_that_passes_on_is_no_question() {
    let around = r#"
import functools
from fastmcp import FastMCP
app = FastMCP("harbour")
def timed(fn):
    @functools.wraps(fn)
    async def wrapper(*args, **kwargs):
        start = now()
        result = await fn(*args, **kwargs)
        log(start)
        return result
    return wrapper
"#;
    let tools = r#"
from openai import OpenAI
TOOLS = [{"type": "function", "function": {"name": "find_ship", "description": "f", "parameters": {"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]}}}]
@timed
async def find_ship(args):
    return await find(args["harbour"])
async def turn(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message
    for call in message.tool_calls:
        if call.function.name == "find_ship":
            await find_ship(json.loads(call.function.arguments))
"#;
    let source = format!("{around}{tools}");
    let files = [("a.py", &*source)];
    assert_eq!(counted(&files), (0, 0, 1));
    assert_eq!(
        with(&files, "args[\"harbour\"]", "args[\"port\"]"),
        (1, 0, 0)
    );
    let changes = source
        .replace("args[\"harbour\"]", "args[\"port\"]")
        .replace("await fn(*args, **kwargs)", "await fn(renamed(args[0]))");
    assert_eq!(counted(&[("a.py", &changes)]), (0, 1, 0));
}

const ACTIONS: &str = r#"
from openai import OpenAI
TOOLS = [{"type": "function", "function": {"name": "projects", "description": "p", "parameters": {"type": "object", "properties": {"action": {"type": "string"}, "title": {"type": "string"}}, "required": ["action"]}}}]
ACTIONS = {
    "list": lambda args: show(),
    "create": lambda args: create(args["title"].strip()),
}
def projects(args):
    run = ACTIONS.get(args.get("action"))
    if run is None:
        return "unknown"
    return run(args)
def turn(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message
    for call in message.tool_calls:
        if call.function.name == "projects":
            projects(json.loads(call.function.arguments))
"#;

/// A field picks the function out of a table.
#[test]
fn one_tool_for_several_actions_is_followed_into_each() {
    let files = [("a.py", ACTIONS)];
    assert_eq!(counted(&files), (0, 0, 1));
    assert_eq!(with(&files, "args[\"title\"]", "args[\"name\"]"), (1, 0, 0));
    // The table may hold more than it shows.
    let hidden = with(&files, "ACTIONS = {", "ACTIONS = {**more(),");
    assert_eq!(hidden, (0, 1, 0));
    // Two things in each place of the table.
    let pairs = ACTIONS
        .replace("lambda args: show()", "(lambda args: show(), True)")
        .replace(
            "lambda args: create(args[\"title\"].strip())",
            "(lambda args: create(args[\"title\"].strip()), False)",
        )
        .replace(
            "run = ACTIONS.get(args.get(\"action\"))",
            "run, quiet = ACTIONS[args[\"action\"]]",
        );
    let files = [("a.py", &*pairs)];
    assert_eq!(counted(&files), (0, 0, 1));
    assert_eq!(with(&files, "args[\"title\"]", "args[\"name\"]"), (1, 0, 0));
}

/// Unknown fields are refused, which reads none of them.
#[test]
fn asking_for_unknown_fields_reads_none() {
    let asks = ACTIONS.replace(
        "    run = ",
        "    if set(args) - {\"action\", \"title\"}:\n        return \"unknown field\"\n    run = ",
    );
    assert_eq!(counted(&[("a.py", &asks)]), (0, 0, 1));
    let reads = ACTIONS.replace(
        "    run = ",
        "    for key in set(args):\n        keep(key, args[key])\n    run = ",
    );
    assert_eq!(counted(&[("a.py", &reads)]).0, 0);
}

/// A table by the name of the tool holds the code of other tools as well.
#[test]
fn a_table_by_a_changed_name_is_not_one_of_actions() {
    let by_name = ACTIONS
        .replace(
            "if call.function.name == \"projects\":\n            projects(",
            "if call.function.name in (\"projects\", \"list\"):\n            ACTIONS[call.function.name.lower()](",
        )
        .replace("def projects(args):", "def unused(args):");
    let found = compared(&[("a.py", &by_name)]);
    let said = format!("{:?} {:?}", found.differences, found.notes);
    assert!(!said.contains("title"), "{said}");
}

/// A class for each tool that hands its name to the class it is made from.
#[test]
fn a_class_that_gives_its_name_to_the_one_above() {
    let source = r#"
from mcp.server import Server
from mcp.types import Tool
FIND = "find_ship"
class Handler:
    def __init__(self, tool_name: str):
        self.name = tool_name
    def run_tool(self, args: dict):
        raise NotImplementedError()
class Find(Handler):
    def __init__(self):
        super().__init__(FIND)
    def get_tool_description(self):
        return Tool(name=self.name, description="f", inputSchema={"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]})
    def run_tool(self, args: dict):
        return find(args["harbour"].strip())
app = Server("harbour")
handlers = {}
def add(handler: Handler):
    handlers[handler.name] = handler
def get(name: str):
    if name not in handlers:
        return None
    return handlers[name]
add(Find())
@app.list_tools()
async def list_tools():
    return [one.get_tool_description() for one in handlers.values()]
@app.call_tool()
async def call_tool(name: str, arguments: dict):
    handler = get(name)
    if not handler:
        raise ValueError(name)
    return handler.run_tool(arguments)
"#;
    let files = [("server.py", source)];
    assert_eq!(counted(&files), (0, 0, 1));
    assert_eq!(
        with(&files, "args[\"harbour\"]", "args[\"port\"]"),
        (1, 0, 0)
    );
    // A name that is made stays out, with a line of its own.
    let made = source.replace("super().__init__(FIND)", "super().__init__(make())");
    let found = compared(&[("server.py", &made)]);
    assert!(found
        .lines()
        .iter()
        .any(|l| l.contains("the name of a tool is made")));
}
