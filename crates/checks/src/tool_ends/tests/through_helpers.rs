//! Both ends behind a helper of the app: a function that makes the field, one that wraps the code,
//! a decorator that writes down what it sees, and handlers that are added to a server.

use super::compare_ecma::{compared, lines};

/// Tools that agree, faults for certain, and what nobody can tell.
fn told(file: &str, source: &str) -> (usize, usize, usize) {
    let found = compared(&[(file, source)]);
    println!("{:?} {:?}", lines(&found), found.not_compared);
    (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
    )
}

/// A tool of the Agent SDK, with `args.READ` in its code and NOTES after it.
const ORDERED: &str = r#"
import { tool } from "@anthropic-ai/claude-agent-sdk";
import { z } from "zod";
const shape = { berth: z.string() };
export const moor = (dock: Dock) =>
  tool("moor", "Moors a ship", shape, async (args) => dock.moor(args.READ.trim())NOTES);
"#;

#[test]
fn notes_after_the_code_hide_nothing() {
    for notes in [
        "",
        ", { annotations: { readOnlyHint: true } }",
        ", { alwaysLoad: true }",
        ", notes",
    ] {
        let source = ORDERED.replace("NOTES", notes);
        assert_eq!(told("a.ts", &source.replace("READ", "berth")), (1, 0, 0));
        assert_eq!(told("a.ts", &source.replace("READ", "place")), (0, 1, 0));
    }
}

/// `save` with a field that a function of the app makes.
const MADE: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
function text() { return z.preprocess((v) => String(v), z.string().min(1)); }
const count = () => z.preprocess(empty, z.coerce.number().optional()).catch(undefined);
export function register(server: McpServer) {
  server.registerTool("save", { description: "b", inputSchema: { FIELDS } }, async (args) => {
    return db.save(args.READ);
  });
}
"#;

#[test]
fn a_function_of_the_app_makes_a_field() {
    let source = MADE.replace(
        "FIELDS",
        r#"id: text(), many: count().describe("How many")"#,
    );
    let trimmed = |field: &str| source.replace("READ", &format!("{field}.trim()"));
    assert_eq!(told("a.ts", &trimmed("id")), (1, 0, 0));
    assert_eq!(told("a.ts", &trimmed("name")), (0, 1, 0));
    // The model may leave out what `count()` makes.
    let source = MADE.replace("FIELDS", "id: text(), many: count()");
    assert_eq!(told("a.ts", &source.replace("READ", "id, args.many")).1, 0);
    // A function that is not shown makes anything.
    let source = MADE.replace("FIELDS", "id: made(), many: other()");
    assert_eq!(told("a.ts", &source.replace("READ", "name.trim()")).1, 0);
}

/// The code of `save` inside two helpers.
const WRAPPED: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
function counted(name: string, hooks: Hooks, handler: Handler) {
  return async (args, extra) => {
    const started = performance.now();
    try { return await handler(args, extra); } finally { hooks.called(name, performance.now() - started); }
  };
}
function inFolder(kind: string, op: Op) {
  return (args) => OP;
}
export function register(server: McpServer, hooks: Hooks) {
  server.registerTool("save", { description: "b", inputSchema: { id: z.string() } },
    counted("save", hooks, inFolder("file", (args) => files.save(args.READ.trim()))) as never);
}
"#;

#[test]
fn the_code_stands_in_a_helper_in_a_helper() {
    let plain = WRAPPED.replace("OP", "op(args)");
    assert_eq!(told("a.ts", &plain.replace("READ", "id")), (1, 0, 0));
    assert_eq!(told("a.ts", &plain.replace("READ", "name")), (0, 1, 0));
    // The inner one gives its function something else.
    let other = WRAPPED.replace("OP", "op(normal(args))");
    assert_eq!(told("a.ts", &other.replace("READ", "name")).1, 0);
}

/// The object of tools holds what a maker gives back.
const MAKERS: &str = r#"
import OpenAI from "openai";
const TOOLS = [{ type: "function", function: { name: "save", description: "b", parameters: { type: "object", properties: { id: { type: "string" } }, required: ["id"] } } }];
function makeSave(client: Client) {
  return async function save({ READ, note = "none" }: { READ: string; note?: string }) { return client.save(READ.trim(), note); };
}
function all(client: Client) { const save = makeSave(client); return { save }; }
export function executor(client: Client) {
  const tools = all(client);
  return async (call: OpenAI.Chat.Completions.ChatCompletionMessageToolCall) => {
    const args = JSON.parse(call.function.arguments);
    switch (call.function.name) { case "save": return tools.save(args); default: return "unknown"; }
  };
}
export const ask = (messages) => new OpenAI().chat.completions.create({ model: "m", messages, tools: TOOLS });
"#;

#[test]
fn a_maker_gives_back_the_function() {
    let ends = |field: &str| told("a.ts", &MAKERS.replace("READ", field));
    assert_eq!(ends("id"), (1, 0, 0));
    assert_eq!(ends("name"), (0, 1, 0));
}

/// A tool whose decorator is `seen`, with BEFORE in the wrapper.
const DECORATED: &str = r#"
import asyncio, functools, inspect, json, logging
from mcp.server.fastmcp import FastMCP
mcp = FastMCP("x")
def note(args, kwargs):
    who = kwargs.get("who") or (args[0] if args else None)
    logging.info(json.dumps(picked(kwargs)))
def picked(kwargs):
    out = {}
    for key in ["berth", "ship"]:
        if key in kwargs and kwargs[key] is not None:
            out[key] = kwargs[key]
    return out
def spoil(kwargs):
    kwargs["berth"] = "x"
def seen(name: str, params=None):
    def decorator(func):
        @functools.wraps(func)
        def plain(*args, **kwargs):
            BEFORE
            return func(*args, **kwargs)
        @functools.wraps(func)
        async def waiting(*args, **kwargs):
            BEFORE
            try:
                return await func(*args, **kwargs)
            finally:
                note(args, kwargs)
        BACK
    return decorator
@mcp.tool()
@seen("moor", params=picked)
def moor(berth: str, ship: str) -> str:
    """Moors a ship.

    Args:
        berth: Where
        SAID: Which
    """
    return dock.moor(berth, ship)
"#;

#[test]
fn a_decorator_that_only_looks_hides_nothing() {
    for before in [
        "note(args, kwargs)",
        "start = kwargs.get('who')",
        "log.info(params(kwargs) if params else {})",
        "return asyncio.run(asyncio.to_thread(func, *args, **kwargs))",
    ] {
        for back in [
            "if inspect.iscoroutinefunction(func):\n            return waiting\n        return plain",
            "return waiting if inspect.iscoroutinefunction(func) else plain",
            "return func",
        ] {
            let source = DECORATED.replace("BEFORE", before).replace("BACK", back);
            let source = source.replace("SAID", "ship");
            assert_eq!(told("a.py", &source).2, 0, "{before} {back}");
        }
    }
    for before in [
        "spoil(kwargs)",
        "kwargs['user'] = user()",
        "kwargs.pop('ship', None)",
        "kwargs = clean(kwargs)",
        "somebody.mend(kwargs)",
        "found = name(kwargs)",
        "return func(1, *args, **kwargs)",
        "need = kwargs['who']",
    ] {
        let source = DECORATED.replace("BEFORE", before);
        let source = source.replace("BACK", "return plain");
        assert_eq!(
            told("a.py", &source.replace("SAID", "ship")),
            (0, 0, 1),
            "{before}"
        );
    }
}

/// A server whose handlers are added after it is made.
const ADDED: &str = r#"
import mcp.types as types
from mcp.server import Server
SPEC = {"name": "tell", "description": "b", "input_schema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}
server = Server("x")
async def listed(context, params):
    return types.ListToolsResult(tools=[
        types.Tool(name="moor", description="d", input_schema={"type": "object", "properties": {"berth": {"type": "string"}}, "required": ["berth"]}),
        types.Tool(**SPEC),
    ])
async def called(context, params):
    given = params.arguments or {}
    if params.name == "moor":
        return dock.moor(given["READ"])
    if params.name == "tell":
        return dock.tell(given["text"])
    return None
server.add_request_handler("tools/list", types.PaginatedRequestParams, listed)
server.add_request_handler("tools/call", types.CallToolRequestParams, called)
"#;

#[test]
fn handlers_are_added_to_a_server() {
    let ends = |field: &str| told("a.py", &ADDED.replace("READ", field));
    assert_eq!(ends("berth"), (2, 0, 0));
    assert_eq!(ends("place"), (1, 1, 0));
    // Another server's handler of the same name for another message is none.
    let other = ADDED
        .replace("tools/call", "prompts/get")
        .replace("READ", "place");
    assert_eq!(told("a.py", &other).1, 0);
}

/// `edit` runs `read` of another tool, and gives it none of that tool's own fields.
const SHARED_TS: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
function read(path: string, offset?: number, limit?: number) {
  const first = Math.max(1, offset ?? 1);
  return disk.lines(path, first, limit ?? 3);
}
function edit(path: string, old: string) { const now = read(path, 1, 1); return now && disk.swap(path, old.trim()); }
function within(op: Op) { return (args) => { const root = folder(); return disk.lock(() => op(root, args)); }; }
export function register(server: McpServer) {
  server.registerTool("read", { description: "b", inputSchema: { path: z.string(), offset: z.number().optional(), limit: z.number().optional() } },
    within((root, args) => read(args.path, args.offset, args.limit)));
  server.registerTool("edit", { description: "b", inputSchema: { path: z.string(), old: z.string() } },
    within((root, args) => edit(args.path, args.READ)));
}
"#;

const SHARED_PY: &str = r#"
from mcp.server.fastmcp import FastMCP
mcp = FastMCP("x")
def lines(path, offset=None, limit=None):
    first = max(1, offset or 1)
    return disk.lines(path, first, limit or 3)
@mcp.tool()
def read(path: str, offset: int | None = None, limit: int | None = None) -> str:
    """Reads."""
    return lines(path, offset, limit)
@mcp.tool()
def edit(path: str, old: str) -> str:
    """Edits."""
    now = lines(path, 1, 1)
    return disk.swap(path, old.strip()) if now else ""
"#;

#[test]
fn one_tool_runs_the_code_of_another() {
    assert_eq!(told("a.ts", &SHARED_TS.replace("READ", "old")), (2, 0, 0));
    assert_eq!(told("a.ts", &SHARED_TS.replace("READ", "text")), (1, 1, 0));
    assert_eq!(told("a.py", SHARED_PY), (2, 0, 0));
}
