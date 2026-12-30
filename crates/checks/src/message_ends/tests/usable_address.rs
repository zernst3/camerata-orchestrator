//! Where the address of a page leads to the one server of the repository, a type that only one of
//! them knows is a difference, also when it is the only one.

use super::repo;

/// Differences, and lines that say that the code doesn't show the other program.
fn seen(file: &str, server: &str, address: &str, kind: &str) -> (usize, usize) {
    let web = format!("const ws = new WebSocket({address});\nform.onsubmit = () => ws.send(JSON.stringify({{ type: \"{kind}\", text: b.value }}));\nws.onmessage = (e) => {{\n  const m = JSON.parse(e.data);\n  if (m.type === \"said\") show(m.text);\n}};\n");
    let seen = repo(&[(file, server), ("web.js", &web)]);
    let lines = seen.found.lines(&seen.lists).concat();
    println!("{lines}");
    let apart = lines.matches("does not show the program at the other end");
    (seen.found.differences.len(), apart.count())
}

const SENDS_ON: &str = "wss.clients.forEach((c) => c.send(data));";

fn node(options: &str, handler: &str) -> String {
    format!("const {{ WebSocketServer }} = require(\"ws\");\nconst wss = new WebSocketServer({options});\nwss.on(\"connection\", (ws) => {{\n  ws.on(\"message\", (data) => {{ {handler} }});\n}});\n")
}

#[test]
fn the_address_names_the_server() {
    for (options, address) in [
        ("{ port: 8080 }", "\"ws://localhost:8080\""),
        ("{ port: process.env.PORT || 8080 }", "`ws://${location.hostname}:8080`"),
        ("{ server, path: \"/live\" }", "`wss://${location.host}/live?token=${token}`"),
        ("{ server, path: \"/live\" }", "(location.protocol === \"https:\" ? \"wss://\" : \"ws://\") + location.host + \"/live\""),
    ] {
        let server = node(options, SENDS_ON);
        assert_eq!(seen("server.js", &server, address, "said"), (0, 0), "{address}");
        assert_eq!(seen("server.js", &server, address, "say"), (1, 0), "{address}");
    }
}

#[test]
fn the_address_names_a_server_in_python() {
    let server = "from fastapi import APIRouter, WebSocket\nrouter = APIRouter()\n@router.websocket(\"/rooms/{room}\")\nasync def chat(ws: WebSocket, room: str):\n    await ws.accept()\n    data = await ws.receive_text()\n    await ws.send_text(data)\n";
    let address = "`ws://${location.host}/api/rooms/${room}`";
    assert_eq!(seen("server.py", server, address, "said"), (0, 0));
    assert_eq!(seen("server.py", server, address, "say"), (1, 0));
}

#[test]
fn the_address_names_another_program_or_none() {
    for (options, address) in [
        ("{ port: 8080 }", "\"ws://localhost:9000\""),
        (
            "{ server, path: \"/live\" }",
            "`ws://${location.host}/feed`",
        ),
        ("{ server, path: \"/live\" }", "address"),
        ("{ server }", "`ws://${location.host}`"),
        ("{ port: 8080 }", "\"wss://feed.shop.test:8080\""),
    ] {
        let found = seen("server.js", &node(options, SENDS_ON), address, "say");
        assert_eq!(found.0, 0, "{address}");
        assert_ne!(found.1, 0, "{address}");
    }
}

/// A server that takes each message and asks for no type.
#[test]
fn a_server_that_asks_for_no_type() {
    let handler = "const m = JSON.parse(data); store(m.text);";
    let server = node("{ port: 8080 }", handler);
    let found = seen("server.js", &server, "\"ws://localhost:8080\"", "say");
    assert_eq!(found.0, 0);
}

/// The class of the server has another name for the field with the type.
#[test]
fn a_type_with_another_name_in_the_class() {
    let server = "from typing import Literal\nfrom pydantic import BaseModel, Field\nfrom fastapi import FastAPI, WebSocket\napp = FastAPI()\nclass Said(BaseModel):\n    kind: Literal[\"said\"] = Field(alias=\"type\")\n    text: str\n@app.websocket(\"/live\")\nasync def chat(ws: WebSocket):\n    await ws.accept()\n    m = Said.model_validate(await ws.receive_json())\n    if isinstance(m, Said):\n        store(m.text)\n";
    let found = seen("server.py", server, "`ws://${location.host}/live`", "said");
    assert_eq!(found.0, 0);
}
