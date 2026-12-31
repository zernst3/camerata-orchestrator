//! Functions inside the function that picks the tool. They see its arguments from there, whatever
//! they are given.

use super::compare_ecma::compared;

const TS: &str = r#"import OpenAI from "openai";
const tools = [
  { type: "function", function: { name: "read_file", description: "a", parameters: { type: "object", properties: { path: { type: "string" } }, required: ["path"] } } },
  { type: "function", function: { name: "find", description: "a", parameters: { type: "object", properties: { query: { type: "string" } }, required: ["query"] } } },
];
export async function turn(messages) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools, messages });
  for (const call of reply.choices[0].message.tool_calls) out.push(await run(call.function.name, JSON.parse(call.function.arguments)));
}
async function run(name, args) {
  INNER
  if (name === "read_file") return read(FIRST);
  if (name === "find") return find(SECOND);
  throw new Error("no such tool");
}
"#;

const PYTHON: &str = r#"import json
from openai import OpenAI
TOOLS = [
    {"type": "function", "function": {"name": "read_file", "description": "a", "parameters": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}}},
    {"type": "function", "function": {"name": "find", "description": "a", "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}}},
]
def turn(messages):
    reply = OpenAI().chat.completions.create(model="m", tools=TOOLS, messages=messages)
    for call in reply.choices[0].message.tool_calls:
        out.append(run(call.function.name, json.loads(call.function.arguments)))
def run(name, args):
    INNER
    if name == "read_file":
        return read(FIRST)
    if name == "find":
        return find(SECOND)
    raise ValueError(name)
"#;

fn counts(file: &str, source: &str, parts: [&str; 3]) -> (usize, usize, usize, usize) {
    let [inner, first, second] = parts;
    let source = source.replace("INNER", inner);
    let source = source.replace("FIRST", first).replace("SECOND", second);
    let found = compared(&[(file, &source)]);
    let unused = found.unread.len();
    (
        found.agree,
        found.differences.len(),
        unused,
        found.not_compared.len(),
    )
}

#[test]
fn it_reads_for_the_tools_that_call_it() {
    let inner = r#"const ref = () => { if (typeof args.KEY !== "string") throw new Error("no"); return args.KEY.trim(); };"#;
    let of = |key: &str| {
        let inner = inner.replace("KEY", key);
        counts("a.ts", TS, [&inner, "ref()", "args.query"])
    };
    assert_eq!(of("path"), (2, 0, 0, 0));
    // The wrong name is the fault of the tool that calls it, and of no other.
    assert_eq!(of("file"), (1, 1, 0, 0));

    let inner = "def ref():\n        return args[\"KEY\"].strip()";
    let of = |key: &str| {
        let inner = inner.replace("KEY", key);
        counts("a.py", PYTHON, [&inner, "ref()", "args[\"query\"]"])
    };
    assert_eq!(of("path"), (2, 0, 0, 0));
    assert_eq!(of("file"), (1, 1, 0, 0));
}

#[test]
fn it_reads_the_field_that_the_call_names() {
    let inner = "const text = (key) => String(args[key].trim());";
    let of = |key: &str| {
        let first = format!("text(\"{key}\")");
        counts("a.ts", TS, [inner, &first, "text(\"query\")"])
    };
    assert_eq!(of("path"), (2, 0, 0, 0));
    assert_eq!(of("file"), (1, 1, 0, 0));

    let inner = "def text(key):\n        return args[key].strip()";
    let of = |key: &str| {
        let first = format!("text(\"{key}\")");
        counts("a.py", PYTHON, [inner, &first, "text(\"query\")"])
    };
    assert_eq!(of("path"), (2, 0, 0, 0));
    assert_eq!(of("file"), (1, 1, 0, 0));
}

/// A key the call makes itself may be any, so nothing is said for certain of that tool.
#[test]
fn a_key_that_is_not_shown_stays_open() {
    let inner = "const text = (key) => String(args[key].trim());";
    let (_, sure, _, open) = counts("a.ts", TS, [inner, "text(keyOf(name))", "text(\"query\")"]);
    assert_eq!((sure, open), (0, 1));
}
