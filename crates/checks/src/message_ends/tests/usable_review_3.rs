//! The causes that the third review of the check named, each with its correct look-alike.

use super::{repo, Seen};

const PACKAGE: &str = "{\"dependencies\":{\"socket.io\":\"4\",\"socket.io-client\":\"4\"}}";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// A server with `body` for each connection, and the code of the page.
fn app(before: &str, body: &str, page: &str, more: &[(&str, &str)]) -> Seen {
    let server = format!("import {{ Server }} from \"socket.io\";\n{before}\nconst io = new Server(1);\nio.on(\"connection\", (socket) => {{\n  {body}\n}});\n");
    let page =
        format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{page}\n");
    let mut files = vec![
        ("package.json", PACKAGE),
        ("server.js", server.as_str()),
        ("web.js", page.as_str()),
    ];
    files.extend_from_slice(more);
    repo(&files)
}

/// Differences, and whether something can't be told.
#[track_caller]
fn check(seen: &Seen, differences: usize, cant_tell: bool) {
    let all = lines(seen);
    assert_eq!(seen.found.differences.len(), differences, "{all:#?}");
    assert_eq!(all.concat().contains("Can't tell"), cant_tell, "{all:#?}");
}

/// A page of the manual and an example of the settings open no connection.
#[test]
fn a_file_that_nothing_runs() {
    let with = |path: &str, text: &str| {
        let page = "socket.on(\"room:gone\", (n) => show(n));";
        app("", "socket.emit(\"room:left\", 1);", page, &[(path, text)])
    };
    let text = "const socket = io(\"x\"); socket.emit(name, \"room:left\")";
    for path in [
        "docs/app.1",
        "man/app.js.8",
        "config.json.sample",
        "server.js.example",
    ] {
        check(&with(path, text), 2, false);
    }
    // Another language may be the other end.
    check(&with("worker.rb", text), 0, true);
}

/// `done(error)` beside `done(null, answer)` hid the whole answer.
#[test]
fn an_answer_that_says_a_failure() {
    let answer = |failure: &str, field: &str, page: &str| {
        let body = format!("socket.on(\"join\", (room, done) => {{ if (!room) return done({failure}); done(null, {{ id: 1, {field}: room }}); }});");
        app("", &body, page, &[])
    };
    let asks = "socket.emit(\"join\", \"a\", (err, data) => { if (err) return fail(err); show(data.name.trim()); });";
    let never = "socket.emit(\"join\", \"a\", (err, data) => { show(data.name.trim()); });";
    for failure in ["new Error(\"full\")", "\"full\"", "why"] {
        check(&answer(failure, "nme", asks), 1, false);
        check(&answer(failure, "name", asks), 0, false);
        // Nothing shows that the page looks which answer it is.
        check(&answer(failure, "nme", never), 1, true);
        check(&answer(failure, "name", never), 0, true);
    }
}

/// `emit("resize", cols, rows)` for `(id, cols, rows) => ...`
#[test]
fn a_value_that_is_left_out_in_front() {
    let resize = |takes: &str, does: &str, gives: &str| {
        let body = format!("socket.on(\"resize\", ({takes}) => {{ {does} }});");
        let page =
            format!("export const f = (id, size, cols, rows) => socket.emit(\"resize\", {gives});");
        app("", &body, &page, &[])
    };
    let does = "all[id].resize(cols, rows);";
    check(&resize("id, cols, rows", does, "cols, rows"), 1, false);
    check(
        &resize("id, cols, rows", does, "size.cols, size.rows"),
        1,
        false,
    );
    check(&resize("id, cols, rows", does, "id, rows"), 1, false);
    check(&resize("id, cols, rows", does, "id, cols, rows"), 0, false);
    // The last one is left out, or nothing says which.
    check(&resize("id, cols, rows", does, "id, cols"), 0, true);
    check(&resize("id, cols, rows", does, "cols, 3"), 0, true);
}

#[test]
fn a_method_on_a_prototype() {
    let session = |field: &str, how: &str| {
        let method = format!("function (a, done) {{ done({{ id: 1, {field}: a }}); }}");
        let text = format!(
            "function Session() {{}}\n{}\nmodule.exports = Session;\n",
            how.replace("METHOD", &method)
        );
        app(
            "const Session = require(\"./session\");",
            "const session = new Session();\n  socket.on(\"create\", (a, done) => session.create(a, done));",
            "socket.emit(\"create\", \"a\", (data) => show(data.name.trim()));",
            &[("session.js", &text)],
        )
    };
    for how in [
        "Session.prototype.create = METHOD;",
        "Session.prototype = { create: METHOD };",
        "const own = Session.prototype;\nown.create = METHOD;",
    ] {
        check(&session("nme", how), 1, false);
        check(&session("name", how), 0, false);
    }
    // Which of the two it is nobody knows.
    let twice = "Session.prototype.create = METHOD;\nif (old) Session.prototype.create = other;";
    check(&session("nme", twice), 0, true);
}

const SOCKET: &str = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"left\", id: \"a\" }));\n});\n";

/// `export const last = ON.PAID` doesn't make `PAID` a name for all others.
#[test]
fn a_table_that_is_only_looked_into() {
    let count = |more: &str| {
        let page = format!("export const ON = {{ PAID: (m) => pay(m.id), left: (m) => leave(m.id) }};\n{more}\nconst ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = (e) => {{ const m = JSON.parse(e.data); ON[m.type]?.(m); }};\n");
        let seen = repo(&[("server/live.js", SOCKET), ("web/live.js", &page)]);
        seen.found.differences.len()
    };
    assert_eq!(count(""), 1);
    assert_eq!(count("export const last = ON.PAID;"), 1);
    assert_eq!(count("export const run = (m) => ON.PAID(m);"), 0);
    assert_eq!(
        count("export const run = (m) => (ON[m.kind] ?? ON.PAID)(m);"),
        0
    );
}

/// A receiver without names isn't the other end of a message that lacks what it can't do without.
#[test]
fn a_receiver_of_something_else() {
    let server = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.on(\"message\", (raw) => {\n    const m = JSON.parse(raw);\n    if (m.type === \"join\") join(m.room);\n  });\n});\nconst points = new WebSocketServer({ port: 2 });\npoints.on(\"connection\", (ws) => {\n  ws.on(\"message\", (raw) => { const p = JSON.parse(raw); USE });\n});\n";
    let page = "const ws = new WebSocket(`ws://${location.host}/live`);\nexport const join = () => ws.send(JSON.stringify({ type: \"join\", room: 1 }));\nexport const leave = () => ws.send(JSON.stringify({ type: \"leave\", room: 1 }));\n";
    let count = |does: &str| {
        let server = server.replace("USE", does);
        let seen = repo(&[("server/live.js", &server), ("web/live.js", page)]);
        seen.found.differences.len()
    };
    assert_eq!(count("draw(p.at.x, p.at.y);"), 1);
    // It could be the one for `leave`.
    assert_eq!(count("store(p);"), 0);
    assert_eq!(count("draw(p.room.toFixed());"), 0);
}

const LIVE: &str = "const ws = new WebSocket(`ws://${location.host}/live`);\nws.onmessage = (e) => {\n  const m = JSON.parse(e.data);\n  if (m.type === \"paid\") pay(m.id.trim(), m.nick.trim());\n  if (m.type === \"left\") leave(m.id.trim());\n};\n";

/// `send(self, kind, **data)` that adds a field before it sends the message.
#[test]
fn everything_a_caller_names_is_changed() {
    let count = |change: &str| {
        let server = format!("from fastapi import FastAPI, WebSocket\napp = FastAPI()\nclass Line:\n    def __init__(self, ws: WebSocket):\n        self.ws = ws\n    async def send(self, kind, **data):\n        {change}\n        await self.ws.send_json({{\"type\": kind, **data}})\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    line = Line(ws)\n    await line.send(\"paid\", id=\"a\")\n    await line.send(\"left\", id=\"a\")\n");
        let seen = repo(&[("server/live.py", &server), ("web/live.js", LIVE)]);
        (
            seen.found.differences.len(),
            lines(&seen).concat().contains("Can't tell"),
        )
    };
    for change in [
        "data.setdefault(\"nick\", \"-\")",
        "data[\"nick\"] = \"-\"",
        "data.update(nick=\"-\")",
        "data |= {\"nick\": \"-\"}",
        "data = {\"nick\": \"-\", **data}",
        "data = dict(data, nick=\"-\")",
    ] {
        assert_eq!(count(change), (0, false), "{change}");
    }
    for change in [
        "pass",
        "data[\"nack\"] = \"-\"",
        "data = {\"nack\": \"-\", **data}",
    ] {
        assert_eq!(count(change), (1, false), "{change}");
    }
    for change in ["fill(data)", "data = fill(data)", "data[name()] = \"-\""] {
        assert_eq!(count(change), (0, true), "{change}");
    }
}

/// `data.nick ??= "b"` gives a field too.
#[test]
fn a_field_that_is_filled() {
    let count = |change: &str| {
        let server = format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.send(JSON.stringify({{ type: \"left\", id: \"a\" }}));\n  const d = {{ type: \"paid\", id: \"a\", nick: \"b\" }};\n  {change}\n  ws.send(JSON.stringify(d));\n}});\n");
        let seen = repo(&[("server/live.js", &server), ("web/live.js", LIVE)]);
        (
            seen.found.differences.len(),
            lines(&seen).concat().contains("Can't tell"),
        )
    };
    assert_eq!(count("delete d.nick;"), (1, false));
    assert_eq!(count("delete d.nick; d.nick ??= \"b\";"), (0, false));
    assert_eq!(count("delete d.nick; d[\"nick\"] ||= \"b\";"), (0, false));
    // It has a name already.
    assert_eq!(count("d.type ||= \"other\";"), (0, false));
    assert_eq!(count("d.type += \".late\";"), (0, true));
}

const TWO: &str = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: \"a\", view: 1 }));\n  ws.send(JSON.stringify({ type: \"KIND\", id: \"a\", view: 1 }));\n});\n";

/// `const view = getView(m.view)` in front of the `switch` handles no unknown message.
#[test]
fn what_only_the_branches_use() {
    let count = |ahead: &str, kind: &str| {
        let page = format!("const ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = (e) => {{\n  const m = JSON.parse(e.data);\n  {ahead}\n  switch (m.type) {{\n    case \"paid\": pay(view, m.id); break;\n    case \"left\": leave(view, m.id); break;\n  }}\n}};\n");
        let server = TWO.replace("KIND", kind);
        let seen = repo(&[("server/live.js", &server), ("web/live.js", &page)]);
        seen.found.differences.len()
    };
    for ahead in [
        "const view = getView(m.view);",
        "const view = views[m.view]; if (!view) return;",
    ] {
        assert_eq!(count(ahead, "gone"), 2, "{ahead}");
        assert_eq!(count(ahead, "left"), 0, "{ahead}");
    }
    // It may be all that is done with `gone`.
    for ahead in [
        "show(m.view);",
        "const view = getView(m.view); view.touch();",
        "const view = getView(m.view); remember(m);",
    ] {
        assert_eq!(count(ahead, "gone"), 1, "{ahead}");
    }
}

#[test]
fn what_only_the_branches_use_in_python() {
    let count = |ahead: &str, kind: &str| {
        let server = format!("from fastapi import FastAPI, WebSocket\napp = FastAPI()\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    m = await ws.receive_json()\n    {ahead}\n    if m[\"type\"] == \"paid\":\n        pay(view, m[\"id\"])\n    elif m[\"type\"] == \"left\":\n        leave(view, m[\"id\"])\n");
        let page = format!("const ws = new WebSocket(`ws://${{location.host}}/live`);\nexport const a = () => ws.send(JSON.stringify({{ type: \"paid\", id: \"a\", view: 1 }}));\nexport const b = () => ws.send(JSON.stringify({{ type: \"{kind}\", id: \"a\", view: 1 }}));\n");
        let seen = repo(&[("server/live.py", &server), ("web/live.js", &page)]);
        seen.found.differences.len()
    };
    assert_eq!(count("view = get_view(m[\"view\"])", "gone"), 2);
    assert_eq!(count("view = get_view(m[\"view\"])", "left"), 0);
    assert_eq!(
        count("view = get_view(m[\"view\"]); view.touch()", "gone"),
        1
    );
    assert_eq!(count("show(m[\"view\"])", "gone"), 1);
}

/// `handlers.get("*")?.(m)` beside `handlers.get(m.type)?.(m)`
#[test]
fn a_listener_for_all() {
    let count = |all: &str| {
        let page = format!("const on = new Map();\non.set(\"paid\", (m) => pay(m.id));\non.set(\"left\", (m) => leave(m.id));\n{all}\nconst ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = (e) => {{ const m = JSON.parse(e.data); on.get(m.type)?.(m); on.get(\"*\")?.(m); }};\n");
        let sends = "view: 1 }));\n  ws.send(JSON.stringify({ type: \"gone\", id: \"a\" }));\n});";
        let server = TWO
            .replace("KIND", "left")
            .replace("view: 1 }));\n});\n", sends);
        let seen = repo(&[("server/live.js", &server), ("web/live.js", &page)]);
        (
            seen.found.differences.len(),
            lines(&seen).concat().contains("Can't tell"),
        )
    };
    assert_eq!(
        count("on.set(\"*\", (m) => show(m.id.trim()));"),
        (0, false)
    );
    assert_eq!(count(""), (1, false));
}

/// The branches of one file, and what they use in another.
#[test]
fn a_name_that_two_files_tell_apart() {
    let long = "export const nothing = 1;\n".repeat(60);
    let first = format!("{long}import {{ more }} from \"./more\";\nconst ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = (e) => {{\n  const m = JSON.parse(e.data);\n  const view = getView(m.view);\n  if (m.type === \"paid\") pay(view, m.id);\n  more(m);\n}};\n");
    let more = "export function more(m) { if (m.type === \"left\") leave(m.id); }\n";
    let server = TWO.replace("KIND", "left");
    let seen = repo(&[
        ("server/live.js", &server),
        ("web/live.js", &first),
        ("web/more.js", more),
    ]);
    assert_eq!(seen.found.differences.len(), 0, "{:#?}", lines(&seen));
}

/// A receiver that looks which values it got, and methods that something else may set.
#[test]
fn what_the_new_rules_must_not_say() {
    let page = "export const f = (cols, rows) => socket.emit(\"resize\", cols, rows);";
    let body = "socket.on(\"resize\", (id, cols, rows) => { if (typeof id === \"number\") return size(id, cols); size(cols, rows); });";
    check(&app("", body, page, &[]), 0, true);
    let session = |more: &str, own: &str| {
        let text = format!("function Session() {{ {own} }}\nSession.prototype.create = function (a, done) {{ done({{ nme: a }}); }};\n{more}\nmodule.exports = Session;\n");
        app(
            "const Session = require(\"./session\");",
            "const session = new Session();\n  socket.on(\"create\", (a, done) => session.create(a, done));",
            "socket.emit(\"create\", \"a\", (data) => show(data.name.trim()));",
            &[("session.js", &text)],
        )
    };
    check(&session("", "this.all = [];"), 1, false);
    check(
        &session("", "this.create = (a, done) => done({ name: a });"),
        0,
        true,
    );
    check(
        &session("Object.assign(Session.prototype, require(\"./more\"));", ""),
        0,
        true,
    );
}
