//! The app's own way of sending reaches the code that sends through something else than its name:
//! an argument, an attribute of a component, a context, or an object that takes a message over.

use super::{repo, Seen};

const SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {\n  socket.on(\"chat\", (m) => {\n    if (m.type === \"typing\") show(m.data.typing.on, m.id.trim());\n    else if (m.type === \"left\") gone(m.id.trim());\n  });\n});\n";
const IO: &str = "import { io } from \"socket.io-client\";\n";
const TYPING: &str = "SEND({ id: \"a\", type: \"typing\", data: { typing: { on: true } } });\n";
const LEFT: &str = "SEND({ id: \"a\", type: \"left\" });\n";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

/// The correct app is quiet, and a fault in each part of the message is certain.
fn holds(files: &[(&str, String)]) {
    let of = |from: &str, to: &str| {
        let files: Vec<(&str, String)> = files
            .iter()
            .map(|(path, text)| (*path, text.replace(from, to)))
            .collect();
        let mut all: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
        all.push(("server/live.js", SERVER));
        repo(&all)
    };
    let right = of("", "");
    let what = files.iter().map(|(_, text)| text.as_str());
    let what = what.collect::<String>();
    assert_eq!(lines(&right).len(), 1, "{what} {:#?}", lines(&right));
    for (from, to, is_there) in [
        ("\"typing\"", "\"typed\"", "`typed`"),
        ("typing: {", "typed: {", "`data.typing` is read"),
        ("id: \"a\"", "key: \"a\"", "`id` is read"),
    ] {
        let wrong = of(from, to);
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

fn sent_with(send: &str) -> String {
    format!("{TYPING}{LEFT}").replace("SEND", send)
}

#[test]
fn a_function_that_is_an_argument_or_an_attribute() {
    let live = format!("{IO}import {{ start }} from \"./a.js\";\nconst socket = io();\nstart((m) => socket.emit(\"chat\", m));\n");
    let a = format!("export function start(send) {{\n{}}}\n", sent_with("send"));
    holds(&[("web/live.js", live), ("web/a.js", a)]);
    let app = |page: &str, around: &str| {
        format!("{IO}import {{ Page }} from \"./a\";\nconst socket = io();\n{around}export function App() {{\n  const send = (m) => socket.emit(\"chat\", m);\n  return {page};\n}}\n")
    };
    let page = |own: &str, send: &str| {
        format!(
            "export function Page({own}) {{\n{}  return null;\n}}\n",
            sent_with(send)
        )
    };
    holds(&[
        ("web/live.jsx", app("<Page send={send} />", "")),
        ("web/a.jsx", page("{ send }", "send")),
    ]);
    // Through one more component, and as a part of `props`.
    holds(&[
        (
            "web/live.jsx",
            app(
                "<Mid send={send} />",
                "function Mid({ send }) { return <Page onSend={send} />; }\n",
            ),
        ),
        ("web/a.jsx", page("props", "props.onSend")),
    ]);
}

#[test]
fn a_function_in_a_context() {
    let provider = |value: &str| {
        format!("{IO}import {{ createContext, useCallback, useContext, useMemo }} from \"react\";\nconst Live = createContext(null);\nconst socket = io();\n{value}export function useLive() {{\n  const live = useContext(Live);\n  if (!live) throw new Error(\"no provider\");\n  return live;\n}}\n")
    };
    let page = |take: &str, send: &str| {
        format!("import {{ useLive }} from \"./live\";\nexport function Page() {{\n  {take}\n{}  return null;\n}}\n", sent_with(send))
    };
    for value in [
        "export function Provider(p) {\n  const send = (m) => socket.emit(\"chat\", m);\n  return <Live.Provider value={{ send }}>{p.children}</Live.Provider>;\n}\n",
        "export function Provider(p) {\n  const send = useCallback((m) => socket.emit(\"chat\", m), []);\n  const value = useMemo(() => ({ send }), [send]);\n  return <Live.Provider value={value}>{p.children}</Live.Provider>;\n}\n",
    ] {
        for (take, send) in [
            ("const { send } = useLive();", "send"),
            ("const live = useLive();", "live.send"),
        ] {
            holds(&[
                ("web/live.jsx", provider(value)),
                ("web/a.jsx", page(take, send)),
            ]);
        }
    }
}

#[test]
fn an_object_that_takes_a_message_over() {
    let of = |own: &str, sends: &str| format!("{IO}const socket = io();\n{own}{sends}");
    let typing = "({ type: \"typing\", data: { typing: { on: true } } })";
    for (own, sends) in [
        ("function send(m) { socket.emit(\"chat\", { id: \"a\", ...m }); }\n", format!("send{typing};\nsend({{ type: \"left\" }});\n")),
        ("const build = (m) => ({ id: \"a\", ...m });\n", format!("socket.emit(\"chat\", build{typing});\nsocket.emit(\"chat\", build({{ type: \"left\" }}));\n")),
        ("function send(type, m) { socket.emit(\"chat\", { id: \"a\", type, ...m }); }\n", "send(\"typing\", { data: { typing: { on: true } } });\nsend(\"left\");\n".to_string()),
    ] {
        holds(&[("web/a.js", of(own, &sends))]);
    }
}

/// Another function under the same key, and a value that nobody shows.
#[test]
fn another_function_of_the_same_name() {
    let live = format!("{IO}import {{ Page }} from \"./a\";\nconst socket = io();\nexport function App() {{\n  const send = (m) => socket.emit(\"chat\", m);\n  return <Page send={{send}} />;\n}}\n");
    let page = format!(
        "export function Page({{ send }}) {{\n{}  return null;\n}}\n",
        sent_with("send")
    );
    let form = "import { mail } from \"mail-kit\";\nexport function Form({ send }) {\n  send({ type: \"letter\" });\n  return null;\n}\nexport const Mail = () => <Form send={(m) => mail(m)} />;\n";
    let seen = repo(&[
        ("server/live.js", SERVER),
        ("web/live.jsx", &live),
        ("web/a.jsx", &page),
        ("web/form.jsx", form),
    ]);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    // `{ ...m, type: "left" }`: the caller's type doesn't count.
    let own = format!("{IO}const socket = io();\nfunction leave(m) {{ socket.emit(\"chat\", {{ id: \"a\", ...m, type: \"left\" }}); }}\nleave({{ type: \"old\" }});\nsocket.emit(\"chat\", {{ id: \"a\", type: \"typing\", data: {{ typing: {{ on: true }} }} }});\n");
    let seen = repo(&[("server/live.js", SERVER), ("web/a.js", &own)]);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    // Nobody shows what is spread.
    let open = format!("{IO}const socket = io();\nfunction send(m) {{ socket.emit(\"chat\", {{ id: \"a\", ...m }}); }}\nsend(await load());\nsend({{ type: \"left\" }});\n");
    let seen = repo(&[("server/live.js", SERVER), ("web/a.js", &open)]);
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    assert!(lines(&seen).len() > 1, "{:#?}", lines(&seen));
}

/// The method of a class that is called like that of the socket.
#[test]
fn a_method_with_the_name_of_the_library() {
    let server = "import { WebSocketServer } from \"ws\";\nconst wss = new WebSocketServer({ port: 1 });\nwss.on(\"connection\", (ws) => {\n  ws.on(\"message\", (raw) => {\n    const m = JSON.parse(raw);\n    if (m.type === \"typing\") show(m.on.trim());\n    else if (m.type === \"left\") gone(m.id.trim());\n  });\n});\n";
    let page = |on: &str| {
        format!("class Api {{\n  constructor() {{ this.socket = new WebSocket(\"/live\"); }}\n  send(m) {{ this.socket.send(JSON.stringify(m)); }}\n}}\nconst api = new Api();\napi.send({{ type: \"typing\", {on}: \"a\" }});\napi.send({{ type: \"left\", id: \"a\" }});\n")
    };
    let right = repo(&[("server/live.js", server), ("web/a.js", &page("on"))]);
    assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
    let wrong = repo(&[("server/live.js", server), ("web/a.js", &page("isOn"))]);
    assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
}
