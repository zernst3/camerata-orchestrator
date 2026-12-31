//! Fields inside a field: an object, or the items of a list.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn typescript(rows: &str, code: &str) -> Compared {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
const row = z.object({{ name: z.string(), size: z.number().optional() }});
export const save = tool({{ description: "s", inputSchema: z.object({{ rows: {rows} }}), execute: async (args) => {{ {code} }} }});
"#
    );
    compared(&[("src/a.ts", &source)])
}

/// `code` with `name`, which is described, and with `title`, which is not.
fn both(run: impl Fn(&str) -> Compared, code: &str) {
    let right = run(code);
    assert_eq!((right.agree, right.lines()), (1, vec![]), "{code}");
    let wrong = run(&code.replace("name", "title"));
    let said = lines(&wrong);
    assert_eq!(said.len(), 1, "{code}: {:?}", wrong.lines());
    assert!(said[0].contains(".title"), "{code}: {said:?}");
}

#[test]
fn a_field_inside_a_field_in_typescript() {
    for code in [
        "return args.rows.map((row) => add(row.name.trim()));",
        "for (const row of args.rows) add(row.name.trim());",
        "for (const { name } of args.rows) add(name.trim());",
        "const { rows } = args; rows.forEach(({ name, size = 1 }) => add(name.trim(), size));",
        "return args.rows.filter((row) => row.size).map((row) => row.name.trim());",
        "const first = args.rows[0]; return add(first.name.trim());",
        "return add(args.rows[0].name.trim());",
    ] {
        for rows in ["z.array(row)", "z.array(row).min(1).describe(\"all\")"] {
            both(|code| typescript(rows, code), code);
        }
    }
    for code in [
        "return add(args.rows.name.trim());",
        "const { name } = args.rows; return add(name.trim());",
        "const { rows: { name } } = args; return add(name.trim());",
        "const one = args.rows; return add(one[\"name\"].trim());",
    ] {
        both(|code| typescript("row", code), code);
    }
}

#[test]
fn what_only_looks_like_a_wrong_field_inside() {
    // The code asks first, gives it itself, or the list has more than its items.
    for code in [
        "return args.rows.map((row) => add(row.title ?? row.name));",
        "return args.rows.map((row) => add(row.title?.trim(), row.name));",
        "for (const row of args.rows) { row.title = titles[row.name]; add(row.title.trim()); }",
        "return add(args.rows.length, args.rows.map((row) => row.name).join());",
        "const made = args.rows.map((row) => ({ title: row.name })); return made.map((one) => one.title.trim());",
    ] {
        let found = typescript("z.array(row)", code);
        assert!(lines(&found).is_empty(), "{code}: {:?}", found.lines());
    }
    // Not all fields are said.
    for rows in [
        "z.array(row.passthrough())",
        "z.array(row).transform(wide)",
        "z.array(loaded)",
        "z.any()",
    ] {
        let found = typescript(rows, "return args.rows.map((row) => row.title.trim());");
        assert!(lines(&found).is_empty(), "{rows}: {:?}", found.lines());
    }
}

const ITEMS: &str =
    r#"{"type": "array", "items": {"type": "object", "properties": {"name": {"type": "string"}}}}"#;
const OBJECT: &str = r#"{"type": "object", "properties": {"name": {"type": "string"}}}"#;

fn by_json(rows: &str, code: &str) -> Compared {
    let source = format!(
        r#"
import anthropic
TOOLS = [{{"name": "save", "description": "s", "input_schema": {{"type": "object", "properties": {{"rows": {rows}}}, "required": ["rows"]}}}}]
def save(args):
    {code}
def run(messages):
    response = anthropic.Anthropic().messages.create(model="m", tools=TOOLS, messages=messages)
    for block in response.content:
        if block.type == "tool_use" and block.name == "save":
            return save(block.input)
"#
    );
    compared(&[("a.py", &source)])
}

#[test]
fn a_field_inside_a_field_in_python() {
    for code in [
        "return [add(row[\"name\"]) for row in args[\"rows\"]]",
        "for row in args[\"rows\"]:\n        add(row[\"name\"])",
        "for index, row in enumerate(args[\"rows\"]):\n        add(index, row[\"name\"])",
        "rows = args[\"rows\"]\n    first = rows[0]\n    return add(first[\"name\"])",
    ] {
        both(|code| by_json(ITEMS, code), code);
    }
    both(
        |code| by_json(OBJECT, code),
        "return add(args[\"rows\"][\"name\"])",
    );
    for code in [
        "return [add(row.get(\"title\")) for row in args[\"rows\"]]",
        "return [add(row[\"title\"]) for row in args[\"rows\"] if \"title\" in row]",
        "for row in args[\"rows\"]:\n        row[\"title\"] = row[\"name\"]\n        add(row[\"title\"])",
    ] {
        let found = by_json(ITEMS, code);
        assert!(lines(&found).is_empty(), "{code}: {:?}", found.lines());
    }
}

#[test]
fn the_class_of_a_parameter_says_what_is_inside() {
    let run = |kind: &str, more: &str, code: &str| {
        let source = format!(
            r#"
from typing import Optional
from pydantic import BaseModel
from mcp.server.fastmcp import FastMCP
mcp = FastMCP("x")
class Base(BaseModel):
    size: int = 1
class Row(Base):
    {more}
    name: str
    def label(self):
        return self.name
@mcp.tool()
def save(rows: {kind}):
    """Save."""
    {code}
"#
        );
        compared(&[("a.py", &source)])
    };
    for (kind, code) in [
        (
            "list[Row]",
            "return [add(row.name, row.size, row.label()) for row in rows]",
        ),
        ("Row", "return add(rows.name, rows.size)"),
    ] {
        both(|code| run(kind, "\"\"\"One.\"\"\"", code), code);
    }
    for more in [
        "model_config = ConfigDict(extra=\"allow\")",
        "def __getattr__(self, name): return None\n",
    ] {
        let found = run("Row", more, "return add(rows.title)");
        assert!(lines(&found).is_empty(), "{more}: {:?}", found.lines());
    }
    let other = run(
        "dict[str, Row]",
        "\"\"\"One.\"\"\"",
        "return add(rows.title)",
    );
    assert!(lines(&other).is_empty());
}
