//! Checks that only look, values that are changed before they are checked, and an app's own form of
//! a call that changes on the way.

use super::compare_ecma::compared;

/// What is certain, what a person decides, and what nobody can tell.
fn told(file: &str, source: &str) -> (usize, usize, usize) {
    let found = compared(&[(file, source)]);
    (
        found.differences.len() - found.held.len(),
        found.held.len(),
        found.not_compared.len(),
    )
}

const CALL: &str = r#"import OpenAI from "openai";
const tools: any[] = [
  { type: "function", function: { name: "add", description: "b", parameters: { type: "object", properties: { title: { type: "string" } }, required: ["title"] } } },
  { type: "function", function: { name: "drop", description: "b", parameters: { type: "object", properties: { ident: { type: "string" } }, required: ["ident"] } } },
];
interface ToolCall { id: string; name: string; params: any }
function prepare(call: ToolCall) {
  PREPARE
}
async function run(call: ToolCall) {
  switch (call.name) {
    case "add": return add(call.params.title, call.params.label.trim());
    case "drop": return drop(call.params.ident);
    default: throw new Error("unknown");
  }
}
export async function turn(messages: any[]) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools, messages });
  for (const block of reply.choices[0].message.tool_calls) {
    const call: ToolCall = { id: block.id, name: block.function.name, params: JSON.parse(block.function.arguments) };
    prepare(call);
    messages.push(await run(call));
  }
}
"#;

#[test]
fn a_call_that_gets_a_field_on_the_way() {
    for prepare in [
        "if (call.name === \"add\") call.params.label = labelOf(call.id);",
        "if (call.name === \"add\") call.params = { ...call.params, label: labelOf(call.id) };",
        "call.params.label = labelOf(call.id);",
        "const { params } = call; params.label = labelOf(call.id);",
        "Object.assign(call.params, { label: labelOf(call.id) });",
    ] {
        let source = CALL.replace("PREPARE", prepare);
        assert_eq!(told("a.ts", &source), (0, 0, 1), "{prepare}");
    }
    // Another field, and another object, say nothing about this one.
    for prepare in [
        "log(call.params.label);",
        "call.params.other = labelOf(call.id);",
        "const page = pageOf(call); page.params.label = labelOf(call.id);",
    ] {
        let source = CALL.replace("PREPARE", prepare);
        assert_eq!(told("a.ts", &source).0, 1, "{prepare}");
    }
}

const WATCH: &str = r#"import OpenAI from "openai";
import { z } from "zod";
const tools: any[] = [
  { type: "function", function: { name: "add", description: "b", parameters: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } } },
];
const shape = z.object({ text: z.string(), tag: z.string() });
function audit(input: unknown): void {
  try { shape.parse(input); } catch (error) { CAUGHT }
}
async function run(name: string, input: any) {
  if (name === "add") { audit(input); return save(input.text); }
  throw new Error("unknown");
}
export async function turn(messages: any[]) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools, messages });
  for (const block of reply.choices[0].message.tool_calls) messages.push(await run(block.function.name, JSON.parse(block.function.arguments)));
}
"#;

const PY_WATCH: &str = r#"import json, logging
from openai import OpenAI
from pydantic import BaseModel, ValidationError
class Shape(BaseModel):
    text: str
    tag: str
TOOLS = [
    {"type": "function", "function": {"name": "add", "description": "b", "parameters": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}},
]
def audit(args):
    try:
        Shape(**args)
    except ValidationError as error:
        CAUGHT
def run(name, args):
    if name == "add":
        audit(args)
        return save(args["text"])
    raise ValueError(name)
def turn(messages):
    reply = OpenAI().chat.completions.create(model="m", tools=TOOLS, messages=messages)
    for call in reply.choices[0].message.tool_calls:
        messages.append(run(call.function.name, json.loads(call.function.arguments)))
"#;

#[test]
fn a_schema_that_only_looks_refuses_nothing() {
    for caught in ["console.warn(error);", "report(error); return;", ""] {
        let source = WATCH.replace("CAUGHT", caught);
        assert_eq!(told("a.ts", &source), (0, 0, 1), "{caught}");
    }
    let source = WATCH.replace("CAUGHT", "throw new Error(\"odd input\");");
    assert_eq!(told("a.ts", &source), (1, 0, 0));
    for caught in [
        "logging.warning(\"odd input %s\", error)",
        "report(error)\n        return",
        "pass",
    ] {
        let source = PY_WATCH.replace("CAUGHT", caught);
        assert_eq!(told("a.py", &source).0, 0, "{caught}");
    }
    let source = PY_WATCH.replace("CAUGHT", "raise ValueError(\"odd input\")");
    assert_eq!(told("a.py", &source).0, 1);
}

const BEFORE: &str = r#"import json
from typing import Annotated
from openai import OpenAI
IMPORT
def to_text(value):
    return ", ".join(value)
class Add(BaseModel):
    text: KIND
TOOLS = [
    {"type": "function", "function": {"name": "add", "description": "b", "parameters": {"type": "object", "properties": {"text": {"type": "array", "items": {"type": "string"}}}, "required": ["text"]}}},
]
def run(name, args):
    if name == "add":
        given = Add(**args)
        return save(given.text)
    raise ValueError(name)
def turn(messages):
    reply = OpenAI().chat.completions.create(model="m", tools=TOOLS, messages=messages)
    for call in reply.choices[0].message.tool_calls:
        messages.append(run(call.function.name, json.loads(call.function.arguments)))
"#;

#[test]
fn a_value_that_is_changed_before_it_is_checked() {
    let of = |import: &str, kind: &str| {
        let source = BEFORE.replace("IMPORT", import).replace("KIND", kind);
        told("a.py", &source).0
    };
    for (import, kind) in [
        ("from pydantic import BaseModel, BeforeValidator", "Annotated[str, BeforeValidator(to_text)]"),
        ("from pydantic import BaseModel, BeforeValidator as Before", "Annotated[str, Before(to_text)]"),
        ("import pydantic as p\nfrom pydantic import BaseModel", "Annotated[str, p.BeforeValidator(to_text)]"),
        ("from pydantic import BaseModel, BeforeValidator as Before\nText = Annotated[str, Before(str)]", "Text"),
    ] {
        assert_eq!(of(import, kind), 0, "{import} {kind}");
    }
    let after = "from pydantic import BaseModel, Field as Before";
    assert_eq!(of(after, "Annotated[str, Before()]"), 1);
    assert_eq!(of(after, "str"), 1);
}
