//! Code that runs a tool of a library itself and puts a field of its own into the call:
//! `call["args"]["state"] = state`. The description lets the model leave it out, and the tool gets
//! it all the same.

use super::compare_ecma::{compared, lines};

fn told(file: &str, source: &str) -> (usize, usize, Vec<String>) {
    let found = compared(&[(file, source)]);
    let open = found.not_compared.iter().map(|one| one.reason.clone());
    (lines(&found).len(), found.agree, open.collect())
}

fn py(run: &str) -> (usize, usize, Vec<String>) {
    let run = run.replace('\n', "\n            ");
    let source = format!(
        r#"
from typing import Dict, Optional
from langchain_core.tools import tool
from langchain_openai import ChatOpenAI
from pydantic import BaseModel
class Input(BaseModel):
    query: str
    state: Optional[Dict] = None
@tool("outline", args_schema=Input)
async def outline(query, state):
    """d"""
    return state.get("sources", {{}}), query.strip()
class Agent:
    def __init__(self):
        self.tools = [outline]
        self.by_name = {{one.name: one for one in self.tools}}
    async def node(self, state):
        model = ChatOpenAI(model="m").bind_tools(self.tools)
        response = await model.ainvoke(state["messages"])
        for call in response.tool_calls:
            {run}
"#
    );
    told("a.py", &source)
}

fn ts(run: &str) -> (usize, usize, Vec<String>) {
    let source = format!(
        r#"
import {{ tool }} from "@langchain/core/tools";
import {{ ChatOpenAI }} from "@langchain/openai";
import {{ z }} from "zod";
const outline = tool(async ({{ query, state }}) => query.trim() + state.toLowerCase(), {{ name: "outline", description: "d", schema: z.object({{ query: z.string(), state: z.string().optional() }}) }});
const byName = {{ outline }};
export async function node(state) {{
  const response = await new ChatOpenAI({{ model: "m" }}).bindTools([outline]).invoke(state.messages);
  for (const call of response.tool_calls ?? []) {{ {run} }}
}}
"#
    );
    told("a.ts", &source)
}

fn is_open(found: &(usize, usize, Vec<String>)) -> bool {
    found.0 == 0 && found.2.len() == 1 && found.2[0].contains("sets `state` itself")
}

#[test]
fn the_code_sets_the_field() {
    for run in [
        "call[\"args\"][\"state\"] = state\nawait self.by_name[call[\"name\"]].ainvoke(call[\"args\"])",
        "args = call[\"args\"]\nargs[\"state\"] = state\nawait self.by_name[call[\"name\"]].ainvoke(args)",
        "await self.by_name[call[\"name\"]].ainvoke({**call[\"args\"], \"state\": state})",
        "await self.by_name[call[\"name\"]].ainvoke({**call, \"args\": {**call[\"args\"], \"state\": state}})",
        "call[\"args\"].update({\"state\": state})\nawait self.by_name[call[\"name\"]].ainvoke(call[\"args\"])",
        "await self.by_name[call[\"name\"]].ainvoke(dict(call[\"args\"], state=state))",
    ] {
        let found = py(run);
        assert!(is_open(&found), "{run}: {found:?}");
    }
    for run in [
        "call.args.state = state; await byName[call.name].invoke(call.args);",
        "await byName[call.name].invoke({ ...call.args, state });",
        "await byName[call.name].invoke({ ...call, args: { ...call.args, state } });",
    ] {
        let found = ts(run);
        assert!(is_open(&found), "{run}: {found:?}");
    }
}

/// The model gives the field, or nobody does.
#[test]
fn the_code_sets_nothing_or_another_field() {
    for run in [
        "await self.by_name[call[\"name\"]].ainvoke(call[\"args\"])",
        "call[\"args\"][\"other\"] = state\nawait self.by_name[call[\"name\"]].ainvoke(call[\"args\"])",
        "log({**call[\"args\"], \"state\": state})\nawait self.by_name[call[\"name\"]].ainvoke(call[\"args\"])",
    ] {
        assert_eq!(py(run).0, 1, "{run}");
    }
    for run in [
        "await byName[call.name].invoke(call);",
        "await byName[call.name].invoke({ ...call.args, other: 1 });",
    ] {
        assert_eq!(ts(run).0, 1, "{run}");
    }
}
