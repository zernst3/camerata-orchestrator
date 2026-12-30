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
