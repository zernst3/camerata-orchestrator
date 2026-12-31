//! What a server in Python does with a message before it goes out.

use super::repo;

fn seen(files: &[(&str, &str)]) -> (usize, usize) {
    let seen = repo(files);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

/// `body` is what a handler does with the message `m` of a page.
fn chat(top: &str, body: &str, reads: &str) -> (usize, usize) {
    let lines: String = body.lines().map(|line| format!("    {line}\n")).collect();
    let server = format!("from flask import Flask\nfrom flask_socketio import SocketIO, emit\nsocketio = SocketIO(Flask(__name__))\n{top}\n@socketio.on(\"say\")\ndef say(m):\n{lines}");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"say\", {{ user: a.value, text: b.value }});\nsocket.on(\"said\", (m) => show(m.user, m.{reads}));\n");
    seen(&[("server.py", &server), ("web.js", &page)])
}

const SENT: &str = "emit(\"said\", m)";

#[test]
fn functions_that_only_read_the_message() {
    for (top, body) in [
        ("def save(m):\n    db.execute(\"insert\", (m[\"text\"],))", "save(m)"),
        ("def save(kind, m):\n    if m and m.get(\"text\"):\n        db.execute(kind, m[\"text\"])", "save(\"new\", m)"),
        ("def save(m):\n    db.execute(json.dumps(m))", "save(m)"),
        ("def save(m):\n    keep({**m, \"at\": 1})", "save(m)"),
        ("def save(m):\n    look(m)\ndef look(m):\n    print(m[\"text\"])", "save(m)"),
        ("def save(note):\n    print(note[\"text\"])", "save(note=m)"),
        ("", "n = m\nprint(n[\"text\"])"),
        ("", "print([m, 1])"),
        ("def save(m):\n    for key in m:\n        print(key)", "save(m)"),
        ("from pymongo import MongoClient\nnotes = MongoClient().a.notes", "notes.insert_one(m)"),
    ] {
        let body = format!("{body}\n{SENT}");
        assert_eq!(chat(top, &body, "text"), (0, 0), "{top}");
        assert_eq!(chat(top, &body, "txt"), (1, 0), "{top}");
    }
    let mongo = "notes.insert_one(m)\nemit(\"said\", m)";
    assert_eq!(chat("", mongo, "_id"), (0, 0));
}

/// The function puts the field in, or gives the message to code that may.
#[test]
fn functions_that_change_the_message() {
    for top in [
        "def save(m):\n    m[\"txt\"] = 1",
        "def save(m):\n    m.update(txt=1)",
        "def save(m):\n    fill(m)\ndef fill(m):\n    m[\"txt\"] = 1",
        "def save(m):\n    n = m\n    n[\"txt\"] = 1",
        "def save(m):\n    m[key()] = 1",
        "def save(m):\n    known.append(m)\n    known[0][\"txt\"] = 1",
        "def save(m):\n    stamp(m)",
        "def save(m):\n    db.execute(\"insert\", m)",
        "def save(m):\n    keep(m=m)",
        "def save(m):\n    keep({\"note\": m})",
    ] {
        let body = format!("save(m)\n{SENT}");
        assert_eq!(chat(top, &body, "txt").0, 0, "{top}");
        assert_eq!(chat(top, &body, "text"), (0, 0), "{top}");
    }
    for (top, body) in [
        ("def fills(f):\n    def run(m):\n        m[\"txt\"] = 1\n        return f(m)\n    return run\n@fills\ndef save(m):\n    print(m)", "save(m)"),
        ("def save(note):\n    note[\"txt\"] = 1", "save(note=m)"),
        ("def save(note):\n    note[\"txt\"] = 1", "save(*[m])"),
        ("def fill(note):\n    note[\"txt\"] = 1", "list(map(fill, [m]))"),
        ("kept = {}\ndef mark():\n    kept[1][\"txt\"] = 1", "kept[1] = m\nmark()"),
        ("", "n = m\nn[\"txt\"] = 1"),
        ("def fill(note):\n    note[\"txt\"] = 1", "n = m\nfill(n)"),
    ] {
        assert_eq!(chat(top, &format!("{body}\n{SENT}"), "txt").0, 0, "{body}");
    }
    let asks = "def save(m):\n    m.setdefault(\"txt\", 1)";
    assert_eq!(chat(asks, &format!("save(m)\n{SENT}"), "txt").0, 0);
    let own = "class Notes:\n    def insert_one(self, m):\n        m[\"txt\"] = 1\nnotes = load()";
    let body = format!("notes.insert_one(m)\n{SENT}");
    assert_eq!(chat(own, &body, "txt").0, 0);
    let fills = "def fill(m):\n    m[\"txt\"] = 1\n    return m";
    assert_eq!(chat(fills, "n = fill(m)\nemit(\"said\", m)", "txt").0, 0);
    let same = "def same(m):\n    return m";
    let body = "n = same(m)\nn[\"txt\"] = 1\nemit(\"said\", m)";
    assert_eq!(chat(same, body, "txt").0, 0);
}

/// `m = clean(m)`
#[test]
fn a_message_that_is_set_anew() {
    let same = "def clean(m):\n    m[\"text\"] = m[\"text\"].strip()\n    return m";
    let other = "def clean(m):\n    return {**m, \"text\": m[\"text\"].strip()}";
    let fields = "def clean(m):\n    return {\"user\": m[\"user\"], \"text\": m[\"text\"].strip()}";
    for (top, body) in [
        (same, "m = clean(m)\nemit(\"said\", m)"),
        (same, "note = clean(m)\nemit(\"said\", note)"),
        (other, "m = clean(m)\nemit(\"said\", m)"),
        (fields, "m = clean(m)\nemit(\"said\", m)"),
        ("", "m = {**m, \"at\": 1}\nemit(\"said\", m)"),
    ] {
        assert_eq!(chat(top, body, "text"), (0, 0), "{top} {body}");
        assert_eq!(chat(top, body, "txt"), (1, 0), "{top} {body}");
    }
    let fills = "def clean(m):\n    m[\"txt\"] = 1\n    return m";
    let more = "def clean(m):\n    return {**m, \"txt\": 1}";
    for (top, body) in [
        (fills, "m = clean(m)\nemit(\"said\", m)"),
        (
            "def tell(note):\n    note[\"txt\"] = 1\n    emit(\"said\", note)",
            "tell(m)",
        ),
        (
            "def tell(note):\n    stamp(note)\n    emit(\"said\", note)",
            "tell(m)",
        ),
        (more, "m = clean(m)\nemit(\"said\", m)"),
        (same, "m = clean(m)\nm[\"txt\"] = 1\nemit(\"said\", m)"),
        (same, "m = clean(m)\nfill(m)\nemit(\"said\", m)"),
        (same, "if m:\n    m = load(m)\nemit(\"said\", m)"),
        (same, "m = clean(m)\nm = load(m)\nemit(\"said\", m)"),
        (
            same,
            "for one in (1, 2):\n    m = load(m)\n    emit(\"said\", m)",
        ),
        ("from clean import clean", "m = clean(m)\nemit(\"said\", m)"),
        (
            "async def clean(m):\n    return {\"user\": 1}",
            "m = clean(m)\nemit(\"said\", m)",
        ),
    ] {
        assert_eq!(chat(top, body, "txt").0, 0, "{top} {body}");
    }
}

/// The same where the server waits for its helpers.
#[test]
fn helpers_that_are_waited_for() {
    let run = |clean: &str, reads: &str| {
        let server = format!("import socketio\nsio = socketio.AsyncServer()\nasync def clean(m):\n{clean}\n@sio.on(\"say\")\nasync def say(sid, m):\n    note = await clean(m)\n    await sio.emit(\"said\", note)\n");
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"say\", {{ user: a.value, text: b.value }});\nsocket.on(\"said\", (m) => show(m.user, m.{reads}));\n");
        seen(&[("server.py", &server), ("web.js", &page)])
    };
    for clean in [
        "    await look(m[\"user\"])\n    return {\"user\": m[\"user\"], \"text\": 1}",
        "    m[\"text\"] = await look(m[\"text\"])\n    return m",
    ] {
        assert_eq!(run(clean, "text"), (0, 0), "{clean}");
        assert_eq!(run(clean, "txt"), (1, 0), "{clean}");
    }
}
