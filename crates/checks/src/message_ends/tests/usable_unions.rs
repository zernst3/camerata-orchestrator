//! Messages that a model of `pydantic` takes in Python: one class, or the one of a union that
//! fits, and what is done with the object.

use super::{repo, Seen};

const WEB: &str = "const ws = new WebSocket(`ws://${location.host}/live`);\nexport const pay = () => ws.send(JSON.stringify({ type: \"paid\", id: \"a\", nick: \"b\" }));\nexport const leave = () => ws.send(JSON.stringify({ type: \"left\", id: \"a\" }));\n";
const HEAD: &str = "from typing import Annotated, Literal, Union\nfrom pydantic import BaseModel, Field, RootModel, TypeAdapter, parse_obj_as\nfrom fastapi import FastAPI, WebSocket\napp = FastAPI()\n";
const MODELS: &str = "class Paid(BaseModel):\n    type: Literal[\"paid\"]\n    id: str\n    nick: str\nclass Left(BaseModel):\n    type: Literal[\"left\"] = \"left\"\n    id: str\nMessage = Annotated[Union[Paid, Left], Field(discriminator=\"type\")]\nadapter = TypeAdapter(Message)\n";
const ONE: &str =
    "class Message(BaseModel):\n    type: str\n    id: str\n    nick: str | None = None\n";
const BY_CLASS: &str =
    "if isinstance(m, Paid):\n    pay(m.id, m.nick)\nelif isinstance(m, Left):\n    leave(m.id)";
const BY_TYPE: &str =
    "if m.type == \"paid\":\n    pay(m.id, m.nick)\nelif m.type == \"left\":\n    leave(m.id)";
const BY_CASE: &str =
    "match m:\n    case Paid():\n        pay(m.id, m.nick)\n    case Left(id=i):\n        leave(i)";

fn server(before: &str, body: &str) -> String {
    let body = body.replace('\n', "\n        ");
    format!("{HEAD}{before}@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    while True:\n        {body}\n")
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

fn seen(web: &str, server: &str) -> Seen {
    repo(&[("web/live.js", web), ("server/live.py", server)])
}

/// Differences, and whether something can't be told.
#[track_caller]
fn check(web: &str, server: &str, differences: usize, cant_tell: bool) {
    let seen = seen(web, server);
    let all = lines(&seen);
    assert_eq!(
        seen.found.differences.len(),
        differences,
        "{server} {all:#?}"
    );
    let says = all.concat().contains("Can't tell");
    assert_eq!(says, cant_tell, "{server} {all:#?}");
}

/// Nothing on the right app; both ends of a name that is wrong at one side, whichever it is.
#[track_caller]
fn knows_the_names(server: &str) {
    check(WEB, server, 0, false);
    check(&WEB.replace("\"left\"", "\"gone\""), server, 2, false);
    check(WEB, &server.replace("\"left\"", "\"gone\""), 2, false);
}

/// The same, and a field that a class needs and the message doesn't have.
#[track_caller]
fn knows_all(server: &str) {
    knows_the_names(server);
    let web = WEB.replace("nick:", "nack:");
    check(&web, server, 1, false);
    assert!(lines(&seen(&web, server)).concat().contains("`nick`"));
}

#[test]
fn the_class_of_a_union_that_fits() {
    let json = "m = adapter.validate_python(await ws.receive_json())\n";
    let text = "m = adapter.validate_json(await ws.receive_text())\n";
    for take in [BY_CLASS, BY_TYPE, BY_CASE] {
        knows_all(&server(MODELS, &format!("{json}{take}")));
        knows_all(&server(MODELS, &format!("{text}{take}")));
    }
    let old = format!("m = parse_obj_as(Message, await ws.receive_json())\n{BY_CLASS}");
    knows_all(&server(MODELS, &old));
    let inline = "m = TypeAdapter(Paid | Left).validate_python(await ws.receive_json())\n";
    knows_all(&server(MODELS, &format!("{inline}{BY_CLASS}")));
    let root = MODELS.replace("Message = Annotated[Union[Paid, Left], Field(discriminator=\"type\")]\nadapter = TypeAdapter(Message)\n", "class Message(RootModel):\n    root: Annotated[Union[Paid, Left], Field(discriminator=\"type\")]\n");
    let body = format!("m = Message.model_validate(await ws.receive_json()).root\n{BY_CLASS}");
    knows_all(&server(&root, &body));
}

#[test]
fn an_object_that_goes_on() {
    let take = "adapter.validate_python(await ws.receive_json())";
    let parse = format!("{MODELS}def parse(raw):\n    return adapter.validate_python(raw)\n");
    let body = format!("m = parse(await ws.receive_json())\n{BY_CLASS}");
    knows_all(&server(&parse, &body));
    let inner = BY_CLASS.replace('\n', "\n    ");
    let handle = format!("{MODELS}async def handle(m):\n    {inner}\n");
    knows_all(&server(&handle, &format!("await handle({take})")));
    let on = format!("{MODELS}def on_paid(m: Paid):\n    pay(m.id, m.nick)\ndef on_left(m: Left):\n    leave(m.id)\n");
    let by_name = format!("{on}ON = {{\"paid\": on_paid, \"left\": on_left}}\n");
    knows_all(&server(&by_name, &format!("m = {take}\nON[m.type](m)")));
    let by_class = format!("{on}ON = {{Paid: on_paid, Left: on_left}}\n");
    knows_all(&server(&by_class, &format!("m = {take}\nON[type(m)](m)")));
    // Everything else is done for the other one.
    let rest = "if isinstance(m, Paid):\n    pay(m.id, m.nick)\nelse:\n    leave(m.id)";
    knows_all(&server(MODELS, &format!("m = {take}\n{rest}")));
}

#[test]
fn a_class_that_a_table_has_for_the_name() {
    let models = format!("{MODELS}MODELS = {{\"paid\": Paid, \"left\": Left}}\n");
    let body =
        format!("raw = await ws.receive_json()\nm = MODELS[raw[\"type\"]](**raw)\n{BY_CLASS}");
    knows_all(&server(&models, &body));
}

/// `m = Message(**raw)` and then `m.type == "paid"`.
#[test]
fn one_class_for_all_messages() {
    for made in [
        "Message(**await ws.receive_json())",
        "Message.model_validate(await ws.receive_json())",
        "Message.model_validate_json(await ws.receive_text())",
    ] {
        knows_the_names(&server(ONE, &format!("m = {made}\n{BY_TYPE}")));
    }
    let kinds =
        "from enum import Enum\nclass Kind(str, Enum):\n    PAID = \"paid\"\n    LEFT = \"left\"\n";
    let one = format!("{kinds}{}", ONE.replace("type: str", "type: Kind"));
    let by_kind = BY_TYPE
        .replace("\"paid\"", "Kind.PAID")
        .replace("\"left\"", "Kind.LEFT");
    let body = format!("m = Message(**await ws.receive_json())\n{by_kind}");
    knows_the_names(&server(&one, &body));
    // The class needs a field that one message doesn't have.
    let strict = ONE.replace("nick: str | None = None", "nick: str");
    let body = format!("m = Message(**await ws.receive_json())\n{BY_TYPE}");
    check(WEB, &server(&strict, &body), 1, false);
}

/// What the code doesn't show is said, and nothing is reported for certain.
#[test]
fn classes_that_do_not_say_it_all() {
    let body = format!("m = adapter.validate_python(await ws.receive_json())\n{BY_CLASS}");
    let wrong = WEB.replace("\"left\"", "\"gone\"");
    let without_names = MODELS
        .replace("Literal[\"paid\"]", "str")
        .replace("Literal[\"left\"] = \"left\"", "str");
    let another = format!(
        "from kit import Third\n{}",
        MODELS.replace("Union[Paid, Left]", "Union[Paid, Left, Third]")
    );
    // The field has another name in the message.
    let renamed = MODELS
        .replace(
            "type: Literal[\"paid\"]",
            "kind: Literal[\"paid\"] = Field(alias=\"type\")",
        )
        .replace(
            "type: Literal[\"left\"] = \"left\"",
            "kind: Literal[\"left\"] = Field(alias=\"type\")",
        );
    for models in [without_names, another, renamed] {
        check(WEB, &server(&models, &body), 0, true);
        check(&wrong, &server(&models, &body), 0, true);
    }
}

/// `who = m["id"]` for each message does nothing with one that nobody asks for, and
/// `last = m.id` may be all that is done with it. It was "agrees" without a word.
#[test]
fn a_field_that_is_read_of_every_message() {
    let take = "if m[\"type\"] == \"paid\":\n    pay(who, m[\"nick\"])\nelif m[\"type\"] == \"left\":\n    leave(who)";
    let named = server(
        "",
        &format!("m = await ws.receive_json()\nwho = m[\"id\"]\n{take}"),
    );
    knows_the_names(&named);
    let used = format!("m = await ws.receive_json()\nshow(m[\"id\"])\nwho = m[\"id\"]\n{take}");
    let used = server("", &used);
    check(WEB, &used, 0, false);
    check(&WEB.replace("\"left\"", "\"gone\""), &used, 1, true);

    let server = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: \"a\" }));\n  ws.send(JSON.stringify({ type: \"left\", id: \"a\" }));\n});\n";
    let page = "let last;\nconst ws = new WebSocket(`ws://${location.host}/live`);\nws.onmessage = (e) => {\n  const m = JSON.parse(e.data);\n  last = m.id;\n  if (m.type === \"paid\") pay(m.id);\n  else if (m.type === \"left\") leave(m.id);\n};\n";
    let count = |server: &str| {
        let seen = repo(&[("server/live.js", server), ("web/live.js", page)]);
        let says = lines(&seen).concat().contains("Can't tell");
        (seen.found.differences.len(), says)
    };
    assert_eq!(count(server), (0, false));
    assert_eq!(count(&server.replace("\"left\"", "\"gone\"")), (1, true));
}
