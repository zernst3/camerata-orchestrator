//! What is done with a message before it goes out: it is stored, logged, checked or cleaned.

use super::repo;

/// The differences and the lines "Can't tell".
fn seen(files: &[(&str, &str)]) -> (usize, usize) {
    let seen = repo(files);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

fn page(reads: &str) -> String {
    format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"say\", {{ user: a.value, text: b.value }});\nsocket.on(\"said\", (m) => show(m.user, m.{reads}));\n")
}

/// A server that does `body` with the message `m` of a page.
fn chat(top: &str, body: &str, reads: &str) -> (usize, usize) {
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\n{top}\nio.on(\"connection\", (socket) => {{\n  socket.on(\"say\", async (m) => {{\n    {body}\n  }});\n}});\n");
    seen(&[("server.js", &server), ("web.js", &page(reads))])
}

/// A server that does `body` with the object `note`, that it makes itself.
fn made(top: &str, body: &str, reads: &str) -> (usize, usize) {
    let page = page(reads).replace("form.onsubmit", "//");
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\nconst app = require(\"express\")();\n{top}\napp.post(\"/notes\", async (req, res) => {{\n  const note = {{ user: req.user, text: req.body.text }};\n  {body}\n}});\n");
    seen(&[("server.js", &server), ("web.js", &page)])
}

const MONGO: &str = "const { MongoClient } = require(\"mongodb\");\nconst notes = new MongoClient(\"x\").db(\"a\").collection(\"n\");";
const MODEL: &str = "const mongoose = require(\"mongoose\");\nconst Note = mongoose.model(\"Note\", new mongoose.Schema({ user: String }));";

/// What is known to leave an object as it is.
const LEAVE_IT: &[(&str, &str)] = &[
    (
        "const logger = require(\"pino\")();",
        "logger.info(IT, \"new\");",
    ),
    (
        "import pino from \"pino\";\nconst log = pino();",
        "log.debug(IT);",
    ),
    (
        "const winston = require(\"winston\");\nconst logger = winston.createLogger();",
        "logger.info(\"new\", IT);",
    ),
    (
        "const debug = require(\"debug\")(\"chat\");",
        "debug(\"new %o\", IT);",
    ),
    (
        "const { PrismaClient } = require(\"@prisma/client\");\nconst prisma = new PrismaClient();",
        "await prisma.note.create({ data: IT });",
    ),
    (
        "const axios = require(\"axios\");",
        "await axios.post(\"/notes\", IT);",
    ),
    (
        "const { Pool } = require(\"pg\");\nconst pool = new Pool();",
        "await pool.query(\"insert\", [IT]);",
    ),
    (
        "const Redis = require(\"ioredis\");\nconst redis = new Redis();",
        "await redis.hset(\"note\", IT);",
    ),
    (
        "const { z } = require(\"zod\");\nconst Note = z.object({ user: z.string() });",
        "Note.parse(IT);",
    ),
    (MONGO, "await notes.insertOne(IT);"),
    (
        "",
        "await req.app.locals.db.collection(\"n\").insertOne(IT);",
    ),
    (MODEL, "await new Note(IT).save();"),
    (MODEL, "await Note.create(IT);"),
    ("", "const copy = structuredClone(IT); keep(copy);"),
    ("", "if (Object.keys(IT).length > 9) return;"),
    ("const kept = new Map();", "kept.set(1, IT);"),
    (
        "const kept = new Map();",
        "kept.set(1, IT); if (kept.size > 9) kept.delete(kept.keys().next().value);",
    ),
    ("const kept = {};", "kept[1] = IT;"),
    (
        "const kept = {};\nfunction all() { return Object.values(kept).map((one) => one.text); }",
        "kept[1] = IT; all();",
    ),
];

#[test]
fn code_that_leaves_the_message_as_it_is() {
    for (top, body) in LEAVE_IT {
        let sent = format!("{} io.emit(\"said\", m);", body.replace("IT", "m"));
        assert_eq!(chat(top, &sent, "text"), (0, 0), "{sent}");
        assert_eq!(chat(top, &sent, "txt"), (1, 0), "{sent}");
        let sent = format!("{} io.emit(\"said\", note);", body.replace("IT", "note"));
        assert_eq!(made(top, &sent, "text"), (0, 0), "{sent}");
        assert_eq!(made(top, &sent, "txt"), (1, 0), "{sent}");
    }
}

/// MongoDB gives the object that it stores its number.
#[test]
fn what_a_database_puts_in() {
    let body = "await notes.insertOne(note); io.emit(\"said\", note);";
    assert_eq!(made(MONGO, body, "_id"), (0, 0));
    let body = "await notes.insertOne(m); io.emit(\"said\", m);";
    assert_eq!(chat(MONGO, body, "_id"), (0, 0));
}

/// Anything may be put in, so nothing is certain of a field that no sender gives. The fields that
/// it does give need no line.
#[test]
fn code_that_may_change_the_message() {
    for (top, body) in [
        ("const stamp = require(\"stamp\");", "stamp(IT);"),
        ("const winston = require(\"winston\");\nconst logger = winston.createLogger();", "logger.info(IT);"),
        ("const _ = require(\"lodash\");", "_.defaults(IT, load());"),
        ("const Ajv = require(\"ajv\");\nconst check = new Ajv({ useDefaults: true }).compile(rules);", "check(IT);"),
        ("const kept = new Map();\nfunction mark(id) { fill(kept.get(id)); }", "kept.set(1, IT); mark(1);"),
        ("const kept = {};\nfunction mark(id) { fill(kept[id]); }", "kept[1] = IT; mark(1);"),
        ("const kept = {};", "kept[1] = IT; fill(kept);"),
        ("const _ = require(\"lodash\");\nconst kept = {};", "kept[1] = IT; _.values(kept).forEach(fill);"),
        ("class Store { constructor(db) { this.db = db; }\n  async insertOne(note) { note.txt = 1; await this.db.save(note); } }", "await req.store.insertOne(IT);"),
    ] {
        let sent = format!("{} io.emit(\"said\", m);", body.replace("IT", "m"));
        assert_eq!(chat(top, &sent, "text"), (0, 0), "{sent}");
        assert_eq!(chat(top, &sent, "txt"), (0, 1), "{sent}");
        let sent = format!("{} io.emit(\"said\", note);", body.replace("IT", "note"));
        assert_eq!(made(top, &sent, "text"), (0, 0), "{sent}");
        assert_eq!(made(top, &sent, "txt"), (0, 1), "{sent}");
    }
}

/// A list with the same rows is made of the table.
#[test]
fn rows_that_are_taken_out_of_a_table() {
    let mark = "one.txt = 1;";
    for (table, rows) in [
        ("{}", "Object.values(kept)"),
        ("{}", "Object.keys(kept).map((id) => kept[id])"),
        ("new Map()", "[...kept.values()]"),
        ("new Map()", "Array.from(kept.values())"),
        ("new Map()", "[...kept.values()].filter((one) => one.user)"),
        ("new Map()", "[...kept.entries()].map(([id, one]) => one)"),
        ("new Map()", "[...kept].map(([id, one]) => one)"),
    ] {
        let top = format!(
            "const kept = {table};\nfunction mark() {{ {rows}.forEach((one) => {{ {mark} }}); }}"
        );
        let keep = match table {
            "{}" => "kept[1] = m;",
            _ => "kept.set(1, m);",
        };
        let body = format!("{keep} mark(); io.emit(\"said\", m);");
        assert_eq!(chat(&top, &body, "txt").0, 0, "{rows}");
    }
}

/// What keeps the object stands in another file, and that one changes it.
#[test]
fn a_table_of_another_file() {
    for (table, keep, one) in [
        ("[]", "kept.push(m);", "kept[0]"),
        ("new Map()", "kept.set(1, m);", "kept.get(1)"),
        ("{}", "kept[1] = m;", "kept[1]"),
    ] {
        let store = format!("const kept = {table};\nfunction mark() {{ {one}.txt = 1; }}\nmodule.exports = {{ kept, mark }};\n");
        let server = format!("const {{ Server }} = require(\"socket.io\");\nconst {{ kept, mark }} = require(\"./store\");\nconst io = new Server(1);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"say\", (m) => {{ {keep} mark(); io.emit(\"said\", m); }});\n}});\n");
        let run = |reads: &str| {
            seen(&[
                ("store.js", &store),
                ("server.js", &server),
                ("web.js", &page(reads)),
            ])
        };
        assert_eq!(run("text"), (0, 0), "{table}");
        assert_eq!(run("txt"), (0, 1), "{table}");
    }
}

/// The field is put in where the object is kept.
#[test]
fn a_field_that_a_table_shows() {
    for (top, body) in [
        ("const kept = new Map();\nfunction mark(id) { kept.get(id).txt = 1; }", "kept.set(1, IT); mark(1);"),
        ("const kept = new Map();\nfunction mark() { kept.forEach((one) => { one.txt = 1; }); }", "kept.set(1, IT); mark();"),
        ("const kept = new Map();\nfunction mark() { for (const one of kept.values()) one.txt = 1; }", "kept.set(1, IT); mark();"),
        ("const kept = new Map();\nfunction mark() { for (const [id, one] of kept) one.txt = id; }", "kept.set(1, IT); mark();"),
        ("const kept = {};\nfunction mark(id) { kept[id].txt = 1; }", "kept[1] = IT; mark(1);"),
        ("const kept = {};\nfunction mark() { Object.values(kept).forEach((one) => { one.txt = 1; }); }", "kept[1] = IT; mark();"),
    ] {
        let sent = format!("{} io.emit(\"said\", m);", body.replace("IT", "m"));
        assert_eq!(chat(top, &sent, "txt").0, 0, "{sent}");
        let sent = format!("{} io.emit(\"said\", note);", body.replace("IT", "note"));
        assert_eq!(made(top, &sent, "txt").0, 0, "{sent}");
    }
}

/// `m = clean(m)`
#[test]
fn a_message_that_is_set_anew() {
    let same = "function clean(m) { m.text = m.text.trim(); return m; }";
    let other = "function clean(m) { return { ...m, text: m.text.trim() }; }";
    let fields = "function clean(m) { return { user: m.user, text: m.text.trim() }; }";
    let waits = "async function clean(m) { await look(m.user); return { user: m.user, text: 1 }; }";
    for (top, body) in [
        (same, "m = clean(m); io.emit(\"said\", m);"),
        (same, "const note = clean(m); io.emit(\"said\", note);"),
        (other, "m = clean(m); io.emit(\"said\", m);"),
        (fields, "m = clean(m); io.emit(\"said\", m);"),
        (waits, "m = await clean(m); io.emit(\"said\", m);"),
        (
            waits,
            "const note = await clean(m); io.emit(\"said\", note);",
        ),
        ("", "m = { ...m, at: 1 }; io.emit(\"said\", m);"),
        ("", "io.emit(\"said\", m); m = null;"),
    ] {
        assert_eq!(chat(top, body, "text"), (0, 0), "{top} {body}");
        assert_eq!(chat(top, body, "txt"), (1, 0), "{top} {body}");
    }
    let fills = "function clean(m) { m.txt = m.text; return m; }";
    let more = "function clean(m) { return { ...m, txt: 1 }; }";
    for (top, body) in [
        (fills, "m = clean(m); io.emit(\"said\", m);"),
        (more, "m = clean(m); io.emit(\"said\", m);"),
        (same, "m = clean(m); m.txt = 1; io.emit(\"said\", m);"),
        (same, "m = clean(m); fill(m); io.emit(\"said\", m);"),
        (same, "if (m.user) m = load(m); io.emit(\"said\", m);"),
        (same, "m = clean(m); m = load(m); io.emit(\"said\", m);"),
        (
            "",
            "setTimeout(() => io.emit(\"said\", m), 1); m = load(m);",
        ),
        (
            "",
            "for (const one of all) { io.emit(\"said\", m); m = load(m); }",
        ),
        (
            "const clean = require(\"clean\");",
            "m = clean(m); io.emit(\"said\", m);",
        ),
        (
            "function send(m) { m = { ...m, txt: 1 }; io.emit(\"said\", m); }",
            "send(m);",
        ),
        (
            "function send(m) { m = load(m); io.emit(\"said\", m); }",
            "send({ user: 1, text: 2 });",
        ),
        (
            "",
            "const first = m; m = load(m); io.emit(\"said\", m); keep(first);",
        ),
        (
            "",
            "later(); m = load(m); function later() { io.emit(\"said\", m); }",
        ),
        // A promise has none of the fields, and that is another fault.
        (waits, "m = clean(m); io.emit(\"said\", m);"),
    ] {
        assert_eq!(chat(top, body, "txt").0, 0, "{top} {body}");
    }
}
