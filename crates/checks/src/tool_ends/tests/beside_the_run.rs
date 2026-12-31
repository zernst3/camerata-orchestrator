//! What stands beside the code that runs a tool: another function that gets the arguments first,
//! and a field that only makes the model say yes.

use super::compare_ecma::{compared, lines};
use crate::tool_ends::compare::Compared;

/// Tools in a plain list, with a function that prepares the arguments before `run` gets them.
fn prepared(checks: &str, run: &str) -> Compared {
    let source = format!(
        r#"
import OpenAI from "openai";
function checked(args: any) {{ const {{ {checks} }} = args; if (!{checks}) {{ throw new Error("missing"); }} return {{ full: resolve({checks}) }}; }}
const edit = {{ name: "edit", description: "d",
  parameters: {{ type: "object", required: ["path", "text"], properties: {{ path: {{ type: "string" }}, text: {{ type: "string" }} }} }},
  prepare: async (args) => {{ const {{ full }} = checked(args); return {{ shown: full }}; }},
  run: async (args) => {run} }};
const all = [edit];
export const tools: OpenAI.ChatCompletionTool[] = all.map((tool) => ({{ type: "function", function: {{ name: tool.name, description: tool.description, parameters: tool.parameters }} }}));
export async function call(toolCall: OpenAI.ChatCompletionMessageToolCall) {{
  const tool = all.find((one) => one.name === toolCall.function.name);
  const args = JSON.parse(toolCall.function.arguments);
  if (tool.prepare) {{ show(await tool.prepare(args)); }}
  return tool.run(args);
}}
"#
    );
    compared(&[("a.ts", &source)])
}

fn never_read(found: &Compared) -> Vec<(String, bool)> {
    let never = found.unread.iter();
    let never = never.filter(|one| one.reason.contains("never reads"));
    never
        .map(|one| (one.reason.clone(), one.is_likely))
        .collect()
}

#[test]
fn what_runs_before_reads_as_well() {
    let found = prepared("path", "save(args.text)");
    assert_eq!(
        (found.agree, lines(&found), never_read(&found)),
        (1, vec![], vec![])
    );
    // It asks for another name than the model gives.
    let found = lines(&prepared("file", "save(args.text)"));
    assert!(found.len() == 1 && found[0].contains("file"), "{found:?}");
    // Nobody reads the text.
    let found = never_read(&prepared("path", "save(1)"));
    assert!(
        found.len() == 1 && found[0].0.contains("`text`"),
        "{found:?}"
    );
}

#[test]
fn a_field_with_one_value_is_a_yes() {
    let tool = |confirm: &str| {
        let source = format!(
            r#"
import {{ tool }} from "ai";
import {{ z }} from "zod";
export const drop = tool({{ description: "d", inputSchema: z.object({{ id: z.string(), confirm: {confirm} }}), execute: async ({{ id }}) => db.drop(id) }});
"#
        );
        never_read(&compared(&[("a.ts", &source)]))
    };
    for (confirm, is_likely) in [
        ("z.literal(true)", false),
        ("z.literal(\"yes\")", false),
        ("z.boolean()", true),
        ("z.enum([\"yes\", \"no\"])", true),
    ] {
        let found = tool(confirm);
        assert!(
            found.len() == 1 && found[0].1 == is_likely,
            "{confirm}: {found:?}"
        );
    }
}

#[test]
fn a_field_with_one_value_is_a_yes_in_python() {
    for (confirm, is_likely) in [("Literal[True]", false), ("bool", true)] {
        let source = format!(
            r#"
from typing import Literal
from mcp.server.fastmcp import FastMCP
mcp = FastMCP("a")
@mcp.tool()
def drop(id: str, confirm: {confirm}) -> str:
    return db.drop(id)
"#
        );
        let found = compared(&[("a.py", &source)]);
        let found = never_read(&found);
        assert!(
            found.iter().all(|one| one.1 == is_likely),
            "{confirm}: {found:?}"
        );
    }
}
