//! Code that runs tools in Python.

use super::{ends, run_in_python, runs};

/// The loop around the Anthropic SDK, with `body` run for each tool call `block`.
fn anthropic(body: &str) -> String {
    format!(
        r#"
import json, anthropic
client = anthropic.Anthropic()
def loop(messages, user):
    response = client.messages.create(model="m", max_tokens=900, messages=messages, tools=TOOLS)
    results = []
    for block in response.content:
        if block.type != "tool_use":
            continue
{}
        results.append({{"type": "tool_result", "tool_use_id": block.id, "content": json.dumps(result)}})
    return results
"#,
        indented(body, 8)
    )
}

/// The loop around OpenAI's chat completions, with `body` run for each `call`.
fn openai(body: &str) -> String {
    format!(
        r#"
import json
from openai import OpenAI
client = OpenAI()
def loop(messages, user):
    message = client.chat.completions.create(model="m", messages=messages, tools=TOOLS).choices[0].message
    for call in message.tool_calls or []:
{}
        messages.append({{"role": "tool", "tool_call_id": call.id, "content": str(result)}})
"#,
        indented(body, 8)
    )
}

fn indented(body: &str, by: usize) -> String {
    body.trim_matches('\n')
        .lines()
        .map(|line| format!("{:by$}{line}\n", ""))
        .collect()
}

#[test]
fn branches_on_the_name_run_the_tools_they_name() {
    let found = run_in_python(&openai(
        r#"
args = json.loads(call.function.arguments)
name = call.function.name
if name == "get_order":
    result = db.load(args["order_id"])
elif "refund_order" == name:
    result = db.refund(args["order_id"], args.get("reason", ""), args.get("note"))
elif name in ("a", "b"):
    result = args["c"]
else:
    result = f"no tool {name}"
"#,
    ));
    assert_eq!(
        found,
        [
            "get_order(order_id!)",
            "refund_order(note?, order_id!, reason?)",
            "a(c!)",
            "b(c!)"
        ]
    );
}

#[test]
fn a_match_on_the_name_or_on_the_block_runs_the_tool_of_each_case() {
    let on_name = run_in_python(
        &anthropic(
            r#"
match block.name:
    case "get_order":
        result = db.load(block.input["order_id"])
    case "a" | "b":
        result = block.input["c"]
    case Tool.GET:
        result = block.input["d"]
    case _:
        raise ValueError(block.name)
"#,
        )
        .replace("client = ", "class Tool:\n    GET = \"get\"\nclient = "),
    );
    assert_eq!(
        on_name,
        ["get_order(order_id!)", "a(c!)", "b(c!)", "get(d!)"]
    );
    let on_block = run_in_python(
        r#"
from anthropic.types import ToolUseBlock
def run(block):
    match block:
        case ToolUseBlock(name="get_order", input=args):
            return db.load(args["order_id"])
        case ToolUseBlock(name="refund_order", input={"order_id": order_id}):
            return db.refund(order_id)
"#,
    );
    assert_eq!(on_block, ["get_order(order_id!)", "refund_order()"]);
}

#[test]
fn a_function_call_of_the_responses_api_is_a_tool_call() {
    let found = run_in_python(
        r#"
import json
def loop(client, messages):
    response = client.responses.create(input=messages, tools=TOOLS)
    for item in response.output:
        if item.type == "function_call" and item.name == "get_order":
            args = json.loads(item.arguments)
            out = db.load(args["order_id"])
    calls = [i for i in response.output if i.type == "function_call"]
    for i, item in enumerate(calls):
        if item.name == "refund_order":
            out = db.refund(json.loads(item.arguments)["order_id"])
"#,
    );
    assert_eq!(found, ["get_order(order_id!)", "refund_order(order_id!)"]);
}

#[test]
fn a_tool_call_that_is_a_dict_is_read_by_its_keys() {
    let found = run_in_python(
        r#"
import json
def loop(message):
    for call in message.get("tool_calls", []):
        fn = call["function"]
        if fn["name"] == "get_order":
            db.load(json.loads(fn["arguments"])["order_id"])
def blocks(content):
    block = next((b for b in content if b["type"] == "tool_use"), None)
    name, args = block["name"], block["input"]
    if name == "refund_order":
        db.refund(args["order_id"])
"#,
    );
    assert_eq!(found, ["get_order(order_id!)", "refund_order(order_id!)"]);
}

#[test]
fn a_table_of_functions_runs_its_keys_across_files() {
    let table = "from .orders import get_order\nfrom . import refunds\nHANDLERS = {\"get_order\": get_order, \"refund_order\": refunds.refund, \"now\": lambda **_: 1}\nHANDLERS[\"later\"] = get_order";
    for run in [
        "result = HANDLERS[block.name](**block.input)",
        "handler = HANDLERS.get(block.name)\nif handler is None:\n    raise KeyError(block.name)\nresult = handler(**block.input)",
        "if block.name in HANDLERS:\n    result = HANDLERS[block.name](**block.input)",
        "if (handler := HANDLERS.get(block.name)):\n    result = handler(**block.input)",
    ] {
        let looped = anthropic(run).replace("import json", "from .table import HANDLERS\nimport json");
        let found = ends(&[
            ("app/loop.py", &looped),
            ("app/table.py", table),
            (
                "app/orders.py",
                "def get_order(order_id: str, note=None): return db.load(order_id)",
            ),
            (
                "app/refunds.py",
                "def refund(order_id, *, amount, **more): return db.refund(order_id, more[\"reason\"])",
            ),
        ]);
        assert_eq!(
            runs(&found),
            [
                "get_order(note?, order_id!)",
                "refund_order(amount!, order_id!, reason!)",
                "now()",
                "later(note?, order_id!)"
            ],
            "{run}"
        );
    }
}

#[test]
fn a_table_that_gives_the_arguments_as_one_dict_is_followed_into_its_functions() {
    let found = run_in_python(
        r#"
class Agent:
    def __init__(self):
        self.handlers = {"get_order": self.get_order, "refund_order": {"run": self.refund, "label": "x"}}
    def get_order(self, args, user):
        return db.load(args["order_id"], user)
    def refund(self, args, user):
        return self.really(args)
    def really(self, data):
        return db.refund(data["order_id"], data["amount"])
    def handle(self, block, user):
        if block.type == "tool_use":
            return self.handlers[block.name](block.input, user)
"#,
    );
    // The second entry holds its code under a key.
    assert_eq!(
        found,
        ["get_order(order_id!)", "refund_order(amount!, order_id!)"]
    );
}

#[test]
fn the_name_and_the_arguments_are_followed_into_the_function_that_runs_them() {
    let run = r#"
async def run_tool(name: str, args: dict, user=None):
    if name == "get_order":
        return await get_order(**args)
    if name == "refund_order":
        return await get_order(user=user, **args)
    return {"error": "unknown"}
async def get_order(order_id, user="x"): return order_id
"#;
    let source = anthropic("result = run_tool(block.name, args=block.input)");
    assert_eq!(
        run_in_python(&format!("{source}{run}")),
        ["get_order(order_id!, user?)", "refund_order(order_id!)"]
    );
}

#[test]
fn arguments_checked_by_a_model_need_its_required_fields() {
    let model = "from pydantic import BaseModel\nclass Args(BaseModel):\n    order_id: str\n    note: str = \"\"\nclient = ";
    for check in [
        "Args(**json.loads(call.function.arguments))",
        "Args.model_validate(json.loads(call.function.arguments))",
        "Args.model_validate_json(call.function.arguments)",
        "Args.parse_raw(call.function.arguments)",
    ] {
        let body = format!(
            "if call.function.name == \"get_order\":\n    data = {check}\n    result = db.load(data.order_id, data.note.strip())"
        );
        let source = openai(&body).replace("client = ", model);
        assert_eq!(
            run_in_python(&source),
            ["get_order(note?, order_id!)"],
            "{check}"
        );
    }
}

#[test]
fn a_field_the_code_can_do_without_says_so() {
    let found = run_in_python(&anthropic(
        r#"
args = block.input
if block.name == "a":
    result = [args.get("b"), args.get("c", 1), args.pop("d", None), args.pop("e")]
    if "f" in args:
        result = args["f"]
    try:
        result = args["g"]
    except KeyError:
        result = None
    try:
        result = args["h"]
    except Exception as error:
        result = str(error)
"#,
    ));
    assert_eq!(found, ["a(b?, c?, d?, e!, f?, g?, h!)"]);
}

#[test]
fn a_field_the_code_adds_itself_is_not_read_from_the_model() {
    for body in [
        "result = load({**block.input, \"user_id\": user.id})",
        "result = load({**block.input, **{\"user_id\": user.id}})",
        "result = load(dict(block.input, user_id=user.id))",
        "result = load(block.input | {\"user_id\": user.id})",
        "args = dict(block.input)\n    args[\"user_id\"] = user.id\n    result = load(args)",
        "args = block.input\n    args.update(user_id=user.id)\n    result = load(args)",
        "args = block.input\n    args.setdefault(\"user_id\", user.id)\n    result = load(args)",
        "args = block.input\n    sign(args, user)\n    result = load(args)",
        "result = spread(user_id=user.id, **block.input)",
        "args = {**block.input, \"user_id\": user.id}\n    result = spread(**args)",
    ] {
        let source = format!(
            "{}\ndef load(args): return db.load(args[\"order_id\"], args[\"user_id\"])\ndef spread(order_id, user_id): return db.load(order_id)\ndef sign(data, user): data[\"user_id\"] = user.id\n",
            anthropic(&format!("if block.name == \"a\":\n    {body}"))
        );
        assert_eq!(run_in_python(&source), ["a(order_id!)"], "{body}");
    }
    // What is added is not shown, so no field is known to come from the model.
    let hidden = anthropic("if block.name == \"a\":\n    args = {**block.input, **session}\n    result = args[\"user_id\"]");
    assert_eq!(run_in_python(&hidden), ["a()"]);
}

#[test]
fn code_that_runs_whatever_the_name_says_runs_any_name() {
    for body in [
        "result = globals()[block.name](**block.input)",
        "result = getattr(tools, block.name)(**block.input)",
        "result = getattr(self, f\"tool_{block.name}\")(**block.input)",
        "result = session.call_tool(block.name, block.input)",
        "result = session.call_tool(name=block.name, arguments=block.input)",
        "result = importlib.import_module(f\"tools.{block.name}\").run(block.input)",
        "tool = next(t for t in tools if t.name == block.name)\nresult = tool.run(block.input)",
        "for tool in tools:\n    if tool[\"name\"] == block.name:\n        result = tool[\"run\"](block.input)",
        "result = handle_elsewhere(block)",
        "table = {\"a\": lambda x: x[\"y\"], **others}\nresult = table[block.name](block.input)",
        "result = registry[block.name](block.input)",
        "result = registry.get(block.name)(block.input)",
    ] {
        let source = anthropic(body).replace("import json", "import importlib, json\nfrom lib import handle_elsewhere, others, registry, session, tools");
        let found = run_in_python(&source);
        assert!(found.contains(&"any name".to_string()), "{body}: {found:?}");
    }
}

#[test]
fn a_registry_that_is_filled_by_a_decorator_runs_any_name() {
    let source = format!(
        "REGISTRY = {{}}\ndef tool(name):\n    def add(f):\n        REGISTRY[name] = f\n        return f\n    return add\n@tool(\"a\")\ndef a(x): return x\n{}",
        anthropic("result = REGISTRY[block.name](**block.input)")
    );
    assert_eq!(run_in_python(&source), ["any name", "shows only"]);
}

#[test]
fn a_name_that_is_only_written_down_is_no_run_of_any_name() {
    let found = run_in_python(&anthropic(
        r#"
print("tool", block.name, block.input)
logger.info("tool %s %s", block.name, block.input)
counts[block.name] = counts.get(block.name, 0) + 1
label = {"a": "Looking", "b": "Refunding"}[block.name]
seen.append((block.name, block.input))
if block.name == "a":
    result = block.input["x"]
"#,
    ));
    assert_eq!(found, ["a(x!)"]);
}

#[test]
fn a_name_of_something_else_is_no_tool_call() {
    let found = run_in_python(
        r#"
def f(user, event):
    if event.type == "tool_use": pass
    if user.name == "admin": return user.input["x"]
"#,
    );
    assert_eq!(found, [""; 0]);
}

#[test]
fn a_check_that_turns_every_other_name_away_leaves_the_rest_to_one_tool() {
    let found = run_in_python(&anthropic(
        r#"
if block.name != "get_order":
    continue
result = db.load(block.input["order_id"])
"#,
    ));
    assert_eq!(found, ["get_order(order_id!)"]);
}

#[test]
fn a_branch_of_several_names_that_asks_again_shows_no_fields() {
    let found = run_in_python(&anthropic(
        r#"
if block.name in {"a", "b"}:
    result = block.input["c"] if block.name == "a" else block.input["d"]
"#,
    ));
    assert_eq!(found, ["a()", "b()", "a(c!)"]);
}

#[test]
fn a_file_that_cannot_be_read_in_full_is_named() {
    let found = ends(&[("a.py", "def f(:\n  tool_use =")]);
    assert_eq!(found.unread.len(), 1);
    assert!(found.unread[0].hides_code);
}
