//! Functions that call each other in a circle or in a long row, and the names they run for.

use super::compare_ecma::compared;

const TOOLS: &str = r#"
import Anthropic from "@anthropic-ai/sdk";
import { read } from "./read";
const client = new Anthropic();
const tools = [
  { name: "book_berth", description: "d", input_schema: { type: "object", properties: { berth: { type: "string" } }, required: ["berth"] } },
  { name: "check_text", description: "d", input_schema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } },
];
const message = await client.messages.create({ tools });
for (const block of message.content) {
  if (block.type !== "tool_use") continue;
  switch (block.name) {
    case CASE: reserve(block.input.berth.trim()); break;
    case "check_text": read(block.input.text, new Map()); break;
  }
}
"#;
/// Eight functions lead to `text`, which calls `once` and is called by it for the texts inside.
/// `store.keep(..)` is code that is not read.
const READ: &str = r#"
export const read = (text: string, done: Map<string, any>): any => first(text, done);
function first(text: string, done: Map<string, any>): any { return second(text, done); }
function second(text: string, done: Map<string, any>): any { return third(text, done); }
function third(text: string, done: Map<string, any>): any { return fourth(text, done); }
function fourth(text: string, done: Map<string, any>): any { return fifth(text, done); }
function fifth(text: string, done: Map<string, any>): any { return sixth(text, done); }
function sixth(text: string, done: Map<string, any>): any { return seventh(text, done); }
function seventh(text: string, done: Map<string, any>): any { return inside(text, done); }
function inside(text: string, done: Map<string, any>): any {
  const known = done.get(text);
  if (known === undefined) return once(text, done);
  return known;
}
function once(text: string, done: Map<string, any>): any {
  done.set(text, 1);
  for (const inner of parts(text)) inside(inner, done);
  return store.keep(text);
}
"#;

fn counted(files: &[(&str, &str)]) -> (usize, usize) {
    let found = compared(files);
    (found.differences.len(), found.not_compared.len())
}

#[test]
fn a_circle_runs_only_for_the_tool_that_starts_it() {
    let ready = TOOLS.replace("CASE", "\"book_berth\"");
    let files = [("src/a.ts", ready.as_str()), ("src/read.ts", READ)];
    assert_eq!(counted(&files), (0, 0));
    let faulty = TOOLS.replace("CASE", "\"book_birth\"");
    let files = [("src/a.ts", faulty.as_str()), ("src/read.ts", READ)];
    let found = compared(&files);
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
    assert!(!found.differences.is_empty());
}

/// Nobody shows who starts this one, so it may run for any tool.
#[test]
fn a_circle_that_the_code_does_not_start_may_run_for_every_tool() {
    let ready = TOOLS.replace("CASE", "\"book_birth\"");
    let starts = r#"
export async function onCall(call: Anthropic.ToolUseBlock) { return again(call); }
function again(call: Anthropic.ToolUseBlock): any { store.run(call); return onCall(call); }
"#;
    let files = [
        ("src/a.ts", ready.as_str()),
        ("src/read.ts", READ),
        ("src/on.ts", starts),
    ];
    let found = compared(&files);
    assert!(!found.not_compared.is_empty(), "{:?}", found.differences);
}

const IN_PYTHON: &str = r#"
import anthropic
from .read import read
client = anthropic.Anthropic()
TOOLS = [
    {"name": "book_berth", "description": "d", "input_schema": {"type": "object", "properties": {"berth": {"type": "string"}}, "required": ["berth"]}},
    {"name": "check_text", "description": "d", "input_schema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
]
message = client.messages.create(tools=TOOLS)
for block in message.content:
    if block.type != "tool_use":
        continue
    if block.name == CASE:
        reserve(block.input["berth"].strip())
    elif block.name == "check_text":
        read(block.input["text"], {})
"#;
const READ_IN_PYTHON: &str = r#"
def read(text, done):
    return first(text, done)
def first(text, done):
    return second(text, done)
def second(text, done):
    return third(text, done)
def third(text, done):
    return fourth(text, done)
def fourth(text, done):
    return fifth(text, done)
def fifth(text, done):
    return sixth(text, done)
def sixth(text, done):
    return inside(text, done)
def inside(text, done):
    return once(text, done)
def once(text, done):
    for inner in parts(text):
        inside(inner, done)
    return store.keep(text)
"#;

#[test]
fn the_same_in_python() {
    for (name, is_ready) in [("\"book_berth\"", true), ("\"book_birth\"", false)] {
        let main = IN_PYTHON.replace("CASE", name);
        let found = compared(&[("app/main.py", &main), ("app/read.py", READ_IN_PYTHON)]);
        assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
        assert_eq!(found.differences.is_empty(), is_ready);
    }
}

/// `add` calls itself, and the list hands it on. It sees the text where it stands, so it runs for
/// the same tool as the function around it.
#[test]
fn a_function_that_only_calls_itself_runs_for_the_tool_around_it() {
    const TREE: &str = r#"
export function read(text: string, done: Map<string, any>): any {
  const add = (one: any): void => {
    store.keep(one, text);
    for (const inner of one.parts) add(inner);
  };
  roots.forEach(add);
}
"#;
    const TREE_IN_PYTHON: &str = r#"
def read(text, done):
    def add(one):
        store.keep(one, text)
        for inner in one.parts:
            add(inner)
    each(roots, add)
"#;
    for (name, certain) in [("\"book_berth\"", 0), ("\"book_birth\"", 1)] {
        let main = TOOLS.replace("CASE", name);
        let files = [("src/a.ts", main.as_str()), ("src/read.ts", TREE)];
        assert_eq!(counted(&files), (certain, 0), "{name}");
        let main = IN_PYTHON.replace("CASE", name);
        let files = [
            ("app/main.py", main.as_str()),
            ("app/read.py", TREE_IN_PYTHON),
        ];
        assert_eq!(counted(&files), (certain, 0), "{name}");
    }
}

/// A method of a class that is written inside a function runs whenever somebody calls it.
#[test]
fn a_method_does_not_run_where_its_class_stands() {
    let main = r#"
import anthropic
from anthropic.types import ToolUseBlock
client = anthropic.Anthropic()
TOOLS = [
    {"name": "book_berth", "description": "d", "input_schema": {"type": "object", "properties": {"berth": {"type": "string"}}, "required": ["berth"]}},
    {"name": "check_text", "description": "d", "input_schema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
]
message = client.messages.create(tools=TOOLS)
def made(first: ToolUseBlock):
    if first.name == "check_text":
        print(first.input["text"].strip())
        class Runner:
            def run(self, block: ToolUseBlock):
                return store.run(block)
        return Runner
for block in message.content:
    if block.type == "tool_use":
        made(block)
"#;
    let found = compared(&[("app/main.py", main)]);
    assert!(found.differences.is_empty(), "{:?}", found.differences);
    let open: Vec<&str> = found
        .not_compared
        .iter()
        .map(|one| one.tool.as_str())
        .collect();
    assert_eq!(open, ["book_berth"]);
}
