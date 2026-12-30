//! A list in a message: the fields of each of its rows are compared too.

use super::repo;

/// The differences and the lines that nobody can tell about.
fn seen(server: (&str, &str), page: &str) -> (usize, usize) {
    let seen = repo(&[server, ("web.js", page)]);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

fn socket(sends: &str, takes: &str) -> (usize, usize) {
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\nexports.tell = async (notes, day) => {{ {sends} }};\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"notes\", (d) => {{ {takes} }});\n");
    seen(("server.js", &server), &page)
}

fn python(sends: &str, takes: &str) -> (usize, usize) {
    let server =
        format!("import socketio\nsio = socketio.Server()\n\ndef tell(notes, day):\n{sends}\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"notes\", (d) => {{ {takes} }});\n");
    seen(("server.py", &server), &page)
}

const SENDS: &[&str] = &[
    "io.emit(\"notes\", [{ id: 1, text: \"a\" }, { id: 2, text: \"b\" }]);",
    "io.emit(\"notes\", notes.map((n) => ({ id: n.id, text: n.body })));",
    "io.emit(\"notes\", notes.map((n) => { const id = n.id; return { id, text: n.body }; }));",
    "io.emit(\"notes\", notes.map(function (n) { return { id: n.id, text: n.body }; }));",
    "const make = (n) => ({ id: n.id, text: n.body }); io.emit(\"notes\", notes.map(make));",
    "const make = (n) => ({ id: n.id, text: n.body }); io.emit(\"notes\", notes.map((n) => make(n)));",
    "const all = notes.filter((n) => n.day === day).map((n) => ({ id: n.id, text: n.body })); io.emit(\"notes\", all);",
    "const all = notes.map((n) => ({ id: n.id, text: n.body })); io.emit(\"notes\", all.filter((n) => n.id).slice(0, 9));",
    "const all = await Promise.all(notes.map(async (n) => ({ id: n.id, text: await n.read() }))); io.emit(\"notes\", all);",
    "const all = []; for (const n of notes) { all.push({ id: n.id, text: n.body }); } io.emit(\"notes\", all);",
    "io.emit(\"notes\", Array.from(notes, (n) => ({ id: n.id, text: n.body })));",
];

const TAKES: &[&str] = &[
    "d.forEach((n) => show(n.id, n.text));",
    "d.forEach(({ id, text }) => show(id, text));",
    "d.forEach(function (n) { show(n.id, n.text); });",
    "const line = (n) => show(n.id, n.text); d.forEach(line);",
    "show(d.map((n) => n.text + n.id));",
    "d.filter((n) => n.id).forEach((n) => show(n.text));",
    "for (const n of d) show(n.id, n.text);",
    "for (const { id, text } of d) { show(id, text); }",
    "for (let i = 0; i < d.length; i++) { show(d[i].id, d[i].text); }",
    "show(d[0].id, d[0].text);",
    "const last = d.find((n) => n.id === 1); show(last.text);",
    "d.sort((a, b) => a.id - b.id).forEach((n) => show(n.text));",
    "show(d.reduce((all, n) => all + n.text, \"\"));",
];

#[test]
fn a_field_of_the_rows_that_nobody_sends() {
    for sends in SENDS {
        for takes in TAKES {
            assert_eq!(socket(sends, takes), (0, 0), "{sends}\n{takes}");
            let wrong = takes.replace("text", "txt");
            let found = socket(sends, &wrong);
            assert_eq!(found, (1, 0), "{sends}\n{wrong}");
        }
    }
}

#[test]
fn the_same_one_field_further_in() {
    for sends in SENDS {
        let inner = format!("const socket = {{ emit: 1 }}; {}", sends);
        let inner = inner.replace("const socket = { emit: 1 }; ", "");
        // The list becomes the field `all` of an object.
        let Some(start) = inner.find("io.emit(\"notes\", ") else {
            panic!("{inner}");
        };
        let from = start + "io.emit(\"notes\", ".len();
        let end = inner.rfind(");").unwrap_or(inner.len());
        let sent = format!(
            "{}{{ day, all: {} }}{}",
            &inner[..from],
            &inner[from..end],
            &inner[end..]
        );
        for takes in TAKES {
            let takes = format!("const {{ all, day }} = d; show(day); {}", takes)
                .replace(" d.", " all.")
                .replace("d.length", "all.length")
                .replace("(d.", "(all.")
                .replace("d[", "all[")
                .replace("of d)", "of all)");
            assert_eq!(socket(&sent, &takes), (0, 0), "{sent}\n{takes}");
            let wrong = takes.replace("text", "txt");
            assert_eq!(socket(&sent, &wrong), (1, 0), "{sent}\n{wrong}");
        }
    }
}

/// What the rows are isn't shown, or not whole.
#[test]
fn rows_that_the_code_does_not_show() {
    let reads = "d.forEach((n) => show(n.id, n.text));";
    for sends in [
        "io.emit(\"notes\", await load());",
        "io.emit(\"notes\", notes.map((n) => ({ id: n.id, ...n.more })));",
        "io.emit(\"notes\", notes.map((n) => make(n)));",
        "const all = [{ id: 1 }]; fill(all); io.emit(\"notes\", all);",
        "const all = [{ id: 1 }]; all.forEach((n) => { n.text = day; }); io.emit(\"notes\", all);",
        "const all = [{ id: 1 }]; for (const n of all) n.text = day; io.emit(\"notes\", all);",
        "const all = [{ id: 1 }]; all[0].text = day; io.emit(\"notes\", all);",
        "io.emit(\"notes\", [{ id: 1 }, ...notes]);",
        "io.emit(\"notes\", [{ id: 1 }, { id: 2, text: \"a\" }]);",
        "const all = []; all.push({ id: 1 }); if (day) all.push({ id: 2, text: day }); io.emit(\"notes\", all);",
        "const all = []; all.push(...notes); all.push({ id: 1 }); io.emit(\"notes\", all);",
    ] {
        let (certain, open) = socket(sends, reads);
        assert_eq!(certain, 0, "{sends}");
        assert!(open > 0, "{sends}");
    }
}

/// Correct code that only looks like it.
#[test]
fn a_list_that_is_right() {
    for (sends, takes) in [
        // A list of texts, and no field of them is read.
        (
            "io.emit(\"notes\", [\"a\", \"b\"]);",
            "d.forEach((n) => show(n.trim(), n.length));",
        ),
        (
            "io.emit(\"notes\", await load());",
            "d.forEach((n) => show(n));",
        ),
        (
            "io.emit(\"notes\", await load());",
            "show(d.map((n) => n.trim()));",
        ),
        // The receiver asks which one it is.
        (
            "io.emit(\"notes\", [{ id: 1 }, { id: 2, text: \"a\" }]);",
            "d.forEach((n) => { if (n.text) show(n.text); });",
        ),
        (
            "io.emit(\"notes\", [{ id: 1 }]);",
            "d.forEach((n) => { n.open = true; show(n.id); });",
        ),
        // The first letter of a text.
        ("io.emit(\"notes\", day);", "show(d[0].toUpperCase());"),
        (
            "io.emit(\"notes\", { a: 1 });",
            "for (const key in d) show(d[key]);",
        ),
        (
            "io.emit(\"notes\", [1, { text: \"a\" }]);",
            "const [id, note] = d; show(id, note.text);",
        ),
        (
            "io.emit(\"notes\", [1, { text: \"a\" }]);",
            "show(d[0], d[1].text);",
        ),
        (
            "io.emit(\"notes\", [{ id: 1 }]);",
            "show(d.concat(more).map((n) => n.id + n.text));",
        ),
        (
            "io.emit(\"notes\", [{ id: 1 }]);",
            "show(d.map((n) => ({ ...n, text: 1 })).map((n) => n.text));",
        ),
        (
            "io.emit(\"notes\", [{ id: 1 }]);",
            "show(d.map((n) => n.id).filter((id) => id.big));",
        ),
        (
            "io.emit(\"notes\", [{ id: 1 }]);",
            "d.forEach((n, at, all) => show(at.text, all.length));",
        ),
    ] {
        assert_eq!(socket(sends, takes).0, 0, "{sends}\n{takes}");
    }
}

/// A row that is no object.
#[test]
fn rows_of_another_kind() {
    let reads = "d.forEach((n) => show(n.text));";
    assert_eq!(socket("io.emit(\"notes\", [\"a\", \"b\"]);", reads), (1, 0));
    assert_eq!(
        socket("io.emit(\"notes\", { text: \"a\" });", reads),
        (1, 0)
    );
    let sends = "io.emit(\"notes\", notes.map((n) => n.body.trim()));";
    assert_eq!(socket(sends, reads).0, 0);
}

#[test]
fn what_the_line_says() {
    let line = |sends: &str, takes: &str| {
        let server = format!(
            "const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\n{sends}\n"
        );
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"notes\", (d) => {takes});\n");
        let seen = repo(&[("server.js", &server), ("web.js", &page)]);
        seen.found.lines(&seen.lists).concat()
    };
    let one = line(
        "io.emit(\"notes\", { all: [{ id: 1 }] });",
        "d.all.map((n) => n.text)",
    );
    assert!(one.contains("`text` in each of `all` is read"), "{one}");
    let one = line(
        "io.emit(\"notes\", [{ by: { id: 1 } }]);",
        "d.map((n) => n.by.nick)",
    );
    assert!(one.contains("`by.nick` in each of value 1"), "{one}");
}

#[test]
fn rows_that_a_server_in_python_sends_and_takes() {
    let sends = [
        "    sio.emit(\"notes\", [{\"id\": 1, \"text\": \"a\"}])",
        "    sio.emit(\"notes\", [{\"id\": n.id, \"text\": n.body} for n in notes])",
        "    rows = [{\"id\": n.id, \"text\": n.body} for n in notes]\n    sio.emit(\"notes\", rows)",
        "    rows = []\n    for n in notes:\n        rows.append({\"id\": n.id, \"text\": n.body})\n    sio.emit(\"notes\", rows)",
        "    sio.emit(\"notes\", [make(n) for n in notes])\n\ndef make(n):\n    return {\"id\": n.id, \"text\": n.body}",
        "    sio.emit(\"notes\", list({\"id\": n.id, \"text\": n.body} for n in notes))",
    ];
    for sends in sends {
        for takes in TAKES {
            assert_eq!(python(sends, takes), (0, 0), "{sends}\n{takes}");
            let wrong = takes.replace("text", "txt");
            assert_eq!(python(sends, &wrong), (1, 0), "{sends}\n{wrong}");
        }
    }
    let reads = "d.forEach((n) => show(n.id, n.text));";
    for sends in [
        "    sio.emit(\"notes\", [{**n, \"id\": 1} for n in notes])",
        "    rows = [{\"id\": 1}]\n    fill(rows)\n    sio.emit(\"notes\", rows)",
        "    rows = [{\"id\": 1}]\n    for n in rows:\n        n[\"text\"] = day\n    sio.emit(\"notes\", rows)",
        "    rows = [{\"id\": 1}]\n    rows.extend(notes)\n    sio.emit(\"notes\", rows)",
        "    rows = [{\"id\": 1}] + notes\n    sio.emit(\"notes\", rows)",
    ] {
        let (certain, open) = python(sends, reads);
        assert_eq!(certain, 0, "{sends}");
        assert!(open > 0, "{sends}");
    }
}

#[test]
fn rows_that_a_server_in_python_takes() {
    let run = |takes: &str| {
        let server = format!("import socketio\nsio = socketio.Server()\n\n@sio.on(\"notes\")\ndef notes(sid, d):\n{takes}\n");
        let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nexport const send = (all) => socket.emit(\"notes\", all.map((n) => ({ id: n.id, text: n.body })));\n";
        seen(("server.py", &server), page)
    };
    for takes in [
        "    for n in d:\n        show(n[\"id\"], n[\"text\"])",
        "    for n in d:\n        show(n[\"id\"])\n        keep(n[\"text\"])",
        "    show([n[\"text\"] for n in d])",
        "    show([make(n[\"id\"], n[\"text\"]) for n in d if n[\"id\"]])",
        "    show(d[0][\"text\"])",
        "    for at, n in enumerate(d):\n        show(at, n[\"text\"])",
        "    show(sum(n[\"text\"] for n in d))",
    ] {
        assert_eq!(run(takes), (0, 0), "{takes}");
        let wrong = takes.replace("text", "txt");
        assert_eq!(run(&wrong), (1, 0), "{wrong}");
    }
    for takes in [
        "    for n in d:\n        n[\"at\"] = 1\n        show(n[\"id\"])",
        "    for n in d:\n        show(n.get(\"id\"))",
        "    n = {}\n    show([n for n in d], n[\"txt\"])",
    ] {
        assert_eq!(run(takes).0, 0, "{takes}");
    }
}

/// A list of the server that is searched and gone through too, as in most small chats.
#[test]
fn a_list_that_the_server_keeps() {
    let run = |uses: &str, reads: &str| {
        let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\nconst users = [];\nio.on(\"connection\", (socket) => {{\n  socket.on(\"join\", (nick) => {{\n    users.push({{ id: socket.id, nick }});\n    io.emit(\"notes\", users);\n  }});\n  {uses}\n}});\n");
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.emit(\"join\", \"a\");\nsocket.on(\"notes\", (d) => d.forEach((n) => show(n.id, n.{reads})));\n");
        seen(("server.js", &server), &page)
    };
    for uses in [
        "",
        "const me = users.find((u) => u.id === socket.id); log(me.nick);",
        "const at = users.findIndex((u) => u.id === socket.id); users.splice(at, 1);",
        "for (let i = 0; i < users.length; i++) { if (users[i].id === 1) users.splice(i, 1); }",
        "users.forEach((u) => log(u.nick));",
        "for (const u of users) log(u.id, u.nick);",
        "const me = users.find((u) => u.id === socket.id); me.nick = \"b\";",
        "users[0].nick = \"b\";",
        "users.forEach((u) => { u.nick = u.nick.trim(); });",
    ] {
        assert_eq!(run(uses, "nick").0, 0, "{uses}");
        assert_eq!(run(uses, "nck").0, 1, "{uses}");
    }
    for uses in [
        "const me = users.find((u) => u.id === socket.id); me.nck = 1;",
        "const me = users.find((u) => u.id === socket.id); fill(me);",
        "const me = users.find((u) => u.id === socket.id); Object.assign(me, more);",
        "const me = users.find((u) => u.id === socket.id); me[key] = 1;",
        "fill(users.find((u) => u.id === socket.id));",
        "users.find((u) => u.id === socket.id).nck = 1;",
        "users[0].nck = 1;",
        "users[0] = load();",
        "users.forEach((u) => { u.nck = 1; });",
        "users.forEach((u) => fill(u));",
        "users.forEach(fill);",
        "for (const u of users) u.nck = 1;",
        "for (const u of users) { fill(u); }",
        "for (const u of users) { const { more } = u; more.x = 1; u.nck ??= 1; }",
        "users.map((u) => { u.nck = 1; return u; });",
        "users.map((u) => fill(u));",
        "users.filter((u) => u.id).forEach((u) => { u.nck = 1; });",
        "const some = users.filter((u) => u.id); some[0].nck = 1;",
        "fill(users);",
        "users.more = 1; keep = users;",
    ] {
        assert_eq!(run(uses, "nck").0, 0, "{uses}");
    }
}
