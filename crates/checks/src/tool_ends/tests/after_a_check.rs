//! A check that lets a field be missing and puts nothing there says nothing about the code after
//! it: `const args = schema.parse(input); args.days.toFixed()`.

use super::compare_ecma::{compared, lines};

/// Certain lines, and how many tools agree and stay open.
fn told(file: &str, source: &str) -> (Vec<String>, usize, usize) {
    let found = compared(&[(file, source)]);
    (lines(&found), found.agree, found.not_compared.len())
}

fn ts(checked: &str, body: &str) -> (Vec<String>, usize, usize) {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
const schema = z.object({{ port: z.string(), days: {checked} }});
export const tides = tool({{ description: "t", inputSchema: z.object({{ port: z.string(), days: z.number().optional() }}), execute: async (input) => {{ {body} }} }});
"#
    );
    told("a.ts", &source)
}

fn py(checked: &str, used: &str) -> (Vec<String>, usize, usize) {
    let source = format!(
        r#"
import json
from typing import Optional
from openai import OpenAI
from pydantic import BaseModel
class Tides(BaseModel):
    port: str
    days: {checked}
TOOLS = [{{"type": "function", "function": {{"name": "tides", "description": "d", "parameters": {{"type": "object", "properties": {{"port": {{"type": "string"}}, "days": {{"type": "string"}}}}, "required": ["port"]}}}}}}]
def turn(messages):
    for call in client.chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message.tool_calls:
        run(call)
def run(call):
    if call.function.name == "tides":
        args = Tides(**json.loads(call.function.arguments))
        return go(args.port.strip(), {used})
"#
    );
    told("a.py", &source)
}

const PARSE: &str = "const args = schema.parse(input); return go(args.port, USED);";
const SAFE: &str = "const args = schema.safeParse(input); if (!args.success) { return 1; } return go(args.data.port, USED);";

#[test]
fn a_field_that_may_still_be_missing_is_used() {
    for (way, args) in [(PARSE, "args"), (SAFE, "args.data")] {
        let used = |used: &str| ts("z.number().optional()", &way.replace("USED", used));
        let found = used(&format!("{args}.days.toFixed()"));
        assert_eq!((found.0.len(), found.1, found.2), (1, 0, 0), "{found:?}");
        assert!(found.0[0].contains("days"), "{found:?}");
        // The code copes with it, once or everywhere.
        for copes in [
            "{}.days ?? 1",
            "{}.days?.toFixed()",
            "{0}.days ? {0}.days.toFixed() : 1",
        ] {
            let found = used(&copes.replace("{}", args).replace("{0}", args));
            assert_eq!(found, (vec![], 1, 0), "{copes}");
        }
    }
    let found = py("Optional[str] = None", "args.days.strip()");
    assert_eq!((found.0.len(), found.1, found.2), (1, 0, 0), "{found:?}");
    for copes in [
        "args.days or \"1\"",
        "args.days.strip() if args.days else \"\"",
        "args.days",
    ] {
        assert_eq!(py("Optional[str] = None", copes), (vec![], 1, 0), "{copes}");
    }
}

#[test]
fn a_check_that_fills_the_field_settles_it() {
    let body = PARSE.replace("USED", "args.days.toFixed()");
    for fills in [
        "z.number().default(1)",
        "z.number().optional().default(1)",
        "z.number().optional().transform((days) => days ?? 1)",
        "z.number().catch(1)",
    ] {
        assert_eq!(ts(fills, &body), (vec![], 1, 0), "{fills}");
    }
    assert_eq!(py("str = \"1\"", "args.days.strip()"), (vec![], 1, 0));
}
