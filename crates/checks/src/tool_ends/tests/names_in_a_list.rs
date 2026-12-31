//! Code that goes through all arguments and takes those that a list or a table names.

use super::compare_ecma::{compared, lines};

const TS: &str = r#"
import { tool } from "ai";
import { z } from "zod";
const COLUMNS: Record<string, string> = { berth: "berth_no", FIELD: "text" };
const NAMES = ["berth", "FIELD"];
const SET = new Set(["berth", "FIELD"]);
export const tools = {
  save: tool({
    description: "b",
    inputSchema: z.object({ id: z.string(), berth: z.string().optional(), shipNote: z.string().optional() }),
    execute: async (args) => {
      const { id, ...fields } = args;
      const out: any = {};
      BODY
      return db.save(id, out);
    },
  }),
};
"#;

const PY: &str = r#"
import json
from openai import OpenAI
COLUMNS = {"berth": "berth_no", "FIELD": "text"}
NAMES = ["berth", "FIELD"]
SET = {"berth", "FIELD"}
TOOLS = [{"type": "function", "function": {"name": "save", "description": "b", "parameters": {"type": "object", "properties": {"id": {"type": "string"}, "berth": {"type": "string"}, "shipNote": {"type": "string"}}, "required": ["id"]}}}]
def save(args):
    out = {}
    BODY
    return db.save(args["id"], out)
def turn(messages):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        if t.function.name == "save":
            messages.append({"role": "tool", "content": json.dumps(save(args))})
"#;

/// Tools that agree, faults, and what nobody can tell, with `field` in the list.
fn told(file: &str, frame: &str, body: &str, field: &str) -> (usize, usize, usize) {
    let source = frame.replace("BODY", body).replace("FIELD", field);
    let found = compared(&[(file, &source)]);
    println!("{:?} {:?}", lines(&found), found.not_compared);
    (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
    )
}

#[test]
fn a_table_names_the_fields_in_typescript() {
    for body in [
        "for (const [k, v] of Object.entries(fields)) { const c = COLUMNS[k]; if (c && v !== undefined) out[c] = v; }",
        "for (const [k, v] of Object.entries(fields)) { if (k in COLUMNS) out[COLUMNS[k]] = v; }",
        "for (const k of Object.keys(fields)) { const c = COLUMNS[k]; if (c) out[c] = fields[k]; }",
        "for (const [k, c] of Object.entries(COLUMNS)) { if (args[k] !== undefined) out[c] = args[k]; }",
        "Object.assign(out, Object.fromEntries(Object.entries(args).filter(([k]) => NAMES.includes(k))));",
        "Object.entries(fields).forEach(([k, v]) => { if (!Object.hasOwn(COLUMNS, k)) return; out[COLUMNS[k]] = v; });",
        "for (const k in args) { if (SET.has(k)) db.put(k, args[k]); }",
    ] {
        assert_eq!(told("a.ts", TS, body, "shipNote"), (1, 0, 0), "{body}");
        assert_eq!(told("a.ts", TS, body, "noteText"), (0, 1, 0), "{body}");
    }
}

#[test]
fn a_table_names_the_fields_in_python() {
    for body in [
        "for k, v in args.items():\n        c = COLUMNS.get(k)\n        if c:\n            out[c] = v",
        "for k, v in args.items():\n        if k in COLUMNS:\n            out[COLUMNS[k]] = v",
        "for k in args:\n        if k not in SET:\n            continue\n        db.put(k, args[k])",
        "out = {k: v for k, v in args.items() if k in NAMES}",
        "out = {COLUMNS[k]: v for k, v in args.items() if v and k in COLUMNS.keys()}",
        "for k, c in COLUMNS.items():\n        if args.get(k) is not None:\n            out[c] = args[k]",
        "out = {c: args[k] for k, c in COLUMNS.items() if k in args}",
    ] {
        assert_eq!(told("a.py", PY, body, "shipNote"), (1, 0, 0), "{body}");
        assert_eq!(told("a.py", PY, body, "noteText"), (0, 1, 0), "{body}");
    }
}

#[test]
fn a_loop_that_does_more_with_the_others_stays_open() {
    for body in [
        "for (const [k, v] of Object.entries(args)) { if (NAMES.includes(k)) out[k] = v; else throw new Error(k); }",
        "for (const [k, v] of Object.entries(args)) { if (v || NAMES.includes(k)) out[k] = v; }",
        "for (const [k, v] of Object.entries(args)) { if (NAMES.includes(k)) out[k] = v; db.log(k); }",
        "const only: any = Object.fromEntries(Object.entries(args).filter(([k]) => NAMES.includes(k))); db.pick(only.harbour.trim());",
        "const names = db.names(); for (const [k, v] of Object.entries(args)) { if (names.includes(k)) out[k] = v; }",
    ] {
        assert_eq!(told("a.ts", TS, body, "noteText"), (0, 0, 1), "{body}");
    }
    for body in [
        "for k, v in args.items():\n        if k not in SET:\n            raise ValueError(k)\n        db.put(k, v)",
        "for k, v in args.items():\n        if v or k in SET:\n            db.put(k, v)",
        "for k, v in args.items():\n        if k in SET:\n            db.put(k, v)\n        db.log(k)",
        "out = {k: v for k, v in args.items() if k in NAMES}\n    db.pick(out[\"harbour\"].strip())",
        "names = db.names()\n    for k, v in args.items():\n        if k in names:\n            db.put(k, v)",
    ] {
        assert_eq!(told("a.py", PY, body, "noteText"), (0, 0, 1), "{body}");
    }
}

/// A list beside the arguments may say which values one field has. Those are no fields.
#[test]
fn a_list_of_values_beside_the_arguments_names_no_field() {
    let source = |body: &str| {
        format!(
            r#"
import Anthropic from "@anthropic-ai/sdk";
const tools = [{{ name: "tides", description: "d", input_schema: {{ type: "object", properties: {{ mode: {{ type: "string" }} }}, required: ["mode"] }} }}];
function pick(args, allowed, key) {{ {body} }}
export async function turn(messages) {{
  const answer = await new Anthropic().messages.create({{ model: "m", max_tokens: 9, messages, tools }});
  for (const block of answer.content) if (block.type === "tool_use" && block.name === "tides") {{ look(pick(block.input, ["low", "high"], "mode")); }}
}}
"#
        )
    };
    let extra = |body: &str| compared(&[("a.ts", &source(body))]).notes.len();
    let value = "const value = args[key];";
    let asked = "if (!allowed.includes(value.toLowerCase())) throw new Error(`one of ${allowed.join(\", \")}`); return value;";
    assert_eq!(extra(&format!("{value} {asked}")), 0);
    assert_eq!(extra(&format!("{value} return value;")), 0);
    // Here they are the names of fields.
    let names = "log(args[key]); return Object.fromEntries(Object.entries(args).filter(([name]) => allowed.includes(name)));";
    assert_eq!(extra(names), 2);
}
