//! Python tools that a class of a library makes from a function.

use super::compare_ecma::compared;

/// Tools that agree, faults, and what nobody can tell.
fn told(source: &str) -> (usize, usize, usize) {
    let found = compared(&[("a.py", source)]);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

const FROM_FUNCTION: &str = r#"from langchain_core.tools import StructuredTool
from langchain_openai import ChatOpenAI
from pydantic import BaseModel
class Input(BaseModel):
    berth: str
    note: str
def save(READ: str, note: str) -> str:
    return db.save(READ, note)
def plain(harbour: str, limit: int = 3) -> str:
    return db.find(harbour, limit)
tools = [StructuredTool.from_function(func=save, name="save_berth", description="b", args_schema=Input), StructuredTool.from_function(plain)]
llm = ChatOpenAI().bind_tools(tools)
"#;

#[test]
fn a_tool_made_from_a_function_and_a_schema() {
    assert_eq!(told(&FROM_FUNCTION.replace("READ", "berth")), (2, 0, 0));
    assert_eq!(told(&FROM_FUNCTION.replace("READ", "place")), (1, 1, 0));
    // Without a schema of its own the parameters are the fields.
    let source = FROM_FUNCTION.replace(", args_schema=Input", "");
    assert_eq!(told(&source.replace("READ", "place")), (2, 0, 0));
    // A function that the code does not show.
    let source = FROM_FUNCTION.replace("func=save", "func=load(\"save\")");
    assert_eq!(told(&source.replace("READ", "place")), (1, 0, 1));
}

const FROM_TEXT: &str = r#"
import json
from agents import Agent, FunctionTool

async def save(ctx, raw):
    args = json.loads(raw)
    return await store.save(args["READ"].strip(), args["note"].strip())

agent = Agent(name="a", tools=[FunctionTool(
    name="save_berth", description="b", on_invoke_tool=save,
    params_json_schema={"type": "object", "properties": {"berth": {"type": "string"}, "note": {"type": "string"}}, "required": ["berth", "note"]},
)])
"#;

#[test]
fn a_tool_whose_code_gets_the_text() {
    assert_eq!(told(&FROM_TEXT.replace("READ", "berth")), (1, 0, 0));
    assert_eq!(told(&FROM_TEXT.replace("READ", "place")), (0, 1, 0));
    let source = FROM_TEXT.replace("json.loads(raw)", "mended(raw)");
    assert_eq!(told(&source.replace("READ", "place")), (0, 0, 1));
}
