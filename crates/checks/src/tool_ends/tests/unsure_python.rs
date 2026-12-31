//! What Python does with a tool call that the reader does not understand: no difference is claimed
//! then, and the line is named. Each has a twin that stays certain.

use super::compare_ecma::{compared, is_open, silent};
use super::compare_python::{anthropic, TOOLS};
use crate::tool_ends::compare::Compared;
use crate::tool_ends::reasons::TOOLS_NOT_SHOWN;

fn with(run: &str) -> Compared {
    let body: String = run.lines().map(|l| format!("    {l}\n")).collect();
    compared(&[("app/tools.py", TOOLS), ("app/loop.py", &anthropic(&body))])
}

#[track_caller]
fn missing_is_open(run: &str) {
    let found = with(run);
    assert!(found.differences.is_empty(), "{run}: {:#?}", found.lines());
    let said = found.lines();
    let line = said.iter().find(|l| l.contains("`refund_order`"));
    let line = line.unwrap_or_else(|| panic!("{run}: nothing said, {said:#?}"));
    assert!(line.starts_with("Can't tell"), "{run}: {line}");
    assert!(line.contains("app/loop.py:"), "{run}: {line}");
}

#[track_caller]
fn missing_is_certain(run: &str) {
    let found = with(run);
    let tools: Vec<_> = found.differences.iter().map(|d| d.tool.as_str()).collect();
    assert_eq!(tools, ["refund_order"], "{run}: {:#?}", found.lines());
}

#[track_caller]
fn first_is_open(found: &Compared, part: &str) {
    assert!(found.differences.is_empty(), "{part}: {:#?}", found.lines());
    let said = found.lines();
    let is_said = |l: &String| {
        (is_open(l) || l.starts_with("Worth knowing"))
            && l.contains("`get_order`")
            && l.contains(part)
    };
    assert!(said.iter().any(is_said), "{part}: {said:#?}");
}

const FIRST: &str = "if name == \"get_order\":\n    return db.load(args[\"order_id\"])";

#[test]
fn code_that_runs_for_every_other_name_may_run_the_missing_one() {
    for rest in [
        "else:\n    return refund()",
        "return refund()",
        "return refund(args[\"order_id\"])",
        "elif name.startswith(\"refund\"):\n    return refund()",
        "if name in MONEY:\n    return httpx.post(\"/pay/\" + name, json=args)",
        "if any(t[\"name\"] == name for t in MONEY):\n    return pay()",
        "return registry.run(name)",
        "JOBS.put((name, args))",
        "url = f\"https://tools.internal/{name}\"\nreturn httpx.get(url)",
        "is_money = name.endswith(\"_order\")\nif is_money:\n    return pay()",
        "if name == \"find_order\" or user.is_admin:\n    return pay(args)",
        "self.last = args",
        "return getattr(payments, name)()",
        "return globals()[f\"run_{name}\"](args)",
        "match name:\n    case \"find_order\":\n        return find()\n    case _:\n        return pay()",
    ] {
        missing_is_open(&format!("{FIRST}\n{rest}"));
    }
    for run in [
        "handlers = {\"get_order\": lambda a: db.load(a[\"order_id\"])}\nreturn handlers.get(name, fallback)(args)",
        "handlers = {\"get_order\": lambda a: db.load(a[\"order_id\"])}\nreturn (handlers.get(name) or fallback)(args)",
        "handlers = {\"get_order\": lambda a: db.load(a[\"order_id\"])}\nhandler = handlers.get(name)\nif handler is None:\n    handler = fallback\nreturn handler(args)",
        "return db.load(args[\"order_id\"]) if name == \"get_order\" else refund()",
        "if name != \"get_order\":\n    return refund()\nreturn db.load(args[\"order_id\"])",
    ] {
        missing_is_open(run);
    }
}

#[test]
fn code_for_every_other_name_that_only_says_so_runs_nothing() {
    for rest in [
        "",
        "raise ValueError(f\"unknown tool {name}\")",
        "return {\"error\": f\"unknown tool {name}\"}",
        "print(\"unknown\", name, args)\nreturn \"unknown tool\"",
        "logger.error(\"unknown tool %s %s\", name, args)\nraise UnknownTool(name)",
        "return json.dumps({\"error\": \"unknown\", \"name\": name})",
        "return \"unknown tool: \" + name",
    ] {
        missing_is_certain(&format!("{FIRST}\n{rest}"));
    }
    for run in [
        "if name not in (\"get_order\",):\n    return \"unknown\"\nreturn db.load(args[\"order_id\"])",
        "handlers = {\"get_order\": lambda a: db.load(a[\"order_id\"])}\nif name not in handlers:\n    raise ValueError(name)\nreturn handlers[name](args)",
        "handlers = {\"get_order\": lambda a: db.load(a[\"order_id\"])}\nhandler = handlers.get(name)\nif not handler:\n    return {\"error\": name}\nreturn handler(args)",
        "is_first = name == \"get_order\"\nif is_first:\n    return db.load(args[\"order_id\"])",
        "match name:\n    case \"get_order\":\n        return db.load(args[\"order_id\"])\n    case _:\n        raise ValueError(name)",
    ] {
        missing_is_certain(run);
    }
}

#[test]
fn keys_the_app_adds_and_does_not_show_leave_the_fields_open() {
    for add in [
        "full = {**args, **user}",
        "full = dict(args, **user)",
        "args.update(user)\nfull = args",
        "for key in KEYS:\n    args[key] = user[key]\nfull = args",
        "full = args\nif user.old:\n    full = upgrade(user)",
        "full = enrich(args, user)",
        "full = args | user",
    ] {
        let run = format!(
            "{add}\nif name == \"get_order\":\n    return db.load(full[\"user_id\"])\nif name == \"refund_order\":\n    return pay(1)"
        );
        first_is_open(&with(&run), "app/loop.py:");
    }
    // In a call that takes the arguments apart.
    let run = |call: &str| {
        format!("if name == \"get_order\":\n    return load({call})\nif name == \"refund_order\":\n    return pay(args[\"order_id\"], args[\"amount\"])\ndef load(order_id, user_id): return order_id")
    };
    first_is_open(&with(&run("**args, **user")), "app/loop.py:");
    silent(&with(&run("user_id=user, **args")), 2);
    assert_eq!(with(&run("**args")).differences.len(), 1);
}

#[test]
fn a_name_given_beside_the_arguments_is_no_field_of_what_takes_the_rest() {
    let run = |call: &str| {
        format!("if name == \"get_order\":\n    return load({call})\nif name == \"refund_order\":\n    return pay(args[\"order_id\"], args[\"amount\"])\ndef load(**more): return db.load(more[\"order_id\"], more[\"user\"])")
    };
    silent(&with(&run("user=user, **args")), 2);
    assert_eq!(with(&run("**args")).differences.len(), 1);
}

#[test]
fn a_class_that_does_more_than_hold_the_fields_leaves_them_open() {
    let source = |class: &str| {
        format!(
            r#"
from dataclasses import dataclass, field
from pydantic import BaseModel, model_validator
{class}
TOOLS = [{{"name": "get_order", "input_schema": {{"type": "object", "properties": {{"order_id": {{"type": "string"}}}}, "required": ["order_id"]}}}}]
def answer(client, messages):
    response = client.messages.create(messages=messages, tools=TOOLS)
    for block in response.content:
        if block.type == "tool_use" and block.name == "get_order":
            save(Order(**block.input))
"#
        )
    };
    let one = |class: &str| compared(&[("a.py", &source(class))]);
    silent(
        &one("@dataclass\nclass Order:\n    order_id: str\n    total: float = field(init=False)"),
        1,
    );
    silent(
        &one("@dataclass\nclass Order:\n    order_id: str\n    total: float = field(default=1)"),
        1,
    );
    silent(&one("class Order(BaseModel):\n    order_id: str\n    @model_validator(mode=\"after\")\n    def check(self): return self"), 1);
    // What its own `__init__` reads counts, and not the fields it lists.
    silent(&one("class Order:\n    id: str\n    def __init__(self, **data): self.id = data[\"order_id\"]"), 1);
    for class in [
        "class Order(BaseModel):\n    id: str\n    @model_validator(mode=\"before\")\n    @classmethod\n    def names(cls, data): return {\"id\": data[\"order_id\"]}",
        "class Order(BaseModel):\n    id: str\n    @root_validator(pre=True)\n    def names(cls, data): return {\"id\": data[\"order_id\"]}",
        "class Order:\n    id: str\n    def __init__(self, **data): self.id = convert(data)",
        "class Order(BaseModel):\n    id: str\n    class Config:\n        alias_generator = order_id",
        "@renames\nclass Order(BaseModel):\n    id: str",
    ] {
        let found = one(class);
        assert!(found.differences.is_empty(), "{class}: {:#?}", found.lines());
        assert_eq!(found.agree, 0, "{class}");
        assert!(!found.lines().is_empty(), "{class}");
    }
    let found = one("class Order(BaseModel):\n    id: str");
    assert_eq!(found.differences.len(), 1, "{:#?}", found.lines());
}

#[test]
fn a_part_that_is_not_read_never_agrees() {
    let run = |functions: &str, handler: &str| {
        with(&format!(
            "{functions}\nhandlers = {{\"get_order\": {handler}, \"refund_order\": lambda a: pay(a[\"order_id\"], a[\"amount\"])}}\nreturn handlers[name](args)"
        ))
    };
    for (functions, handler) in [
        ("def load(a): return a[\"order_id\"]", "retry(load)"),
        ("@audited\ndef load(a): return a[\"order_id\"]", "load"),
        ("", "db.load"),
    ] {
        let found = run(functions, handler);
        assert_eq!(found.agree, 1, "{handler}: {:#?}", found.lines());
        first_is_open(&found, "app/loop.py:");
    }
    let found = with(
        "if name == \"get_order\":\n    return httpx.post(\"/orders\", json=args)\nif name == \"refund_order\":\n    return pay(args[\"order_id\"], args[\"amount\"])",
    );
    assert_eq!(found.agree, 1);
    first_is_open(&found, "app/loop.py:");
}

#[test]
fn a_field_the_model_must_give_and_nobody_reads_is_said() {
    let run = |load: &str| {
        with(&format!(
            "if name == \"get_order\":\n{load}\nif name == \"refund_order\":\n    return pay(args[\"order_id\"], args[\"amount\"])"
        ))
    };
    let found = run("    return db.all()");
    assert_eq!(found.agree, 1);
    first_is_open(&found, "`order_id`");
    // Without `id` it always gives up, and the model never gives one.
    let always = "    key = args.get(\"id\")\n    if not key:\n        return \"id is required\"\n    return db.load(key)";
    assert_eq!(run(always).differences.len(), 1);
}

#[test]
fn an_object_that_runs_the_tool_is_followed_into_its_class() {
    let run = |field: &str| {
        with(&format!(
            "class Load:\n    def run(self, args): return db.load(args[\"{field}\"])\nclass Pay:\n    def run(self, args): return pay(args[\"order_id\"], args[\"amount\"])\nall_tools = {{\"get_order\": Load(), \"refund_order\": Pay()}}\nreturn all_tools[name].run(args)"
        ))
    };
    silent(&run("order_id"), 2);
    assert_eq!(run("id").differences.len(), 1);
}

#[test]
fn a_list_or_a_library_that_is_not_read_is_named() {
    for (source, part) in [
        ("from langchain_core.tools import tool\n@tool\ndef now(): return 1", "`langchain_core`"),
        ("from mcp.server.lowlevel import Server\nserver = Server(\"shop\")", "`mcp`"),
        ("from google import genai\nclient = genai.Client()", "`google.genai`"),
        ("import boto3\nboto3.client(\"bedrock-runtime\").converse(toolConfig=CONFIG)", "`boto3`"),
        ("from brand_new_agents import Agent\nAgent(tools=[now])", "`brand_new_agents`"),
        ("import anthropic, json\nanthropic.Anthropic().messages.create(tools=json.load(open(\"tools.json\")))", "list of tools"),
    ] {
        let said = compared(&[("app/a.py", source)]).lines();
        assert_eq!(said.len(), 1, "{part}: {said:#?}");
        assert!(said[0].contains(part) && said[0].contains("app/a.py:"), "{said:#?}");
    }
    assert_eq!(
        compared(&[("app/a.py", "import openai, boto3\nboto3.client(\"s3\")")]).lines(),
        [""; 0]
    );
}

#[test]
fn an_entry_of_a_list_that_is_no_tool_the_reader_knows_is_named() {
    let named = |list: &str| {
        let source = format!(
            "import anthropic\nfrom made import make_tool, OTHERS\nclient = anthropic.Anthropic()\nown = {{\"name\": \"get_order\", \"input_schema\": {{\"type\": \"object\", \"properties\": {{}}}}}}\ndef ask(messages): return client.messages.create(messages=messages, tools={list})"
        );
        let found = compared(&[("a.py", source.as_str())]);
        found
            .not_read
            .iter()
            .any(|one| one.reason == TOOLS_NOT_SHOWN)
    };
    assert!(!named("[own]") && !named("None"));
    for list in [
        "[make_tool(\"a\")]",
        "[own, make_tool(\"a\")]",
        "[own, *OTHERS]",
        "[own] + OTHERS",
        "OTHERS",
    ] {
        assert!(named(list), "{list}");
    }
}

#[test]
fn a_text_made_from_the_arguments_is_followed_to_where_it_goes() {
    let run = |then: &str| {
        with(&format!(
            "label = f\"Order {{args}}\"\n{then}\nif name == \"get_order\":\n    return db.load(args[\"order_id\"])\nif name == \"refund_order\":\n    return pay(args[\"order_id\"], args[\"amount\"])"
        ))
    };
    // Whoever gets it and gives nothing back takes no field out of it.
    for then in ["print(label)", "post(label)", "post(label.strip())"] {
        silent(&run(then), 2);
    }
    for then in [
        "sent = post(label)",
        "both = [args]\npost(both[0])",
        "for one in [args]:\n    post(one)",
    ] {
        first_is_open(&run(then), "app/loop.py:");
    }
}

#[test]
fn a_field_that_one_of_two_descriptions_needs_and_nobody_reads_is_open() {
    let run = "    if name == \"get_order\":\n        return db.load(args[\"order_id\"])\n    if name == \"refund_order\":\n        return pay(args[\"order_id\"], args[\"amount\"])\n";
    let old = "OLD = [{\"name\": \"get_order\", \"input_schema\": {\"type\": \"object\", \"properties\": {\"order_id\": {\"type\": \"string\"}, \"shop\": {\"type\": \"string\"}}, \"required\": [\"order_id\", \"shop\"]}}]";
    let tools = format!("{TOOLS}\n{old}\n");
    let found = compared(&[("app/tools.py", &tools), ("app/loop.py", &anthropic(run))]);
    first_is_open(&found, "`shop`");
    assert_eq!(found.agree, 1, "{:#?}", found.lines());
}

/// The result for a branch of `get_order` with `body`, `refund_order` being right.
fn first(body: &str) -> Compared {
    let body = body.replace('\n', "\n    ");
    with(&format!("if name == \"get_order\":\n    {body}\nif name == \"refund_order\":\n    return pay(args[\"order_id\"], args[\"amount\"])"))
}

#[test]
fn a_field_that_the_app_puts_in_is_none_the_model_must_give() {
    for add in [
        "args |= {\"user_id\": user.id}",
        "args = args | {\"user_id\": user.id}",
        "args |= dict(user_id=user.id)",
    ] {
        let found = first(&format!(
            "{add}\nreturn db.load(args[\"order_id\"], args[\"user_id\"])"
        ));
        silent(&found, 2);
        let found = first(&format!("{add}\nreturn db.load(args[\"id\"])"));
        assert_eq!(found.differences.len(), 1, "{add}: {:#?}", found.lines());
    }
    let found = first("args |= session\nreturn db.load(args[\"order_id\"], args[\"user_id\"])");
    first_is_open(&found, "app/loop.py:");
}

#[test]
fn an_old_field_read_only_where_the_described_one_is_missing_is_no_difference() {
    for read in [
        "db.load(args[\"order_id\"] if \"order_id\" in args else args[\"id\"])",
        "db.load(args[\"id\"] if \"order_id\" not in args else args[\"order_id\"])",
        "db.load(args.get(\"order_id\") or args[\"id\"])",
        "if \"order_id\" in args:\n    db.load(args[\"order_id\"])\nelse:\n    db.load(args[\"id\"])",
        "if \"order_id\" in args:\n    return db.load(args[\"order_id\"])\ndb.load(args[\"id\"])",
        "key = args.get(\"order_id\")\nif key is None:\n    key = args[\"id\"]\ndb.load(key)",
        "key = args.get(\"order_id\")\nif not key:\n    key = args[\"id\"]\ndb.load(key)",
    ] {
        silent(&first(read), 2);
        // The field that is asked for is not described either.
        let wrong = read.replace("order_id", "order");
        let found = first(&wrong);
        assert!(!found.differences.is_empty() || found.agree == 1, "{wrong}");
        assert!(!found.lines().is_empty(), "{wrong}");
    }
    // Read where the described field is there, or whatever becomes of it.
    for read in [
        "db.load(args[\"id\"] if \"order_id\" in args else None)",
        "if args.get(\"order_id\") == \"last\":\n    db.last()\nelse:\n    db.load(args[\"id\"])",
        "if \"order_id\" in args:\n    log(args[\"order_id\"])\ndb.load(args[\"id\"])",
        "db.load(args[\"order_id\"] if \"order_id\" in args else args[\"id\"], args[\"id\"])",
    ] {
        let found = first(read);
        assert_eq!(found.differences.len(), 1, "{read}: {:#?}", found.lines());
    }
}
