//! The fields of messages that go through functions of the app's own.

use super::{repo, Seen};

const HELPER: &str = "class Helper {\n  connect(io) { this.io = io; }\n  tell(name, data) { this.io.of(this.room).emit(name, data); }\n}\nmodule.exports = Helper;\n";
const CLIENT: &str = "import { io } from \"socket.io-client\";\nexport class Live {\n  constructor() { this.socket = io(); this.all = []; }\n  start() { this.socket.onAny((name, data) => this.all.forEach((one) => one(name, data))); }\n  sign(up) { this.all.push(up); }\n}\n";
const TELLS: &str = "helper.tell(\"PAID\", { id: 1, nick: \"a\" });\n  helper.tell(\"SENT\", { id: 1, day: 2 });\n  helper.tell(\"LOST\", { id: 1 });\n  helper.tell(\"BACK\", { id: 1 });\n  helper.tell(\"OVER\", { id: 1 });";
const ASKS: &str = "if (name === \"PAID\") show(data.id, data.nick);\n  else if (name === \"SENT\") hide(data.id, data.day);\n  else if (name === \"LOST\") warn(data.id);\n  else if (name === \"BACK\") load(data.id);\n  else if (name === \"OVER\") stop(data.id);";

fn shop(tells: &str, asks: &str, more: &str) -> Seen {
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst Helper = require(\"./helper\");\nconst io = new Server(3000);\nconst helper = new Helper();\nhelper.connect(io);\nio.on(\"connection\", (socket) => socket.onAny((name, data) => helper.took(name, data)));\nfunction run() {{\n  {tells}\n}}\n");
    let page = format!(
        "import {{ live }} from \"./app\";\nlive.sign((name, data) => {{\n  {asks}\n}});\n"
    );
    repo(&[
        ("server/helper.js", HELPER),
        ("server/index.js", &server),
        ("web/live.js", CLIENT),
        ("web/page.js", &page),
        ("web/more.js", more),
    ])
}

/// Differences, and whether something can't be told.
fn count(tells: &str, asks: &str, more: &str) -> (usize, bool) {
    let seen = shop(tells, asks, more);
    let lines = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        lines.contains("field that is read"),
    )
}

#[test]
fn a_field_that_nobody_gives() {
    assert_eq!(count(TELLS, ASKS, ""), (0, false));
    assert_eq!(count(&TELLS.replace("nick", "nack"), ASKS, ""), (1, false));
    assert_eq!(count(TELLS, &ASKS.replace("day", "date"), ""), (1, false));
    // It is only asked for.
    let asks = ASKS.replace("data.nick", "data.nack ?? \"-\", data.nick");
    assert_eq!(count(TELLS, &asks, "").0, 0);
}

/// As the cases of a `switch` over a field of the message.
#[test]
fn a_message_that_says_what_it_is() {
    let ws = |field: &str| {
        let server = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: 1, nick: \"a\" }));\n  ws.send(JSON.stringify({ type: \"sent\", id: 1, day: 1 }));\n  ws.send(JSON.stringify({ type: \"lost\", id: 1 }));\n  ws.send(JSON.stringify({ type: \"back\", id: 1 }));\n});\n";
        let line = "export function open(on) {\n  const ws = new WebSocket(`ws://${location.host}/live`);\n  ws.onmessage = (e) => on.all.forEach((one) => one.take(JSON.parse(e.data)));\n  return ws;\n}\n";
        let page = format!("export const take = (m) => {{\n  if (m.nick && m.nick === me) return;\n  if (m.id && m.type !== \"paid\" && m.type !== \"sent\") {{ if (away) return; }}\n  switch (m.type) {{\n    case \"paid\": return show(m.id, m.{field});\n    case \"sent\": return hide(m.id, m.day);\n    case \"lost\": return warn(m.id);\n    case \"back\": return load(m.id);\n  }}\n}};\n");
        let seen = repo(&[
            ("server/live.js", server),
            ("web/line.js", line),
            ("web/page.js", &page),
        ]);
        let lines = seen.found.lines(&seen.lists);
        (seen.found.differences.len(), lines)
    };
    assert_eq!(ws("nick").0, 0, "{:#?}", ws("nick").1);
    assert_eq!(ws("name").0, 1, "{:#?}", ws("name").1);
}

/// The code between the two may put a field in, or make something else of the message.
#[test]
fn a_field_that_may_be_put_in_on_the_way() {
    let tells = TELLS.replace(", nick: \"a\"", "");
    assert_eq!(count(&tells, ASKS, ""), (1, false));
    for more in [
        "export const add = (data) => { data.nick = \"a\"; return data; };",
        "export const add = (data) => ({ ...data, nick: \"a\" });",
        "export const add = (text) => { const data = JSON.parse(text); data.nick = \"a\"; return data; };",
    ] {
        assert_eq!(count(&tells, ASKS, more), (0, true), "{more}");
    }
    // This is no message.
    for more in [
        "export const row = () => ({ nick: \"a\" });",
        "export const row = () => { const one = document.createElement(\"p\"); one.nick = \"a\"; };",
    ] {
        assert_eq!(count(&tells, ASKS, more), (1, false), "{more}");
    }
    // Several lack the same one, or hardly any field fits.
    let asks = ASKS.replace("data.id)", "data.id, data.room)");
    assert_eq!(count(TELLS, &asks, "").0, 0);
    let asks = ASKS.replace("data.", "data.body.");
    assert_eq!(count(TELLS, &asks, "").0, 0);
}

/// `if (...) { if (away) return; }` in front of the branches says nothing of what they read.
#[test]
fn a_way_out_before_the_branches() {
    let count = |field: &str| {
        let server = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: 1, nick: \"a\" }));\n  ws.send(JSON.stringify({ type: \"sent\", id: 1 }));\n});\n";
        let page = format!("const ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = (e) => {{\n  const m = JSON.parse(e.data);\n  if (m.type !== \"sent\") {{ if (away) return; }}\n  switch (m.type) {{\n    case \"paid\": return show(m.id, m.{field});\n    case \"sent\": return hide(m.id);\n  }}\n}};\n");
        let seen = repo(&[("server/live.js", server), ("web/page.js", &page)]);
        seen.found.differences.len()
    };
    assert_eq!(count("nick"), 0);
    assert_eq!(count("name"), 1);
}
