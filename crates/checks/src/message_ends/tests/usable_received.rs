//! How a message gets from the connection to the code that takes it apart.

use super::{repo, Seen};

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// A field that only one kind of message has is looked up before the code knows the kind.
#[test]
fn a_field_that_is_read_before_the_kind_is_known() {
    let server = |page: &str| {
        format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.send(JSON.stringify({{ type: \"page\", rows: 1{page} }}));\n  ws.send(JSON.stringify({{ type: \"users\", users: 1 }}));\n}});\n")
    };
    let page = |ahead: &str, users: &str| {
        format!("const ws = new WebSocket(\"/live\");\nws.onmessage = (event) => {{\n  const msg = JSON.parse(event.data);\n  {ahead}\n  switch (msg.type) {{\n    case \"page\": view.show(msg.rows); break;\n    case \"users\": list(msg.users{users}); break;\n  }}\n}};\nfunction find(id) {{ return panels[id]; }}\n")
    };
    let of = |page: &str, app: &str| repo(&[("server/live.js", page), ("web/live.js", app)]);
    let given = server(", view: 1");
    for ahead in [
        "const view = panels[msg.view];",
        "const view = find(msg.view);",
        "const { view: id } = msg;\n  const view = panels[id];",
        "const view = open(msg.view);",
    ] {
        let seen = of(&given, &page(ahead, ""));
        assert!(
            seen.found.differences.is_empty(),
            "{ahead} {:#?}",
            lines(&seen)
        );
        // No kind has it.
        let seen = of(&server(""), &page(ahead, ""));
        assert!(
            !seen.found.differences.is_empty(),
            "{ahead} {:#?}",
            lines(&seen)
        );
    }
    // This kind needs it: its own branch reads it, or the code fails before.
    for (ahead, users) in [
        ("const view = panels[msg.view];", ", msg.view"),
        ("const view = panels[msg.view.toFixed()];", ""),
    ] {
        let seen = of(&given, &page(ahead, users));
        assert_eq!(
            seen.found.differences.len(),
            1,
            "{ahead} {:#?}",
            lines(&seen)
        );
    }
}

const SERVER: &str = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: \"a\", order: { total: 1 } }));\n  ws.send(JSON.stringify({ type: \"left\", id: \"a\" }));\n});\n";
const PAID: &str = "paid(m.order.total.toFixed(), m.id.trim())";
const LEFT: &str = "left(m.id.trim())";
const REACT: &str = "import { useEffect, useReducer, useRef, useState } from \"react\";\n";

fn with(server: &str, files: &[(&str, String)]) -> Seen {
    let mut all: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    all.push(("server/live.js", server));
    repo(&all)
}

/// The correct app is quiet, and a fault in each part of the message is certain.
fn holds(files: &[(&str, String)]) {
    let what: String = files.iter().map(|(_, text)| text.as_str()).collect();
    let right = with(SERVER, files);
    assert_eq!(lines(&right).len(), 1, "{what} {:#?}", lines(&right));
    for (from, to, is_there) in [
        ("\"paid\"", "\"payed\"", "`payed`"),
        ("total", "sum", "`order.total` is read"),
        ("id: \"a\"", "key: \"a\"", "`id` is read"),
    ] {
        let wrong = with(&SERVER.replace(from, to), files);
        assert!(
            !wrong.found.differences.is_empty(),
            "{to} {what} {:#?}",
            lines(&wrong)
        );
        assert!(
            lines(&wrong).concat().contains(is_there),
            "{to} {what} {:#?}",
            lines(&wrong)
        );
    }
}

fn by_type() -> String {
    format!("if (m.type === \"paid\") {PAID};\n  else if (m.type === \"left\") {LEFT};\n")
}

/// `open((message) => ...)`, and everybody who asked to be told.
#[test]
fn a_function_that_the_caller_gives() {
    let by_type = by_type();
    let live = "export function open(take) {\n  const ws = new WebSocket(\"/live\");\n  ws.onmessage = (e) => take(JSON.parse(e.data));\n}\n";
    let app = format!("import {{ open }} from \"./live.js\";\nopen((m) => {{\n  {by_type}}});\n");
    holds(&[("web/live.js", live.to_string()), ("web/a.js", app)]);
    for (all, add) in [("new Set()", "add"), ("[]", "push")] {
        let live = format!("const all = {all};\nexport function subscribe(f) {{ all.{add}(f); }}\nexport function open() {{\n  const ws = new WebSocket(\"/live\");\n  ws.onmessage = (e) => {{ const m = JSON.parse(e.data); all.forEach((f) => f(m)); }};\n}}\n");
        let app = format!(
            "import {{ subscribe }} from \"./live.js\";\nsubscribe((m) => {{\n  {by_type}}});\n"
        );
        holds(&[("web/live.js", live), ("web/a.js", app)]);
    }
}

/// A table of functions that fills up later: `when("paid", f)`.
#[test]
fn a_table_that_fills_up_later() {
    let run = |ask: &str| {
        format!("export function open() {{\n  const ws = new WebSocket(\"/live\");\n  ws.onmessage = (e) => {{ const m = JSON.parse(e.data); {ask} }};\n}}\n")
    };
    let app = |paid: &str| {
        format!("import {{ when }} from \"./live.js\";\nwhen({paid}, (m) => {PAID});\nwhen(\"left\", (m) => {LEFT});\n")
    };
    let one = "const f = on.get(m.type); if (f) f(m);";
    let tables = [
        ("const on = {};\nexport function when(type, f) { on[type] = f; }\n", "on[m.type]?.(m);"),
        ("const on = new Map();\nexport function when(type, f) { on.set(type, f); }\n", one),
        ("const on = new Map();\nexport function when(type, f) { if (!on.has(type)) on.set(type, new Set()); on.get(type).add(f); }\n", "on.get(m.type)?.forEach((f) => f(m));"),
        ("const on = {};\nexport function when(type, f) { (on[type] ||= []).push(f); }\n", "for (const f of on[m.type] || []) f(m);"),
        ("const on = new Map();\nexport function when(type, f) { const all = on.get(type) ?? []; all.push(f); on.set(type, all); }\n", "on.get(m.type)?.forEach((f) => f(m));"),
    ];
    for (table, ask) in tables {
        let live = format!("{table}{}", run(ask));
        holds(&[("web/live.js", live), ("web/a.js", app("\"paid\""))]);
    }
    // A name that nobody shows may be any: nothing is missing for certain.
    let live = format!("{}{}", tables[1].0, run(one));
    let files = [("web/live.js", live), ("web/a.js", app("window.kind"))];
    let seen = with(SERVER, &files);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    assert!(lines(&seen).len() > 1, "{:#?}", lines(&seen));
    // A table that goes on to other code may get more there.
    let live = format!(
        "{}import {{ fill }} from \"more-kit\";\nfill(on);\n{}",
        tables[1].0,
        run(one)
    );
    let seen = with(
        &SERVER.replace("\"paid\"", "\"payed\""),
        &[("web/live.js", live), ("web/a.js", app("\"paid\""))],
    );
    assert!(
        !lines(&seen).concat().contains("`payed`"),
        "{:#?}",
        lines(&seen)
    );
}

/// A hook that gives the last message, a function that a hook takes, and a reducer.
#[test]
fn a_message_in_react() {
    let by_type = by_type();
    let hook = |take: &str, set: &str, back: &str| {
        format!("{REACT}export function useLive({take}) {{\n  {set}\n  {back}\n}}\n")
    };
    let page = |with: &str| {
        format!("{REACT}import {{ useLive }} from \"./live\";\nexport function Page() {{\n  {with}\n  return null;\n}}\n")
    };
    let listen = |run: &str| {
        format!("useEffect(() => {{\n    const ws = new WebSocket(\"/live\");\n    ws.onmessage = (e) => {run}(JSON.parse(e.data));\n  }}, []);")
    };
    let of_state = format!(
        "const [last, setLast] = useState(null);\n  {}",
        listen("setLast")
    );
    let effect = format!("useEffect(() => {{\n    if (!m) return;\n    {by_type}  }}, [m]);");
    for (back, take) in [
        ("return { last };", "const { last: m } = useLive();"),
        ("return last;", "const m = useLive();"),
        ("return [last, 1];", "const [m] = useLive();"),
    ] {
        let app = page(&format!("{take}\n  {effect}"));
        holds(&[
            ("web/live.jsx", hook("", &of_state, back)),
            ("web/a.jsx", app),
        ]);
    }
    let app = page(&format!("useLive((m) => {{ {by_type} }});"));
    holds(&[
        ("web/live.jsx", hook("take", &listen("take"), "")),
        ("web/a.jsx", app),
    ]);
    let kept = format!(
        "const keep = useRef(onMessage);\n  keep.current = onMessage;\n  {}",
        listen("keep.current?.")
    );
    let app = page(&format!(
        "useLive({{ onMessage: (m) => {{ {by_type} }} }});"
    ));
    holds(&[
        ("web/live.jsx", hook("{ onMessage }", &kept, "")),
        ("web/a.jsx", app),
    ]);
    let reduce = format!("{REACT}function reduce(state, m) {{\n  switch (m.type) {{\n    case \"paid\": return {PAID};\n    case \"left\": return {LEFT};\n    default: return state;\n  }}\n}}\nexport function Page() {{\n  const [state, dispatch] = useReducer(reduce, 1);\n  {}\n  return state;\n}}\n", listen("dispatch"));
    holds(&[("web/a.jsx", reduce)]);
}

/// `on("paid", f)` around a listener: each name goes to the function that stands beside it.
#[test]
fn each_name_goes_to_its_own_function() {
    let server = "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {\n  socket.emit(\"paid\", { id: \"a\", total: 1 });\n  socket.emit(\"left\", { room: \"b\" });\n});\n";
    let app = "import { io } from \"socket.io-client\";\nconst socket = io();\nfunction on(name, run) { socket.on(name, (m) => run(m)); }\non(\"paid\", (m) => paid(m.id.trim(), m.total.toFixed()));\non(\"left\", (m) => left(m.room.trim()));\n";
    let seen = repo(&[("server/live.js", server), ("web/a.js", app)]);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    let seen = repo(&[
        ("server/live.js", &server.replace("room:", "space:")),
        ("web/a.js", app),
    ]);
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
}
