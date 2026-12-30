//! The ways in which a server in Python sends a message over a plain web socket.

use super::{repo, Seen};

const WEB: &str = "const ws = new WebSocket(\"/live\");\nws.onmessage = (e) => {\n  const m = JSON.parse(e.data);\n  if (m.type === \"paid\") paid(m.order.total.toFixed(), m.id.trim());\n  else if (m.type === \"left\") left(m.id.trim());\n};\n";
const HEAD: &str =
    "import asyncio\nimport json\nfrom fastapi import FastAPI, WebSocket\napp = FastAPI()\n";
const PAID: &str = "{\"type\": \"paid\", \"id\": \"a\", \"order\": {\"total\": 1}}";
const LEFT: &str = "{\"type\": \"left\", \"id\": \"a\"}";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

fn of(server: &str) -> Seen {
    repo(&[("server/live.py", server), ("web/live.js", WEB)])
}

/// The correct app is quiet, and a fault in the type or in an inner field is certain.
fn holds(server: &str) {
    let right = of(server);
    assert_eq!(lines(&right).len(), 1, "{server} {:#?}", lines(&right));
    for (from, to, is_there) in [
        ("\"paid\"", "\"payed\"", "`paid`"),
        ("total", "sum", "`order.total` is read"),
    ] {
        let wrong = of(&server.replace(from, to));
        assert!(
            !wrong.found.differences.is_empty(),
            "{to} {server} {:#?}",
            lines(&wrong)
        );
        assert!(
            lines(&wrong).concat().contains(is_there),
            "{to} {server} {:#?}",
            lines(&wrong)
        );
    }
}

fn route(body: &str) -> String {
    let body = body.replace('\n', "\n    ");
    format!("\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    {body}\n")
}

#[test]
fn a_message_that_waits_in_a_queue() {
    let take = route("while True:\n    m = await q.get()\n    await ws.send_json(m)");
    let put = format!("\n@app.post(\"/pay\")\nasync def pay():\n    await q.put({PAID})\n    q.put_nowait({LEFT})\n");
    let server = format!("{HEAD}q = asyncio.Queue()\n{take}{put}");
    holds(&server);
    // Something that the code doesn't show is put there too.
    let more = format!(
        "{}    await q.put(await load())\n",
        server.replace("\"paid\"", "\"payed\"")
    );
    let seen = of(&more);
    assert!(
        !lines(&seen).concat().contains("nothing sends it"),
        "{:#?}",
        lines(&seen)
    );
    // Another queue of another function.
    let other = format!(
        "{server}\nasync def print_all(jobs):\n    await jobs.put({{\"type\": \"printed\"}})\n"
    );
    assert_eq!(lines(&of(&other)).len(), 1, "{:#?}", lines(&of(&other)));
}

#[test]
fn a_message_from_a_generator_and_through_a_function() {
    let steps = format!("{HEAD}async def steps():\n    yield {PAID}\n    yield {LEFT}\n");
    let each = route("async for m in steps():\n    await ws.send_json(m)");
    holds(&format!("{steps}{each}"));
    let work =
        format!("{HEAD}async def work(tell):\n    await tell({PAID})\n    await tell({LEFT})\n");
    let own = route("async def tell(m):\n    await ws.send_json(m)\nawait work(tell)");
    holds(&format!("{work}{own}"));
    // The package that gets it may send anything.
    let own = own.replace("work(tell)", "work(tell)\n    await more_kit.run(tell)");
    let seen = of(&format!("{work}{own}").replace("\"paid\"", "\"payed\""));
    assert!(
        !lines(&seen).concat().contains("nothing sends it"),
        "{:#?}",
        lines(&seen)
    );
}

#[test]
fn a_message_that_is_put_together() {
    // `**data`
    let tell =
        "async def tell(ws, type, **data):\n    await ws.send_json({\"type\": type, **data})\n";
    let calls = "await tell(ws, \"paid\", id=\"a\", order={\"total\": 1})\nawait tell(ws, \"left\", id=\"a\")";
    holds(&format!("{HEAD}{tell}{}", route(calls)));
    let open = calls.replace("order={\"total\": 1}", "**row");
    let seen = of(&format!("{HEAD}{tell}{}", route(&open)));
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    // Line by line. In an `if` it may be missing.
    let steps = "m = {\"type\": \"paid\", \"id\": \"a\"}\nm[\"order\"] = {\"total\": 1}\nawait ws.send_json(m)\nawait ws.send_json({\"type\": \"left\", \"id\": \"a\"})";
    holds(&format!("{HEAD}{}", route(steps)));
    let maybe = steps.replace("m[\"order\"] = ", "if ws.state.full:\n    m[\"order\"] = ");
    let seen = of(&format!("{HEAD}{}", route(&maybe)));
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    // `Paid(...).to_dict()`
    let class = "class Paid:\n    def __init__(self, id, all):\n        self.id = id\n        self.all = all\n    def to_dict(self):\n        return {\"type\": \"paid\", \"id\": self.id, \"order\": {\"total\": self.all}}\n";
    holds(&format!(
        "{HEAD}{class}{}",
        route(&format!(
            "await ws.send_json(Paid(\"a\", 1).to_dict())\nawait ws.send_json({LEFT})"
        ))
    ));
}

/// A model in a model: its class says what is in it.
#[test]
fn a_model_in_a_model() {
    let models = "from typing import Literal\nfrom pydantic import BaseModel\nclass Order(BaseModel):\n    total: int\nclass Paid(BaseModel):\n    type: Literal[\"paid\"] = \"paid\"\n    id: str\n    order: Order\n";
    let send = route(&format!("await ws.send_json(Paid(id=\"a\", order=Order(total=1)).model_dump())\nawait ws.send_json({LEFT})"));
    let server = format!("{HEAD}{models}{send}");
    holds(&server);
    // It lets other fields through.
    let open = server.replace(
        "class Order(BaseModel):\n",
        "class Order(BaseModel):\n    model_config = {\"extra\": \"allow\"}\n",
    );
    let seen = of(&open.replace("total", "sum"));
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
}

#[test]
fn the_libraries() {
    let sock = format!("import json\nfrom flask import Flask\nfrom flask_sock import Sock\napp = Flask(__name__)\nsock = Sock(app)\n@sock.route(\"/live\")\ndef live(ws):\n    ws.send(json.dumps({PAID}))\n    ws.send(json.dumps({LEFT}))\n");
    holds(&sock);
    let all = format!("import asyncio\nimport json\nimport websockets\nall = set()\nasync def live(ws):\n    all.add(ws)\n    websockets.broadcast(all, json.dumps({PAID}))\n    websockets.broadcast(all, json.dumps({LEFT}))\nasync def main():\n    async with websockets.serve(live, \"0.0.0.0\", 1):\n        await asyncio.Future()\n");
    holds(&all);
}
