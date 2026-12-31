//! Tools as Python code describes them.

use super::{described, described_in_python, ends, lists};

#[test]
fn a_tool_for_anthropic_is_described_by_its_input_schema() {
    let source = r#"
TOOLS = [
    {
        "name": "get_order",
        "description": "Look up one order",
        "input_schema": {
            "type": "object",
            "properties": {"order_id": {"type": "string"}, "note": {"type": "string"}},
            "required": ["order_id"],
        },
    },
    {"name": "list_orders", "input_schema": {"type": "object", "properties": {}}},
]
"#;
    let found = ends(&[("a.py", source)]);
    assert_eq!(
        described(&found),
        [
            "get_order(note?, order_id) by code",
            "list_orders() by code"
        ]
    );
    assert_eq!(lists(&found), [["get_order", "list_orders"]]);
}

#[test]
fn a_tool_for_openai_is_described_under_function_or_flat() {
    let found = described_in_python(
        r#"
schema = {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"], "additionalProperties": False}
tools = [
    {"type": "function", "function": {"name": "a", "parameters": schema}},
    {"type": "function", "name": "b", "parameters": schema, "strict": True},
    {"type": "function", "function": {"name": "c"}},
    ChatCompletionToolParam(type="function", function=FunctionDefinition(name="d", parameters=schema)),
    dict(name="e", input_schema=schema),
]
"#
        .replacen('\n', "\nfrom openai.types.chat import ChatCompletionToolParam\nfrom openai.types.shared_params import FunctionDefinition\n", 1)
        .as_str(),
    );
    assert_eq!(
        found,
        [
            "a(id) by code",
            "b(id) by code",
            "c() by code",
            "d(id) by code",
            "e(id) by code"
        ]
    );
}

#[test]
fn a_choice_or_an_earlier_call_of_a_tool_describes_none() {
    let found = described_in_python(
        r#"
client.chat.completions.create(
    tools=[{"type": "function", "function": {"name": "a", "parameters": {"type": "object", "properties": {"b": {}}}}}],
    tool_choice={"type": "function", "function": {"name": "a"}},
    messages=[
        {"role": "assistant", "tool_calls": [{"id": "1", "type": "function", "function": {"name": "a", "arguments": "{}"}}]},
        {"role": "assistant", "content": [{"type": "tool_use", "id": "1", "name": "a", "input": {}}]},
    ],
)
requests.post(url, json={"name": "x", "parameters": {"type": "object"}})
"#
        .replacen('\n', "\nimport requests\n", 1)
        .as_str(),
    );
    assert_eq!(found, ["a(b?) by code"]);
}

#[test]
fn a_schema_that_allows_or_hides_more_fields_is_not_whole() {
    for schema in [
        r#"{"type": "object", "properties": {"b": {}, **more}}"#,
        r#"{"type": "object", "properties": {"b": {}, key: {}}}"#,
        r#"{"type": "object", "properties": {"b": {}}, "anyOf": []}"#,
    ] {
        let source = format!(r#"T = [{{"name": "a", "input_schema": {schema}}}]"#);
        assert_eq!(
            described_in_python(&source),
            ["a(b?, ...) by code"],
            "{schema}"
        );
    }
    // This one says so itself: that is a whole description.
    let open = r#"T = [{"name": "a", "input_schema": {"type": "object", "properties": {"b": {}}, "additionalProperties": True}}]"#;
    assert_eq!(described_in_python(open), ["a(b?) by code"]);
    // Fields that are added later count when the code shows them.
    let later = r#"
S = {"type": "object", "properties": {"b": {}}}
S["properties"]["c"] = {}
S["description"] = "x"
T = [{"name": "a", "input_schema": S}]
"#;
    assert_eq!(described_in_python(later), ["a(b?, c?, ...) by code"]);
}

#[test]
fn a_model_of_pydantic_describes_its_fields() {
    let model = r#"
import openai
from openai import pydantic_function_tool
from pydantic import BaseModel, Field
from typing import Optional, ClassVar

class Base(BaseModel):
    shop: str

class GetOrder(Base):
    """Look up one order."""
    model_config = ConfigDict(frozen=True)
    kind: ClassVar[str] = "x"
    order_id: str = Field(description="The order")
    needed: str = Field(..., description="Needed")
    note: str | None = None
    limit: int = Field(default=5)
    tags: list[str] = Field(default_factory=list)
    def total(self): return 1
"#;
    for (tool, name) in [
        ("openai.pydantic_function_tool(GetOrder)", "GetOrder"),
        (
            "pydantic_function_tool(GetOrder, name=\"get_order\")",
            "get_order",
        ),
        (
            r#"{"name": "get_order", "input_schema": GetOrder.model_json_schema()}"#,
            "get_order",
        ),
        (
            r#"{"name": "get_order", "input_schema": GetOrder.schema()}"#,
            "get_order",
        ),
    ] {
        assert_eq!(
            described_in_python(&format!("{model}\nTOOLS = [{tool}]")),
            [format!(
                "{name}(limit?, needed, note?, order_id, shop, tags?) by code"
            )],
            "{tool}"
        );
    }
    // Another name for a field, or a class of a package below it, hides what the model is told.
    for class in [
        "class M(BaseModel):\n    b: str = Field(alias=\"c\")",
        "class M(Other):\n    b: str",
    ] {
        let source = format!("from pydantic import BaseModel, Field\nfrom lib import Other\n{class}\nT = [{{\"name\": \"a\", \"input_schema\": M.model_json_schema()}}]");
        let found = described_in_python(&source);
        assert!(found[0].ends_with("...) by code"), "{class}: {found:?}");
    }
}

#[test]
fn a_function_that_is_the_tool_itself_cannot_differ() {
    let source = r#"
from anthropic import beta_tool
import anthropic

@beta_tool
def get_order(order_id: str) -> str:
    return load(order_id)

@anthropic.beta_async_tool(name="refund", description="x")
async def refund_order(order_id: str) -> str:
    return load(order_id)

runner = client.beta.messages.tool_runner(tools=[get_order, refund_order])
"#;
    let found = ends(&[("a.py", source)]);
    assert_eq!(
        described(&found),
        [
            "get_order(order_id) by itself(order_id!)",
            "refund(order_id) by itself(order_id!)"
        ]
    );
    assert_eq!(lists(&found), [["get_order", "refund"]]);
}

#[test]
fn a_function_with_a_schema_of_its_own_is_held_against_it() {
    let source = r#"
from anthropic import beta_tool
@beta_tool(input_schema={"type": "object", "properties": {"id": {}, "note": {}}, "required": ["id"]})
def get_order(order_id: str, note: str = "") -> str:
    return load(order_id)
"#;
    assert_eq!(
        described_in_python(source),
        ["get_order(id, note?) by itself(note?, order_id!)"]
    );
}

#[test]
fn a_dict_with_its_code_keeps_the_name_in_step_and_not_the_fields() {
    let tools = r#"
def load(args): return args["order_id"]
TOOLS = [{"name": "get_order", "input_schema": {"type": "object", "properties": {"id": {}}}, "handler": load}]
"#;
    // Without a call the name of the parameter says that it gets the arguments.
    let read = ["get_order(id?) by itself(order_id!)"];
    assert_eq!(described_in_python(tools), read);
    // Which way they go in here, only the call shows.
    let other = tools.replace("args", "row");
    assert_eq!(described_in_python(&other), ["get_order(id?) by itself()"]);
    let run = r#"
def run(block):
    if block.type == "tool_use":
        for tool in TOOLS:
            if tool["name"] == block.name:
                return tool["handler"](block.input)
"#;
    assert_eq!(
        described_in_python(&format!("{tools}{run}")),
        ["get_order(id?) by itself(order_id!)"]
    );
    let hidden = r#"TOOLS = [{"name": "a", "input_schema": {"type": "object"}, **more}]"#;
    assert_eq!(described_in_python(hidden), ["a() by ?"]);
}

#[test]
fn names_schemas_and_tools_are_followed_across_files() {
    let found = ends(&[
        (
            "app/names.py",
            "from enum import Enum\nclass Tool(str, Enum):\n    GET = \"get_order\"\nREFUND = \"refund_order\"",
        ),
        (
            "app/orders.py",
            "from . import names\nfrom .names import Tool\nGET = {\"name\": Tool.GET.value, \"input_schema\": {\"type\": \"object\"}}\nREFUND = {\"name\": names.REFUND, \"input_schema\": {\"type\": \"object\"}}",
        ),
        (
            "app/tools.py",
            "from app.orders import GET, REFUND\nBASE = [GET]\nTOOLS = [*BASE, REFUND]\nALL = BASE + [REFUND]",
        ),
    ]);
    assert_eq!(
        described(&found),
        ["get_order() by code", "refund_order() by code"]
    );
    assert_eq!(
        lists(&found),
        [
            vec!["get_order"],
            vec!["get_order", "refund_order"],
            vec!["get_order", "refund_order"],
            vec!["refund_order"]
        ]
    );
}

#[test]
fn a_tool_with_a_type_of_the_provider_is_run_elsewhere() {
    let found = described_in_python(
        r#"
TOOLS = [
    {"type": "web_search_20260209", "name": "web_search", "max_uses": 3},
    {"type": "web_search"},
    {"type": "custom", "name": "a", "input_schema": {"type": "object"}},
]
"#,
    );
    assert_eq!(found, ["web_search() by elsewhere", "a() by code"]);
}

#[test]
fn a_dict_that_only_looks_like_a_tool_is_none() {
    for source in [
        r#"X = [{"name": "a", "description": "b"}]"#,
        r#"X = [{"name": "a", "parameters": {"b": 1}}]"#,
        r#"X = [{"name": "a", "parameters": [1]}]"#,
        r#"X = [{"type": "object", "properties": {"name": {}}}]"#,
        r#"X = [{"type": "function", "name": "a"}]"#,
    ] {
        assert_eq!(described_in_python(source), [""; 0], "{source}");
    }
}

#[test]
fn a_name_that_is_made_at_run_time_is_named_as_not_read() {
    let found = ends(&[(
        "a.py",
        r#"X = [{"name": f"get_{kind}", "input_schema": {"type": "object"}}]"#,
    )]);
    assert_eq!(described(&found), [""; 0]);
    assert_eq!(found.unread.len(), 1);
    assert!(!found.unread[0].hides_code);
}
