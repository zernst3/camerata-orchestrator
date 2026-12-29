//! Messages of a Python server that are objects of a class of its own: a pydantic model, a
//! dataclass, a `TypedDict`.

use super::{repo, Seen};

const PAGE: &str = "const socket = new WebSocket(`ws://${location.host}/live`);\nsocket.onmessage = (event) => {\n  const message = JSON.parse(event.data);\n  if (message.type === \"paid\") show(message.order.toFixed());\n  if (message.type === \"sent\") done(message.at);\n};\n";

fn seen(models: &str, sends: &str, page: &str) -> Seen {
    let server = format!("import json\nfrom dataclasses import asdict\nfrom fastapi import FastAPI, WebSocket\nfrom .models import Paid, Sent\n\napp = FastAPI()\n\n\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n{sends}");
    repo(&[
        ("server/__init__.py", ""),
        ("server/models.py", models),
        ("server/live.py", &server),
        ("web/live.ts", page),
    ])
}

const PYDANTIC: &str = "from typing import Literal\nfrom pydantic import BaseModel\n\n\nclass Message(BaseModel):\n    type: str\n\n\nclass Paid(Message):\n    type: Literal[\"paid\"] = \"paid\"\n    order: int\n\n\nclass Sent(Message):\n    type: Literal[\"sent\"] = \"sent\"\n    at: int = 0\n";
const DATACLASS: &str = "from dataclasses import dataclass\n\n\n@dataclass\nclass Paid:\n    order: int\n    type: str = \"paid\"\n\n\n@dataclass(frozen=True)\nclass Sent:\n    at: int = 0\n    type: str = \"sent\"\n";
const TYPED: &str = "from typing import TypedDict\n\n\nclass Paid(TypedDict):\n    type: str\n    order: int\n\n\nclass Sent(TypedDict, total=False):\n    type: str\n    at: int\n";

const WAYS: &[(&str, &str)] = &[
    (PYDANTIC, "    await ws.send_json(Paid(order=1).model_dump())\n    await ws.send_json(Sent().model_dump())\n"),
    (PYDANTIC, "    await ws.send_text(Paid(order=1).model_dump_json())\n    await ws.send_text(Sent(at=3).json())\n"),
    (PYDANTIC, "    paid = Paid(order=1)\n    await ws.send_json(paid.model_dump(mode=\"json\"))\n    await tell(ws, Sent(at=2))\n\n\nasync def tell(ws, message):\n    await ws.send_json(message.dict())\n"),
    (DATACLASS, "    await ws.send_json(asdict(Paid(order=1)))\n    await ws.send_text(json.dumps(asdict(Sent(2))))\n"),
    (DATACLASS, "    await ws.send_json(asdict(Paid(1)))\n    await ws.send_json(asdict(Sent()))\n"),
    (TYPED, "    await ws.send_json(Paid(type=\"paid\", order=1))\n    await ws.send_json(Sent(type=\"sent\", at=1))\n"),
];

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

#[test]
fn a_model_is_compared() {
    for (models, sends) in WAYS {
        println!("{sends}");
        let right = seen(models, sends, PAGE);
        assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
        assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
        // The page looks for another name.
        let other = seen(models, sends, &PAGE.replace("\"paid\"", "\"settled\""));
        assert!(!other.found.differences.is_empty(), "{:#?}", lines(&other));
        // The page reads another field.
        let other = seen(
            models,
            sends,
            &PAGE.replace("message.order", "message.orderId"),
        );
        assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
        assert!(
            lines(&other).concat().contains("orderId"),
            "{:#?}",
            lines(&other)
        );
    }
}

/// The class says that more is sent, or the same under another name.
#[test]
fn a_model_that_may_be_sent_in_another_way() {
    let page = PAGE.replace("message.order", "message.orderId");
    let sends = WAYS[0].1;
    for models in [
        PYDANTIC.replace("    type: str\n", "    type: str\n    model_config = ConfigDict(extra=\"allow\")\n"),
        PYDANTIC.replace("    type: str\n", "    type: str\n\n    class Config:\n        alias_generator = camel\n"),
        PYDANTIC.replace("    order: int\n", "    order: int = Field(serialization_alias=\"orderId\")\n"),
        PYDANTIC.replace("    order: int\n", "    order: int\n\n    @computed_field\n    @property\n    def orderId(self) -> int:\n        return self.order\n"),
        PYDANTIC.replace("    order: int\n", "    order: int\n\n    @model_serializer\n    def out(self):\n        return {\"type\": \"paid\", \"orderId\": self.order}\n"),
        PYDANTIC.replace("    order: int\n", "    order: int\n\n    def model_dump(self, **more):\n        return {**super().model_dump(**more), \"orderId\": self.order}\n"),
        PYDANTIC.replace("class Message(BaseModel)", "class Message(Base)").replace("import BaseModel", "import BaseModel\nfrom elsewhere import Base"),
    ] {
        println!("{models}");
        let found = seen(&models, sends, &page);
        assert!(found.found.differences.is_empty(), "{:#?}", lines(&found));
        assert!(lines(&found).len() > 1, "{:#?}", lines(&found));
    }
    for sends in [
        "    await ws.send_json(Paid(order=1).model_dump(by_alias=True) | {\"orderId\": 1})\n    await ws.send_json(Sent().model_dump())\n",
        "    message = Paid(order=1).model_dump()\n    message[\"orderId\"] = 1\n    await ws.send_json(message)\n    await ws.send_json(Sent().model_dump())\n",
    ] {
        println!("{sends}");
        let found = seen(PYDANTIC, sends, &page);
        assert!(found.found.differences.is_empty(), "{:#?}", lines(&found));
    }
    // What has no value of its own is left out.
    let sends = "    await ws.send_json(Paid(order=1).model_dump())\n    await ws.send_json(Sent().model_dump(exclude_unset=True))\n";
    let found = seen(
        PYDANTIC,
        sends,
        &PAGE.replace("message.at", "message.at.toFixed()"),
    );
    assert!(found.found.differences.is_empty(), "{:#?}", lines(&found));
    assert!(lines(&found).len() > 1, "{:#?}", lines(&found));
}

/// The name of the message is set after the object was made.
#[test]
fn a_model_that_is_changed() {
    let sends = "    paid = Paid(order=1)\n    paid.type = kind()\n    await ws.send_json(paid.model_dump())\n    await ws.send_json(Sent().model_dump())\n";
    let page = PAGE.replace("\"paid\"", "\"settled\"");
    let found = seen(PYDANTIC, sends, &page);
    assert!(found.found.differences.is_empty(), "{:#?}", lines(&found));
    assert!(lines(&found).len() > 1, "{:#?}", lines(&found));
}

/// The same with Socket.IO: only the fields come from the class.
#[test]
fn a_model_in_an_event() {
    let server = |sends: &str| {
        format!("import socketio\nfrom .models import Paid, Sent\nsio = socketio.AsyncServer()\n\n\nasync def tell(order):\n    await sio.emit(\"sent\", {{\"at\": 1}})\n    {sends}\n")
    };
    let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"sent\", (msg) => done(msg.at));\nsocket.on(\"paid\", (msg) => show(msg.order.toFixed()));\n";
    let seen = |page: &str| {
        repo(&[
            ("server/__init__.py", ""),
            ("server/models.py", PYDANTIC),
            (
                "server/live.py",
                &server("await sio.emit(\"paid\", Paid(order=order).model_dump())"),
            ),
            ("web/live.ts", page),
        ])
    };
    let right = seen(page);
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
    assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
    let other = seen(&page.replace("msg.order", "msg.orderId"));
    assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
}
