//! What happens to a message between the place that makes it and the one that sends it: its name is
//! set again, a field is taken out, or its parts stand in several tables.

use super::{repo, Seen};

const WEB: &str = "const ws = new WebSocket(`ws://${location.host}/live`);\nws.onmessage = (e) => {\n  const m = JSON.parse(e.data);\n  if (m.type === \"paid\") pay(m.id.trim(), m.nick.trim());\n  if (m.type === \"left\") leave(m.id.trim());\n};\n";
const PAID_PY: &str = "{\"type\": \"paid\", \"id\": \"a\", \"nick\": \"b\"}";
const DRAFT_PY: &str = "{\"type\": \"draft\", \"id\": \"a\", \"nick\": \"b\"}";
const PAID_JS: &str = "{ type: \"paid\", id: \"a\", nick: \"b\" }";
const DRAFT_JS: &str = "{ type: \"draft\", id: \"a\", nick: \"b\" }";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// What is said of a server that sends `left` and what `body` sends.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Says {
    Nothing,
    /// `draft` has no receiver.
    Draft,
    /// `nick` is missing.
    Nick,
    CantTell,
}

fn said(seen: &Seen) -> Says {
    let all = lines(seen).concat();
    match seen.found.differences.len() {
        0 if all.contains("Can't tell") => Says::CantTell,
        0 => Says::Nothing,
        _ if all.contains("`nick`") => Says::Nick,
        _ => Says::Draft,
    }
}

#[track_caller]
fn python(helper: &str, body: &str, expected: Says) {
    let body = body
        .replace("PAID", PAID_PY)
        .replace("DRAFT", DRAFT_PY)
        .replace("SEND", "await ws.send_json(d)")
        .replace('\n', "\n    ");
    let server = format!("from fastapi import FastAPI, WebSocket\napp = FastAPI()\n{helper}\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket, late: bool):\n    await ws.accept()\n    await ws.send_json({{\"type\": \"left\", \"id\": \"a\"}})\n    {body}\n");
    let seen = repo(&[("server/live.py", &server), ("web/live.js", WEB)]);
    assert_eq!(said(&seen), expected, "{server} {:#?}", lines(&seen));
}

#[track_caller]
fn script(helper: &str, body: &str, expected: Says) {
    let body = body
        .replace("PAID", PAID_JS)
        .replace("DRAFT", DRAFT_JS)
        .replace("SEND", "ws.send(JSON.stringify(d));");
    let server = format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\n{helper}\nwss.on(\"connection\", (ws, late) => {{\n  ws.send(JSON.stringify({{ type: \"left\", id: \"a\" }}));\n  {body}\n}});\n");
    let seen = repo(&[("server/live.js", &server), ("web/live.js", WEB)]);
    assert_eq!(said(&seen), expected, "{server} {:#?}", lines(&seen));
}

#[test]
fn a_name_that_is_set_again() {
    python("", "d = DRAFT\nd[\"type\"] = \"paid\"\nSEND", Says::Nothing);
    python(
        "",
        "d = DRAFT\nd.update(type=\"paid\")\nSEND",
        Says::Nothing,
    );
    python(
        "",
        "d = DRAFT\nd |= {\"type\": \"paid\"}\nSEND",
        Says::Nothing,
    );
    python(
        "",
        "d = DRAFT\nif late:\n    d[\"type\"] = \"paid\"\nSEND",
        Says::Draft,
    );
    let tell = "async def tell(ws, d):\n    d[\"type\"] = \"paid\"\n    await ws.send_json(d)\n";
    python(tell, "await tell(ws, DRAFT)", Says::Nothing);
    script(
        "",
        "const d = DRAFT; d.type = \"paid\"; SEND",
        Says::Nothing,
    );
    script(
        "",
        "const d = DRAFT; Object.assign(d, { type: \"paid\" }); SEND",
        Says::Nothing,
    );
    script(
        "",
        "const d = DRAFT; if (late) d.type = \"paid\"; SEND",
        Says::Draft,
    );
    let tell = "const tell = (ws, d) => { d.type = \"paid\"; ws.send(JSON.stringify(d)); };";
    script(tell, "tell(ws, DRAFT);", Says::Nothing);
    // It is set for the next one, after the first was sent.
    python(
        "",
        "d = PAID\nSEND\nd[\"type\"] = \"left\"\nSEND",
        Says::Nothing,
    );
    script(
        "",
        "const d = PAID; SEND d.type = \"left\"; SEND",
        Says::Nothing,
    );
    script("", "const d = DRAFT; SEND d.type = \"paid\";", Says::Draft);
}

#[test]
fn a_field_that_is_taken_out() {
    python("", "d = PAID\nd.pop(\"nick\")\nSEND", Says::Nick);
    python("", "d = PAID\ndel d[\"nick\"]\nSEND", Says::Nick);
    let tell = "async def tell(ws, d):\n    d.pop(\"nick\", None)\n    await ws.send_json(d)\n";
    python(tell, "await tell(ws, PAID)", Says::Nick);
    python(
        "",
        "d = PAID\nif late:\n    d.pop(\"nick\")\nSEND",
        Says::CantTell,
    );
    python(
        "",
        "d = PAID\nif late:\n    d.pop(\"nick\")\n    return\nSEND",
        Says::Nothing,
    );
    python(
        "",
        "d = PAID\nd[\"nick\"] = d.pop(\"nick\").strip()\nSEND",
        Says::Nothing,
    );
    python(
        "",
        "d = PAID\nn = d.pop(\"nick\")\nd[\"nick\"] = n.strip()\nSEND",
        Says::Nothing,
    );
    python("", "d = PAID\nSEND\nd.pop(\"nick\")", Says::Nothing);
    script("", "const d = PAID; delete d.nick; SEND", Says::Nick);
    script("", "const d = PAID; d.nick = undefined; SEND", Says::Nick);
    script(
        "",
        "const d = PAID; if (late) delete d.nick; SEND",
        Says::CantTell,
    );
    script(
        "",
        "const d = PAID; delete d.nick; d.nick = \"c\"; SEND",
        Says::Nothing,
    );
    script("", "const d = PAID; SEND delete d.nick;", Says::Nothing);
    let tell = "const tell = (ws, d) => { delete d.nick; ws.send(JSON.stringify(d)); };";
    script(tell, "tell(ws, PAID);", Says::Nick);
}

#[test]
fn a_message_of_several_dictionaries() {
    python(
        "",
        "await ws.send_json({\"type\": \"paid\", \"id\": \"a\"} | {\"nick\": \"b\"})",
        Says::Nothing,
    );
    python(
        "",
        "await ws.send_json({\"type\": \"paid\", \"id\": \"a\"} | {\"nack\": \"b\"})",
        Says::Nick,
    );
    let tell =
        "async def tell(ws, kind, **data):\n    await ws.send_json({\"type\": kind, **data})\n";
    python(
        tell,
        "p = {\"id\": \"a\", \"nick\": \"b\"}\nawait tell(ws, \"paid\", **p)",
        Says::Nothing,
    );
    python(
        tell,
        "p = {\"id\": \"a\"}\nawait tell(ws, \"paid\", **p)",
        Says::Nick,
    );
    python(tell, "await tell(ws, \"paid\", **load())", Says::CantTell);
    let line = "class Line:\n    def __init__(self, ws: WebSocket):\n        self.ws = ws\n    async def send(self, kind, **data):\n        await self.ws.send_json({\"type\": kind, **data})\n";
    python(
        line,
        "line = Line(ws)\nawait line.send(\"paid\", id=\"a\", nick=\"b\")",
        Says::Nothing,
    );
    python(
        line,
        "line = Line(ws)\nawait line.send(\"paid\", id=\"a\")",
        Says::Nick,
    );
    python(
        line,
        "line = Line(ws)\nawait line.send(\"draft\", id=\"a\", nick=\"b\")",
        Says::Draft,
    );
}

/// A message in a `const` was "can't tell" whenever its name was wrong.
#[test]
fn a_wrong_name_in_a_message_with_a_name() {
    script("", "const d = DRAFT; SEND", Says::Draft);
    script("", "const d = DRAFT; d.nick = \"c\"; SEND", Says::Draft);
    // It is sent as it is, whatever else gets it.
    script(
        "const keep = (d) => store(d.id);",
        "const d = DRAFT; keep(d); SEND",
        Says::Draft,
    );
}

const THREE: &str = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: \"a\" }));\n  ws.send(JSON.stringify({ type: \"left\", id: \"a\" }));\n  ws.send(JSON.stringify({ type: \"seen\", id: \"a\" }));\n});\n";

fn page(before: &str, body: &str) -> String {
    format!("{before}\nconst ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = (e) => {{\n  const m = JSON.parse(e.data);\n  {body}\n}};\n")
}

/// `emit("*", message)` takes every message only when something listens to `*`.
#[test]
fn a_second_call_that_nothing_listens_to() {
    let bus = "class Bus {\n  h = {};\n  on(t, f) { (this.h[t] ||= []).push(f); }\n  emit(t, d) { (this.h[t] || []).forEach((f) => f(d)); }\n}\nconst bus = new Bus();\nbus.on(\"paid\", (m) => pay(m.id.trim()));\nbus.on(\"left\", (m) => leave(m.id.trim()));\n";
    let every = "bus.on(\"*\", (m) => store(m.id.trim(), m));\n";
    let count = |before: &str| {
        let page = page(before, "bus.emit(m.type, m);\n  bus.emit(\"*\", m);");
        let seen = repo(&[("server/live.js", THREE), ("web/live.js", &page)]);
        seen.found.differences.len()
    };
    assert_eq!(count(bus), 1);
    assert_eq!(count(&format!("{bus}{every}")), 0);
    // The function looks at the name itself, so the second call isn't read as one.
    let asks = bus.replace(
        "emit(t, d) { ",
        "emit(t, d) { if (t === \"*\") return store(d.id.trim(), d); ",
    );
    assert_eq!(count(&asks), 0);
}

/// `{ ...paid, ...left }` of tables in other files.
#[test]
fn a_table_made_of_others() {
    let pay = "export const pay = { paid: (m) => go(m.id.trim()) };\n";
    let leave = "export default { left: (m) => leave(m.id.trim()) };\n";
    let of = |from: &str| {
        let before = format!("import {{ pay }} from \"./pay\";\nimport leave from \"{from}\";\nconst handlers = {{ ...pay, ...leave }};");
        let page = page(&before, "handlers[m.type]?.(m);");
        repo(&[
            ("server/live.js", THREE),
            ("web/pay.js", pay),
            ("web/leave.js", leave),
            ("web/live.js", &page),
        ])
    };
    let seen = of("./leave");
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
    assert!(lines(&seen).concat().contains("`seen`"));
    // One of them isn't shown.
    let open = of("leave-kit");
    assert_eq!(said(&open), Says::CantTell, "{:#?}", lines(&open));
}
