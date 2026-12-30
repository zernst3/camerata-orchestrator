//! What happens to a message, or to a row of it, on its way: it is kept in a list, given back by
//! a helper, or filled up by the receiver.

use super::repo;

fn seen(files: &[(&str, &str)]) -> (usize, usize) {
    let seen = repo(files);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

fn socket(sends: &str, takes: &str) -> (usize, usize) {
    let server = format!(
        "const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\n{sends}\n"
    );
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"notes\", (d) => {{ {takes} }});\n");
    seen(&[("server.js", &server), ("web.js", &page)])
}

/// The receiver puts more into what it got.
#[test]
fn a_receiver_that_fills_up_the_message() {
    let object = "io.emit(\"notes\", { id: 1, text: 1 });";
    let list = "io.emit(\"notes\", [{ id: 1, text: 1 }]);";
    for fills in [
        "Object.assign(D, { el: 1 });",
        "Object.assign(D, more);",
        "Object.assign(D, load(), { other: 1 });",
        "$.extend(D, { el: 1 });",
        "_.assign(D, more);",
        "_.defaults(D, { el: 1 });",
        "_.merge(D, more);",
        "D.el = 1;",
    ] {
        let takes = format!("{} show(d.id, d.el.x);", fills.replace('D', "d"));
        assert_eq!(socket(object, &takes).0, 0, "{takes}");
        let of_rows = fills.replace('D', "n");
        let takes =
            format!("d.forEach((n) => {{ {of_rows} }}); d.forEach((n) => show(n.id, n.el.x));");
        assert_eq!(socket(list, &takes).0, 0, "{takes}");
    }
    // What it puts in is another field, or it goes into another object.
    for fills in [
        "Object.assign(d, { el: 1 });",
        "Object.assign({}, d);",
        "Object.assign(all, d);",
        "$.extend({}, d);",
        "_.assign(d, { el: 1 });",
    ] {
        let takes = format!("{fills} show(d.id, d.txt.x);");
        assert_eq!(socket(object, &takes).0, 1, "{takes}");
    }
}

/// The best known way to write a small chat.
fn chat(more: &str, uses: &str, reads: &str) -> (usize, usize) {
    let users = format!("const users = [];\nfunction join(id, name, room) {{ const user = {{ id, name, room }}; users.push(user); return user; }}\nfunction current(id) {{ return users.find((user) => user.id === id); }}\nfunction leave(id) {{ const index = users.findIndex((user) => user.id === id); if (index !== -1) {{ return users.splice(index, 1)[0]; }} }}\nfunction inRoom(room) {{ return users.filter((user) => user.room === room); }}\n{more}\nmodule.exports = {{ join, current, leave, inRoom }};\n");
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst {{ join, current, leave, inRoom }} = require(\"./users\");\nconst io = new Server(1);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"join\", ({{ name, room }}) => {{\n    const user = join(socket.id, name, room);\n    socket.join(user.room);\n    io.to(user.room).emit(\"notes\", {{ room: user.room, users: inRoom(user.room) }});\n  }});\n  socket.on(\"disconnect\", () => {{\n    const user = leave(socket.id);\n    if (user) io.to(user.room).emit(\"notes\", {{ room: user.room, users: inRoom(user.room) }});\n  }});\n  {uses}\n}});\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.emit(\"join\", {{ name: 1, room: 2 }});\nsocket.on(\"notes\", ({{ room, users }}) => {{\n  title(room);\n  users.forEach((user) => {{ add(user.{reads}); }});\n}});\n");
    seen(&[
        ("users.js", &users),
        ("server.js", &server),
        ("web.js", &page),
    ])
}

#[test]
fn a_row_that_a_helper_keeps_and_gives_back() {
    assert_eq!(chat("", "", "name"), (0, 0));
    assert_eq!(chat("", "", "nick"), (1, 0));
    assert_eq!(chat("", "log(current(1).name);", "nick"), (1, 0));
    for uses in [
        "current(socket.id).nick = 1;",
        "const user = current(socket.id); if (user) user.nick = 1;",
        "const user = join(1, 2, 3); user.nick = 1;",
        "const user = leave(1); fill(user);",
        "inRoom(1).forEach((user) => { user.nick = 1; });",
        "for (const user of inRoom(1)) fill(user);",
    ] {
        assert_eq!(chat("", uses, "nick").0, 0, "{uses}");
    }
    for more in [
        "users.push({ id: 1, name: 2, room: 3, nick: 4 });",
        "users.push(...load());",
        "exports.users = users;",
        "load(users);",
    ] {
        assert_eq!(chat(more, "", "nick").0, 0, "{more}");
    }
}

/// The same for a message that is no row.
#[test]
fn an_object_that_a_helper_gives_back() {
    let run = |more: &str, reads: &str| {
        let sends = format!("const make = (id) => {{ const note = {{ id, text: 1 }}; all.push(note); return note; }};\nconst note = make(1);\n{more}\nio.emit(\"notes\", note);");
        let sends = format!("const all = [];\n{sends}");
        socket(&sends, &format!("show(d.id, d.{reads});"))
    };
    for more in ["", "log(note.id);", "if (note.id) log(note.text);"] {
        assert_eq!(run(more, "text"), (0, 0), "{more}");
        assert_eq!(run(more, "txt"), (1, 0), "{more}");
    }
    for more in [
        "note.txt = 1;",
        "all[0].txt = 1;",
        "fill(note);",
        "fill(all);",
        "make(2).txt = 1;",
        "all.forEach((one) => { one.txt = 1; });",
        "exports.make = make;\nexports.all = all;",
    ] {
        assert_eq!(run(more, "txt").0, 0, "{more}");
    }
}

/// The list comes from a helper, and the caller adds to it.
#[test]
fn a_list_that_a_helper_gives_back() {
    let run = |more: &str, reads: &str| {
        let sends = format!("const load = () => {{ const all = [{{ id: 1 }}]; return all; }};\nconst rows = load();\n{more}\nio.emit(\"notes\", rows);");
        socket(&sends, &format!("d.forEach((n) => show(n.id, n.{reads}));"))
    };
    assert_eq!(run("", "text"), (1, 0));
    assert_eq!(run("rows.push({ id: 2 });", "text"), (1, 0));
    for more in [
        "rows.push({ id: 2, text: 1 });",
        "rows.forEach((row) => { row.text = 1; });",
        "fill(rows);",
        "load().push({ id: 2, text: 1 });",
    ] {
        assert_eq!(run(more, "text").0, 0, "{more}");
    }
}

/// `Row[]` says which fields a row may lack, as `Row` does.
#[test]
fn a_type_that_says_what_a_row_may_lack() {
    let run = |kind: &str| {
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\ninterface Row {{ id: number; text?: string }}\nsocket.on(\"notes\", (d: {kind}) => d.forEach((n) => show(n.id, n.text)));\n");
        let server = "import { Server } from \"socket.io\";\nconst io = new Server(1);\nio.emit(\"notes\", [{ id: 1 }]);\n";
        seen(&[("server.ts", server), ("web.ts", &page)]).0
    };
    assert_eq!(run("Row[]"), 0);
    assert_eq!(run("Array<Row>"), 0);
    assert_eq!(run("ReadonlyArray<Row>"), 0);
    assert_eq!(run("Other[]"), 1);
}

#[test]
fn a_list_that_a_server_in_python_keeps() {
    let run = |more: &str, reads: &str| {
        let server = format!("import socketio\nsio = socketio.Server()\nrows = []\n\ndef add(name):\n    rows.append({{\"id\": 1, \"name\": name}})\n    sio.emit(\"notes\", rows)\n\n{more}\n");
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"notes\", (d) => d.forEach((n) => show(n.id, n.{reads})));\n");
        seen(&[("server.py", &server), ("web.js", &page)])
    };
    for more in [
        "",
        "def find(id):\n    return next((r for r in rows if r[\"id\"] == id), None)",
        "def show():\n    for r in rows:\n        print(r[\"name\"])",
        "def drop(id):\n    for r in rows:\n        if r[\"id\"] == id:\n            rows.remove(r)",
        "def first():\n    return rows[0][\"name\"]",
    ] {
        assert_eq!(run(more, "name"), (0, 0), "{more}");
        assert_eq!(run(more, "nick"), (1, 0), "{more}");
    }
    for more in [
        "def find(id):\n    return next((r for r in rows if r[\"id\"] == id), None)\n\ndef mark():\n    find(1)[\"nick\"] = 1",
        "def find(id):\n    return [r for r in rows if r[\"id\"] == id]\n\ndef mark():\n    find(1)[0].update(nick=1)",
        "def mark():\n    for r in rows:\n        r[\"nick\"] = 1",
        "def mark():\n    for r in rows:\n        r.update(more)",
        "def mark():\n    for r in rows:\n        fill(r)",
        "def mark():\n    rows[0][\"nick\"] = 1",
        "def mark():\n    fill(rows[0])",
        "def mark():\n    first = rows[0]\n    first[\"nick\"] = 1",
        "def mark():\n    rows.extend(more)",
    ] {
        assert_eq!(run(more, "nick").0, 0, "{more}");
    }
}
