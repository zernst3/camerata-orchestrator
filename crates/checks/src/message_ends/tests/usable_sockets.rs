//! Web sockets without a library: the name of a message is one of its fields.

use super::{repo, Seen};

/// What the server does with a connection, and what the page does with its socket.
fn app(server: &str, page: &str) -> Seen {
    let server = format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (socket) => {{\n{server}\n}});\n");
    let page = format!("const socket = new WebSocket(`ws://${{location.host}}/live`);\n{page}\n");
    repo(&[("server/live.ts", &server), ("web/live.ts", &page)])
}

const SENDS: &str = "  socket.send(JSON.stringify({ type: \"paid\", orderId: 1 }));\n  socket.send(JSON.stringify({ type: \"sent\", at: 2 }));";
const TAKES: &str = "socket.onmessage = (event) => {\n  const msg = JSON.parse(event.data);\n  switch (msg.type) {\n    case \"paid\":\n      show(msg.orderId);\n      break;\n    case \"sent\":\n      note(msg.at);\n      break;\n  }\n};";

#[track_caller]
fn right(seen: &Seen) {
    seen.is_right();
    assert_eq!(seen.notes(), Vec::<String>::new());
}

/// The one sentence there is.
#[track_caller]
fn wrong(seen: &Seen) -> String {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.differences().len(), 1, "{lines:#?}");
    lines[1].clone()
}

#[test]
fn a_type_without_its_other_end() {
    right(&app(SENDS, TAKES));
    // Renamed at both ends.
    right(&app(
        &SENDS.replace("paid", "settled"),
        &TAKES.replace("paid", "settled"),
    ));
    let line = wrong(&app(
        &SENDS.replace("\"sent\"", "\"shipped\""),
        &TAKES.replace(
            "    case \"sent\":\n      note(msg.at);\n      break;\n",
            "",
        ),
    ));
    assert!(
        line.contains("`shipped`") && line.contains("nothing receives it"),
        "{line}"
    );
    let line = wrong(&app(
        &SENDS.replace(
            "  socket.send(JSON.stringify({ type: \"sent\", at: 2 }));",
            "",
        ),
        TAKES,
    ));
    assert!(
        line.contains("`sent`") && line.contains("nothing sends it"),
        "{line}"
    );
}

#[test]
fn the_ways_to_take_a_type() {
    for takes in [
        "socket.addEventListener(\"message\", (event) => {\n  const { type, orderId, at } = JSON.parse(event.data);\n  if (type === \"paid\") show(orderId);\n  else if (type === \"sent\") note(at);\n});",
        "socket.onmessage = ({ data }) => {\n  const msg = JSON.parse(data);\n  if (msg.type !== \"paid\" && msg.type !== \"sent\") return;\n  show(msg);\n};",
        "const handlers = {\n  paid: (msg) => show(msg.orderId),\n  sent(msg) { note(msg.at); },\n};\nsocket.onmessage = (event) => {\n  const msg = JSON.parse(event.data);\n  handlers[msg.type]?.(msg);\n};",
        "const read = (text) => { try { return JSON.parse(text); } catch { return null; } };\nsocket.onmessage = (event) => {\n  const msg = read(event.data);\n  if (!msg) return;\n  handle(msg);\n};\nfunction handle(msg) {\n  switch (msg.type) {\n    case \"paid\": return show(msg.orderId);\n    case \"sent\": return note(msg.at);\n    default: console.warn(\"unknown\", msg);\n  }\n}",
        "const PAID = \"paid\";\nsocket.onmessage = (event) => {\n  const msg = JSON.parse(event.data);\n  if (msg.type === PAID) show(msg.orderId);\n  if ([\"sent\"].includes(msg.type)) note(msg.at);\n};",
    ] {
        println!("{takes}");
        let seen = app(SENDS, takes);
        seen.is_right();
        let seen = app(&SENDS.replace("\"paid\"", "\"settled\""), takes);
        assert!(!seen.differences().is_empty(), "{:?}", seen.found.lines(&seen.lists));
    }
}

#[test]
fn the_ways_to_send_a_type() {
    for sends in [
        "  const msg = { type: \"paid\", orderId: 1 };\n  socket.send(JSON.stringify(msg));\n  socket.send(JSON.stringify({ type: \"sent\", at: 1 }));",
        "  const tell = (msg) => socket.send(JSON.stringify(msg));\n  tell({ type: \"paid\", orderId: 1 });\n  tell({ type: \"sent\", at: 1 });",
        "  const tell = (type, more) => socket.send(JSON.stringify({ type, ...more }));\n  tell(\"paid\", { orderId: 1 });\n  tell(\"sent\", { at: 1 });",
        "  const tell = (msg) => wss.clients.forEach((client) => { if (client.readyState === 1) client.send(JSON.stringify(msg)); });\n  tell({ type: \"paid\", orderId: 1 });\n  tell({ type: \"sent\", at: 1 });",
        "  tell(socket, { type: \"paid\", orderId: 1 });\n  tell(socket, { type: \"sent\", at: 1 });\n  function tell(ws, msg) { ws.send(JSON.stringify(msg)); }",
    ] {
        println!("{sends}");
        right(&app(sends, TAKES));
        let seen = app(&sends.replace("\"paid\"", "\"settled\""), TAKES);
        assert!(!seen.differences().is_empty(), "{:?}", seen.found.lines(&seen.lists));
        let line = wrong(&app(&sends.replace("orderId", "order_id"), TAKES));
        assert!(line.contains("`orderId` is read"), "{line}");
    }
}

/// Each type has its own fields, and a field is only looked for where its type is taken.
#[test]
fn the_fields_of_one_type() {
    let line = wrong(&app(&SENDS.replace("at: 2", "when: 2"), TAKES));
    assert!(line.contains("`at` is read"), "{line}");
    // The server's side takes them the same way.
    let server = "  socket.on(\"message\", (data) => {\n    const msg = JSON.parse(data.toString());\n    if (msg.type === \"join\") join(msg.room);\n  });";
    let page = |field: &str| {
        format!(
            "socket.onopen = () => socket.send(JSON.stringify({{ type: \"join\", {field}: 1 }}));"
        )
    };
    right(&app(server, &page("room")));
    let line = wrong(&app(server, &page("roomId")));
    assert!(line.contains("`room` is read"), "{line}");
}

#[test]
fn what_nobody_can_tell() {
    let none = |seen: Seen, why: &str| {
        assert_eq!(seen.differences(), Vec::<String>::new());
        let notes = seen.notes();
        assert!(notes.iter().any(|note| note.contains(why)), "{notes:?}");
    };
    // One sender doesn't show its message.
    let hidden =
        "  socket.send(JSON.stringify({ type: \"sent\", at: 2 }));\n  socket.send(load());";
    none(app(hidden, TAKES), "put together at run time");
    // Every message goes on.
    let every = TAKES.replace("  switch", "  store.put(msg);\n  switch");
    let seen = app(&SENDS.replace("\"sent\", at", "\"shipped\", at"), &every);
    assert_eq!(
        seen.differences().len(),
        1,
        "{:?}",
        seen.found.lines(&seen.lists)
    );
    // The other end is another program.
    let foreign = "const feed = new WebSocket(\"wss://feed.shop.test/v1\");\nfeed.onmessage = (event) => {\n  const msg = JSON.parse(event.data);\n  if (msg.type === \"price\") show(msg.value);\n};";
    none(
        app(SENDS, &format!("{TAKES}\n{foreign}")),
        "does not show the program",
    );
    // Messages without a type are named as not read.
    none(
        app(
            "  socket.send(JSON.stringify({ price: 1 }));",
            "socket.onmessage = (event) => show(JSON.parse(event.data).price);",
        ),
        "messages without a type",
    );
}

/// What only looks like a web socket.
#[test]
fn another_send_is_no_web_socket() {
    let more = "export const answer = (res) => res.send(JSON.stringify({ type: \"other\" }));\nexport const ask = () => { const x = new XMLHttpRequest(); x.send(JSON.stringify({ type: \"third\" })); };";
    right(&app(SENDS, &format!("{TAKES}\n{more}")));
}

// ── a server in Python ───────────────────────────────────────────────────────

fn python(server: &str, page: &str) -> Seen {
    let server = format!("import json\nfrom fastapi import FastAPI, WebSocket\n\napp = FastAPI()\n\n\n@app.websocket(\"/live\")\nasync def live(websocket: WebSocket):\n    await websocket.accept()\n{server}");
    let page = format!("const socket = new WebSocket(`ws://${{location.host}}/live`);\n{page}\n");
    repo(&[("server/live.py", &server), ("web/live.ts", &page)])
}

const JOINS: &str = "socket.onopen = () => {\n  socket.send(JSON.stringify({ type: \"join\", room: 1 }));\n  socket.send(JSON.stringify({ type: \"say\", text: \"a\" }));\n};";

#[test]
fn a_server_in_python_sends() {
    for sends in [
        "    await websocket.send_json({\"type\": \"paid\", \"orderId\": 1})\n    await websocket.send_json({\"type\": \"sent\", \"at\": 2})\n",
        "    await websocket.send_text(json.dumps({\"type\": \"paid\", \"orderId\": 1}))\n    text = json.dumps(dict(type=\"sent\", at=2))\n    await websocket.send_text(text)\n",
        "    await tell(websocket, {\"type\": \"paid\", \"orderId\": 1})\n    await tell(websocket, {\"type\": \"sent\", \"at\": 2})\n\n\nasync def tell(ws, message):\n    await ws.send_json(message)\n",
        "    async def tell(kind, **more):\n        pass\n\n    message = {\"type\": \"paid\"}\n    message[\"orderId\"] = 1\n    await websocket.send_json(message)\n    await websocket.send_json({\"type\": \"sent\", \"at\": 2})\n",
        "    room = Room()\n    await room.tell({\"type\": \"paid\", \"orderId\": 1})\n    await room.tell({\"type\": \"sent\", \"at\": 2})\n\n\nclass Room:\n    def __init__(self):\n        self.active: list[WebSocket] = []\n\n    async def tell(self, message: dict):\n        for connection in self.active:\n            await connection.send_json(message)\n",
    ] {
        println!("{sends}");
        right(&python(sends, TAKES));
        let seen = python(&sends.replace("\"paid\"", "\"settled\""), TAKES);
        assert!(!seen.differences().is_empty(), "{:?}", seen.found.lines(&seen.lists));
        let line = wrong(&python(&sends.replace("orderId", "order_id"), TAKES));
        assert!(line.contains("`orderId` is read"), "{line}");
    }
}

#[test]
fn a_server_in_python_receives() {
    for takes in [
        "    while True:\n        data = await websocket.receive_json()\n        if data[\"type\"] == \"join\":\n            await join(data[\"room\"])\n        elif data[\"type\"] == \"say\":\n            await say(data[\"text\"])\n",
        "    while True:\n        raw = await websocket.receive_text()\n        data = json.loads(raw)\n        kind = data.get(\"type\")\n        if kind == \"join\":\n            await join(data[\"room\"])\n        if kind in (\"say\", \"whisper\"):\n            await say(data[\"text\"])\n",
        "    async for data in websocket.iter_json():\n        match data[\"type\"]:\n            case \"join\":\n                await join(data[\"room\"])\n            case \"say\":\n                await say(data[\"text\"])\n            case _:\n                raise ValueError(\"unknown\")\n",
        "    while True:\n        await handle(json.loads(await websocket.receive_text()))\n\n\nasync def handle(message):\n    if message[\"type\"] == \"join\":\n        return await join(message[\"room\"])\n    if message[\"type\"] != \"say\":\n        return\n    await say(message[\"text\"])\n",
        "    while True:\n        data = await websocket.receive_json()\n        await HANDLERS[data[\"type\"]](data)\n\n\nHANDLERS = {\"join\": join, \"say\": say}\n",
    ] {
        println!("{takes}");
        let seen = python(takes, JOINS);
        assert_eq!(seen.differences(), Vec::<String>::new());
        let seen = python(takes, &JOINS.replace("\"join\"", "\"enter\""));
        assert!(!seen.differences().is_empty(), "{:?}", seen.found.lines(&seen.lists));
        if takes.contains("\"room\"") {
            let line = wrong(&python(takes, &JOINS.replace("room", "roomId")));
            assert!(line.contains("`room` is read"), "{line}");
        }
    }
}

/// A server in Python that is itself the client of another server.
#[test]
fn two_connections_in_one_file() {
    let more = "\n\nasync def feed():\n    async with session.ws_connect(URL) as upstream:\n        await upstream.send_json({\"type\": \"watch\", \"of\": 1})\n        event = await upstream.receive_json()\n        if event[\"type\"] == \"price\":\n            print(event[\"value\"])\n";
    let sends = "    await websocket.send_json({\"type\": \"paid\", \"orderId\": 1})\n    await websocket.send_json({\"type\": \"sent\", \"at\": 2})\n";
    let seen = python(&format!("{sends}{more}"), TAKES);
    assert_eq!(seen.differences(), Vec::<String>::new());
    let notes = seen.notes();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("does not show the program")),
        "{notes:?}"
    );
}

#[test]
fn a_python_server_that_does_not_show_its_messages() {
    let sends = "    await websocket.send_json({\"type\": \"paid\", \"orderId\": 1})\n    async for event in queue:\n        await websocket.send_json(event)\n";
    let seen = python(sends, TAKES);
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert!(!seen.notes().is_empty());
}
