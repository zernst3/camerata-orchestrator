//! `{ schema: { name, description, inputSchema }, handle }`: a description that is an object of its
//! own beside the code.

use super::compare_ecma::compared;

const TOOLS: &str = r#"
import { z } from "zod";
const TidesInput = z.object({ port: z.string().min(1) });
const tidesSchema = { name: "tides", description: "d", inputSchema: TidesInput };
async function handleTides(context: any, params: z.infer<typeof TidesInput>) { return context.look(READ); }
const daySchema = { name: "day", description: "d", inputSchema: z.object({}) };
async function handleDay(context: any) { return context.day(); }
export const tidesTool = { capability: "core", schema: tidesSchema, handle: handleTides };
export const TOOLS = [tidesTool, { capability: "core", schema: daySchema, handle: handleDay }];
"#;

const HARBOUR: &str = r#"
export class Harbour {
  async run(tool: any, args: unknown) {
    if ("handle" in tool && typeof tool.handle === "function") return await tool.handle(this, args);
    throw new Error("no code");
  }
}
"#;

const SERVER: &str = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { TOOLS } from "./tools";
import { Harbour } from "./harbour";
export function serve(server: McpServer) {
  const harbour = new Harbour();
  TOOLS.forEach((tool) => { REGISTER });
}
"#;

const REGISTERED: [&str; 2] = [
    "server.tool(tool.schema.name, tool.schema.description, tool.schema.inputSchema.shape, async (params) => CALL)",
    "server.registerTool(tool.schema.name, { inputSchema: tool.schema.inputSchema.shape }, async (params) => CALL)",
];

/// How many are reported for certain, are open and agree.
fn counted(read: &str, register: &str, more: &str) -> (usize, usize, usize) {
    let tools = format!("{}\n{more}\n", TOOLS.replace("READ", read));
    let found = compared(&[
        ("src/tools.ts", &tools),
        ("src/harbour.ts", HARBOUR),
        ("src/server.ts", &SERVER.replace("REGISTER", register)),
    ]);
    assert!(found.held.is_empty());
    (
        found.differences.len(),
        found.not_compared.len(),
        found.agree,
    )
}

#[test]
fn both_are_held_against_each_other() {
    for register in REGISTERED {
        for call in ["harbour.run(tool, params)", "tool.handle({}, params)"] {
            let register = register.replace("CALL", call);
            let right = counted("params.port.trim()", &register, "");
            assert_eq!(right, (0, 0, 2), "{register}");
            let wrong = counted("params.harbour.trim()", &register, "");
            assert_eq!(wrong, (1, 0, 1), "{register}");
        }
    }
}

/// Nothing shows that the arguments get to it as the model wrote them.
#[test]
fn without_a_call_that_is_understood_it_stays_open() {
    let register = REGISTERED[0].replace("CALL", "tool.handle({}, reshaped(params))");
    let (certain, open, _) = counted("params.harbour.trim()", &register, "");
    assert_eq!((certain, open > 0), (0, true));
}

/// The code of one of them is not that of the description.
#[test]
fn a_description_in_two_objects_says_nothing_for_certain() {
    let register = REGISTERED[0].replace("CALL", "tool.handle({}, params)");
    let more = "export const other = { schema: tidesSchema, handle: async (_: any, params: any) => look(params.port) };";
    let (certain, open, _) = counted("params.harbour.trim()", &register, more);
    assert_eq!((certain, open > 0), (0, true));
}
