//! A pair whose fields were not compared must not read as if they had been.

use super::{repo, Seen};

const LINE: &str = "Not read: the fields of messages that a receiver hands on whole, or takes in a way the code doesn't show, in ";

fn socket(server: &str) -> Seen {
    let server = format!(
        "import {{ Server }} from \"socket.io\";\nconst io = new Server(80);\nio.on(\"connection\", (socket) => {{\n  {server}\n}});\n"
    );
    let app = "import { io } from \"socket.io-client\";\nconst socket = io(\"/\");\nsocket.emit(\"join\", { room: 1, inner: { name: \"a\" } });\n";
    repo(&[("server/io.ts", &server), ("web/a.ts", app)])
}

fn said(seen: &Seen) -> Vec<String> {
    seen.is_right();
    let lines = seen.found.lines(&seen.lists);
    let lines = lines.iter().filter(|line| line.starts_with("Not read:"));
    lines.cloned().collect()
}

#[test]
fn a_handler_that_a_function_makes() {
    for server in [
        "socket.on(\"join\", onJoin(io, socket));",
        "socket.on(\"join\", safe(async (msg) => { use(msg.other); }));",
    ] {
        println!("{server}");
        let expected = format!("{LINE}acme/shop server/io.ts:4.");
        assert_eq!(said(&socket(server)), [expected]);
    }
}

#[test]
fn a_message_that_goes_on_whole() {
    for server in [
        "socket.on(\"join\", (raw) => { const msg = Join.parse(raw); use(msg.other); });",
        "socket.on(\"join\", (msg) => { store(msg); });",
        "socket.on(\"join\", (msg) => { use(msg.room); store(msg.inner); });",
        "socket.on(\"join\", (msg) => { use(msg.room); all.push({ ...msg }); });",
    ] {
        println!("{server}");
        let expected = format!("{LINE}acme/shop server/io.ts:4.");
        assert_eq!(said(&socket(server)), [expected]);
    }
}

#[test]
fn nothing_is_said_when_all_was_compared() {
    for server in [
        "socket.on(\"join\", (msg) => { use(msg.room, msg.inner.name); });",
        "socket.on(\"join\", ({ room }) => { store(room); });",
        "socket.on(\"join\", (msg) => { use(msg.room, msg.inner.name); store(msg); });",
        "socket.on(\"join\", () => { start(); });",
    ] {
        println!("{server}");
        assert_eq!(said(&socket(server)), Vec::<String>::new());
    }
}

#[test]
fn a_kind_whose_fields_are_not_read_says_it_once() {
    let seen = repo(&[
        ("web/Box.vue", "<template><p /></template>\n<script setup>\nconst emit = defineEmits([\"a\", \"b\"]);\nemit(\"a\", 1);\nemit(\"b\", 2);\n</script>\n"),
        ("web/Page.vue", "<script setup>\nimport Box from \"./Box.vue\";\n</script>\n<template><Box @a=\"load\" @b=\"load\" /></template>\n"),
    ]);
    assert_eq!(
        said(&seen),
        ["Not read: the fields of messages of this kind: Events of components, in acme/shop web/Page.vue:4."]
    );
}
