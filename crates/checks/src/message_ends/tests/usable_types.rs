//! A message of Socket.IO that says in a field of its own what it is: `{ type: "paid", ... }`.

use super::{repo, Seen};

fn app(sends: &str, takes: &str) -> Seen {
    let server = format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(1);\nexport function tell(order, extra) {{\n{sends}\n}}\n");
    let page =
        format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{takes}\n");
    repo(&[("server/io.ts", &server), ("web/a.ts", &page)])
}

const SENDS: &str = "  io.emit(\"update\", { type: \"paid\", orderId: order.id });\n  io.emit(\"update\", { type: \"sent\", at: 2 });";
const TAKES: &str = "socket.on(\"update\", (msg) => {\n  switch (msg.type) {\n    case \"paid\":\n      show(msg.orderId.trim());\n      break;\n    case \"sent\":\n      note(msg.at);\n      break;\n  }\n});";
const SENT: &str = "    case \"sent\":\n      note(msg.at);\n      break;\n";

#[track_caller]
fn right(seen: &Seen) {
    seen.is_right();
    assert_eq!(seen.notes(), Vec::<String>::new());
}

#[track_caller]
fn wrong(seen: &Seen) -> String {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.differences().len(), 1, "{lines:#?}");
    lines[1].clone()
}

#[test]
fn a_type_without_its_other_end() {
    right(&app(SENDS, TAKES));
    right(&app(
        &SENDS.replace("paid", "settled"),
        &TAKES.replace("paid", "settled"),
    ));
    // Nobody has a branch for it.
    let more = format!("{SENDS}\n  io.emit(\"update\", {{ type: \"lost\", at: 2 }});");
    let line = wrong(&app(&more, TAKES));
    assert!(
        line.contains("`lost` on `update.type`") && line.contains("nothing receives it"),
        "{line}"
    );
    // Nobody sends it.
    let only = SENDS.lines().next().unwrap();
    let line = wrong(&app(only, TAKES));
    assert!(
        line.contains("`sent`") && line.contains("nothing sends it"),
        "{line}"
    );
    // One name at one end only.
    let seen = app(&SENDS.replace("\"paid\"", "\"payed\""), TAKES);
    assert!(!seen.differences().is_empty());
}

#[test]
fn the_fields_of_one_type() {
    let line = wrong(&app(&SENDS.replace("orderId:", "order:"), TAKES));
    assert!(line.contains("`orderId` is read"), "{line}");
    let line = wrong(&app(&SENDS.replace("at: 2", "time: 2"), TAKES));
    assert!(line.contains("`at` is read"), "{line}");
    // Another type gives a field of that name.
    let more = SENDS.replace("at: 2", "orderId: 3, time: 2");
    let line = wrong(&app(&more, TAKES));
    assert!(line.contains("`at` is read"), "{line}");
}

#[test]
fn what_only_looks_like_a_fault() {
    for sends in [
        // A constant, a helper, a payload in steps, a spread.
        "  const PAID = \"paid\";\n  io.emit(\"update\", { type: PAID, orderId: order.id });\n  io.emit(\"update\", { type: \"sent\", at: 2 });",
        "  const send = (type, more) => io.emit(\"update\", { type, ...more });\n  send(\"paid\", { orderId: order.id });\n  send(\"sent\", { at: 2 });",
        "  const msg = { type: \"paid\" };\n  msg.orderId = order.id;\n  io.emit(\"update\", msg);\n  io.emit(\"update\", { ...extra, type: \"sent\", at: 2 });",
    ] {
        println!("{sends}");
        assert_eq!(app(sends, TAKES).differences(), Vec::<String>::new());
    }
    for takes in [
        "const handlers = {\n  paid: (msg) => show(msg.orderId),\n  sent: (msg) => note(msg.at),\n};\nsocket.on(\"update\", (msg) => handlers[msg.type]?.(msg));",
        "socket.on(\"update\", ({ type, orderId, at }) => {\n  if (type === \"paid\") show(orderId);\n  else note(at);\n});",
        "socket.on(\"update\", (msg) => store.add(msg));",
        "socket.on(\"update\", (msg) => { if (msg.type === \"paid\") show(msg.orderId); });\nsocket.on(\"update\", (msg) => { if (msg.type === \"sent\") note(msg.at); });",
    ] {
        println!("{takes}");
        assert_eq!(app(SENDS, takes).differences(), Vec::<String>::new());
    }
    // Two events with the same types are two things.
    let sends = format!("{SENDS}\n  io.emit(\"other\", {{ type: \"new\" }});");
    let takes = format!("{TAKES}\nsocket.on(\"other\", (x) => show(x.type));");
    right(&app(&sends, &takes));
}

#[test]
fn what_nobody_can_tell_says_so() {
    let line = |seen: Seen, why: &str| {
        assert_eq!(seen.differences(), Vec::<String>::new());
        let notes = seen.notes();
        assert!(notes.iter().any(|note| note.contains(why)), "{notes:?}");
    };
    // The one branch there is may be all that is wanted.
    let takes = TAKES.replace(SENT, "");
    line(app(SENDS, &takes), "asks for one type only");
    // A type that the code puts together may be the missing one.
    let sends = "  io.emit(\"update\", { type: \"paid\", orderId: order.id });\n  io.emit(\"update\", { type: order.kind, at: 2 });";
    line(app(sends, TAKES), "put together at run time");
}

#[test]
fn an_object_that_is_sent_as_text() {
    let sends = SENDS
        .replace("{ type", "JSON.stringify({ type")
        .replace(" });", " }));");
    let takes = TAKES.replace("(msg) => {", "(text) => {\n  const msg = JSON.parse(text);");
    right(&app(&sends, &takes));
    let seen = app(&sends.replace("\"sent\"", "\"shipped\""), &takes);
    assert!(!seen.differences().is_empty());
}

fn python(sends: &str) -> Seen {
    let server = format!("import socketio\nsio = socketio.AsyncServer()\nPAID = \"paid\"\n\n\nasync def tell(order):\n{sends}\n");
    let page =
        format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{TAKES}\n");
    repo(&[("server/app.py", &server), ("web/a.ts", &page)])
}

#[test]
fn a_server_in_python() {
    for sends in [
        "    await sio.emit(\"update\", {\"type\": \"paid\", \"orderId\": order})\n    await sio.emit(\"update\", {\"type\": \"sent\", \"at\": 1})",
        "    await pass_on(\"paid\", orderId=order)\n    await pass_on(\"sent\", at=1)\n\n\nasync def pass_on(kind, **more):\n    await sio.emit(\"update\", {\"type\": kind, **more})",
    ] {
        println!("{sends}");
        assert_eq!(python(sends).differences(), Vec::<String>::new());
        let seen = python(&sends.replace("\"sent\"", "\"shipped\""));
        assert!(!seen.differences().is_empty(), "{:?}", seen.notes());
    }
    let sends = "    await sio.emit(\"update\", {\"type\": \"paid\", \"orderId\": order})\n    await sio.emit(\"update\", {\"type\": \"sent\", \"time\": 1})";
    let line = wrong(&python(sends));
    assert!(line.contains("`at` is read"), "{line}");
}

#[test]
fn a_server_in_python_that_receives() {
    let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nsocket.emit(\"act\", { action: \"join\", room: 1 });\nsocket.emit(\"act\", { action: \"say\", text: \"a\" });\n";
    let server = "import socketio\nsio = socketio.AsyncServer()\n\n\n@sio.on(\"act\")\nasync def act(sid, data):\n    if data[\"action\"] == \"join\":\n        await join(data[\"room\"])\n    elif data[\"action\"] == \"say\":\n        await say(data[\"text\"])\n";
    let both = |server: &str, page: &str| repo(&[("server/app.py", server), ("web/a.ts", page)]);
    right(&both(server, page));
    let seen = both(server, &page.replace("\"say\"", "\"tell\""));
    assert!(!seen.differences().is_empty());
    let line = wrong(&both(server, &page.replace("room: 1", "roomId: 1")));
    assert!(line.contains("`room` is read"), "{line}");
    let class = "import socketio\nsio = socketio.AsyncServer()\n\n\nclass Room(socketio.AsyncNamespace):\n    async def on_act(self, sid, data):\n        kind = data.get(\"action\")\n        if kind == \"join\":\n            await join(data[\"room\"])\n        if kind == \"say\":\n            await say(data[\"text\"])\n\n\nsio.register_namespace(Room(\"/\"))\n";
    right(&both(class, page));
    let seen = both(class, &page.replace("\"say\"", "\"tell\""));
    assert!(!seen.differences().is_empty());
}

/// The type may stand in an object of the message.
#[test]
fn a_type_one_level_deeper() {
    let sends = SENDS
        .replace("{ type", "{ id: 1, data: { type")
        .replace(" });", " } });");
    let takes = TAKES
        .replace("msg.type", "msg.data.type")
        .replace("msg.orderId", "msg.data.orderId")
        .replace("msg.at", "msg.data.at");
    right(&app(&sends, &takes));
    let more = format!("{sends}\n  io.emit(\"update\", {{ id: 1, data: {{ type: \"lost\" }} }});");
    let line = wrong(&app(&more, &takes));
    assert!(line.contains("`lost` on `update.data.type`"), "{line}");
    let line = wrong(&app(&sends.replace("at: 2", "time: 2"), &takes));
    assert!(line.contains("`data.at` is read"), "{line}");

    let server = "import socketio\nsio = socketio.AsyncServer()\n\n\nasync def tell(order):\n    await send({\"type\": \"paid\", \"orderId\": order})\n    await send({\"type\": \"sent\", \"at\": 1})\n\n\nasync def send(data):\n    await sio.emit(\"update\", {\"id\": 1, \"data\": data})\n";
    let page =
        format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{takes}\n");
    let both = |server: &str| repo(&[("server/app.py", server), ("web/a.ts", &page)]);
    right(&both(server));
    let seen = both(&server.replace("\"sent\"", "\"shipped\""));
    assert!(!seen.differences().is_empty(), "{:?}", seen.notes());
}

/// `socket.json.send(...)`: only the name says what `socket` is, and nothing else has `json.send`.
#[test]
fn a_message_that_is_sent_as_json() {
    let handler = "const fs = require(\"fs\");\nexports.handle = (socket, order) => {\n  socket.json.send({ type: \"paid\", orderId: order.id });\n  socket.json.send({ type: \"sent\", at: 1 });\n};\n";
    let server = "const { Server } = require(\"socket.io\");\nconst parts = {};\nexports.add = (name, part) => { parts[name] = part; };\nnew Server(1).on(\"connection\", (socket) => {\n  for (const name of Object.keys(parts)) parts[name].handle(socket);\n});\n";
    let page = format!(
        "import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{}\n",
        TAKES.replace("\"update\"", "\"message\"")
    );
    let all = |handler: &str| {
        repo(&[
            ("server/io.js", server),
            ("server/orders.js", handler),
            ("web/a.ts", &page),
        ])
    };
    let seen = all(handler);
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert!(!seen.lists.ends.iter().any(|end| end.name.is_open()));
    let seen = all(&handler.replace("orderId:", "order:"));
    assert!(wrong(&seen).contains("`orderId` is read"));
}

/// The types reach a function that the code doesn't show.
#[test]
fn types_that_go_on_out_of_sight_get_one_line() {
    let takes = "socket.on(\"update\", (msg) => parts.main.handle(msg));";
    let seen = app(SENDS, takes);
    assert_eq!(seen.differences(), Vec::<String>::new());
    let notes = seen.notes();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("sees every message"), "{notes:?}");
    // One kind of message has nothing to tell apart.
    let one = SENDS.lines().next().unwrap();
    assert_eq!(app(one, takes).notes(), Vec::<String>::new());
}

/// The message has a name in the code. That is no second place that does something with it.
#[test]
fn a_message_that_stands_in_a_variable() {
    let sends = "function tell(m) { io.emit(\"update\", m); }\nconst paid = { type: \"paid\", orderId: order.id };\ntell(paid);\nconst lost = { type: \"sent\", at: 2 };\nio.emit(\"update\", lost);";
    let seen = app(sends, TAKES);
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert_eq!(seen.notes(), Vec::<String>::new());
    let seen = app(&sends.replace("\"paid\"", "\"payed\""), TAKES);
    assert!(!seen.differences().is_empty());
    let seen = app(&sends.replace("\"sent\"", "\"send\""), TAKES);
    assert!(!seen.differences().is_empty());
}

/// The name of a type is often a plain word. Code that never names the event takes none.
#[test]
fn a_type_that_is_a_plain_word_somewhere() {
    let sends = SENDS.replace("\"sent\"", "\"send\"");
    let server = format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(1);\nexport function tell(order) {{\n{sends}\n}}\n");
    let page =
        format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{TAKES}\n");
    let of = |file: &str, text: &str| {
        repo(&[("server/io.ts", &server), ("web/a.ts", &page), (file, text)])
    };
    let seen = of(
        "deploy.yaml",
        "steps:\n  - send: 'send'\n  - sent: 'sent'\n",
    );
    assert!(!seen.differences().is_empty());
    assert_eq!(seen.notes(), Vec::<String>::new());
    let seen = of(
        "web/keys.ts",
        "export const press = (key) => key.kind === \"send\" || key.kind === \"sent\";\n",
    );
    assert!(!seen.differences().is_empty());
    assert_eq!(seen.notes(), Vec::<String>::new());
    let seen = of("Taker.java", "on(\"update\", m -> { if (m.type.equals(\"send\")) go(); if (m.type.equals(\"sent\")) go(); });\n");
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert!(!seen.notes().is_empty());
}
