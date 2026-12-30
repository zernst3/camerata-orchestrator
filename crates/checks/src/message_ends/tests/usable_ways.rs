//! Ways from the sender to the receiver that a review found passed over: a connection that a
//! table keeps, an object that says itself how it is written, and a message that goes on under
//! its own name.

use super::{repo, Seen};

const PAGE: &str = "const socket = new WebSocket(`ws://${location.host}/live`);\nsocket.onmessage = (event) => {\n  const message = JSON.parse(event.data);\n  if (message.type === \"paid\") show(message.order.toFixed());\n  if (message.type === \"sent\") done(message.at);\n};\n";

fn seen(server: &str, page: &str) -> Seen {
    let server = format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 80, path: \"/live\" }});\nconst clients = {{}};\nconst people = new Map();\n{server}\n");
    repo(&[("server/live.ts", &server), ("web/live.ts", page)])
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

#[track_caller]
fn compared(server: &str) {
    println!("{server}");
    let right = seen(server, PAGE);
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
    assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
    for (from, to) in [
        ("message.order", "message.orderId"),
        ("\"paid\"", "\"settled\""),
    ] {
        let other = seen(server, &PAGE.replace(from, to));
        assert!(!other.found.differences.is_empty(), "{:#?}", lines(&other));
    }
}

const SENDS: &str = "\nexport function tell(id) {\n  const sent = JSON.stringify({ type: \"sent\", at: 1 });\n  const paid = JSON.stringify({ type: \"paid\", order: 1 });\n  SOCKET.send(sent);\n  SOCKET.send(paid);\n}";

/// The connection is kept under a key, alone or in an object with more.
#[test]
fn a_connection_in_a_table() {
    for (keeps, socket) in [
        ("wss.on(\"connection\", (ws) => { clients[ws.id] = ws; });", "clients[id]"),
        ("wss.on(\"connection\", (ws) => { clients[ws.id] = { ws, name: \"\" }; });", "clients[id].ws"),
        ("wss.on(\"connection\", (ws) => { people.set(ws.id, { ws, name: \"\" }); });", "people.get(id).ws"),
        ("wss.on(\"connection\", (conn) => { people.set(conn.id, { conn }); });", "people.get(id)?.conn"),
        ("wss.on(\"connection\", (conn) => { const player = { conn, name: \"\" }; clients[conn.id] = player; });", "clients[id].conn"),
    ] {
        compared(&format!("{keeps}{}", SENDS.replace("SOCKET", socket)));
    }
    let loops = "wss.on(\"connection\", (conn) => { people.set(conn.id, { conn }); });\nexport function tell() {\n  for (const person of people.values()) {\n    person.conn.send(JSON.stringify({ type: \"sent\", at: 1 }));\n    person.conn.send(JSON.stringify({ type: \"paid\", order: 1 }));\n  }\n}";
    compared(loops);
}

/// `toJSON` says what is written of an object.
#[test]
fn an_object_that_says_how_it_is_written() {
    let server = "class Paid {\n  constructor(order) { this.order = order; this.at = Date.now(); }\n  toJSON() { return { type: \"paid\", order: this.order }; }\n}\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify(new Paid(1)));\n  ws.send(JSON.stringify({ type: \"sent\", at: 1 }));\n});";
    compared(server);
    let method = "class Paid {\n  constructor(order) { this.order = order; }\n  serialize() { return { type: \"paid\", order: this.order }; }\n}\nwss.on(\"connection\", (ws) => {\n  const paid = new Paid(1);\n  ws.send(JSON.stringify(paid.serialize()));\n  ws.send(JSON.stringify({ type: \"sent\", at: 1 }));\n});";
    compared(method);
}

/// The page hands the message on as an event of its own.
#[test]
fn a_message_that_goes_on_under_its_name() {
    let server = "wss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", order: 1 }));\n  ws.send(JSON.stringify({ type: \"sent\", at: 1 }));\n});";
    let page = |passes: &str| {
        format!("const socket = new WebSocket(`ws://${{location.host}}/live`);\nsocket.onmessage = (event) => {{\n  const message = JSON.parse(event.data);\n  {passes}\n}};\nwindow.addEventListener(\"paid\", (event) => show(event.detail.order.toFixed()));\nwindow.addEventListener(\"sent\", (event) => done(event.detail.at));\n")
    };
    for passes in [
        "window.dispatchEvent(new CustomEvent(message.type, { detail: message }));",
        "const { type } = message;\n  window.dispatchEvent(new CustomEvent(type, { detail: message }));",
        "if (message.type === \"paid\") window.dispatchEvent(new CustomEvent(\"paid\", { detail: message }));\n  if (message.type === \"sent\") window.dispatchEvent(new CustomEvent(\"sent\", { detail: message }));",
    ] {
        println!("{passes}");
        let right = seen(server, &page(passes));
        assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
        // Not compared, and a line says so.
        let other = seen(server, &page(passes).replace("detail.order", "detail.orderId"));
        assert!(
            !other.found.differences.is_empty() || lines(&other).len() > 1,
            "{:#?}",
            lines(&other)
        );
    }
}

/// Some platforms call a method of a class with each message, and the connection comes first.
#[test]
fn a_class_that_the_platform_calls() {
    let page = "const socket = new WebSocket(`wss://${location.host}/live`);\nconst tell = (message) => socket.send(JSON.stringify(message));\ntell({ type: \"paid\", order: 1 });\ntell({ type: \"sent\", at: 1 });\nsocket.onmessage = (event) => {\n  const message = JSON.parse(event.data);\n  if (message.type === \"done\") show(message.id.toFixed());\n};\n";
    let server = "export class Room {\n  constructor(state) { this.state = state; }\n  async webSocketMessage(ws, text) {\n    if (typeof text !== \"string\") return;\n    const message = JSON.parse(text);\n    if (message.type === \"paid\") pay(message.order.toFixed());\n    if (message.type === \"sent\") mark(message.at.toFixed());\n    ws.send(JSON.stringify({ type: \"done\", id: 1 }));\n  }\n}\n";
    let of = |server: &str| repo(&[("worker/room.ts", server), ("web/live.ts", page)]);
    let right = of(server);
    right.is_right();
    for (from, to) in [
        ("message.order", "message.orderId"),
        ("\"sent\"", "\"left\""),
        ("id: 1", "key: 1"),
    ] {
        let wrong = of(&server.replace(from, to));
        assert!(!wrong.found.differences.is_empty(), "{:#?}", lines(&wrong));
    }
}
