//! A helper that parses the arguments gives them back beside whether that went well.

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

const TS: &str = r#"
import OpenAI from "openai";
const TOOLS = [{ type: "function", function: { name: "save", description: "b", parameters: { type: "object", properties: { id: { type: "string" } }, required: ["id"] } } }];
function save({ READ }) { return client.save(READ.trim()); }
function parse(text: string) {
  try { const value = JSON.parse(text); GOOD } catch { return BAD; }
}
export async function run(call: OpenAI.Chat.Completions.ChatCompletionMessageToolCall) {
  TAKE
  if (call.function.name === "save") return save(args);
}
export const ask = (messages) => new OpenAI().chat.completions.create({ model: "m", messages, tools: TOOLS });
"#;

#[test]
fn an_object_says_whether_it_went_well() {
    let taken = "const got = parse(call.function.arguments); if (!got.ok) return \"bad\"; const args = got.value;";
    let apart =
        "const { ok, value: args } = parse(call.function.arguments); if (!ok) return \"bad\";";
    for (good, bad, take) in [
        (
            "return { ok: true as const, value };",
            "{ ok: false as const }",
            taken,
        ),
        (
            "return { ok: true, value };",
            "{ ok: false, value: null }",
            taken,
        ),
        (
            "return { ok: true, value };",
            "{ ok: false, error: \"bad\" }",
            apart,
        ),
    ] {
        let source = TS
            .replace("GOOD", good)
            .replace("BAD", bad)
            .replace("TAKE", take);
        assert_eq!(
            told("a.ts", &source.replace("READ", "id")),
            (1, 0, 0),
            "{good} {bad}"
        );
        assert_eq!(
            told("a.ts", &source.replace("READ", "name")),
            (0, 1, 0),
            "{good} {bad}"
        );
    }
    // One end gives something that is not shown.
    let source = TS.replace("GOOD", "return { ok: true, value };");
    let source = source
        .replace("BAD", "{ ok: true, value: mend(text) }")
        .replace("TAKE", taken);
    assert_eq!(told("a.ts", &source.replace("READ", "name")), (0, 0, 1));
}

const PY: &str = r#"
import json
from dataclasses import dataclass
from openai import OpenAI
TOOLS = [{"type": "function", "function": {"name": "save", "description": "b", "parameters": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}}}]
@dataclass
class Parsed:
    ok: bool
    value: dict | None = None
def save(args):
    return db.save(args["READ"].strip())
def parse(text):
    try:
        value = json.loads(text)
    except ValueError:
        return BAD
    return GOOD
def turn(messages):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        TAKE
        if t.function.name == "save":
            messages.append({"role": "tool", "content": json.dumps(save(args))})
"#;

#[test]
fn a_pair_a_dict_or_a_small_class_says_it() {
    let got = "got = parse(t.function.arguments)\n        ";
    for (good, bad, take) in [
        (
            "value, None",
            "None, 'bad'",
            "args, error = parse(t.function.arguments)",
        ),
        (
            "(value, None)",
            "({}, 'bad')",
            "args, error = parse(t.function.arguments)",
        ),
        (
            "{'ok': True, 'value': value}",
            "{'ok': False}",
            &format!("{got}args = got['value']"),
        ),
        (
            "Parsed(ok=True, value=value)",
            "Parsed(ok=False)",
            &format!("{got}args = got.value"),
        ),
        (
            "Parsed(True, value)",
            "Parsed(False, None)",
            &format!("{got}args = got.value"),
        ),
    ] {
        let source = PY
            .replace("GOOD", good)
            .replace("BAD", bad)
            .replace("TAKE", take);
        assert_eq!(
            told("a.py", &source.replace("READ", "id")),
            (1, 0, 0),
            "{good} {bad}"
        );
        assert_eq!(
            told("a.py", &source.replace("READ", "name")),
            (0, 1, 0),
            "{good} {bad}"
        );
    }
    let source = PY
        .replace("GOOD", "value, None")
        .replace("BAD", "mend(text), None");
    let source = source.replace("TAKE", "args, error = parse(t.function.arguments)");
    assert_eq!(told("a.py", &source.replace("READ", "name")), (0, 0, 1));
}

#[test]
fn a_helper_asks_for_what_the_description_lists() {
    let take = "const args = JSON.parse(call.function.arguments); LOOP";
    for ask in [
        "for (const key of schema.parameters.required) { if (typeof args[key] !== \"string\") return \"no \" + key; }",
        "const required = schema.parameters?.required ?? []; const missing = required.filter((k: string) => !args[k]); if (missing.length) return \"no\";",
    ] {
        let source = TS.replace("GOOD", "return value;").replace("BAD", "null");
        let source = source.replace("TAKE", take).replace("LOOP", ask);
        assert_eq!(told("a.ts", &source.replace("READ", "id")), (1, 0, 0), "{ask}");
        assert_eq!(told("a.ts", &source.replace("READ", "name")), (0, 1, 0), "{ask}");
    }
    // Any other list may name anything.
    let source = TS
        .replace("GOOD", "return value;")
        .replace("BAD", "null")
        .replace("TAKE", take);
    let source = source.replace("LOOP", "for (const key of rules.wanted) check(args[key]);");
    assert_eq!(told("a.ts", &source.replace("READ", "name")), (0, 0, 1));
    let take = "args = json.loads(t.function.arguments)\n        for key in schema.get('required', []):\n            if not args.get(key) or not args[key]:\n                continue";
    let source = PY
        .replace("GOOD", "value")
        .replace("BAD", "None")
        .replace("TAKE", take);
    assert_eq!(told("a.py", &source.replace("READ", "id")), (1, 0, 0));
    assert_eq!(told("a.py", &source.replace("READ", "name")), (0, 1, 0));
}

#[test]
fn a_field_that_a_helper_may_find_elsewhere_is_not_missing() {
    let source = r#"
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
function resolved(given: Given) {
  if (given.url) { return { berth: given.berth ?? given.fallback, ship: given.ship }; }
  return { berth: given.berth, ship: given.ship };
}
export function register(server: McpServer) {
  server.registerTool("moor", { description: "b", inputSchema: { url: z.string().optional(), berth: z.string().optional(), ship: z.string() } }, async (args) => {
    const { berth, ship } = resolved({ url: args.url, berth: args.berth, ship: args.ship });
    if (!berth) { throw new Error("Give a berth or a url that has it."); }
    return dock.moor(berth, ship);
  });
}
"#;
    assert_eq!(told("a.ts", source), (1, 0, 0));
}
