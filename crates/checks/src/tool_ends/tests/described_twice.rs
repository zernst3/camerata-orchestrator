//! A tool that is registered with its code, and described once more for the model that calls it.

use super::compare_ecma::compared;

const SERVER: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
export const server = new McpServer({ name: "harbour", version: "1.0.0" });
server.registerTool("find_ship", { description: "f", inputSchema: { port: z.string() } }, async ({ port }) => find(port.trim()));
"#;

const CHAT: &str = r#"
import Anthropic from "@anthropic-ai/sdk";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
const mcp = new Client({ name: "chat", version: "1.0.0" });
const tools = [
  { name: "find_ship", description: "f", input_schema: { type: "object", properties: { port: { type: "string" } }, required: ["port"] } },
];
export async function answer(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", messages, tools });
  for (const block of reply.content) {
    if (block.type === "tool_use") await mcp.callTool({ name: block.name, arguments: block.input });
  }
}
"#;

fn counted(server: &str, chat: &str, ends_in: &str) -> (usize, usize, usize) {
    let paths = [format!("server.{ends_in}"), format!("chat.{ends_in}")];
    let found = compared(&[(&paths[0], server), (&paths[1], chat)]);
    let open = found.held.len() + found.not_compared.len();
    (found.differences.len(), open, found.agree)
}

const IN_CHAT: &str = r#"properties: { port: { type: "string" } }, required: ["port"]"#;
const OTHER: &str = r#"properties: { harbour: { type: "string" } }, required: ["harbour"]"#;

#[test]
fn each_description_is_held_against_the_code() {
    assert_eq!(counted(SERVER, CHAT, "ts"), (0, 0, 2));
    // The one the model gets is wrong.
    assert_eq!(
        counted(SERVER, &CHAT.replace(IN_CHAT, OTHER), "ts"),
        (1, 0, 1)
    );
    // The one it was registered with is, and so both are.
    let server = SERVER.replace(
        "({ port }) => find(port.trim())",
        "({ quay }) => find(quay.trim())",
    );
    assert_eq!(counted(&server, CHAT, "ts"), (2, 0, 0));
}

#[test]
fn a_call_that_is_changed_on_its_way_stays_open() {
    let chat = CHAT
        .replace(IN_CHAT, OTHER)
        .replace("arguments: block.input", "arguments: renamed(block.input)");
    assert_eq!(counted(SERVER, &chat, "ts"), (0, 1, 1));
    // So does one whose server is not here.
    assert_eq!(counted("export const a = 1;", CHAT, "ts"), (0, 1, 0));
}

#[test]
fn the_same_in_python() {
    let server = r#"
from mcp.server.fastmcp import FastMCP
mcp = FastMCP("harbour")
@mcp.tool()
async def find_ship(port: str) -> str:
    return await find(port.strip())
"#;
    let chat = r#"
import anthropic
from mcp import ClientSession
TOOLS = [{"name": "find_ship", "description": "f", "input_schema": {"type": "object", "properties": {"port": {"type": "string"}}, "required": ["port"]}}]
async def answer(session: ClientSession, messages):
    reply = anthropic.Anthropic().messages.create(model="m", messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use":
            await session.call_tool(block.name, block.input)
"#;
    assert_eq!(counted(server, chat, "py"), (0, 0, 2));
    let fault = chat.replace(
        r#"{"port": {"type": "string"}}, "required": ["port"]"#,
        r#"{"harbour": {"type": "string"}}, "required": ["harbour"]"#,
    );
    assert_eq!(counted(server, &fault, "py"), (1, 0, 1));
    let changed = fault.replace("block.input)", "renamed(block.input))");
    assert_eq!(counted(server, &changed, "py"), (0, 1, 1));
}

/// `registry[call.function.name].execute(args)` with tools made by a library.
#[test]
fn a_table_of_made_tools_runs_what_they_hold() {
    let tools = r#"
import { tool } from "ai";
import { z } from "zod";
export const registry = {
  find_ship: tool({ description: "f", inputSchema: z.object({ port: z.string() }), execute: async ({ port }) => find(port.trim()) }),
};
"#;
    let chat = r#"
import OpenAI from "openai";
import { registry } from "./server";
const tools = [
  { type: "function", function: { name: "find_ship", description: "f", parameters: { type: "object", properties: { port: { type: "string" } }, required: ["port"] } } },
];
export async function answer(messages) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const call of reply.choices[0].message.tool_calls ?? []) {
    await registry[call.function.name].execute(JSON.parse(call.function.arguments), {});
  }
}
"#;
    assert_eq!(counted(tools, chat, "ts"), (0, 0, 2));
    assert_eq!(
        counted(tools, &chat.replace(IN_CHAT, OTHER), "ts"),
        (1, 0, 1)
    );
}
