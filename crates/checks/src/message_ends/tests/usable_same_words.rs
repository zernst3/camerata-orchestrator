//! A menu, a reducer or keys that have words in common with the messages of a connection.

use super::{repo, Seen};

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

fn sent(names: &[&str]) -> String {
    let all = names.iter().map(|name| {
        format!("export const {name}Now = (id) => tell({{ type: \"{name}\", id }});\n")
    });
    all.collect()
}

fn reducer(names: &[&str]) -> String {
    let all = names
        .iter()
        .map(|name| format!("    case \"{name}\": return {name}In(state, action);\n"));
    let all: String = all.collect();
    format!("export function reduce(state, action) {{\n  switch (action.type) {{\n{all}    default: return state;\n  }}\n}}\n")
}

/// The browser talks to a server of somebody else, or to one that nothing shows.
#[test]
fn a_reducer_of_the_page_is_no_server() {
    let four = ["add", "remove", "move", "update"];
    for address in ["\"wss://live.other-host.com/v1\"", "load().address"] {
        for (sends, asks) in [
            (
                &["add", "remove", "move", "update", "subscribe"][..],
                &four[..],
            ),
            (&four[..], &["add", "remove", "move", "update", "clear"][..]),
            (
                &["add", "remove", "move", "update", "subscribe"][..],
                &["add", "remove", "move", "update", "clear"][..],
            ),
        ] {
            let page = format!("const socket = new WebSocket({address});\nconst tell = (msg) => socket.send(JSON.stringify(msg));\n{}", sent(sends));
            let seen = repo(&[("web/live.ts", &page), ("web/state.ts", &reducer(asks))]);
            assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
        }
    }
}

const NAMES: [&str; 6] = ["copy", "paste", "undo", "redo", "print", "help"];

/// The page gets every message in one function, and has a menu with the same words.
fn page_with(menu: &str, sends: &[&str]) -> Seen {
    let all = sends
        .iter()
        .map(|name| format!("  io.emit(\"{name}\", 1);\n"));
    let all: String = all.collect();
    let server = format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(1);\nexport function start() {{\n{all}}}\n");
    let page = "import { io } from \"socket.io-client\";\nimport { signed } from \"./list\";\nconst socket = io();\nsocket.onAny((name, data) => signed.forEach((one) => one(name, data)));\n";
    repo(&[
        (
            "server/package.json",
            "{\"dependencies\":{\"socket.io\":\"^4.0.0\"}}",
        ),
        (
            "web/package.json",
            "{\"dependencies\":{\"socket.io-client\":\"^4.0.0\"}}",
        ),
        ("server/live.ts", &server),
        ("web/live.ts", page),
        ("web/list.ts", "export const signed = [];\n"),
        ("web/menu.ts", menu),
    ])
}

fn asks(names: &[&str]) -> String {
    let all = names
        .iter()
        .map(|name| format!("  if (what === \"{name}\") {name}It();\n"));
    let all: String = all.collect();
    format!("export function run(what) {{\n{all}}}\n")
}

#[test]
fn a_menu_with_the_words_of_messages_takes_none() {
    // The menu has its own list of the words, and calls the function with them.
    for uses in [
        "export const items = [\"copy\", \"paste\", \"undo\", \"redo\", \"print\"].map((id) => ({ id, run: () => run(id) }));\n",
        "export const copy = () => run(\"copy\");\nexport const paste = () => run(\"paste\");\n",
        "import { useMenu } from \"some-menus\";\nuseMenu(run);\n",
    ] {
        let menu = format!("{uses}{}", asks(&NAMES[..5]));
        let seen = page_with(&menu, &NAMES);
        assert!(seen.found.differences.is_empty(), "{uses} {:#?}", lines(&seen));
    }
    let keys = format!(
        "window.addEventListener(\"keydown\", (event) => {{\n{}}});\n",
        asks(&NAMES[..5])
            .replace("export function run(what) {\n", "")
            .replace("}\n", "")
            .replace("what", "event.key")
    );
    let seen = page_with(&keys, &NAMES);
    assert!(
        seen.found.differences.is_empty(),
        "{keys} {:#?}",
        lines(&seen)
    );
}

/// The very function that gets them, though nobody can follow how: nothing else has the words.
#[test]
fn a_function_that_alone_has_the_words_takes_them() {
    let takes = format!(
        "import {{ signed }} from \"./list\";\n{}signed.push(run);\n",
        asks(&NAMES[..5])
    );
    let right = page_with(&takes, &NAMES[..5]);
    assert!(right.found.differences.is_empty(), "{:#?}", lines(&right));
    let wrong = page_with(&takes, &NAMES);
    let all = lines(&wrong).concat();
    assert!(all.contains("`help`"), "{all}");
    assert_eq!(wrong.found.differences.len(), 1, "{all}");
}

/// A server that runs in the same repository, and a reducer that runs in the page.
#[test]
fn a_reducer_beside_a_server_that_takes_everything() {
    let server = "import { WebSocketServer } from \"ws\";\nimport { hand } from \"some-bus\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => ws.on(\"message\", (raw) => hand(JSON.parse(raw))));\n";
    let page = format!("const socket = new WebSocket(`ws://${{location.host}}/live`);\nconst tell = (msg) => socket.send(JSON.stringify(msg));\n{}", sent(&["add", "remove", "move", "update", "subscribe"]));
    let seen = repo(&[
        (
            "server/package.json",
            "{\"dependencies\":{\"ws\":\"^8.0.0\"}}",
        ),
        (
            "web/package.json",
            "{\"dependencies\":{\"react\":\"^18.0.0\"}}",
        ),
        ("server/live.ts", server),
        ("web/live.ts", &page),
        (
            "web/state.ts",
            &reducer(&["add", "remove", "move", "update"]),
        ),
    ]);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
}
