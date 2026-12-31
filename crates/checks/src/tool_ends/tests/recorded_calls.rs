//! A record of a call that has run already says nothing about the fields of the next one:
//! `{ name, args: { ...call.args, state }, result }`.

use super::compare_ecma::{compared, lines};

fn py(record: &str) -> usize {
    let source = format!(
        r#"
from typing import Dict, Optional
from langchain_core.tools import tool
from langchain_openai import ChatOpenAI

@tool
def outline(query: str, state: Optional[Dict] = None):
    """d"""
    return state["sources"], query.strip()

by_name = {{"outline": outline}}

async def node(messages, state):
    response = await ChatOpenAI(model="m").bind_tools([outline]).ainvoke(messages)
    for call in response.tool_calls:
        answer = await by_name[call["name"]].ainvoke(call["args"])
        save({record})
"#
    );
    lines(&compared(&[("a.py", &source)])).len()
}

fn ts(record: &str) -> usize {
    let source = format!(
        r#"
import {{ tool }} from "@langchain/core/tools";
import {{ ChatOpenAI }} from "@langchain/openai";
import {{ z }} from "zod";
const outline = tool(async ({{ query, state }}) => query.trim() + state.toLowerCase(), {{ name: "outline", description: "d", schema: z.object({{ query: z.string(), state: z.string().optional() }}) }});
const byName = {{ outline }};
export async function node(state) {{
  const response = await new ChatOpenAI({{ model: "m" }}).bindTools([outline]).invoke(state.messages);
  for (const call of response.tool_calls ?? []) {{
    const result = await byName[call.name].invoke(call);
    save({record});
  }}
}}
"#
    );
    lines(&compared(&[("a.ts", &source)])).len()
}

#[test]
fn a_call_with_its_result_sets_no_field_of_the_next_one() {
    assert_eq!(
        ts("{ name: call.name, args: { ...call.args, state }, result }"),
        1
    );
    assert_eq!(
        ts("{ name: call.name, args: { ...call.args, state }, output: result.text }"),
        1
    );
    // Without a result it may be a call that is still to come.
    assert_eq!(ts("{ name: call.name, args: { ...call.args, state } }"), 0);
    let args = r#""name": call["name"], "args": {**call["args"], "state": state}"#;
    assert_eq!(py(&format!(r#"{{{args}, "result": answer}}"#)), 1);
    assert_eq!(py(&format!("{{{args}}}")), 0);
}
