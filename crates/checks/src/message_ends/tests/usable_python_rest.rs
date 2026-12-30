//! Correct ways of a server in Python that look like a fault: a way for all other messages, values
//! that stand beside the message, a model that fills in fields itself, two shapes of one kind.

use super::{repo, Seen};

const WEB: &str = "const ws = new WebSocket(\"/live\");\nexport function pay() { ws.send(JSON.stringify({ type: \"paid\", id: \"a\" })); }\nexport function leave() { ws.send(JSON.stringify({ type: \"left\", id: \"a\" })); }\nexport function more() { ws.send(JSON.stringify({ type: \"seen\", id: \"a\" })); }\n";
const HEAD: &str = "import json\nfrom fastapi import FastAPI, WebSocket\napp = FastAPI()\n";
const TWO: &str =
    "async def on_paid(m):\n    pay(m[\"id\"])\nasync def on_left(m):\n    leave(m[\"id\"])\n";
const TABLE: &str = "ON = {\"paid\": on_paid, \"left\": on_left}\n";
const WORKS: &str = "async def other(m):\n    await store(m[\"id\"], m)\n";
const LOGS: &str = "async def other(m):\n    log.warning(\"unknown %s\", m[\"type\"])\n";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

#[track_caller]
fn count(server: &str, web: &str, expected: usize) {
    let files = [("server/live.py", server), ("web/live.js", web)];
    let seen = repo(&files);
    let found = seen.found.differences.len();
    assert_eq!(found, expected, "{server} {:#?}", lines(&seen));
}

fn route(body: &str) -> String {
    let body = body.replace('\n', "\n        ");
    format!("\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    while True:\n        m = await ws.receive_json()\n        {body}\n")
}

#[test]
fn a_way_for_all_other_messages() {
    let ways = [
        "await ON.get(m[\"type\"], other)(m)",
        "f = ON.get(m[\"type\"], other)\nawait f(m)",
        "f = ON.get(m[\"type\"]) or other\nawait f(m)",
        "f = ON[m[\"type\"]] if m[\"type\"] in ON else other\nawait f(m)",
        "f = ON.get(m[\"type\"])\nif f is None:\n    f = other\nawait f(m)",
        "if m[\"type\"] in ON:\n    await ON[m[\"type\"]](m)\nelse:\n    await other(m)",
    ];
    for way in ways {
        let server = |rest: &str| format!("{HEAD}{TWO}{TABLE}{rest}{}", route(way));
        count(&server(WORKS), WEB, 0);
        // It only says that it doesn't know the message.
        count(&server(LOGS), WEB, 1);
    }
    let more = "ON[\"*\"] = other\n";
    for way in [
        "f = ON.get(m[\"type\"]) or ON[\"*\"]\nawait f(m)",
        "f = ON.get(m[\"type\"], ON.get(\"*\"))\nawait f(m)",
        "if m[\"type\"] in ON:\n    await ON[m[\"type\"]](m)\nawait ON[\"*\"](m)",
    ] {
        count(
            &format!("{HEAD}{TWO}{WORKS}{TABLE}{more}{}", route(way)),
            WEB,
            0,
        );
    }
}

#[test]
fn a_method_for_all_other_messages() {
    let methods = "    async def on_paid(self, m):\n        pay(m[\"id\"])\n    async def on_left(self, m):\n        leave(m[\"id\"])\n";
    let of = |ask: &str, rest: &str| {
        format!("{HEAD}class Session:\n    async def run(self, ws):\n        while True:\n            m = await ws.receive_json()\n            kind = m[\"type\"]\n            await {ask}(m)\n{methods}{rest}\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await Session().run(ws)\n")
    };
    let rest = "    async def on_unknown(self, m):\n        await store(m[\"id\"], m)\n";
    let with = "getattr(self, f\"on_{kind}\", self.on_unknown)";
    count(&of(with, rest), WEB, 0);
    count(
        &of(with, &rest.replace("store(m[\"id\"], m)", "nothing()")),
        WEB,
        1,
    );
    // A method that only begins like the others is no message that nobody sends.
    let known = WEB.replace("seen", "left");
    let more = "    async def on_close(self):\n        await store(1)\n";
    count(&of("getattr(self, \"on_\" + kind)", more), &known, 0);
    count(&of("getattr(self, \"on_\" + kind)", more), WEB, 1);
}

fn model(class: &str, call: &str) -> String {
    let head = "from typing import Optional\nfrom dataclasses import dataclass, field\nfrom pydantic import BaseModel, field_validator, model_validator, root_validator\n";
    let body = format!("if m[\"type\"] == \"paid\":\n    pay({call})\nelif m[\"type\"] == \"left\":\n    leave(m[\"id\"])\nelse:\n    await store(m)");
    format!("{HEAD}{head}{class}{}", route(&body))
}

#[test]
fn what_a_class_needs_and_gets_elsewhere() {
    let class = "class Paid(BaseModel):\n    type: str\n    id: str\n    at: str\n";
    count(&model(class, "Paid(**m)"), WEB, 1);
    count(&model(class, "Paid(**m, at=now())"), WEB, 0);
    count(&model(class, "Paid(**{**m, \"at\": now()})"), WEB, 0);
    count(&model(class, "Paid(**m, by=now())"), WEB, 1);
    for (how, expected) in [
        ("@model_validator(mode=\"before\")", 0),
        ("@field_validator(\"at\", mode=\"before\")", 0),
        ("@root_validator(pre=True)", 0),
        ("@model_validator(mode=\"after\")", 1),
        ("@field_validator(\"at\")", 1),
    ] {
        let fills =
            format!("{class}    {how}\n    def fill(cls, values):\n        return look(values)\n");
        count(&model(&fills, "Paid(**m)"), WEB, expected);
    }
    let data = "@dataclass\nclass Paid:\n    type: str\n    id: str\n    at: str = field(HOW)\n";
    for (how, expected) in [("init=False", 0), ("default=\"\"", 0), ("repr=False", 1)] {
        count(
            &model(&data.replace("HOW", how), "Paid(**m)"),
            WEB,
            expected,
        );
    }
}

/// `str | None` without a value has to be there only since version 2.
#[test]
fn a_field_that_may_be_none_in_the_old_pydantic() {
    let class = "class Paid(BaseModel):\n    type: str\n    id: str\n    at: Optional[str]\n";
    let server = model(class, "Paid(**m)");
    for (file, text, expected) in [
        ("requirements.txt", "fastapi\npydantic<2\n", 0),
        ("requirements.txt", "pydantic[email]==1.10.4\n", 0),
        ("requirements.txt", "pydantic>=1.8,<2.0\n", 0),
        (
            "pyproject.toml",
            "[tool.poetry.dependencies]\npydantic = \"^1.10\"\n",
            0,
        ),
        ("requirements.txt", "pydantic>=2.1\n", 1),
        ("requirements.txt", "pydantic-settings==1.0\npydantic\n", 1),
    ] {
        let files = [
            ("server/live.py", server.as_str()),
            ("web/live.js", WEB),
            (file, text),
        ];
        let seen = repo(&files);
        let found = seen.found.differences.len();
        assert_eq!(found, expected, "{text} {:#?}", lines(&seen));
    }
    count(
        &server.replace("from pydantic import", "from pydantic.v1 import"),
        WEB,
        0,
    );
}

#[test]
fn two_shapes_of_one_kind() {
    let cases = |more: &str| {
        route(&format!("match m:\n    case {{\"type\": \"paid\", \"id\": id, \"code\": code}}:\n        pay(id, code)\n{more}    case {{\"type\": \"left\", \"id\": id, \"why\": why}}:\n        leave(id, why)\n    case {{\"type\": \"left\", \"id\": id}}:\n        leave(id)\n    case {{\"type\": \"seen\"}}:\n        see()"))
    };
    let second = "    case {\"type\": \"paid\", \"id\": id}:\n        pay(id)\n";
    count(&format!("{HEAD}{}", cases(second)), WEB, 0);
    // Only the first shape is there.
    count(&format!("{HEAD}{}", cases("")), WEB, 1);
}

const PAGE: &str = "const ws = new WebSocket(\"/live\");\nws.onmessage = (e) => {\n  const m = JSON.parse(e.data);\n  if (m.type === \"paid\") paid(m.order.nick.trim(), m.id.trim());\n  else if (m.type === \"left\") left(m.id.trim());\n};\n";

/// A field below the first level is put in after the message was made.
#[test]
fn an_inner_part_that_changes_on_the_way() {
    let of = |around: &str, body: &str| {
        let body = body.replace('\n', "\n    ");
        format!("{HEAD}{around}\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    {body}\n")
    };
    let paid = "{\"type\": \"paid\", \"id\": \"a\", \"order\": {\"total\": 1}}";
    let left = "{\"type\": \"left\", \"id\": \"a\"}";
    let tell = |change: &str| {
        format!("async def tell(ws, m):\n    if m[\"type\"] == \"paid\":\n        {change}\n    await ws.send_json(m)\n")
    };
    let sends = format!("await tell(ws, {paid})\nawait tell(ws, {left})");
    for (change, expected) in [
        ("m[\"order\"][\"nick\"] = nick()", 0),
        ("m[\"order\"].update(more())", 0),
        ("order = m[\"order\"]\n        order[\"nick\"] = nick()", 0),
        ("look(m[\"order\"][\"total\"])", 1),
        ("m[\"other\"] = {}", 1),
    ] {
        count(&of(&tell(change), &sends), PAGE, expected);
    }
    let here = format!("m = {paid}\nCHANGE\nawait ws.send_json(m)\nawait ws.send_json({left})");
    count(
        &of("", &here.replace("CHANGE", "m[\"order\"][\"nick\"] = 1")),
        PAGE,
        0,
    );
    count(&of("", &here.replace("CHANGE", "pass")), PAGE, 1);
    let steps = format!("async def steps():\n    yield {paid}\n    yield {left}\n");
    let each = "async for m in steps():\n    CHANGE\n    await ws.send_json(m)";
    let nick = "if m[\"type\"] == \"paid\":\n        m[\"order\"][\"nick\"] = nick()";
    count(&of(&steps, &each.replace("CHANGE", nick)), PAGE, 0);
    count(&of(&steps, &each.replace("CHANGE", "pass")), PAGE, 1);
    let models = "from pydantic import BaseModel, field_serializer\nclass Order(BaseModel):\n    total: int\nclass Paid(BaseModel):\n    type: str = \"paid\"\n    id: str\n    order: Order\n";
    let sends = format!("await ws.send_json(Paid(id=\"a\", order=Order(total=1)).model_dump())\nawait ws.send_json({left})");
    count(&of(models, &sends), PAGE, 1);
    let own = format!("{models}    @field_serializer(\"order\")\n    def write(self, order):\n        return look(order)\n");
    count(&of(&own, &sends), PAGE, 0);
}

/// The name is put in after the message was made, or the caller names all parts of it.
#[test]
fn a_name_that_is_put_in_later() {
    let server = |pay: &str, helper: &str| {
        format!("{HEAD}{helper}\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    {}\n", pay.replace('\n', "\n    "))
    };
    let web = "const ws = new WebSocket(\"/live\");\nws.onmessage = (e) => {\n  const m = JSON.parse(e.data);\n  if (m.type === \"paid\") pay(m.id.trim());\n  if (m.type === \"left\") leave(m.id.trim());\n};\n";
    let set = "async def tell(ws, kind, **data):\n    data[\"type\"] = kind\n    await ws.send_json(data)\n";
    let named = "async def tell(ws, **data):\n    await ws.send_json(data)\n";
    let queue = "import asyncio\nq = asyncio.Queue()\nasync def paid():\n    await q.put({\"type\": \"paid\", \"id\": \"a\"})\nasync def left():\n    await q.put({\"type\": \"left\", \"id\": \"a\"})\n";
    for (body, helper) in [
        (
            "await tell(ws, \"paid\", id=\"a\")\nawait tell(ws, \"left\", id=\"a\")",
            set,
        ),
        (
            "await tell(ws, type=\"paid\", id=\"a\")\nawait tell(ws, type=\"left\", id=\"a\")",
            named,
        ),
        (
            "m = {\"id\": \"a\"}\nm[\"type\"] = \"paid\"\nawait ws.send_json(m)\nn = {\"id\": \"a\"}\nn[\"type\"] = \"left\"\nawait ws.send_json(n)",
            "",
        ),
        (
            "while True:\n    await ws.send_json(await q.get())",
            queue,
        ),
    ] {
        let right = server(body, helper);
        count(&right, web, 0);
        let seen = repo(&[("server/live.py", &right), ("web/live.js", web)]);
        assert_eq!(lines(&seen).len(), 1, "{right} {:#?}", lines(&seen));
        let name = right.replace("\"left\"", "\"leftt\"");
        count(&name, web, 2);
        let field = right
            .replacen("id=\"a\"", "key=\"a\"", 1)
            .replacen("\"id\": \"a\"", "\"key\": \"a\"", 1);
        count(&field, web, 1);
    }
    // What the caller hands on isn't shown.
    let open = server("await tell(ws, **load())", named);
    let seen = repo(&[("server/live.py", &open), ("web/live.js", web)]);
    assert!(
        lines(&seen).concat().contains("Can't tell"),
        "{:#?}",
        lines(&seen)
    );
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
}
