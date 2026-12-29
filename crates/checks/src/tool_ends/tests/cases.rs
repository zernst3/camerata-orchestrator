//! Many small ways to write a tool, the code that picks it and the code that reads what the model
//! gave, each with all that is said of it. The cases stand in text files: a new way is one more
//! line.

use super::ends;
use crate::ends_shared::{assert_apps, assert_rows};
use crate::tool_ends::compare::{compare, Compared, Difference, Kind, NotCompared};
use crate::tool_ends::form::{Need, Read, Run, RunBy};

const TOOLS_TS: &str = r#"export const tools = [
  { name: "get_order", description: "Look up one order", input_schema: { type: "object", properties: { orderId: { type: "string" }, note: { type: "string" } }, required: ["orderId"] } },
  { name: "refund_order", description: "Give the money back", input_schema: { type: "object", properties: { orderId: { type: "string" }, amount: { type: "number" } }, required: ["orderId", "amount"] } },
];"#;
const LOOP_TS: &str = r#"import { tools } from "./tools";
import { client } from "./client";
export async function answer(messages, session) {
  const response = await client.messages.create({ model: "m", max_tokens: 900, messages, tools });
  const results = [];
  for (const block of response.content) {
    if (block.type === "tool_use") {
      const result = await run(block.name, block.input, session);
      results.push({ type: "tool_result", tool_use_id: block.id, content: JSON.stringify(result) });
    }
  }
  return results;
}
"#;
const TOOLS_PY: &str = r#"TOOLS = [
    {"name": "get_order", "description": "Look up one order", "input_schema": {"type": "object", "properties": {"order_id": {"type": "string"}, "note": {"type": "string"}}, "required": ["order_id"]}},
    {"name": "refund_order", "description": "Give the money back", "input_schema": {"type": "object", "properties": {"order_id": {"type": "string"}, "amount": {"type": "number"}}, "required": ["order_id", "amount"]}},
]"#;
const LOOP_PY: &str = r#"import json
from anthropic import Anthropic
from .tools import TOOLS
client = Anthropic()
def answer(messages, user):
    response = client.messages.create(model="m", max_tokens=900, messages=messages, tools=TOOLS)
    results = []
    for block in response.content:
        if block.type == "tool_use":
            result = run_tool(block.name, block.input, user)
            results.append({"type": "tool_result", "tool_use_id": block.id, "content": json.dumps(result)})
    return results
"#;
const SCHEMA_TS: &str = r#"import { z } from "zod";
import { zodToJsonSchema } from "zod-to-json-schema";
const base = z.object({ id: z.string(), note: z.string() });
export const tool = { name: "t", description: "d", input_schema: SCHEMA };"#;
const SCHEMA_PY: &str = r#"from pydantic import BaseModel, Field
from typing import Optional, TypedDict
from dataclasses import dataclass, field
class Base(BaseModel):
    id: str
    note: Optional[str] = None
TOOL = {"name": "t", "description": "d", "input_schema": SCHEMA}"#;
const CLASSES: &str = "from pydantic import BaseModel, Field, ConfigDict
from typing import Optional, TypedDict, ClassVar, NotRequired, Annotated
from dataclasses import dataclass, field
class Base(BaseModel):
    id: str
";

/// The start of a reason, enough to tell which one it is.
fn start(reason: &str) -> String {
    reason.split(' ').take(9).collect::<Vec<_>>().join(" ")
}

/// The tools an app describes, those it runs with what each reads, and what the comparison says.
fn in_short(files: &[(&str, &str)]) -> [String; 3] {
    let ends = ends(files);
    let reads = |run: &Run| {
        let mark = |need: &Need| match need {
            Need::Needed => "!",
            Need::HandedOn => "~",
            Need::SetAtTimes => "=",
            Need::Compared => "<",
            Need::Copes => "?",
        };
        let read = |(name, read): (&String, &Read)| {
            let instead = read.instead_of.as_ref();
            let instead = instead.map_or(String::new(), |i| format!(" for {i}"));
            format!("{name}{}{instead}", mark(&read.need))
        };
        let mut all: Vec<String> = run.reads.iter().map(read).collect();
        all.extend(run.lost.as_ref().map(|_| "...".to_string()));
        format!("({})", all.join(", "))
    };
    let described = ends.described.iter().map(|tool| {
        let needed = tool.fields.needed.iter();
        let mut fields: Vec<String> = needed
            .map(|(name, needed)| format!("{name}{}", if *needed { "" } else { "?" }))
            .collect();
        if !tool.fields.whole {
            fields.push("...".to_string());
        }
        let by = match &tool.by {
            RunBy::Code => String::new(),
            RunBy::Itself(Some(run)) => format!(" by itself{}", reads(run)),
            other => format!(" by {other:?}"),
        };
        let changed = tool.changed.as_ref().map_or(String::new(), |c| {
            let what = if c.renames { "renamed" } else { "changed" };
            format!(" {what}: {}", start(&c.unsure.reason))
        });
        format!("{}({}){by}{changed}", tool.name, fields.join(", "))
    });
    let described: Vec<String> = described.collect();
    let runs = ends.dispatches.iter().flat_map(|d| {
        let shows = if d.uses_arguments { "" } else { "shows " };
        let run = move |r: &Run| format!("{shows}{}{}", r.name, reads(r));
        d.runs.iter().map(run)
    });
    let runs: Vec<String> = runs.collect();
    [
        described.join("; "),
        runs.join("; "),
        result(&compare(&ends)),
    ]
}

/// What the comparison says, without the places.
fn result(found: &Compared) -> String {
    let difference = |d: &Difference| match &d.kind {
        Kind::NothingRuns { run_instead, .. } => {
            let instead = run_instead.as_ref();
            let instead = instead.map_or(String::new(), |i| format!(" but {i}"));
            format!("nothing runs {}{instead}", d.tool)
        }
        Kind::FieldNotDescribed {
            field,
            has_default,
            described_instead,
        } => {
            let instead = described_instead.as_ref();
            let instead = instead.map_or(String::new(), |i| format!(", not {i}"));
            let reads = if *has_default { "reads" } else { "needs" };
            format!("{} {reads} {field}{instead}", d.tool)
        }
    };
    let open = |n: &NotCompared| {
        let how = if n.is_likely { "likely" } else { "open" };
        format!("{} {how}: {}", n.tool, start(&n.reason))
    };
    let mut all: Vec<String> = found.differences.iter().map(difference).collect();
    let held = found.held.iter();
    all.extend(held.map(|d| format!("{} (spelling)", difference(d))));
    all.extend(found.not_compared.iter().map(open));
    let notes = found.notes.iter();
    all.extend(notes.map(|n| format!("note on {}: {}", n.tool, start(&n.reason))));
    let unread = found.not_read.iter();
    all.extend(unread.map(|u| format!("not read: {}", start(&u.reason))));
    all.push(format!("{} agree", found.agree));
    all.join("; ")
}

/// What is run and what is said of it, for the function that runs the tools.
fn told(files: &[(&str, &str)]) -> String {
    let [_, runs, result] = in_short(files);
    format!("{runs} => {result}").trim_start().to_string()
}

/// The tools an app describes.
fn described(path: &str, code: &str) -> String {
    let [described, ..] = in_short(&[(path, code)]);
    match described.as_str() {
        "" => "no tool".to_string(),
        _ => described,
    }
}

fn told_ts(body: &str) -> String {
    let code = format!("{LOOP_TS}async function run(name, args, session) {{ {body} }}");
    told(&[("src/tools.ts", TOOLS_TS), ("src/loop.ts", &code)])
}

fn told_py(body: &str) -> String {
    let body = body.replace(" / ", "\n    ");
    let code = format!("{LOOP_PY}def run_tool(name, args, user):\n    {body}\n");
    told(&[("tools.py", TOOLS_PY), ("loop.py", &code)])
}

#[test]
fn the_code_that_is_picked_in_typescript() {
    assert_rows(include_str!("cases/picked_in_typescript.txt"), told_ts);
}

#[test]
fn the_fields_that_are_read_in_typescript() {
    assert_rows(include_str!("cases/read_in_typescript.txt"), |code| {
        let other = "return pay(args.orderId, args.amount);";
        told_ts(&format!(
            r#"if (name === "get_order") {{ {code} }} if (name === "refund_order") {other}"#
        ))
    });
}

#[test]
fn schemas_in_typescript() {
    assert_rows(include_str!("cases/schemas_in_typescript.txt"), |schema| {
        described("src/a.ts", &SCHEMA_TS.replace("SCHEMA", schema))
    });
}

#[test]
fn the_code_that_is_picked_in_python() {
    assert_rows(include_str!("cases/picked_in_python.txt"), told_py);
}

#[test]
fn the_fields_that_are_read_in_python() {
    assert_rows(include_str!("cases/read_in_python.txt"), |code| {
        let code = code.replace(" / ", " /     ");
        let other = r#"return pay(args["order_id"], args["amount"])"#;
        told_py(&format!(
            r#"if name == "get_order": /     {code} / if name == "refund_order": /     {other}"#
        ))
    });
}

#[test]
fn schemas_in_python() {
    assert_rows(include_str!("cases/schemas_in_python.txt"), |schema| {
        described("a.py", &SCHEMA_PY.replace("SCHEMA", schema))
    });
}

#[test]
fn classes_in_python() {
    let tool = r#"TOOL = {"name": "t", "description": "d", "input_schema": M.model_json_schema()}"#;
    assert_rows(include_str!("cases/classes_in_python.txt"), |class| {
        let class = class.replace(" / ", "\n");
        described("a.py", &format!("{CLASSES}{class}\n{tool}"))
    });
}

/// All lines that a reader gets, and how many tools agree. What the signs in a file of apps stand
/// for is said above them.
fn lines(files: &[(&str, &str)], usual: &str) -> String {
    let files: Vec<(&str, String)> = files
        .iter()
        .map(|(path, code)| {
            let usual = match code.contains("<CR>") {
                true => usual.replace('\n', "<CR>\n"),
                false => usual.to_string(),
            };
            let code = code.replace("<LOOP>", &usual).replace("<CR>", "\r");
            (*path, code.replace("<LONG>", &"x".repeat(30_000)))
        })
        .collect();
    let files: Vec<_> = files.iter().map(|(path, code)| (*path, &**code)).collect();
    let found = compare(&ends(&files));
    let mut all = found.lines();
    all.push(format!("{} agree", found.agree));
    all.join("\n")
}

#[test]
fn apps_in_typescript() {
    let usual = r#"import { tools } from "./tools";
import { client } from "./client";
export async function answer(messages) {
  const response = await client.messages.create({ model: "m", max_tokens: 900, messages, tools: tools });
  for (const block of response.content) {
    if (block.type === "tool_use") await run(block.name, block.input);
  }
}"#;
    assert_apps(include_str!("cases/apps_in_typescript.txt"), |files| {
        lines(files, usual)
    });
}

#[test]
fn apps_in_python() {
    let usual = r#"from anthropic import Anthropic
from .tools import TOOLS
client = Anthropic()
def answer(messages):
    response = client.messages.create(model="m", max_tokens=900, messages=messages, tools=TOOLS)
    for block in response.content:
        if block.type == "tool_use":
            run_tool(block.name, block.input)"#;
    assert_apps(include_str!("cases/apps_in_python.txt"), |files| {
        lines(files, usual)
    });
}

#[test]
fn loops_with_a_name_from_before_them() {
    assert_apps(
        include_str!("cases/loops_with_an_older_name.txt"),
        |files| lines(files, ""),
    );
}

#[test]
fn tools_that_are_only_named() {
    assert_apps(
        include_str!("cases/tools_that_are_only_named.txt"),
        |files| lines(files, ""),
    );
}
