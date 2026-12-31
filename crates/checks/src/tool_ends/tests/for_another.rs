//! A helper that several tools share: what one of them gives it is not what another gives.

use super::compare_ecma::{compared, lines};

const APP: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
import { db } from "./db";
const Row = z.object({ id: z.string(), made: z.string(), note: z.string() });
const safe = (row) => Row.safeParse(row);
async function change({ id, body }) {
  const now = await db.row.find({ where: { id } });
  const result = safe({ ...now, ...body });
  if (!result.success) throw new Error("no");
  return db.row.update({ where: { id }, data: { ...body } });
}
async function show({ id }) {
  const row = await db.row.find({ where: { id } });
  const parsed = safe(row);
  if (!parsed.success) throw new Error("no");
  return parsed.data;
}
async function add({ id, NOTE }) {
  const row = safe({ id, note: NOTE, made: now() });
  return db.row.add(row.data.id.trim(), row.data.note.trim());
}
export function setup(server: McpServer) {
  server.registerTool("change", { description: "w", inputSchema: { id: z.string(), note: z.string().optional() } }, async (args) => { const { id, ...body } = args; return change({ id: args.id, body }); });
  server.registerTool("show", { description: "w", inputSchema: { id: z.string() } }, async (args) => show({ id: args.id }));
  server.registerTool("drop", { description: "w", inputSchema: { id: z.string() } }, async (args) => change({ id: args.id, body: { closed: true } }));
  server.registerTool("add", { description: "w", inputSchema: { id: z.string(), note: z.string() } }, async (args) => add({ id: args.id, NOTE: args.NOTE }));
}
"#;

#[test]
fn a_tool_answers_only_for_what_it_gives_itself() {
    let found = compared(&[("src/tools.ts", &APP.replace("NOTE", "note"))]);
    assert_eq!(lines(&found), Vec::<String>::new());
    assert_eq!((found.agree, found.not_compared.len()), (3, 1));
    assert_eq!(found.not_compared[0].tool, "change");
}

#[test]
fn and_a_field_it_gives_still_counts() {
    let found = lines(&compared(&[("src/tools.ts", &APP.replace("NOTE", "text"))]));
    assert!(
        found.len() == 1 && found[0].contains("add") && found[0].contains("text"),
        "{found:?}"
    );
}

const PYTHON: &str = r#"
from anthropic import Anthropic
from pydantic import BaseModel
from db import rows
class Row(BaseModel):
    id: str
    made: str
    note: str
def safe(row):
    return Row.model_validate(row)
def change(id, body):
    now = rows.find(id)
    row = safe({**now, **body})
    return rows.update(id, row.note)
def show_one(id):
    row = safe(rows.find(id))
    return row.note
TOOLS = [
  {"name": "change", "description": "w", "input_schema": {"type": "object", "properties": {"id": {"type": "string"}, "note": {"type": "string"}}, "required": ["id"]}},
  {"name": "show", "description": "w", "input_schema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}},
  {"name": "drop", "description": "w", "input_schema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}},
]
def run(name, args):
    if name == "change":
        return change(args["id"], args)
    if name == "show":
        return show_one(args["id"])
    if name == "drop":
        return change(args["id"], {"closed": True})
    raise ValueError(name)
def turn(messages):
    reply = Anthropic().messages.create(model="m", messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use":
            run(block.name, block.input)
"#;

#[test]
fn the_same_in_python() {
    for check in ["Row.model_validate(row)", "Row(**row)"] {
        let source = PYTHON.replace("Row.model_validate(row)", check);
        let found = compared(&[("app/tools.py", &source)]);
        assert_eq!(lines(&found), Vec::<String>::new(), "{check}");
        let open: Vec<_> = found
            .not_compared
            .iter()
            .map(|one| one.tool.as_str())
            .collect();
        assert_eq!((found.agree, open), (2, vec!["change"]), "{check}");
    }
}
