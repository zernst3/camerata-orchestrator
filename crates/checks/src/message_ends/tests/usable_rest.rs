//! A table of functions in JavaScript: a way for all other messages, entries that other files put
//! there, and a table that changes in a way that isn't read.

use super::{repo, Seen};

const SERVER: &str = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.send(JSON.stringify({ type: \"paid\", id: \"a\" }));\n  ws.send(JSON.stringify({ type: \"left\", id: \"a\" }));\n  ws.send(JSON.stringify({ type: \"seen\", id: \"a\" }));\n});\n";
const OBJECT: &str =
    "const handlers = { paid: (m) => pay(m.id.trim()), left: (m) => leave(m.id.trim()) };\n";
const MAP: &str = "const handlers = new Map();\nhandlers.set(\"paid\", (m) => pay(m.id.trim()));\nhandlers.set(\"left\", (m) => leave(m.id.trim()));\n";
const WORKS: &str = "const other = (m) => { store(m.id.trim(), m); };\n";
const LOGS: &str = "const other = (m) => { console.warn(\"unknown\", m.type); };\n";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

fn page(before: &str, body: &str) -> String {
    format!("{before}const socket = new WebSocket(`ws://${{location.host}}/live`);\nsocket.onmessage = (e) => {{\n  const msg = JSON.parse(e.data);\n  {body}\n}};\n")
}

#[track_caller]
fn count(page: &str, server: &str, expected: usize) -> Seen {
    let seen = repo(&[("server/live.ts", server), ("web/live.ts", page)]);
    let found = seen.found.differences.len();
    assert_eq!(found, expected, "{page} {:#?}", lines(&seen));
    seen
}

#[test]
fn a_way_for_all_other_messages() {
    for (table, ways) in [
        (
            OBJECT,
            [
                "(handlers[msg.type] ?? other)(msg);",
                "const run = handlers[msg.type] || other;\n  run(msg);",
                "const run = handlers[msg.type] ? handlers[msg.type] : other;\n  run(msg);",
                "let run = handlers[msg.type];\n  if (!run) run = other;\n  run(msg);",
            ],
        ),
        (
            MAP,
            [
                "(handlers.get(msg.type) ?? other)(msg);",
                "const run = handlers.get(msg.type) || other;\n  run(msg);",
                "const run = handlers.has(msg.type) ? handlers.get(msg.type) : other;\n  run(msg);",
                "let run = handlers.get(msg.type);\n  if (!run) run = other;\n  run(msg);",
            ],
        ),
    ] {
        for way in ways {
            count(&page(&format!("{table}{WORKS}"), way), SERVER, 0);
            // It only says that it doesn't know the message.
            count(&page(&format!("{table}{LOGS}"), way), SERVER, 1);
            // A field that nobody gives, in a function of the table and in the other one.
            let wrong = table.replace("pay(m.id", "pay(m.code");
            count(&page(&format!("{wrong}{WORKS}"), way), SERVER, 1);
        }
    }
}

/// `*` and `default` are no messages that nobody sends.
#[test]
fn a_name_for_all_others_in_the_table() {
    let any = "const ANY = \"*\";\nhandlers.set(ANY, (m) => store(m.id.trim(), m));\n";
    for body in [
        "(handlers.get(msg.type) ?? handlers.get(ANY))?.(msg);",
        "handlers.get(msg.type)?.(msg);\n  handlers.get(\"*\")?.(msg);",
    ] {
        count(&page(&format!("{MAP}{any}"), body), SERVER, 0);
    }
    let object = OBJECT.replace(" };", ", default: (m) => store(m.id.trim(), m) };");
    count(
        &page(&object, "(handlers[msg.type] || handlers.default)(msg);"),
        SERVER,
        0,
    );
    let class = "class Bus {\n  listeners = new Map();\n  on(type, f) { const all = this.listeners.get(type) ?? []; all.push(f); this.listeners.set(type, all); }\n  emit(type, data) { (this.listeners.get(type) ?? []).forEach((f) => f(data)); }\n  take(m) { this.emit(m.type, m); ALSO }\n}\nconst bus = new Bus();\nbus.on(\"paid\", (m) => pay(m.id.trim()));\nbus.on(\"left\", (m) => leave(m.id.trim()));\nMORE";
    let both = class
        .replace("ALSO", "this.emit(\"*\", m);")
        .replace("MORE", "bus.on(\"*\", (m) => store(m.id.trim(), m));\n");
    count(&page(&both, "bus.take(msg);"), SERVER, 0);
    let alone = class.replace("ALSO", "").replace("MORE", "");
    count(&page(&alone, "bus.take(msg);"), SERVER, 1);
}

/// The table stands in a file of its own, and other files put their functions there.
#[test]
fn a_table_that_other_files_fill() {
    let two = SERVER.replace(
        "  ws.send(JSON.stringify({ type: \"seen\", id: \"a\" }));\n",
        "",
    );
    for (table, put, take) in [
        (
            "export const handlers = new Map();\n",
            "import { handlers } from \"./table\";\nhandlers.set(\"NAME\", (m) => FN(m.id.trim()));\n",
            "handlers.get(msg.type)?.(msg);",
        ),
        (
            "export const handlers = {};\n",
            "import { handlers as all } from \"./table\";\nall[\"NAME\"] = (m) => FN(m.id.trim());\n",
            "handlers[msg.type]?.(msg);",
        ),
        (
            "export const handlers = {};\n",
            "import { handlers } from \"./table\";\nhandlers.NAME = (m) => FN(m.id.trim());\n",
            "handlers[msg.type]?.(msg);",
        ),
        (
            "export const handlers = new Map();\nexport const when = (type, f) => handlers.set(type, f);\n",
            "import { when } from \"./table\";\nwhen(\"NAME\", (m) => FN(m.id.trim()));\n",
            "handlers.get(msg.type)?.(msg);",
        ),
    ] {
        let of = |server: &str, more: &str| {
            let live = page(
                "import { handlers } from \"./table\";\nimport \"./pay\";\nimport \"./leave\";\n",
                take,
            );
            let pay = put.replace("NAME", "paid").replace("FN", "pay");
            let leave = put.replace("NAME", "left").replace("FN", "leave");
            repo(&[
                ("server/live.ts", server),
                ("web/table.ts", table),
                ("web/pay.ts", &pay),
                ("web/leave.ts", &format!("{leave}{more}")),
                ("web/live.ts", &live),
            ])
        };
        let right = of(&two, "");
        assert_eq!(lines(&right).len(), 1, "{put} {:#?}", lines(&right));
        let wrong = of(&two.replace("\"paid\"", "\"payed\""), "");
        assert_eq!(wrong.found.differences.len(), 2, "{put} {:#?}", lines(&wrong));
        let wrong = of(&two.replace("type: \"paid\", id", "type: \"paid\", key"), "");
        assert_eq!(wrong.found.differences.len(), 1, "{put} {:#?}", lines(&wrong));
        let more = "import * as kit from \"more-kit\";\nimport { handlers as rest } from \"./table\";\nkit.fill(rest);\n";
        let open = of(&two.replace("\"paid\"", "\"payed\""), more);
        let said = lines(&open).concat();
        assert!(!said.contains("nothing receives"), "{put} {said}");
        assert!(said.contains("Can't tell"), "{put} {said}");
    }
}

/// Nobody can say that a name is handled when the table changes in another way too.
#[test]
fn a_table_that_changes_in_another_way() {
    let class = "class Bus {\n  listeners = {};\n  on(type, f) { (this.listeners[type] ||= []).push(f); }\n  off(type, f) { CHANGE }\n  take(m) { (this.listeners[m.type] ?? []).forEach((f) => f(m)); }\n}\nconst bus = new Bus();\nbus.on(\"paid\", (m) => pay(m.id.trim()));\nbus.on(\"left\", (m) => leave(m.id.trim()));\n";
    // Taking one out puts nothing in.
    let filter = class.replace(
        "CHANGE",
        "this.listeners[type] = this.listeners[type].filter((one) => one !== f);",
    );
    count(&page(&filter, "bus.take(msg);"), SERVER, 1);
    let other = class.replace("CHANGE", "this.listeners[type] = load(type);");
    let seen = count(&page(&other, "bus.take(msg);"), SERVER, 0);
    let said = lines(&seen).concat();
    assert!(said.contains("Can't tell"), "{said}");
}

/// `dispatch({ type: "RESET" })` beside the messages of the connection.
#[test]
fn a_message_that_the_page_gives_itself() {
    let two = SERVER.replace(
        "  ws.send(JSON.stringify({ type: \"seen\", id: \"a\" }));\n",
        "",
    );
    let page = |own: &str| {
        format!("import {{ useReducer, useEffect }} from \"react\";\nfunction reducer(state, action) {{\n  switch (action.type) {{\n    case \"paid\": return pay(action.id.trim());\n    case \"left\": return leave(action.id.trim());\n    case \"RESET\": return {{}};\n    default: return state;\n  }}\n}}\nexport function Page() {{\n  const [state, dispatch] = useReducer(reducer, {{}});\n  useEffect(() => {{\n    const ws = new WebSocket(`ws://${{location.host}}/live`);\n    ws.onmessage = (e) => dispatch(JSON.parse(e.data));\n  }}, []);\n  return <button onClick={{() => dispatch({own})}}>{{state.id}}</button>;\n}}\n")
    };
    let of = |own: &str| {
        repo(&[
            ("server/live.ts", two.as_str()),
            ("web/live.tsx", &page(own)),
        ])
    };
    let right = of("{ type: \"RESET\" }");
    assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
    let wrong = of("{ type: \"RESTE\" }");
    assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
}

/// Two messages on one line are one place.
#[test]
fn a_place_is_named_once() {
    let web = "const ws = new WebSocket(`ws://${location.host}/live`);\nconst send = (type, data) => ws.send(JSON.stringify({ type, ...data }));\nexport const a = () => { send(\"moved\", { x: 1 }); send(\"moved\", { y: 1 }); };\nexport const b = () => send(\"stopped\", { x: 1 });\n";
    let server = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.on(\"message\", (raw) => { const m = JSON.parse(raw); if (m.type === \"stopped\") stop(m.x); });\n});\n";
    let seen = repo(&[("server/live.ts", server), ("web/live.ts", web)]);
    let all = lines(&seen);
    assert_eq!(all[0], "Sent in 2, received in 1, to look at: 1.");
    assert_eq!(all[1].matches("live.ts:3").count(), 1, "{all:#?}");
}
