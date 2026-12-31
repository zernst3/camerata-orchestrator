//! Several tools with one wrapper around the code of each: what that code does with a field counts
//! as if it stood alone.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn script(field: &str, code: &str) -> Compared {
    let source = format!(
        r#"
import {{ McpServer }} from "@modelcontextprotocol/sdk/server/mcp.js";
import {{ z }} from "zod";
function put(path: string, note: string) {{ store.put(path, note); }}
function drop(path: string) {{ store.drop(path); }}
function inHarbour(run) {{ return (args) => {{ if (isClosed()) return null; return run(1, args); }}; }}
export function setup(server: McpServer) {{
  server.registerTool("put", {{ description: "p", inputSchema: {{ path: z.string(), note: {field} }} }}, inHarbour((harbour, args) => {code}));
  server.registerTool("drop", {{ description: "d", inputSchema: {{ path: z.string() }} }}, inHarbour((harbour, args) => drop(args.path)));
}}
"#
    );
    compared(&[("src/tools.ts", &source)])
}

#[test]
fn what_a_wrapped_function_does_with_a_field_counts() {
    let may = "z.string().optional()";
    for code in [
        "put(args.path, args.note)",
        "store.put(args.path, args.note.trim())",
    ] {
        let found = lines(&script(may, code));
        assert!(
            found.len() == 1 && found[0].contains("put may lack note"),
            "{code}: {found:?}"
        );
        let correct = script("z.string()", code);
        assert_eq!((correct.agree, correct.lines()), (2, vec![]), "{code}");
    }
    for code in [
        "put(args.path, args.note ?? \"\")",
        "args.note ? put(args.path, args.note) : drop(args.path)",
    ] {
        let found = script(may, code);
        assert_eq!((found.agree, found.lines()), (2, vec![]), "{code}");
    }
}

fn python(needed: &str, code: &str) -> Compared {
    let source = format!(
        r#"
from openai import OpenAI
import json
def in_harbour(work):
    def run(args):
        if is_closed():
            return None
        return work(args)
    return run
def put(args):
    {code}
def drop(args):
    store.drop(args["path"].strip())
TOOLS = [
    {{"type": "function", "function": {{"name": "put", "description": "p", "parameters": {{"type": "object", "properties": {{"path": {{"type": "string"}}, "note": {{"type": "string"}}}}, "required": [{needed}]}}}}, "handler": in_harbour(put)}},
    {{"type": "function", "function": {{"name": "drop", "description": "d", "parameters": {{"type": "object", "properties": {{"path": {{"type": "string"}}}}, "required": ["path"]}}}}, "handler": in_harbour(drop)}},
]
def turn(messages):
    message = OpenAI().chat.completions.create(model="m", messages=messages, tools=[one["function"] for one in TOOLS]).choices[0].message
    for call in message.tool_calls:
        tool = next(one for one in TOOLS if one["function"]["name"] == call.function.name)
        tool["handler"](json.loads(call.function.arguments))
"#
    );
    compared(&[("app/tools.py", &source)])
}

#[test]
fn the_same_in_python() {
    let code = "store.put(args[\"path\"].strip(), args[\"note\"].strip())";
    let found = lines(&python("\"path\"", code));
    assert!(
        found.len() == 1 && found[0].contains("put may lack note"),
        "{found:?}"
    );
    let correct = python("\"path\", \"note\"", code);
    assert_eq!((correct.agree, correct.lines()), (2, vec![]));
    let asks = "store.put(args[\"path\"].strip(), args.get(\"note\", \"\").strip())";
    let correct = python("\"path\"", asks);
    assert_eq!((correct.agree, correct.lines()), (2, vec![]));
}
