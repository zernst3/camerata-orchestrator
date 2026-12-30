//! A server that sends on what it got: what is in it the senders of the first message show.

use super::repo;

fn seen(files: &[(&str, &str)]) -> (usize, usize) {
    let seen = repo(files);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

/// A page that sends `{ user, text }` as `say` and reads `user` and `reads` of `said`.
fn page(reads: &str) -> String {
    format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"say\", {{ user: 1, text: 2 }});\nsocket.on(\"said\", (m) => show(m.user, m.{reads}));\n")
}

fn server(top: &str, handler: &str) -> String {
    format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\n{top}\nio.on(\"connection\", (socket) => {{\n  socket.on(\"say\", {handler});\n}});\n")
}

fn chat(top: &str, handler: &str, reads: &str) -> (usize, usize) {
    seen(&[
        ("server.js", &server(top, handler)),
        ("web.js", &page(reads)),
    ])
}

const TELL: &str = "function tell(name, note) { io.emit(name, note); }";
const SAY: &str = "function say(m) { io.emit(\"said\", m); }";

#[test]
fn a_message_that_is_sent_on() {
    for (top, handler) in [
        ("", "(m) => io.emit(\"said\", m)"),
        ("", "(m) => { socket.broadcast.emit(\"said\", m); }"),
        ("", "(m) => io.emit(\"said\", { ...m, at: 1 })"),
        ("", "(m) => io.emit(\"said\", { at: 1, ...m })"),
        ("", "(m) => { m.at = 1; io.emit(\"said\", m); }"),
        (
            "",
            "(m) => { const n = { ...m, id: socket.id }; io.emit(\"said\", n); }",
        ),
        ("", "(m) => { const n = m; io.emit(\"said\", n); }"),
        (
            "",
            "(m) => io.emit(\"said\", Object.assign({}, m, { at: 1 }))",
        ),
        (
            "",
            "(m) => { Object.assign(m, { at: 1 }); io.emit(\"said\", m); }",
        ),
        ("", "({ user, text }) => io.emit(\"said\", { user, text })"),
        (TELL, "(m) => tell(\"said\", m)"),
        (SAY, "say"),
        (
            "function say(socket, m) { io.emit(\"said\", m); }",
            "say.bind(null, socket)",
        ),
    ] {
        assert_eq!(chat(top, handler, "text"), (0, 0), "{handler}");
        assert_eq!(chat(top, handler, "txt"), (1, 0), "{handler}");
    }
}

/// Something on the way may put the field in.
#[test]
fn a_message_that_is_changed_on_the_way() {
    let fill = "function fill(note) { note.txt = 1; }";
    for (top, handler) in [
        ("", "(m) => { m.txt = 1; io.emit(\"said\", m); }"),
        ("", "(m) => io.emit(\"said\", { ...m, txt: 1 })"),
        ("", "(m) => io.emit(\"said\", { txt: 1, ...m })"),
        ("", "(m) => { m = { ...m, txt: 1 }; io.emit(\"said\", m); }"),
        ("", "(m) => { m = clean(m); io.emit(\"said\", m); }"),
        ("", "(m) => { m[name()] = 1; io.emit(\"said\", m); }"),
        (
            "",
            "(m) => { Object.assign(m, { txt: 1 }); io.emit(\"said\", m); }",
        ),
        (
            "",
            "(m) => { Object.assign(m, more); io.emit(\"said\", m); }",
        ),
        ("", "(m) => io.emit(\"said\", Object.assign({ txt: 1 }, m))"),
        ("", "(m) => io.emit(\"said\", { ...m, ...more })"),
        (
            "",
            "(m) => { const n = Object.assign({}, m); n.txt = 1; io.emit(\"said\", n); }",
        ),
        ("", "(m) => { save(m); io.emit(\"said\", m); }"),
        (
            "",
            "(m) => { const n = m; n.txt = 1; io.emit(\"said\", m); }",
        ),
        (
            "",
            "function (m) { arguments[0].txt = 1; io.emit(\"said\", m); }",
        ),
        (fill, "(m) => { fill(m); io.emit(\"said\", m); }"),
        (
            "const safe = (run) => (m) => run({ ...m, txt: 1 });",
            "safe((m) => io.emit(\"said\", m))",
        ),
        (
            "function say(m) { io.emit(\"said\", m); }\nsay({ user: 1, txt: 2 });",
            "say",
        ),
        (
            "function say(m) { io.emit(\"said\", m); }\napp.locals.say = say;",
            "say",
        ),
        (
            "function say(m) { io.emit(\"said\", m); }\nbus.on(\"note\", say);",
            "say",
        ),
    ] {
        assert_eq!(chat(top, handler, "txt").0, 0, "{top} {handler}");
    }
}

/// Only a part of the message is sent on.
#[test]
fn a_part_of_a_message() {
    let run = |handler: &str, reads: &str| {
        let page = page(reads).replace("{ user: 1, text: 2 }", "{ note: { user: 1, text: 2 } }");
        seen(&[("server.js", &server("", handler)), ("web.js", &page)])
    };
    for handler in [
        "(m) => io.emit(\"said\", m.note)",
        "({ note }) => io.emit(\"said\", note)",
        "(m) => { const { note } = m; io.emit(\"said\", note); }",
    ] {
        assert_eq!(run(handler, "text"), (0, 0), "{handler}");
        assert_eq!(run(handler, "txt"), (1, 0), "{handler}");
    }
    for handler in [
        "(m) => { m.note.txt = 1; io.emit(\"said\", m.note); }",
        "({ note }) => { note.txt = 1; io.emit(\"said\", note); }",
        "(m) => { const n = m.note; n.txt = 1; io.emit(\"said\", m.note); }",
        "({ note }) => { fill(note); io.emit(\"said\", note); }",
    ] {
        assert_eq!(run(handler, "txt").0, 0, "{handler}");
    }
}

/// Not all senders of the first message are known, or they differ.
#[test]
fn the_senders_of_the_first_message() {
    let run = |more: &str, reads: &str| {
        let page = format!("{}{more}\n", page(reads));
        seen(&[
            ("server.js", &server("", "(m) => io.emit(\"said\", m)")),
            ("web.js", &page),
        ])
    };
    let open = [
        "socket.emit(\"say\", values(form));",
        "socket.emit(name(), { user: 1, txt: 2 });",
        "socket.emit(\"say\", { user: 1, txt: 2 });",
    ];
    for more in open {
        assert_eq!(run(more, "txt").0, 0, "{more}");
    }
    let same = "socket.emit(\"say\", { user: 3, text: 4, more: 5 });";
    assert_eq!(run(same, "text"), (0, 0));
    assert_eq!(run(same, "txt"), (1, 0));
    // It is sent back and forth.
    let again = "socket.on(\"said\", (m) => { m.seen = 1; socket.emit(\"say\", m); });";
    assert_eq!(run(again, "txt").0, 0);
}

/// A list of messages that the server keeps.
#[test]
fn a_history() {
    let run = |handler: &str, reads: &str| {
        let page = page(reads).replace(
            "(m) => show(m.user, ",
            "(d) => d.forEach((m) => show(m.user, ",
        );
        let page = page.replace(&format!("m.{reads}));"), &format!("m.{reads})));"));
        seen(&[
            ("server.js", &server("const all = [];", handler)),
            ("web.js", &page),
        ])
    };
    let keeps = "(m) => { all.push(m); io.emit(\"said\", all); }";
    assert_eq!(run(keeps, "text"), (0, 0));
    assert_eq!(run(keeps, "txt"), (1, 0));
    for handler in [
        "(m) => { m.txt = 1; all.push(m); io.emit(\"said\", all); }",
        "(m) => { all.push(m); all.forEach((n) => { n.txt = 1; }); io.emit(\"said\", all); }",
    ] {
        assert_eq!(run(handler, "txt").0, 0, "{handler}");
    }
}

/// What the server puts in itself is nothing that the page should send.
#[test]
fn a_field_that_the_receiver_only_sets() {
    let handler = "(m) => { m.at = 1; io.emit(\"said\", m); }";
    assert_eq!(chat("", handler, "at"), (0, 0));
    assert_eq!(chat("", handler, "text"), (0, 0));
    // Here it is read too.
    let handler = "(m) => { if (!m.at) m.at = 1; io.emit(\"said\", m); }";
    assert_eq!(chat("", handler, "text"), (0, 1));
}

fn python(top: &str, body: &str, reads: &str) -> (usize, usize) {
    let server = format!("from flask import Flask\nfrom flask_socketio import SocketIO, emit\nsocketio = SocketIO(Flask(__name__))\n{top}\n@socketio.on(\"say\")\ndef say(m):\n    {body}\n");
    seen(&[("server.py", &server), ("web.js", &page(reads))])
}

#[test]
fn a_message_that_python_sends_on() {
    let tell = "def tell(note):\n    emit(\"said\", note, broadcast=True)\n";
    for (top, body) in [
        ("", "emit(\"said\", m, broadcast=True)"),
        ("", "m[\"at\"] = 1\n    emit(\"said\", m)"),
        ("", "m.update({\"at\": 1})\n    emit(\"said\", m)"),
        ("", "emit(\"said\", {**m, \"at\": 1})"),
        (tell, "tell(m)"),
    ] {
        assert_eq!(python(top, body, "text"), (0, 0), "{body}");
        assert_eq!(python(top, body, "txt"), (1, 0), "{body}");
    }
    for body in [
        "m[\"txt\"] = 1\n    emit(\"said\", m)",
        "m[name()] = 1\n    emit(\"said\", m)",
        "m.update(more)\n    emit(\"said\", m)",
        "emit(\"said\", {**m, **more})",
        "m = clean(m)\n    emit(\"said\", m)",
        "fill(m)\n    emit(\"said\", m)",
        "m.setdefault(\"txt\", 1)\n    emit(\"said\", m)",
    ] {
        assert_eq!(python("", body, "txt").0, 0, "{body}");
    }
    // It is taken out.
    let gone = "m.pop(\"text\")\n    emit(\"said\", m)";
    assert_ne!(python("", gone, "text"), (0, 0));
}

#[test]
fn a_message_that_a_class_of_python_sends_on() {
    let server = "import socketio\nclass Chat(socketio.AsyncNamespace):\n    async def on_say(self, sid, m):\n        await self.emit(\"said\", m)\nsio = socketio.AsyncServer()\nsio.register_namespace(Chat(\"/\"))\n";
    let run = |reads: &str| seen(&[("server.py", server), ("web.js", &page(reads))]);
    assert_eq!(run("text"), (0, 0));
    assert_eq!(run("txt"), (1, 0));
}
