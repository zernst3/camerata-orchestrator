//! The ways in which a server in Python takes a message from a plain web socket.

use super::{repo, Seen};

const WEB: &str = "const ws = new WebSocket(\"/live\");\nexport function pay() { ws.send(JSON.stringify({ type: \"paid\", id: \"a\", order: { total: 1 } })); }\nexport function leave() { ws.send(JSON.stringify({ type: \"left\", id: \"a\" })); }\n";
const HEAD: &str = "import json\nfrom fastapi import FastAPI, WebSocket\napp = FastAPI()\n";
const IF: &str = "if m[\"type\"] == \"paid\":\n    pay(m[\"order\"][\"total\"], m[\"id\"])\nelif m[\"type\"] == \"left\":\n    leave(m[\"id\"])";
const TWO: &str = "async def on_paid(m):\n    pay(m[\"order\"][\"total\"], m[\"id\"])\nasync def on_left(m):\n    leave(m[\"id\"])\n";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

fn of(web: &str, server: &str) -> Seen {
    repo(&[("server/live.py", server), ("web/live.js", web)])
}

/// The correct app is quiet, and a fault in the type or in an inner field is certain.
fn holds(server: &str) {
    let right = of(WEB, server);
    assert_eq!(lines(&right).len(), 1, "{server} {:#?}", lines(&right));
    for (from, to, says) in [
        ("\"paid\"", "\"payed\"", "`payed`"),
        ("total", "sum", "`order.total` is read"),
    ] {
        let wrong = of(&WEB.replace(from, to), server);
        assert!(
            !wrong.found.differences.is_empty() && lines(&wrong).concat().contains(says),
            "{to} {server} {:#?}",
            lines(&wrong)
        );
    }
}

/// A name that the page sends and nobody there takes is no difference: the code doesn't say it.
fn stays_open(server: &str) {
    let seen = of(&WEB.replace("\"paid\"", "\"payed\""), server);
    assert!(
        !lines(&seen).concat().contains("nothing receives"),
        "{server} {:#?}",
        lines(&seen)
    );
}

fn inside(text: &str, by: usize) -> String {
    let start = format!("\n{}", " ".repeat(by));
    text.replace('\n', &start)
}

fn route(body: &str) -> String {
    format!(
        "\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    while True:\n        {}\n",
        inside(body, 8)
    )
}

#[test]
fn a_loop_over_what_comes_in() {
    let each = |over: &str| {
        let take = inside(IF, 8);
        format!("    async for raw in {over}:\n        m = json.loads(raw)\n        {take}\n")
    };
    let texts = each("ws.iter_text()");
    holds(&format!(
        "{HEAD}\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n{texts}"
    ));
    let own = format!("import json, asyncio, websockets\nasync def live(ws):\n{}async def main():\n    async with websockets.serve(live, \"0.0.0.0\", 1):\n        await asyncio.Future()\n", each("ws"));
    holds(&own);
    // Everything goes on to a package as well.
    stays_open(&own.replace(
        "m = json.loads(raw)",
        "m = json.loads(raw)\n        more_kit.take(m)",
    ));
}

#[test]
fn a_match_with_a_dictionary_in_each_case() {
    let cases = "m = await ws.receive_json()\nmatch m:\n    case {\"type\": \"paid\", \"order\": order, \"id\": id}:\n        pay(order[\"total\"], id)\n    case {\"type\": \"left\", \"id\": id}:\n        leave(id)";
    let server = format!("{HEAD}{}", route(cases));
    holds(&server);
    // A dictionary in the dictionary.
    let deeper = server.replace("\"order\": order", "\"order\": {\"total\": total}");
    holds(&deeper.replace("order[\"total\"]", "total"));
    // Without the field the message gets to no case.
    let seen = of(
        &WEB.replace("type: \"left\", id", "type: \"left\", key"),
        &server,
    );
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
    // The rest is taken too.
    let every = format!("{cases}\n    case other:\n        more_kit.take(other)");
    stays_open(&format!("{HEAD}{}", route(&every)));
}

#[test]
fn a_table_that_fills_up_line_by_line() {
    let keep = "ON = {}\ndef on(kind):\n    def keep(f):\n        ON[kind] = f\n        return f\n    return keep\n";
    let two = TWO
        .replace("async def on_paid", "@on(\"paid\")\nasync def on_paid")
        .replace("async def on_left", "@on(\"left\")\nasync def on_left");
    let take = route("m = await ws.receive_json()\nawait ON[m[\"type\"]](m)");
    let server = format!("{HEAD}{keep}{two}{take}");
    holds(&server);
    let lines_of =
        format!("{HEAD}{TWO}ON = {{}}\nON[\"paid\"] = on_paid\nON[\"left\"] = on_left\n{take}");
    holds(&lines_of);
    let lists = format!("{HEAD}from collections import defaultdict\n{TWO}ON = defaultdict(list)\nON[\"paid\"].append(on_paid)\nON[\"left\"].append(on_left)\n{}", route("m = await ws.receive_json()\nfor f in ON[m[\"type\"]]:\n    await f(m)"));
    holds(&lists);
    // Something else puts more into it.
    stays_open(&format!("{lines_of}\nmore_kit.fill(ON)\n"));
    stays_open(&format!(
        "{lines_of}\nfor name, f in more_kit.all():\n    ON[name] = f\n"
    ));
}

/// The table stands in a file of its own, and the functions in others.
#[test]
fn a_table_in_a_file_of_its_own() {
    let keep = "ON = {}\ndef on(kind):\n    def keep(f):\n        ON[kind] = f\n        return f\n    return keep\n";
    let live = format!(
        "{HEAD}from app.table import ON\nimport app.pay\nimport app.leave\n{}",
        route("m = await ws.receive_json()\nawait ON[m[\"type\"]](m)")
    );
    let pay = "from app.table import on\n\n@on(\"paid\")\nasync def on_paid(m):\n    pay(m[\"order\"][\"total\"], m[\"id\"])\n";
    let leave =
        "from app.table import on\n\n@on(\"left\")\nasync def on_left(m):\n    leave(m[\"id\"])\n";
    let of = |web: &str, pay: &str, leave: &str| {
        repo(&[
            ("app/__init__.py", ""),
            ("app/table.py", keep),
            ("app/pay.py", pay),
            ("app/leave.py", leave),
            ("app/live.py", &live),
            ("web/live.js", web),
        ])
    };
    let lines_of = |text: &str| {
        let text = text.replace("import on\n", "import ON\n");
        let name = if text.contains("on_paid") {
            "paid"
        } else {
            "left"
        };
        let text = text.replace(&format!("@on(\"{name}\")\n"), "");
        format!("{text}ON[\"{name}\"] = on_{name}\n")
    };
    for (pay, leave) in [
        (pay.to_string(), leave.to_string()),
        (lines_of(pay), lines_of(leave)),
    ] {
        let right = of(WEB, &pay, &leave);
        assert_eq!(lines(&right).len(), 1, "{pay} {:#?}", lines(&right));
        let wrong = of(&WEB.replace("\"paid\"", "\"payed\""), &pay, &leave);
        assert_eq!(wrong.found.differences.len(), 2, "{:#?}", lines(&wrong));
        let wrong = of(&WEB.replace("total", "sum"), &pay, &leave);
        assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
        // Something else is put there that the code doesn't show.
        let more = format!("{pay}\nimport more_kit\nfrom app.table import ON\nmore_kit.fill(ON)\n");
        let seen = of(&WEB.replace("\"paid\"", "\"payed\""), &more, &leave);
        assert!(
            !lines(&seen).concat().contains("nothing receives"),
            "{:#?}",
            lines(&seen)
        );
    }
}

#[test]
fn a_name_that_nobody_sends_beside_one_in_the_same_line() {
    let take = route("m = await ws.receive_json()\nawait ON[m[\"type\"]](m)");
    let server = |table: &str| of(WEB, &format!("{HEAD}{TWO}ON = {table}\n{take}"));
    let seen = server("{\"paid\": on_paid, \"left\": on_left, \"gone\": on_gone}");
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
    // The old and the new name of one piece of work.
    let seen = server("{\"paid\": on_paid, \"left\": on_left, \"gone\": on_left}");
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
}

#[test]
fn a_table_or_methods_of_a_class() {
    let methods = "    async def on_paid(self, m):\n        pay(m[\"order\"][\"total\"], m[\"id\"])\n    async def on_left(self, m):\n        leave(m[\"id\"])\n";
    let run = |take: &str| {
        format!("    async def run(self, ws):\n        while True:\n            m = await ws.receive_json()\n            {take}\n")
    };
    let end = "\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await Session().run(ws)\n";
    let table = "class Session:\n    def __init__(self):\n        self.on = {\"paid\": self.on_paid, \"left\": self.on_left}\n";
    let one = run("await self.on[m[\"type\"]](m)");
    holds(&format!("{HEAD}{table}{one}{methods}{end}"));
    for name in ["\"on_\" + m[\"type\"]", "f\"on_{m['type']}\""] {
        let two = run(&format!("await getattr(self, {name})(m)"));
        let server = format!("{HEAD}class Session:\n{two}{methods}{end}");
        holds(&server);
        // The class it comes from may have more of them.
        stays_open(&server.replace("class Session:", "class Session(more_kit.Base):"));
    }
}

#[test]
fn a_message_that_goes_on_before_it_is_read() {
    let take = inside(IF, 4);
    let queue = format!("{HEAD}import asyncio\nq = asyncio.Queue()\nasync def work():\n    while True:\n        m = await q.get()\n        {}\n{}", inside(IF, 8), route("await q.put(await ws.receive_json())"));
    holds(&queue);
    let given = format!("{HEAD}async def handle(ws, take):\n    while True:\n        await take(await ws.receive_json())\nasync def take(m):\n    {take}\n\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await handle(ws, take)\n");
    holds(&given);
    stays_open(&format!("{given}    await handle(ws, more_kit.take)\n"));
    let parse = "def parse(raw):\n    try:\n        return json.loads(raw)\n    except ValueError:\n        return None\n";
    let body = format!("m = parse(await ws.receive_text())\nif m is None:\n    continue\n{IF}");
    holds(&format!("{HEAD}{parse}{}", route(&body)));
}

#[test]
fn a_message_that_a_class_takes_over() {
    let classes = "from pydantic import BaseModel\nclass Order(BaseModel):\n    total: int\n    note: str = \"\"\nclass Paid(BaseModel):\n    type: str\n    id: str\n    order: Order\nclass Left(BaseModel):\n    type: str\n    id: str\n    why: str | None = None\n";
    let body = "m = await ws.receive_json()\nif m[\"type\"] == \"paid\":\n    pay(Paid(**m))\nelif m[\"type\"] == \"left\":\n    leave(Left.model_validate(m))";
    let server = format!("{HEAD}{classes}{}", route(body));
    // `note` and `why` have a value of their own.
    holds(&server);
    for (value, is_needed) in [
        ("Field(...)", true),
        ("Field(description=\"the order\")", true),
        ("Field(default=\"\")", false),
        ("Field(default_factory=make)", false),
    ] {
        let more = server.replace("why: str | None = None", &format!("why: str = {value}"));
        let more = more.replace("import BaseModel", "import BaseModel, Field");
        let seen = of(WEB, &more);
        let found = seen.found.differences.len();
        assert_eq!(found, usize::from(is_needed), "{value} {:#?}", lines(&seen));
    }
    let seen = of(
        &WEB.replace("type: \"left\", id", "type: \"left\", key"),
        &server,
    );
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
    // A class that the code doesn't show says nothing.
    let unknown = server.replace("class Left(BaseModel)", "class Left(more_kit.Base)");
    let seen = of(
        &WEB.replace("type: \"left\", id", "type: \"left\", key"),
        &unknown,
    );
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
}

#[test]
fn a_type_that_is_an_enum() {
    let kinds =
        "from enum import Enum\nclass Kind(str, Enum):\n    PAID = \"paid\"\n    LEFT = \"left\"\n";
    let body = "m = await ws.receive_json()\nkind = Kind(m[\"type\"])\nif kind == Kind.PAID:\n    pay(m[\"order\"][\"total\"], m[\"id\"])\nelif kind is Kind.LEFT:\n    leave(m[\"id\"])";
    let server = format!("{HEAD}{kinds}{}", route(body));
    holds(&server);
    stays_open(&format!(
        "{HEAD}{kinds}{}",
        route(&format!("{body}\nelse:\n    more_kit.take(m)"))
    ));
}
