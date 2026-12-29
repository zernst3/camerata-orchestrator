//! Planted faults and their correct twins in Python, from the code to the result.

use super::compare_ecma::{compared, lines, open, silent};
use crate::tool_ends::compare::Compared;

pub(super) const TOOLS: &str = r#"
TOOLS = [
    {
        "name": "get_order",
        "description": "Look up one order",
        "input_schema": {"type": "object", "properties": {"order_id": {"type": "string"}, "note": {"type": "string"}}, "required": ["order_id"]},
    },
    {
        "name": "refund_order",
        "description": "Give the money back",
        "input_schema": {"type": "object", "properties": {"order_id": {"type": "string"}, "amount": {"type": "number"}}, "required": ["order_id", "amount"]},
    },
]
"#;

/// The loop around the SDK of Anthropic, which runs tools with the body `run`.
pub(super) fn anthropic(run: &str) -> String {
    format!(
        r#"
import json
from anthropic import Anthropic
from .tools import TOOLS
from . import orders, payments
client = Anthropic()
def answer(messages, user):
    response = client.messages.create(model="m", max_tokens=900, messages=messages, tools=TOOLS)
    results = []
    for block in response.content:
        if block.type == "tool_use":
            result = run_tool(block.name, block.input, user)
            results.append({{"type": "tool_result", "tool_use_id": block.id, "content": json.dumps(result)}})
    return results
def run_tool(name, args, user):
{run}
"#
    )
}

/// The same around the SDK of OpenAI.
fn openai(run: &str) -> String {
    format!(
        r#"
import json
from openai import OpenAI
from .tools import TOOLS
from . import orders, payments
client = OpenAI()
def answer(messages, user):
    # The same tools in the shape this SDK takes.
    tools = [{{"type": "function", "function": {{"name": t["name"], "parameters": t["input_schema"]}}}} for t in TOOLS]
    message = client.chat.completions.create(model="m", messages=messages, tools=tools).choices[0].message
    for call in message.tool_calls or []:
        result = run_tool(call.function.name, json.loads(call.function.arguments), user)
        messages.append({{"role": "tool", "tool_call_id": call.id, "content": json.dumps(result)}})
    return messages
def run_tool(name, args, user):
{run}
"#
    )
}

const BRANCHES: &str = r#"
    if name == "get_order":
        return orders.load(args["order_id"])
    elif name == "refund_order":
        return payments.refund(args["order_id"], args["amount"])
    return {"error": f"unknown tool {name}"}
"#;

const TABLE: &str = r#"
    handlers = {"get_order": orders.get_order, "refund_order": payments.refund_order}
    return handlers[name](**args)
"#;

const ORDERS: &str =
    "from db import store\ndef load(key): return store.get(key)\ndef get_order(order_id, note=None): return store.get(order_id)";
const PAYMENTS: &str =
    "from db import store\ndef refund(key, amount): return store.refund(key, amount)\ndef refund_order(order_id, amount): return store.refund(order_id, amount)";

fn files(run: &str, tools: &str, orders: &str) -> Vec<Compared> {
    [anthropic(run), openai(run)]
        .iter()
        .map(|looped| {
            compared(&[
                ("app/tools.py", tools),
                ("app/loop.py", looped),
                ("app/orders.py", orders),
                ("app/payments.py", PAYMENTS),
            ])
        })
        .collect()
}

/// The results for the tools above and one way to run them, with each of the two SDKs.
fn with(run: &str) -> Vec<Compared> {
    files(run, TOOLS, ORDERS)
}

#[test]
fn both_ends_that_say_the_same_are_silent() {
    for run in [BRANCHES, TABLE] {
        for found in with(run) {
            silent(&found, 2);
        }
    }
}

#[test]
fn a_field_read_under_another_name_is_a_difference() {
    let run = BRANCHES.replace(
        "orders.load(args[\"order_id\"])",
        "orders.load(args[\"id\"])",
    );
    for found in with(&run) {
        assert_eq!(
            lines(&found),
            ["get_order needs id [order_id] app/tools.py:3 app/loop.py:18"]
        );
    }
}

#[test]
fn a_function_that_takes_a_field_under_another_name_is_a_difference() {
    let orders = "def get_order(id, note=None): return id";
    for found in files(TABLE, TOOLS, orders) {
        assert_eq!(
            lines(&found),
            ["get_order needs id [order_id] app/tools.py:3 app/orders.py:1"]
        );
    }
}

#[test]
fn a_tool_missing_from_the_table_is_a_difference() {
    let run = TABLE.replace(", \"refund_order\": payments.refund_order", "");
    for found in with(&run) {
        assert_eq!(
            lines(&found),
            ["nothing runs refund_order [-] app/tools.py:8 app/loop.py:18"]
        );
    }
    let renamed = TABLE.replace("\"refund_order\":", "\"refund\":");
    for found in with(&renamed) {
        assert_eq!(
            lines(&found),
            ["nothing runs refund_order [refund] app/tools.py:8 app/loop.py:18"]
        );
    }
}

#[test]
fn a_field_the_code_can_do_without_is_silent() {
    let run = BRANCHES.replace(
        "orders.load(args[\"order_id\"])",
        "orders.load(args[\"order_id\"], args.get(\"shop\"), args.get(\"note\"))",
    );
    for found in with(&run) {
        silent(&found, 2);
        assert_eq!(found.notes.len(), 1);
    }
}

#[test]
fn a_user_the_code_adds_is_silent() {
    let orders = "def get_order(order_id, user, note=None): return order_id";
    for call in [
        "orders.get_order(user=user, **args)",
        "orders.get_order(**args, user=user)",
        "orders.get_order(**{**args, \"user\": user})",
    ] {
        let run = BRANCHES.replace("orders.load(args[\"order_id\"])", call);
        for found in files(&run, TOOLS, orders) {
            silent(&found, 2);
        }
    }
    // Without it the model would have to give a user nobody told it about.
    let run = BRANCHES.replace(
        "orders.load(args[\"order_id\"])",
        "orders.get_order(**args)",
    );
    for found in files(&run, TOOLS, orders) {
        assert_eq!(
            lines(&found),
            ["get_order needs user [-] app/tools.py:3 app/orders.py:1"]
        );
    }
}

#[test]
fn a_name_through_a_constant_agrees() {
    let tools = TOOLS.replace("\"name\": \"get_order\"", "\"name\": GET_ORDER");
    let tools = format!("from .names import GET_ORDER\n{tools}");
    let run = BRANCHES.replace("name == \"get_order\"", "name == names.GET_ORDER");
    let looped = anthropic(&run).replace("import orders,", "import names, orders,");
    let found = compared(&[
        ("app/names.py", "GET_ORDER = \"get_order\""),
        ("app/tools.py", &tools),
        ("app/loop.py", &looped),
        ("app/orders.py", ORDERS),
        ("app/payments.py", PAYMENTS),
    ]);
    silent(&found, 2);
}

#[test]
fn a_model_for_both_ends_agrees_and_one_that_differs_is_a_difference() {
    let source = |run: &str| {
        format!(
            r#"
import json, openai
from pydantic import BaseModel
class GetOrder(BaseModel):
    order_id: str
class Refund(BaseModel):
    order_id: str
    amount: float
tools = [openai.pydantic_function_tool(GetOrder, name="get_order"), openai.pydantic_function_tool(Refund)]
def answer(client, messages):
    message = client.chat.completions.create(messages=messages, tools=tools).choices[0].message
    for call in message.tool_calls or []:
        raw = call.function.arguments
        if call.function.name == "get_order":
            load(GetOrder.model_validate_json(raw).order_id)
        elif call.function.name == "Refund":
            {run}
"#
        )
    };
    let good = source("refund(Refund.model_validate_json(raw))");
    silent(&compared(&[("a.py", &good)]), 2);
    let bad = source("refund(json.loads(raw)[\"total\"])");
    assert_eq!(
        lines(&compared(&[("a.py", &bad)])),
        ["Refund needs total [-] a.py:9 a.py:17"]
    );
}

#[test]
fn a_tool_that_is_its_own_function_is_silent() {
    let source = r#"
from anthropic import Anthropic, beta_tool
@beta_tool
def get_order(order_id: str) -> str:
    """Look up one order."""
    return load(order_id)
def answer(messages):
    return Anthropic().beta.messages.tool_runner(messages=messages, tools=[get_order]).until_done()
"#;
    silent(&compared(&[("a.py", source)]), 1);
}

#[test]
fn a_name_that_may_run_elsewhere_leaves_the_tool_open() {
    let short = BRANCHES.replace(
        "    elif name == \"refund_order\":\n        return payments.refund(args[\"order_id\"], args[\"amount\"])\n",
        "",
    );
    let dynamic = short.replace(
        "    return {\"error\": f\"unknown tool {name}\"}",
        "    return getattr(payments, name)(**args)",
    );
    for found in with(&dynamic) {
        let open = open(&found);
        assert_eq!(open.len(), 1, "{open:?}");
        assert!(open[0].starts_with("refund_order: "), "{open:?}");
    }
    let mentioned = format!("{PAYMENTS}\nLATE = {{\"refund_order\"}}");
    let found = compared(&[
        ("app/tools.py", TOOLS),
        ("app/loop.py", &anthropic(&short)),
        ("app/orders.py", ORDERS),
        ("app/payments.py", &mentioned),
    ]);
    assert_eq!(
        open(&found),
        ["refund_order: the name also stands in app/payments.py:4, where nothing is seen to run it"]
    );
    // The twin: nobody names it.
    for found in with(&short) {
        assert_eq!(
            lines(&found),
            ["nothing runs refund_order [-] app/tools.py:8 app/loop.py:17"]
        );
    }
}

#[test]
fn one_language_may_describe_what_the_other_runs() {
    let page = |name: &str| {
        format!(
            r#"
export function onCall(block) {{
  if (block.type !== "tool_use") return;
  switch (block.name) {{
    case "get_order": return show(block.input.order_id.trim());
    case "{name}": return show(block.input.order_id.trim(), block.input.amount);
  }}
}}
"#
        )
    };
    silent(
        &compared(&[
            ("api/tools.py", TOOLS),
            ("web/calls.ts", &page("refund_order")),
        ]),
        2,
    );
    assert_eq!(
        lines(&compared(&[
            ("api/tools.py", TOOLS),
            ("web/calls.ts", &page("refund"))
        ])),
        ["nothing runs refund_order [refund] api/tools.py:8 web/calls.ts:5"]
    );
}

/// Correct code of many shapes. Each of the two tools is run and gets what it needs.
#[test]
fn correct_code_of_other_shapes_is_no_difference() {
    let shapes = [
        // A decorator gives the user.
        (
            "@with_user\ndef get_order(user, order_id): return user.load(order_id)\ndef refund_order(order_id, amount): return order_id",
            "HANDLERS = {\"get_order\": get_order, \"refund_order\": refund_order}",
            "HANDLERS[name](**args)",
        ),
        // Only `**more`.
        (
            "def get_order(**more): return load(more[\"order_id\"], more.get(\"note\"))\ndef refund_order(**more): return more[\"order_id\"], more[\"amount\"]",
            "HANDLERS = dict(get_order=get_order, refund_order=refund_order)",
            "HANDLERS[name](**args)",
        ),
        // Functions with one value fixed, and a small function around another.
        (
            "import functools\ndef get_order(order_id, user): return order_id\ndef refund_order(order_id, amount, user): return order_id",
            "HANDLERS = {\"get_order\": functools.partial(get_order, user=1), \"refund_order\": lambda **a: refund_order(user=2, **a)}",
            "HANDLERS[name](**args)",
        ),
        // The user comes first, by its place.
        (
            "def get_order(user, order_id, note=None): return order_id\ndef refund_order(user, order_id, amount): return order_id",
            "HANDLERS = {\"get_order\": get_order, \"refund_order\": refund_order}",
            "HANDLERS[name](user, **args)",
        ),
        // Objects that run themselves.
        (
            "class GetOrder:\n    def run(self, order_id): return order_id\nclass Refund(GetOrder):\n    def run(self, order_id, amount): return order_id",
            "HANDLERS = {\"get_order\": GetOrder(), \"refund_order\": Refund()}",
            "HANDLERS[name].run(**args)",
        ),
        // What is inside a field is no field of the tool.
        (
            "def get_order(args): return args[\"order_id\"][\"number\"], args[\"order_id\"].text\ndef refund_order(args): return [args[k] for k in (\"order_id\", \"amount\")]",
            "HANDLERS = {\"get_order\": get_order, \"refund_order\": refund_order}",
            "HANDLERS[name](args)",
        ),
        // Only what the function takes is handed on.
        (
            "import inspect\ndef get_order(order_id, user=None): return order_id\ndef refund_order(order_id, amount, user): return order_id",
            "HANDLERS = {\"get_order\": get_order, \"refund_order\": refund_order}",
            "HANDLERS[name](**{k: v for k, v in {**args, \"user\": user}.items() if k in inspect.signature(HANDLERS[name]).parameters})",
        ),
        (
            "async def get_order(order_id): return order_id\nasync def refund_order(order_id, amount): return order_id",
            "HANDLERS = {\"get_order\": get_order, \"refund_order\": refund_order}",
            "asyncio.run(asyncio.wait_for(HANDLERS[name](**args), 5))",
        ),
    ];
    for (functions, table, run) in shapes {
        let run = format!("    return {run}\n");
        for looped in [anthropic(&run), openai(&run)] {
            let looped = looped.replace("client = ", &format!("{functions}\n{table}\nclient = "));
            let found = compared(&[("app/tools.py", TOOLS), ("app/loop.py", &looped)]);
            assert_eq!(lines(&found), [""; 0], "{functions}\n{table}");
        }
    }
}

#[test]
fn an_agent_that_is_a_class_is_read_and_two_agents_keep_their_own_tools() {
    let agent = |class: &str, tool: &str, field: &str, read: &str| {
        format!(
            r#"
import asyncio
from anthropic import AsyncAnthropic
class {class}:
    TOOLS = [
        {{"name": "{tool}", "input_schema": {{"type": "object", "properties": {{"{field}": {{}}}}, "required": ["{field}"]}}}},
        {{"name": "{tool}_later", "input_schema": {{"type": "object", "properties": {{}}}}}},
    ]
    def __init__(self, user):
        self.user = user
        self.client = AsyncAnthropic()
        self.table = {{"{tool}": self.first, "{tool}_later": self.later}}
    async def first(self, args):
        return await self.user.load(args["{read}"])
    async def later(self, args):
        return "later"
    async def _run(self, block):
        try:
            return await self.table[block.name](block.input)
        except Exception as error:
            return str(error)
    async def answer(self, messages):
        response = await self.client.messages.create(messages=messages, tools=self.TOOLS)
        blocks = [b for b in response.content if b.type == "tool_use"]
        return await asyncio.gather(*[self._run(b) for b in blocks])
"#
        )
    };
    let one = agent("Orders", "get_order", "order_id", "order_id");
    let two = agent("Stock", "get_item", "item_id", "item_id");
    silent(&compared(&[("app/one.py", &one), ("app/two.py", &two)]), 4);
    let wrong = agent("Stock", "get_item", "item_id", "sku");
    assert_eq!(
        lines(&compared(&[("app/one.py", &one), ("app/two.py", &wrong)])),
        ["get_item needs sku [item_id] app/two.py:6 app/two.py:14"]
    );
}
