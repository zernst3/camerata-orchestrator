//! Calls that are put aside in a list and run later, beside the ones that run at once.

use super::compare_ecma::compared;

const TS: &str = r#"import OpenAI from "openai";
const tools = [
  { type: "function", function: { name: "add", description: "b", parameters: { type: "object", properties: { title: { type: "string" } }, required: ["title"] } } },
  { type: "function", function: { name: "drop", description: "b", parameters: { type: "object", properties: { ident: { type: "string" } }, required: ["ident"] } } },
];
const LATER = new Set(["add"]);
async function run(call) {
  const args = JSON.parse(call.function.arguments);
  switch (call.function.name) {
    case "add": return add(args.TITLE);
    case "drop": return drop(args.IDENT);
    default: throw new Error("unknown");
  }
}
export async function turn(messages) {
  const reply = await new OpenAI().chat.completions.create({ model: "m", tools, messages });
  const later = [];
  for (const call of reply.choices[0].message.tool_calls) {
    if (LATER.has(call.function.name)) later.push(call);
    else messages.push(await run(call));
  }
  messages.push(...(await Promise.all(later.map(EACH))));
}
"#;

const PYTHON: &str = r#"import asyncio, json
from openai import AsyncOpenAI
TOOLS = [
    {"type": "function", "function": {"name": "add", "description": "b", "parameters": {"type": "object", "properties": {"title": {"type": "string"}}, "required": ["title"]}}},
    {"type": "function", "function": {"name": "drop", "description": "b", "parameters": {"type": "object", "properties": {"ident": {"type": "string"}}, "required": ["ident"]}}},
]
LATER = {"add"}
async def run(call):
    args = json.loads(call.function.arguments)
    if call.function.name == "add":
        return await add(args["TITLE"])
    elif call.function.name == "drop":
        return await drop(args["IDENT"])
    return "unknown"
async def turn(messages):
    reply = await AsyncOpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    later = []
    for call in reply.choices[0].message.tool_calls:
        if call.function.name in LATER:
            later.append(call)
        else:
            messages.append(await run(call))
    messages.extend(await asyncio.gather(*[run(call) for call in later]))
"#;

fn counts(file: &str, source: &str, fields: [&str; 2]) -> (usize, usize, usize, usize) {
    let source = source
        .replace("TITLE", fields[0])
        .replace("IDENT", fields[1]);
    let found = compared(&[(file, &source)]);
    let open = found.not_compared.len();
    (
        found.agree,
        found.differences.len(),
        found.unread.len(),
        open,
    )
}

#[test]
fn both_ways_are_ways_to_run_it() {
    for each in ["run", "(call) => run(call)"] {
        let source = TS.replace("EACH", each);
        let of = |fields| counts("a.ts", &source, fields);
        assert_eq!(of(["title", "ident"]), (2, 0, 0, 0), "{each}");
        assert_eq!(of(["title", "id"]), (1, 1, 0, 0), "{each}");
        assert_eq!(of(["name", "ident"]), (1, 1, 0, 0), "{each}");
    }
    let of = |fields| counts("a.py", PYTHON, fields);
    assert_eq!(of(["title", "ident"]), (2, 0, 0, 0));
    assert_eq!(of(["title", "id"]), (1, 1, 0, 0));
    assert_eq!(of(["name", "ident"]), (1, 1, 0, 0));
}

/// A list that also takes something else says nothing about what is in it.
#[test]
fn a_mixed_list_is_no_list_of_calls() {
    let source = TS.replace("EACH", "(call) => run(call)");
    let source = source.replace(
        "const later = [];",
        "const later = []; later.push(extra(messages));",
    );
    let (_, sure, ..) = counts("a.ts", &source, ["title", "ident"]);
    assert_eq!(sure, 0);
}
