//! Functions below functions: a field that only another tool gives stays that tool's own, however
//! many functions it goes through.

use super::compare_ecma::{compared, lines};

const TYPESCRIPT: &str = r#"
import OpenAI from "openai";
const tools: any = [
  { type: "function", function: { name: "find_ship", description: "b", parameters: { type: "object", properties: { harbour: { type: "string" }, ship: { type: "string" } }, required: ["harbour", "ship"] } } },
  { type: "function", function: { name: "drop_berth", description: "b", parameters: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } } },
];
function link(harbour: string, ship: string) { return linkBelow("x", harbour, ship); }
function linkBelow(host: string, harbour: string, ship: string) { return linkLast(harbour, ship.trim()); }
function linkLast(harbour: string, ship: string) { return harbour.trim() + ship.trim(); }
export async function turn(messages: any, db: any) {
  const r = await new OpenAI().chat.completions.create({ model: "m", messages, tools });
  for (const t of r.choices[0].message.tool_calls) {
    const args = JSON.parse(t.function.arguments);
    const row = await db.last();
    switch (t.function.name) {
      case "find_ship": messages.push(link(args.harbour, args.ship)); break;
      case "drop_berth": messages.push(link(args.harbour, OTHER)); break;
    }
  }
}
"#;

const PYTHON: &str = r#"
import json
from openai import OpenAI
TOOLS = [
    {"type": "function", "function": {"name": "find_ship", "description": "b", "parameters": {"type": "object", "properties": {"harbour": {"type": "string"}, "ship": {"type": "string"}}, "required": ["harbour", "ship"]}}},
    {"type": "function", "function": {"name": "drop_berth", "description": "b", "parameters": {"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]}}},
]
def link(harbour, ship):
    return link_below("x", harbour, ship)
def link_below(host, harbour, ship):
    return link_last(harbour, ship.strip())
def link_last(harbour, ship):
    return harbour.strip() + ship.strip()
def turn(messages, db):
    r = OpenAI().chat.completions.create(model="m", messages=messages, tools=TOOLS)
    for t in r.choices[0].message.tool_calls:
        args = json.loads(t.function.arguments)
        row = db.last()
        if t.function.name == "find_ship":
            messages.append(link(args["harbour"], args["ship"]))
        elif t.function.name == "drop_berth":
            messages.append(link(args["harbour"], OTHER))
"#;

#[test]
fn a_field_of_another_tool_stays_with_that_tool() {
    for (file, source, field) in [
        ("a.ts", TYPESCRIPT, "args.ship"),
        ("a.py", PYTHON, "args[\"ship\"]"),
    ] {
        for other in ["row.id", "row", "\"x\""] {
            let other = if file == "a.py" && other == "row.id" {
                "row[\"id\"]"
            } else {
                other
            };
            let found = compared(&[(file, &source.replace("OTHER", other))]);
            assert_eq!(
                (found.agree, found.differences.len()),
                (2, 0),
                "{other}: {:?}",
                lines(&found)
            );
        }
        let found = compared(&[(file, &source.replace("OTHER", field))]);
        assert_eq!((found.agree, found.differences.len()), (1, 1), "{field}");
    }
}
