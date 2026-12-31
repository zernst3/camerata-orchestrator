//! The values a field may have where an `enum` lists them.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

fn typescript(allowed: &str, asked: &str) -> Compared {
    let source = format!(
        r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
enum Kind {{ Ship = "ship", Port = "port" }}
enum Count {{ One, Two }}
const Names = {{ Ship: "ship", Port: "port" }} as const;
export const save = tool({{ description: "s", inputSchema: z.object({{ id: z.string(), kind: {allowed} }}), execute: async (args) => {{
  if (args.kind === {asked}) return ships(args.id);
  return ports(args.id);
}} }});
"#
    );
    compared(&[("src/a.ts", &source)])
}

#[test]
fn an_enum_in_typescript_lists_its_values() {
    for allowed in [
        "z.nativeEnum(Kind)",
        "z.nativeEnum(Kind).describe(\"which\")",
        "z.enum(Kind)",
        "z.nativeEnum(Names)",
        "z.enum(Object.values(Names) as [string, ...string[]])",
    ] {
        for right in ["\"ship\"", "Kind.Port", "Names.Port"] {
            let found = typescript(allowed, right);
            assert_eq!((found.agree, found.lines()), (1, vec![]), "{allowed}");
        }
        let wrong = typescript(allowed, "\"dock\"");
        assert_eq!(lines(&wrong).len(), 1, "{allowed}: {:?}", wrong.lines());
    }
    // Numbers, and values that come from elsewhere, are not compared.
    for allowed in ["z.nativeEnum(Count)", "z.nativeEnum(loaded)"] {
        assert!(lines(&typescript(allowed, "\"dock\"")).is_empty());
    }
}

fn python(bases: &str, kind: &str, asked: &str) -> Compared {
    let source = format!(
        r#"
from enum import Enum, StrEnum, auto
from typing import Optional
from mcp.server.fastmcp import FastMCP
mcp = FastMCP("x")
class Kind({bases}):
    SHIP = "ship"
    PORT = "port"
class Made(StrEnum):
    SHIP = auto()
@mcp.tool()
def save(id: str, kind: {kind}):
    """Save."""
    if {asked}:
        return ships(id)
    return ports(id)
"#
    );
    compared(&[("a.py", &source)])
}

#[test]
fn an_enum_in_python_lists_its_values() {
    for (bases, kind, asked) in [
        ("str, Enum", "Kind", "kind == FIELD"),
        ("StrEnum", "Kind", "kind == FIELD"),
        ("Enum", "Kind", "kind.value == FIELD"),
        ("Enum", "Kind", "kind.value in (\"port\", FIELD)"),
        ("str, Enum", "Kind | None = None", "kind == FIELD"),
        ("str, Enum", "Optional[Kind] = None", "kind == FIELD"),
    ] {
        let right = python(bases, kind, &asked.replace("FIELD", "\"ship\""));
        assert_eq!((right.agree, right.lines()), (1, vec![]), "{bases} {kind}");
        let wrong = python(bases, kind, &asked.replace("FIELD", "\"dock\""));
        assert_eq!(
            lines(&wrong).len(),
            1,
            "{bases} {kind}: {:?}",
            wrong.lines()
        );
    }
    for kind in ["list[Kind]", "Made", "Other", "Kind | str"] {
        assert!(
            lines(&python("str, Enum", kind, "kind == \"dock\"")).is_empty(),
            "{kind}"
        );
    }
}

#[test]
fn a_schema_in_python_takes_its_list_from_an_enum() {
    let source = |value: &str| {
        format!(
            r#"
from enum import Enum
import anthropic
class Kind(str, Enum):
    SHIP = "ship"
    PORT = "port"
TOOLS = [{{"name": "save", "description": "s", "input_schema": {{"type": "object", "properties": {{"kind": {{"type": "string", "enum": [k.value for k in Kind]}}}}, "required": ["kind"]}}}}]
def save(args):
    if args["kind"] == "{value}":
        return ships()
    return ports()
def run(messages):
    response = anthropic.Anthropic().messages.create(model="m", tools=TOOLS, messages=messages)
    for block in response.content:
        if block.type == "tool_use" and block.name == "save":
            return save(block.input)
"#
        )
    };
    let right = compared(&[("a.py", &source("port"))]);
    assert_eq!((right.agree, right.lines()), (1, vec![]));
    assert_eq!(lines(&compared(&[("a.py", &source("dock"))])).len(), 1);
}
