//! Messages that are kept and sent later, and connections that a function of the app gets.

use super::{repo, Seen};

const SERVER: &str = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.on(\"message\", (raw) => {\n    const msg = JSON.parse(raw);\n    switch (msg.type) {\n      case \"paint\": draw(msg.color.trim()); break;\n      case \"undo\": undo(msg.steps.toFixed()); break;\n    }\n  });\n});\n";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// The page sends with `tell({...})`, and `way` says how that goes.
fn kept(way: &str, server: &str) -> Seen {
    let page = format!("const socket = new WebSocket(`ws://${{location.host}}/live`);\n{way}\ntell({{ type: \"paint\", color: \"red\" }});\ntell({{ type: \"undo\", steps: 1 }});\n");
    repo(&[("server/live.ts", server), ("web/live.ts", &page)])
}

/// `right` is right with nothing left open, so that a fault is certain in `wrong`.
#[track_caller]
fn told_apart(right: &Seen, wrong: &Seen) {
    assert!(right.found.differences.is_empty(), "{:#?}", lines(right));
    assert_eq!(right.not_compared(), Vec::<String>::new());
    let all = lines(wrong).concat();
    assert!(all.contains("no sender gives it"), "{all}");
}

const WAYS: &[&str] = &[
    "let waiting = null;\nfunction tell(msg) {\n  const json = JSON.stringify(msg);\n  if (socket.readyState !== 1) { waiting = json; return; }\n  socket.send(json);\n}\nsocket.onopen = () => { if (waiting) { socket.send(waiting); waiting = null; } };",
    "const queue = [];\nfunction tell(msg) {\n  if (socket.readyState !== 1) queue.push(JSON.stringify(msg));\n  else socket.send(JSON.stringify(msg));\n}\nsocket.onopen = () => { while (queue.length) socket.send(queue.shift()); };",
    "let queue = [];\nfunction tell(msg) {\n  if (socket.readyState !== 1) queue.push(msg);\n  else socket.send(JSON.stringify(msg));\n}\nsocket.onopen = () => { for (const one of queue) socket.send(JSON.stringify(one)); queue = []; };",
    "const queue = [];\nfunction tell(msg) {\n  if (socket.readyState !== 1) return queue.push(msg);\n  socket.send(JSON.stringify(msg));\n}\nsocket.onopen = () => { queue.forEach((one) => tell(one)); queue.length = 0; };",
    "const queue = [];\nfunction tell(msg) {\n  if (socket.readyState !== 1) { queue.push(msg); return; }\n  socket.send(JSON.stringify(msg));\n}\nsocket.onopen = () => { while (queue.length > 0) { const next = queue.shift(); if (next) tell(next); } };",
    "class Line {\n  waiting = [];\n  tell(msg) {\n    const json = JSON.stringify(msg);\n    if (socket.readyState !== 1) this.waiting.push(json);\n    else socket.send(json);\n  }\n  flush() { this.waiting.forEach((json) => socket.send(json)); this.waiting = []; }\n}\nconst line = new Line();\nsocket.onopen = () => line.flush();\nconst tell = (msg) => line.tell(msg);",
    "const app = { waiting: null };\nfunction tell(msg) {\n  const json = JSON.stringify(msg);\n  if (socket.readyState !== 1) { app.waiting = json; return; }\n  socket.send(json);\n}\nsocket.onopen = () => { if (app.waiting) { socket.send(app.waiting); app.waiting = null; } };",
    "const app = { live: { queue: [] } };\nfunction tell(msg) {\n  if (socket.readyState !== 1) app.live.queue.push(JSON.stringify(msg));\n  else socket.send(JSON.stringify(msg));\n}\nsocket.onopen = () => { while (app.live.queue.length) socket.send(app.live.queue.shift()); };",
];

#[test]
fn a_message_that_is_kept_and_sent_later() {
    let wrong = SERVER.replace("msg.color", "msg.colour");
    for way in WAYS {
        println!("{way}\n");
        told_apart(&kept(way, SERVER), &kept(way, &wrong));
    }
}

/// Something else that is put there may be any message.
#[test]
fn what_is_kept_may_come_from_somewhere_else() {
    let wrong = SERVER.replace("msg.color", "msg.colour");
    for (way, more) in [
        (WAYS[0], "waiting = localStorage.getItem(\"waiting\");"),
        (WAYS[1], "queue.push(localStorage.getItem(\"waiting\"));"),
        (WAYS[1], "queue.push(...load());"),
        (WAYS[1], "fill(queue);"),
        (WAYS[2], "queue = load();"),
        (WAYS[2], "export { queue };"),
        (WAYS[5], "line.waiting.push(load());"),
        (WAYS[6], "app.waiting = load();"),
        (WAYS[6], "Object.assign(app, { waiting: load() });"),
        (WAYS[6], "const other = app;\nother.waiting = load();"),
        (WAYS[7], "app.live.queue.push(load());"),
        (WAYS[7], "app.live.queue = load();"),
    ] {
        println!("{more}");
        let seen = kept(&format!("{way}\n{more}"), &wrong);
        let all = lines(&seen).concat();
        assert!(!all.contains("no sender gives it"), "{all}");
        assert!(lines(&seen).len() > 1, "{all}");
    }
}

/// The server sends with `tell(id, {...})`.
fn handed(keeps: &str, way: &str, page: &str) -> Seen {
    let server = format!("import {{ WebSocketServer }} from \"ws\";\nimport net from \"node:net\";\nconst wss = new WebSocketServer({{ port: 1 }});\nconst clients = {{}};\nconst people = new Map();\nconst printers = new Map();\nwss.on(\"connection\", (ws) => {{ {keeps} }});\n{way}\nexport const paid = (id) => tell(id, {{ type: \"paid\", order: 1 }});\nexport const sent = (id) => tell(id, {{ type: \"sent\", at: 1 }});\n");
    repo(&[("server/live.ts", &server), ("web/live.ts", page)])
}

const PAGE: &str = "const socket = new WebSocket(`ws://${location.host}/live`);\nsocket.onmessage = (event) => {\n  const message = JSON.parse(event.data);\n  if (message.type === \"paid\") show(message.order.toFixed());\n  if (message.type === \"sent\") done(message.at.toFixed());\n};\n";

/// A function of the app gets the connection out of a table, under any name.
#[test]
fn a_connection_that_a_function_gets() {
    let wrong = PAGE.replace("message.order", "message.orderId");
    for (keeps, way) in [
        (
            "clients[ws.id] = { ws };",
            "function send(c, text) { if (c) c.send(text); }\nfunction tell(id, data) { send(clients[id].ws, JSON.stringify(data)); }",
        ),
        (
            "people.set(ws.id, ws);",
            "const write = (to, data) => to.send(JSON.stringify(data));\nconst tell = (id, data) => write(people.get(id), data);",
        ),
        (
            "people.set(ws.id, { ws });",
            "const write = (to, text) => to.send(text);\nconst pass = (one, data) => write(one, JSON.stringify(data));\nconst tell = (id, data) => { const person = people.get(id); pass(person.ws, data); };",
        ),
    ] {
        println!("{way}");
        told_apart(&handed(keeps, way, PAGE), &handed(keeps, way, &wrong));
    }
}

/// `printers` holds something else under the same key.
#[test]
fn the_same_key_in_another_table() {
    let more = "net.createServer((plug) => printers.set(plug.id, { socket: plug })).listen(9);\nexport const print = (id) => printers.get(id).socket.send(JSON.stringify({ type: \"page\", text: \"a\" }));\n";
    let keeps = "people.set(ws.id, { socket: ws });";
    let way = |table: &str| {
        format!(
            "{more}const tell = (id, data) => {table}.get(id).socket.send(JSON.stringify(data));"
        )
    };
    let seen = handed(keeps, &way("people"), PAGE);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    let wrong = PAGE.replace("message.order", "message.orderId");
    let seen = handed(keeps, &way("people"), &wrong);
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
    // The connection in the right table is read as before.
    let gone = PAGE.replace("\"sent\"", "\"page\"");
    let seen = handed(keeps, &way("people"), &gone);
    assert!(
        !lines(&seen).concat().contains("printers"),
        "{:#?}",
        lines(&seen)
    );
}

/// What comes out of the queue gets one more field before it is sent.
#[test]
fn a_kept_message_that_gets_a_field_later() {
    let right = SERVER.replace("msg.color", "msg.tries.name");
    for way in [
        WAYS[4].replace(
            "if (next) tell(next);",
            "next.tries = { name: \"a\" }; tell(next);",
        ),
        WAYS[2]
            .replace(
                "of queue) socket",
                "of queue) { one.tries = { name: \"a\" }; socket",
            )
            .replace("(one)); queue", "(one)); } queue"),
        WAYS[3].replace(
            "(one) => tell(one)",
            "(one) => { Object.assign(one, more()); tell(one); }",
        ),
    ] {
        println!("{way}");
        let seen = kept(&way, &right);
        let all = lines(&seen).concat();
        assert!(!all.contains("no sender gives it"), "{all}");
    }
}

/// `waiting = msg` keeps the message itself.
#[test]
fn a_message_that_is_kept_before_it_is_a_text() {
    let way = "let waiting = null;\nfunction tell(msg) {\n  if (socket.readyState !== 1) { waiting = msg; return; }\n  socket.send(JSON.stringify(msg));\n}\nsocket.onopen = () => { if (waiting) socket.send(JSON.stringify(waiting)); waiting = null; };";
    let seen = kept(way, SERVER);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    assert_eq!(seen.not_compared(), Vec::<String>::new());
    // Said, and not passed over.
    let seen = kept(way, &SERVER.replace("msg.color", "msg.colour"));
    assert!(lines(&seen).len() > 1 || !seen.found.differences.is_empty());
}

/// The same function also writes to something else.
#[test]
fn a_function_that_gets_connections_and_something_else() {
    let way = "const write = (to, data) => to.send(JSON.stringify(data));\nconst tell = (id, data) => write(people.get(id), data);\nnet.createServer((plug) => write(plug, { type: \"page\", text: \"a\" })).listen(9);";
    let seen = handed("people.set(ws.id, ws);", way, PAGE);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
}
