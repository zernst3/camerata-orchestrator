//! Python handlers that stand in something of the app: a `try`, a login around them, a package
//! with functions of similar names.

use super::{repo, Seen};

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// The page sends `{ id }` with "pay", and the server does `body` with it.
fn paid(more: &str, decorators: &str, body: &str, given: &str) -> Seen {
    let server = format!("from flask import Flask\nfrom flask_socketio import SocketIO, disconnect\nfrom functools import wraps\napp = Flask(__name__)\nsocketio = SocketIO(app)\n{more}\n@socketio.on(\"pay\")\n{decorators}def pay(data):\n{body}\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.emit(\"pay\", {given});\n");
    repo(&[("shop/live.py", &server), ("web/live.js", &page)])
}

#[track_caller]
fn reported(seen: &Seen) {
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(seen));
    assert!(lines(seen).concat().contains("`id`"), "{:#?}", lines(seen));
}

#[track_caller]
fn quiet(seen: &Seen) {
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(seen));
}

/// A `try` that catches something else, or that only says that it failed.
const FAILS: &[&str] = &[
    "    try:\n        charge(data[\"id\"])\n    except ConnectionError:\n        disconnect()",
    "    try:\n        charge(data[\"id\"])\n    except (ValueError, TimeoutError) as e:\n        log.warning(e)",
    "    try:\n        charge(data[\"id\"])\n    finally:\n        done()",
    "    try:\n        charge(data[\"id\"])\n    except Exception as e:\n        log.warning(\"failed: %s\", e)",
    "    try:\n        charge(data[\"id\"])\n    except Exception:\n        raise",
    "    try:\n        charge(data[\"id\"])\n    except Exception as e:\n        return fail(str(e))",
    "    try:\n        charge(data[\"id\"])\n    except:\n        socketio.emit(\"broken\")",
];

/// A `try` that has something else for the missing field.
const ASKS: &[&str] = &[
    "    try:\n        charge(data[\"id\"])\n    except KeyError:\n        log.info(\"none\")",
    "    try:\n        charge(data[\"id\"])\n    except (KeyError, TypeError):\n        return",
    "    try:\n        charge(data[\"id\"])\n    except LookupError as e:\n        log.info(e)",
    "    try:\n        one = data[\"id\"]\n    except Exception:\n        one = None\n    charge(one)",
    "    try:\n        charge(data[\"id\"])\n    except Exception:\n        pass",
    "    try:\n        charge(data[\"id\"])\n    except ConnectionError:\n        disconnect()\n    except KeyError:\n        pass",
];

#[test]
fn a_try_around_a_field() {
    for body in FAILS {
        println!("{body}");
        quiet(&paid("", "", body, "{ id: 1 }"));
        reported(&paid("", "", body, "{ order: 1 }"));
    }
    for body in ASKS {
        println!("{body}");
        quiet(&paid("", "", body, "{ id: 1 }"));
        let seen = paid("", "", body, "{ order: 1 }");
        quiet(&seen);
        assert!(lines(&seen).len() > 1, "{:#?}", lines(&seen));
    }
}

const BODY: &str = "    charge(data[\"id\"])";

#[test]
fn a_login_around_a_handler() {
    let plain = "def needs_login(f):\n    @wraps(f)\n    def wrapped(*args, **kwargs):\n        if not user():\n            return disconnect()\n        return f(*args, **kwargs)\n    return wrapped\n";
    let with_value = "def needs_login(store):\n    def around(f):\n        @wraps(f)\n        def wrapped(*args, **kwargs):\n            if not store.user():\n                disconnect()\n                return None\n            return f(*args, **kwargs)\n        return wrapped\n    return around\n";
    for (more, decorator) in [
        (plain, "@needs_login\n"),
        (with_value, "@needs_login(store)\n"),
    ] {
        println!("{more}");
        quiet(&paid(more, decorator, BODY, "{ id: 1 }"));
        reported(&paid(more, decorator, BODY, "{ order: 1 }"));
    }
    // It gives the function something else.
    for changes in [
        "def needs_login(f):\n    def wrapped(data):\n        return f(load(data))\n    return wrapped\n",
        "def needs_login(f):\n    def wrapped(*args, **kwargs):\n        args[0][\"id\"] = user()\n        return f(*args, **kwargs)\n    return wrapped\n",
        "def needs_login(f):\n    def wrapped(*args, **kwargs):\n        enrich(args[0])\n        return f(*args, **kwargs)\n    return wrapped\n",
        "def needs_login(f):\n    def wrapped(*args, **kwargs):\n        data = args[0]\n        data[\"id\"] = user()\n        return f(*args, **kwargs)\n    return wrapped\n",
        "def needs_login(f):\n    def wrapped(*args, **kwargs):\n        args = (load(args[0]),)\n        return f(*args, **kwargs)\n    return wrapped\n",
    ] {
        println!("{changes}");
        let seen = paid(changes, "@needs_login\n", BODY, "{ order: 1 }");
        quiet(&seen);
        assert!(lines(&seen).len() > 1, "{:#?}", lines(&seen));
    }
}

/// `to_json` writes the message, and adds nothing to it.
#[test]
fn a_message_that_is_written_before_it_is_sent() {
    let server = "from fastapi import FastAPI, WebSocket\napp = FastAPI()\n\n@app.websocket(\"/live\")\nasync def live(socket: WebSocket):\n    message = await socket.receive_json()\n    if message[\"type\"] == \"follow\":\n        start(message[\"since\"])\n";
    let client = |field: &str, write: &str| {
        format!("from pydantic_core import to_json\nfrom websockets.asyncio.client import connect\n\nasync def follow():\n    async with connect(\"ws://localhost/live\") as socket:\n        message = {{\"type\": \"follow\", \"{field}\": 1}}\n        await socket.send({write})\n")
    };
    for write in ["to_json(message)", "to_json(message).decode()"] {
        let app = |field: &str| {
            let client = client(field, write);
            repo(&[("shop/server.py", server), ("shop/client.py", &client)])
        };
        quiet(&app("since"));
        let wrong = app("from");
        assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
    }
}

/// The last part of the name stands inside another name of that file.
#[test]
fn a_task_name_that_only_looks_like_a_function() {
    let app = |name: &str, more: &str| {
        let tasks = format!("from celery import shared_task\n\n@shared_task\ndef send_all(order):\n    pass\n\ndef refund_later(order):\n    pass\n{more}");
        let start = format!("from celery import current_app\ncurrent_app.send_task(\"shop.tasks.{name}\", args=[1])\n");
        repo(&[
            ("shop/__init__.py", ""),
            ("shop/tasks.py", &tasks),
            ("shop/start.py", &start),
        ])
    };
    quiet(&app("send_all", ""));
    let wrong = app("refund", "");
    assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
    // It is there, and made a task in a way that isn't read.
    for more in [
        "\ndef refund(order):\n    pass\n",
        "\nclass refund(Base):\n    pass\n",
        "\nrefund = make_task(refund_later)\n",
        "\nasync def refund(order):\n    pass\n",
    ] {
        println!("{more}");
        quiet(&app("refund", more));
    }
}

/// What the app does with its server beside sending keeps no message open.
#[test]
fn uses_of_the_server_that_send_nothing() {
    let wrong = |more: &str| paid(more, "", BODY, "{ order: 1 }");
    let with = |more: &str| {
        let server = "socketio = SocketIO(app)\n";
        let listens =
            format!("{more}\ndef tell():\n    socketio.emit(\"told\", {{\"text\": 1}})\n");
        let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"told\", (msg) => show(msg.words.trim()));\n";
        let all = format!("from flask import Flask\nfrom flask_socketio import SocketIO\nfrom tool import watch\napp = Flask(__name__)\n{server}{listens}");
        repo(&[("shop/live.py", &all), ("web/live.js", page)])
    };
    for more in [
        "socketio.store = {}\nsocketio.store[\"a\"] = 1",
        "socketio.store.clear()",
        "count = len(socketio.server.manager.rooms)",
        "count = len(socketio.server.eio.sockets)",
        "if hasattr(socketio, \"shutdown\"):\n    pass",
        "print(socketio)",
        "known = isinstance(socketio, SocketIO)",
    ] {
        println!("{more}");
        reported(&wrong(more));
        let seen = with(more);
        assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
        let said = lines(&seen).concat();
        assert!(said.contains("no sender gives it"), "{said}");
    }
    // Here somebody else may send it.
    for more in [
        "watch(socketio)",
        "socketio.server.emit(name(), load())",
        "watch(socketio.server)",
        "send = socketio.emit\nwatch(send)",
        "socketio.tell_all(load())",
    ] {
        println!("{more}");
        let said = lines(&with(more)).concat();
        assert!(!said.contains("no sender gives it"), "{said}");
    }
}
