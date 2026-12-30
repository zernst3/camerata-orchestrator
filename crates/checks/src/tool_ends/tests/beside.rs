//! Code that stands between the model and the code that runs a tool: another function of the same
//! tool, and a check that only some calls go through.

use super::compare_ecma::{compared, lines};

const TOOL: &str = r#"import OpenAI from "openai";
const edit = {
  name: "edit",
  parameters: { type: "object", properties: { file: { type: "string" }, text: { type: "string" } }, required: ["file", "text"] },
  BESIDE
  run: async (args) => save(args.PATH, args.text),
};
const TOOLS = [edit];
export async function turn(messages) {
  const tools = TOOLS.map((t) => ({ type: "function", function: { name: t.name, description: "a", parameters: t.parameters } }));
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools, messages });
  for (const call of reply.choices[0].message.tool_calls) {
    const tool = TOOLS.find((t) => t.name === call.function.name);
    const args = JSON.parse(call.function.arguments);
    out.push(await tool.run(args));
  }
}
"#;

fn told(beside: &str, path: &str) -> (Vec<String>, usize) {
    let source = TOOL.replace("BESIDE", beside).replace("PATH", path);
    let found = compared(&[("a.ts", &source)]);
    (lines(&found), found.not_compared.len())
}

#[test]
fn another_function_of_the_tool_may_make_the_field() {
    let (found, _) = told("", "path");
    assert_eq!(found, ["edit needs path [file] a.ts:2 a.ts:6"]);
    let makes = "prepare: async ({ file, text }) => ({ args: { path: full(file), text } }),";
    let (found, open) = told(makes, "path");
    assert_eq!((found, open), (vec![], 1));
    // This one makes no such field.
    let shows = "title: (args) => ({ label: args.file }),";
    let (found, open) = told(shows, "path");
    assert_eq!((found.len(), open), (1, 0), "{found:?}");
    assert_eq!(told(shows, "file"), (vec![], 0));
}

const CHECK: &str = r#"import { z } from "zod";
import Anthropic from "@anthropic-ai/sdk";
const tools = [{ name: "rate", description: "b", input_schema: { type: "object", properties: { kind: { type: "string", enum: ["ship", "berth"] }, note: { type: "string" } }, required: ["kind"] } }];
const shipSchema = z.object({ kind: z.literal("ship"), note: z.string().optional() });
export async function turn(messages) {
  const reply = await new Anthropic().messages.create({ model: "m", tools, messages });
  for (const block of reply.content) {
    if (block.type === "tool_use" && block.name === "rate") {
      const { kind, note } = block.input;
      BODY
    }
  }
}
"#;

#[test]
fn a_check_for_one_value_refuses_no_other() {
    let of = |body: &str| {
        let found = compared(&[("a.ts", &CHECK.replace("BODY", body))]);
        (found.differences.len(), found.not_compared.len())
    };
    assert_eq!(
        of("send(kind, note, shipSchema.parse(block.input));"),
        (1, 0)
    );
    for body in [
        "const more = kind === \"ship\" ? shipSchema.parse(block.input) : undefined; send(kind, note, more);",
        "if (block.input.kind === \"ship\") sail(shipSchema.parse(block.input)); send(kind, note);",
    ] {
        assert_eq!(of(body), (0, 0), "{body}");
    }
    // Nothing says which kind goes there.
    let body = "if (note) sail(shipSchema.parse(block.input)); send(kind, note);";
    assert_eq!(of(body), (0, 1));
}

#[test]
fn the_same_in_python() {
    let source = r#"from pydantic import BaseModel
from typing import Literal
import anthropic
class Ship(BaseModel):
    kind: Literal["ship"]
    note: str | None = None
TOOLS = [{"name": "rate", "description": "b", "input_schema": {"type": "object", "properties": {"kind": {"type": "string", "enum": ["ship", "berth"]}, "note": {"type": "string"}}, "required": ["kind"]}}]
def turn(messages):
    reply = anthropic.Anthropic().messages.create(model="m", max_tokens=9, messages=messages, tools=TOOLS)
    for block in reply.content:
        if block.type == "tool_use" and block.name == "rate":
            args = block.input
            BODY
            send(args["kind"], args.get("note"))
"#;
    let of = |body: &str| {
        let found = compared(&[("a.py", &source.replace("BODY", body))]);
        (found.differences.len(), found.not_compared.len())
    };
    assert_eq!(of("sail(Ship(**args))"), (1, 0));
    assert_eq!(
        of("more = Ship(**args) if args[\"kind\"] == \"ship\" else None"),
        (0, 0)
    );
    let block = "if args[\"kind\"] == \"ship\":\n                sail(Ship(**args))";
    assert_eq!(of(block), (0, 0));
    let block = "if args.get(\"note\"):\n                sail(Ship(**args))";
    assert_eq!(of(block), (0, 1));
}

const BY_NAME: &str = r#"import OpenAI from "openai";
const list = {
  type: "function",
  function: { name: "list", description: "a", parameters: { type: "object", properties: { folder: { type: "string" } }, required: ["folder"] } },
  prepare: async (args) => ({ path: full(args.folder) }),
};
const TOOLS = [list];
async function run(name, args) {
  switch (name) {
    case "list": return read(args.FOLDER);
    default: throw new Error("no such tool");
  }
}
export async function turn(messages) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools: TOOLS.map((t) => ({ type: "function", function: t.function })), messages });
  for (const call of reply.choices[0].message.tool_calls) {
    out.push(await run(call.function.name, JSON.parse(call.function.arguments)));
  }
}
"#;

#[test]
fn an_object_with_functions_may_still_be_run_by_its_name() {
    let of = |field: &str| {
        let found = compared(&[("a.ts", &BY_NAME.replace("FOLDER", field))]);
        (
            found.differences.len(),
            found.agree,
            found.not_compared.len(),
        )
    };
    assert_eq!(of("folder"), (0, 1, 0));
    // The function beside the description may have made it.
    assert_eq!(of("path"), (0, 0, 1));
}

#[test]
fn one_tool_is_one_question() {
    let source = TOOL
        .replace(
            "BESIDE",
            "prepare: async ({ file, text }) => ({ path: full(file), note: text }),",
        )
        .replace("args.PATH, args.text", "args.path, args.note");
    let found = compared(&[("a.ts", &source)]);
    assert_eq!(
        (found.differences.len(), found.not_compared.len()),
        (0, 1),
        "{found:#?}"
    );
    let reason = &found.not_compared[0].reason;
    assert!(
        reason.contains("`path`") && reason.contains("`note`"),
        "{reason}"
    );
}

/// Types that the grammar does not know hide no code.
#[test]
fn a_type_that_is_not_known_hides_nothing() {
    let types = "export type * from \"./types\";\ninterface Page { abstract?: string }\nclass Shelf<in out T extends Page> { a: T }\nasync function real<T>() { return load<typeof import(\"./x\")>(); }\n";
    let source = format!("{types}{}", BY_NAME.replace("FOLDER", "folder"));
    let found = compared(&[("a.ts", &source)]);
    assert_eq!(
        (found.agree, found.not_compared.len()),
        (1, 0),
        "{found:#?}"
    );
}
