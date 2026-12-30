//! Plain web sockets: a server that sends on what it got, and messages that don't say what they
//! are.

use super::repo;

/// Differences, and lines that say what isn't compared.
fn seen(files: &[(&str, &str)]) -> (usize, usize) {
    let seen = repo(files);
    let lines = seen.found.lines(&seen.lists);
    println!("{lines:?}");
    let is_note = |line: &&String| line.contains("Can't tell") || line.contains("Not read");
    let notes = lines.iter().filter(is_note).count();
    (seen.found.differences.len(), notes)
}

/// A page that sends a text and reads `user` and `reads` of what comes. `kind` is its type.
fn page(kind: Option<&str>, reads: &str) -> String {
    let (says, asks) = match kind {
        Some(kind) => (
            format!("type: \"{kind}\", "),
            "if (m.type === \"chat\") ".to_string(),
        ),
        None => Default::default(),
    };
    format!("const ws = new WebSocket(\"ws://\" + location.host);\nform.onsubmit = () => ws.send(JSON.stringify({{ {says}user: a.value, text: b.value }}));\nws.onmessage = (e) => {{\n  const m = JSON.parse(e.data);\n  {asks}show(m.user, m.{reads});\n}};\n")
}

fn node(handler: &str) -> String {
    format!("const WebSocket = require(\"ws\");\nconst wss = new WebSocket.Server({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.on(\"message\", (data) => {{ {handler} }});\n}});\n")
}

fn python(handler: &str) -> String {
    let manager = match handler.contains("manager") {
        true => "class Manager:\n    def __init__(self):\n        self.active = []\n    async def tell(self, message: str):\n        for c in self.active:\n            await c.send_text(message)\nmanager = Manager()\n",
        false => "peers = []\n",
    };
    format!("import json\nfrom fastapi import FastAPI, WebSocket\napp = FastAPI()\n{manager}@app.websocket(\"/ws\")\nasync def chat(ws: WebSocket):\n    await ws.accept()\n    while True:\n        {handler}\n")
}

/// The same server with a page that is right, and one that reads a field nobody gives.
#[track_caller]
fn tells(file: &str, server: &str) {
    for kind in [None, Some("chat")] {
        let run = |reads: &str| seen(&[(file, server), ("web.js", &page(kind, reads))]);
        assert_eq!(run("text"), (0, 0), "{kind:?} {server}");
        assert_eq!(run("txt").0, 1, "{kind:?} {server}");
    }
}

/// A page that reads a field of which nobody can say that it is missing.
#[track_caller]
fn is_quiet(file: &str, server: &str) {
    for kind in [None, Some("chat")] {
        let web = page(kind, "txt");
        let found = seen(&[(file, server), ("web.js", &web)]);
        assert_eq!(found.0, 0, "{kind:?} {server}");
    }
}

#[test]
fn a_text_that_a_server_sends_on() {
    for handler in [
        "wss.clients.forEach((c) => { if (c.readyState === 1) c.send(data); });",
        "wss.clients.forEach((c) => c.send(data.toString()));",
        "const text = String(data); console.log(text); wss.clients.forEach((c) => c.send(text));",
        "const m = JSON.parse(data); wss.clients.forEach((c) => c.send(JSON.stringify(m)));",
        "const m = JSON.parse(data); m.at = 1; wss.clients.forEach((c) => c.send(JSON.stringify(m)));",
        "const m = JSON.parse(data); wss.clients.forEach((c) => c.send(JSON.stringify({ ...m, at: 1 })));",
    ] {
        tells("server.js", &node(handler));
    }
    for handler in [
        "const m = JSON.parse(data); m.txt = m.text; wss.clients.forEach((c) => c.send(JSON.stringify(m)));",
        "const m = clean(JSON.parse(data)); wss.clients.forEach((c) => c.send(JSON.stringify(m)));",
        "const m = JSON.parse(data); clean(m); wss.clients.forEach((c) => c.send(JSON.stringify(m)));",
        "const m = JSON.parse(data); wss.clients.forEach((c) => c.send(JSON.stringify({ ...m, ...more })));",
        "wss.clients.forEach((c) => c.send(translate(data)));",
    ] {
        is_quiet("server.js", &node(handler));
    }
}

#[test]
fn a_text_that_python_sends_on() {
    for handler in [
        "data = await ws.receive_text()\n        await manager.tell(data)",
        "data = await ws.receive_text()\n        print(data)\n        for c in peers:\n            await c.send_text(data)",
        "data = await ws.receive_json()\n        await ws.send_json(data)",
        "data = json.loads(await ws.receive_text())\n        await manager.tell(json.dumps(data))",
        "data = json.loads(await ws.receive_text())\n        data[\"at\"] = 1\n        await manager.tell(json.dumps(data))",
        "async for data in ws.iter_text():\n            await manager.tell(data)",
    ] {
        tells("server.py", &python(handler));
    }
    for handler in [
        "data = json.loads(await ws.receive_text())\n        data[\"txt\"] = data[\"text\"]\n        await manager.tell(json.dumps(data))",
        "data = await ws.receive_json()\n        data[\"txt\"] = data.pop(\"text\")\n        await ws.send_json(data)",
        "data = await ws.receive_json()\n        fill(data)\n        await ws.send_json(data)",
        "data = await ws.receive_text()\n        data = translate(data)\n        await manager.tell(data)",
        "data = await ws.receive_json()\n        await ws.send_json(clean(data))",
    ] {
        is_quiet("server.py", &python(handler));
    }
}

/// What the server sends on is not what the page waits for.
#[test]
fn another_type_is_sent_on() {
    let server = node("wss.clients.forEach((c) => c.send(data));")
        + "const stop = () => wss.clients.forEach((c) => c.send(JSON.stringify({ type: \"end\" })));\n";
    let found = seen(&[
        ("server.js", &server),
        ("web.js", &page(Some("chat"), "text")),
    ]);
    assert_eq!(found.0, 1);
}

/// A message without a type that the server makes itself.
#[test]
fn a_message_without_a_type() {
    let run = |sends: &str| {
        let server = node(&format!(
            "const {{ user, text }} = JSON.parse(data); wss.clients.forEach((c) => c.send(JSON.stringify({sends})));"
        ));
        seen(&[("server.js", &server), ("web.js", &page(None, "text"))])
    };
    assert_eq!(run("{ user, text, at: 1 }"), (0, 0));
    assert_eq!(run("{ user, body: text }").0, 1);
    // Unknown fields, and a message that isn't shown.
    assert_eq!(run("{ user, ...more }").0, 0);
    assert_eq!(run("load(user)").0, 0);
}

/// Nothing says which connection a message without a type is for: they stay in the line of what
/// isn't read.
#[test]
fn messages_without_a_type_on_several_connections() {
    let server = node("wss.clients.forEach((c) => c.send(data));");
    let web = page(None, "txt");
    let is_named = |files: &[(&str, &str)]| {
        let seen = repo(files);
        assert_eq!(seen.differences(), Vec::<String>::new());
        let notes = seen.notes();
        let is_it = |note: &String| note.contains("messages without a type");
        assert!(notes.iter().any(is_it), "{notes:?}");
    };
    let more = format!("{web}const other = new WebSocket(\"ws://\" + location.host + \"/b\");\nother.onmessage = (e) => draw(JSON.parse(e.data).line);\n");
    is_named(&[("server.js", &server), ("web.js", &more)]);
    let second = "const other = new WebSocket.Server({ port: 2 });\nother.on(\"connection\", (ws) => ws.send(JSON.stringify({ line: 1 })));\n";
    let two = format!("{server}{second}");
    is_named(&[("server.js", &two), ("web.js", &web)]);
    // Only words that every program has.
    let plain = "const ws = new WebSocket(\"ws://\" + location.host);\nws.onmessage = (e) => { const m = JSON.parse(e.data); show(m.id, m.name, m.size); };\n";
    let sends = "const { WebSocketServer } = require(\"ws\");\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => ws.send(JSON.stringify({ id: 1, name: 2 })));\n";
    is_named(&[("server.js", sends), ("web.js", plain)]);
}
