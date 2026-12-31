//! A receiver that does nothing without a field: `if (!order.id) return;`.

use super::repo;

/// The differences and the lines "Can't tell" of a server that does `body` with `order`, of which
/// the page only gives `given`.
fn server(body: &str, given: &str) -> (usize, usize) {
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"order\", (order, reply) => {{\n    {body}\n  }});\n}});\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"order\", {{ {given} }}, show);\n");
    let seen = repo(&[("server.js", &server), ("web.js", &page)]);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

/// Each leaves without `order.id`.
const LEAVE: &[&str] = &[
    "if (!order.id) return;",
    "if (!order || !order.id) return;",
    "if (!order?.id) return;",
    "if (typeof order.id == \"undefined\" || order.id == null || order.id === \"\") return;",
    "if (typeof order.id !== \"string\") return;",
    "if (order.id === undefined) { return; }",
    "const { id } = order;\n    if (!id) return;",
    "const id = order.id;\n    const user = users.get(socket.id);\n    if (!user) return;\n    if (!id) return;",
    "console.log(\"order\", order);\n    if (!order.id) throw new Error(\"no id\");",
    "if (!order.id) {\n      logger.warn(\"no id\");\n      return reply({ error: \"id is missing\" });\n    }",
    "if (!order.id) {\n      reply(\"invalid\");\n      return;\n    }",
];

#[test]
fn nobody_gives_what_the_receiver_leaves_without() {
    for leaves in LEAVE {
        let body = format!("{leaves}\n    save(order.total);");
        assert_eq!(server(&body, "key: 1, total: 2"), (1, 0), "{leaves}");
        assert_eq!(server(&body, "id: 1, total: 2"), (0, 0), "{leaves}");
        // It may be a message that this receiver isn't meant for. That is worth a word.
        assert_eq!(server(&body, "total: 2"), (0, 1), "{leaves}");
    }
}

/// Each does something without `order.id`, or for all that the code shows.
#[test]
fn a_receiver_that_goes_on_without_it() {
    for body in [
        "save(order.total);\n    if (!order.id) return;\n    tell(order.id);",
        "const saved = save(order);\n    if (!order.id) return;\n    tell(saved);",
        "if (save(order)) return;\n    if (!order.id) return;\n    tell(order.id);",
        "if (!order.id) return save(order.total);\n    change(order.id);",
        "if (!order.id) { save(order.total); return; }\n    change(order.id);",
        "if (!order.id) add(order.total);\n    else change(order.id);",
        "if (order.id) return;\n    save(order.total);",
        "if (order.id == null && order.total) return;\n    save(order.total);",
        "if (!(order.id == null)) return;\n    save(order.total);",
        "if (typeof order.id !== \"undefined\") return;\n    save(order.total);",
        "if (order.total) {\n      if (!order.id) return;\n      change(order.id);\n    }",
        "later(() => {\n      if (!order.id) return;\n      change(order.id);\n    });\n    save(order.total);",
        "save(order.total);\n    if (!order.id) return;\n    console.log(order.id);",
        "if (!order.id) return;\n    console.log(order.id);",
    ] {
        assert_eq!(server(body, "key: 1, total: 2").0, 0, "{body}");
    }
}

/// Somebody else may give it.
#[test]
fn a_field_that_may_be_given() {
    let body = "if (!order.id) return;\n    save(order.total);";
    assert_eq!(server(body, "...more, total: 2").0, 0);
    let filled = "Object.assign(order, more);\n    if (!order.id) return;\n    save(order.total);";
    assert_eq!(server(filled, "key: 1, total: 2").0, 0);
}

/// The same for a server in Python.
fn python(body: &str, given: &str) -> (usize, usize) {
    let server = format!("from flask import Flask\nfrom flask_socketio import SocketIO, emit\nsocketio = SocketIO(Flask(__name__))\n@socketio.on(\"order\")\ndef order(data):\n    {body}\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"order\", {{ {given} }});\n");
    let seen = repo(&[("server.py", &server), ("web.js", &page)]);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

#[test]
fn a_python_server_that_leaves_without_a_field() {
    for leaves in [
        "if not data.get(\"id\"):\n        return",
        "if \"id\" not in data:\n        return",
        "if data is None or data.get(\"id\") is None:\n        return",
        "id = data.get(\"id\")\n    if not id:\n        return",
        "id = data.get(\"id\")\n    user = users.get(request.sid)\n    if not user or not id:\n        return {\"error\": \"no id\"}",
        "print(data)\n    if not data.get(\"id\"):\n        log.warning(\"no id\")\n        raise ValueError(\"no id\")",
    ] {
        let body = format!("{leaves}\n    save(data[\"total\"])");
        assert_eq!(python(&body, "key: 1, total: 2"), (1, 0), "{leaves}");
        assert_eq!(python(&body, "id: 1, total: 2"), (0, 0), "{leaves}");
        assert_eq!(python(&body, "total: 2"), (0, 1), "{leaves}");
    }
}

#[test]
fn a_python_server_that_goes_on_without_it() {
    for body in [
        "save(data[\"total\"])\n    if not data.get(\"id\"):\n        return\n    tell(data[\"total\"])",
        "saved = save(data)\n    if not data.get(\"id\"):\n        return\n    tell(saved)",
        "if not data.get(\"id\"):\n        return save(data[\"total\"])\n    tell(data[\"total\"])",
        "if not data.get(\"id\"):\n        save(data[\"total\"])\n        return\n    tell(data[\"total\"])",
        "if not data.get(\"id\"):\n        return\n    elif data[\"total\"]:\n        save(1)\n    tell(1)",
        "if data.get(\"id\"):\n        return\n    save(data[\"total\"])",
        "if \"id\" in data:\n        return\n    save(data[\"total\"])",
        "if not data.get(\"id\") and data[\"total\"]:\n        return\n    save(data[\"total\"])",
        "if data[\"total\"]:\n        if not data.get(\"id\"):\n            return\n        save(1)",
        "id = data.get(\"id\")\n    save(data[\"total\"])\n    if not id:\n        return\n    tell(id)",
        "if not data.get(\"id\"):\n        return\n    print(data[\"total\"])",
    ] {
        assert_eq!(python(body, "key: 1, total: 2").0, 0, "{body}");
    }
}

/// Correct apps in which the message is handled all the same.
#[test]
fn the_message_is_handled_elsewhere_or_filled_on_the_way() {
    let leaves = "if (!order.id) return;\n    save(order.total);";
    let second = format!(
        "{leaves}\n  }});\n  socket.on(\"order\", (order) => {{\n    keep(order.key, order.total);"
    );
    let every =
        format!("{leaves}\n  }});\n  socket.onAny((name, order) => {{\n    order.id = order.key;");
    let rest = every
        .replace("(name, order)", "(name, ...all)")
        .replace("order.id = order.key", "all[0].id = all[0].key");
    for body in [
        second.as_str(),
        &every,
        &rest,
        "const { id = 1, total } = order;\n    if (!id) return;\n    save(total);",
        "if (!order.id) return;\n    console.table(order);",
    ] {
        assert_eq!(server(body, "key: 1, total: 2").0, 0, "{body}");
    }
    // What such a function does with a message isn't read, so it may be the one that handles it.
    let logs = format!(
        "{leaves}\n  }});\n  socket.onAny((name, order) => {{\n    console.log(name, order);"
    );
    assert_eq!(server(&logs, "key: 1, total: 2"), (0, 1));
}

#[test]
fn a_python_message_with_a_second_receiver() {
    let body = "if not data.get(\"id\"):\n        return\n    save(data[\"total\"])\n@socketio.on(\"order\")\ndef keep(data):\n    store(data[\"key\"])";
    assert_eq!(python(body, "key: 1, total: 2").0, 0);
}
