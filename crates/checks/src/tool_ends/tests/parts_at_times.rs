//! Descriptions that have some fields only at times: `**({"code": ..} if codes else {})`.

use super::compare_ecma::{compared, lines};

const PY: &str = r#"
import json
from openai import OpenAI
MORE = {"code": {"type": "string"}, "sort": {"type": "string"}}
def turn(messages, codes, rest):
    tools = [{"type": "function", "function": {"name": "drop_berth", "description": "b", "parameters": {"type": "object", "properties": PROPERTIES, "required": ["berth"]}}}]
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=tools)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        if t.function.name == "drop_berth":
            db.drop(args["berth"], READ)
"#;

const TS: &str = r#"
import OpenAI from "openai";
const more = { code: { type: "string" }, sort: { type: "string" } };
export async function turn(messages: any, codes: any, rest: any) {
  const tools: any = [{ type: "function", function: { name: "drop_berth", description: "b", parameters: { type: "object", properties: PROPERTIES, required: ["berth"] } } }];
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const t of r.choices[0].message.tool_calls) {
    const args = JSON.parse(t.function.arguments);
    if (t.function.name === "drop_berth") db.drop(args.berth, READ);
  }
}
"#;

const ZOD: &str = r#"
import { tool } from "ai";
import { z } from "zod";
const more = { code: z.string(), sort: z.string() };
export const tools = (codes: any, rest: any) => ({
  dropBerth: tool({
    description: "b",
    inputSchema: z.object(PROPERTIES),
    execute: async (args: any) => db.drop(args.berth, READ),
  }),
});
"#;

/// Tools that agree, faults, and what nobody can tell.
fn told(file: &str, frame: &str, properties: &str, read: &str) -> (usize, usize, usize) {
    let source = frame
        .replace("PROPERTIES", properties)
        .replace("READ", read);
    let found = compared(&[(file, &source)]);
    println!("{:?} {:?}", lines(&found), found.not_compared);
    (
        found.agree,
        found.differences.len(),
        found.not_compared.len(),
    )
}

#[test]
fn a_field_at_times_is_described_in_python() {
    let berth = "\"berth\": {\"type\": \"string\"}";
    for properties in [
        format!("{{{berth}, **(MORE if codes else {{}})}}"),
        format!("{{{berth}, **({{\"code\": {{\"type\": \"string\"}}}} if codes else {{}})}}"),
        format!("{{{berth}, **(MORE if codes else {{}})}} if rest else {{{berth}}}"),
    ] {
        for read in ["args[\"code\"].strip()", "args.get(\"code\")"] {
            assert_eq!(
                told("a.py", PY, &properties, read),
                (1, 0, 0),
                "{properties}"
            );
        }
        assert_eq!(
            told("a.py", PY, &properties, "args[\"harbour\"]"),
            (0, 1, 0),
            "{properties}"
        );
    }
    for properties in [
        format!("{{{berth}, **(rest if codes else {{}})}}"),
        format!("{{{berth}, **rest}}"),
        format!("{{{berth}, codes: 1, **(MORE if codes else {{}})}}"),
        format!("rest if codes else {{{berth}}}"),
    ] {
        assert_eq!(
            told("a.py", PY, &properties, "args[\"harbour\"]"),
            (0, 0, 1),
            "{properties}"
        );
    }
}

#[test]
fn a_field_at_times_is_described_in_typescript() {
    let json = "berth: { type: \"string\" }";
    let zod = "berth: z.string()";
    for (frame, berth) in [(TS, json), (ZOD, zod)] {
        for properties in [
            format!("{{ {berth}, ...(codes ? more : {{}}) }}"),
            format!("{{ {berth}, ...(codes && more) }}"),
        ] {
            for read in ["args.code.trim()", "args.code"] {
                assert_eq!(
                    told("a.ts", frame, &properties, read),
                    (1, 0, 0),
                    "{properties}"
                );
            }
            assert_eq!(
                told("a.ts", frame, &properties, "args.harbour.trim()"),
                (0, 1, 0),
                "{properties}"
            );
        }
        for properties in [
            format!("{{ {berth}, ...(codes ? rest : {{}}) }}"),
            format!("{{ {berth}, ...rest }}"),
            format!("{{ {berth}, [codes]: 1, ...(codes ? more : {{}}) }}"),
        ] {
            assert_eq!(
                told("a.ts", frame, &properties, "args.harbour.trim()"),
                (0, 0, 1),
                "{properties}"
            );
        }
    }
}
