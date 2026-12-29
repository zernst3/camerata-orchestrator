//! Connections as real apps keep and hand them on: in a store, in a component, out of a function.
//! Each has the fault, the same code written correctly, and a case where nobody can tell.

use super::{read, repo, Seen, Source};
use crate::message_ends::compare;

const SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {\n  socket.on(\"order:join\", join);\n  socket.on(\"order:leave\", leave);\n});\nio.emit(\"order:paid\", 1);\nio.emit(\"stock:low\", 1);\n";
const CLIENT: &str = "import { io } from \"socket.io-client\";\nimport { writable } from \"svelte/store\";\nexport const socket = writable(null);\nsocket.set(io());\n";
const LEAVE: &str = "NobodySends: server/io.ts:5 Receives /#order:leave";

fn with(files: &[(&str, &str)]) -> Seen {
    let server = [("server/io.ts", SERVER), ("web/stores.ts", CLIENT)];
    repo(&[&server, files].concat())
}

// ── components ───────────────────────────────────────────────────────────────

#[test]
fn the_script_and_the_markup_of_a_component_are_read() {
    let svelte = |leave: &str| {
        format!("<script lang=\"ts\">\n  import {{ socket }} from \"./stores\";\n  $socket?.on(\"order:paid\", show);\n  $socket?.on(\"stock:low\", show);\n  $socket?.emit(\"order:join\");\n</script>\n\n<p>Order</p>\n<button on:click={{() => $socket.emit(\"{leave}\")}}>x</button><i>{{#if a}}{{b}}{{/if}}</i>\n")
    };
    let vue = |leave: &str| {
        format!("<template>\n  <button @click=\"socket.emit('{leave}')\" :a=\"b\">x</button>\n</template>\n<script setup>\nimport {{ useSocket }} from \"some-package\";\nconst socket = useSocket();\nsocket.on(\"order:paid\", show);\nsocket.on(\"stock:low\", show);\nsocket.emit(\"order:join\");\n</script>\n")
    };
    let page = |leave: &str| {
        format!("<html><body>\n<button onclick=\"leave()\">x</button>\n<script src=\"/socket.io/socket.io.js\"></script>\n<script>\nconst s = io();\ns.on(\"order:paid\", show);\ns.on(\"stock:low\", show);\ns.emit(\"order:join\");\nfunction leave() {{ s.emit(\"{leave}\"); }}\n</script>\n</body></html>\n")
    };
    for (path, line, right, wrong) in [
        (
            "web/Order.svelte",
            9,
            svelte("order:leave"),
            svelte("order:exit"),
        ),
        ("web/Order.vue", 2, vue("order:leave"), vue("order:exit")),
        ("web/order.html", 9, page("order:leave"), page("order:exit")),
    ] {
        with(&[(path, &right)]).is_right();
        let expected = [
            format!("NobodyReceives: {path}:{line} Sends /#order:exit"),
            LEAVE.to_string(),
        ];
        let seen = with(&[(path, &wrong)]);
        let open = seen.not_compared();
        assert_eq!(seen.differences(), expected, "{path} {open:?}");
    }
    // A server puts text into the page, so its scripts are not read, and its names hide.
    let filled = page("order:leave").replace("show);\ns.on", "{{ show }});\ns.on");
    with(&[("web/order.html", &filled)])
        .is_not_compared("server/io.ts:5 Receives /#order:leave", "web/order.html:9");
}

/// Markup that only asks whether the connection stands sends nothing.
#[test]
fn markup_that_calls_nothing_of_a_connection_hides_nothing() {
    let app = "import { io } from \"socket.io-client\";\nexport const socket = io();\nsocket.on(\"order:paid\", show);\nsocket.on(\"stock:low\", show);\nsocket.emit(\"order:join\");\n";
    let of = |markup: &str| {
        repo(&[
            ("server/io.ts", SERVER),
            ("web/a.ts", app),
            ("web/Layout.vue", markup),
        ])
    };
    let quiet = "<template><p v-if=\"!$root.socket.connected\">lost</p></template>\n";
    assert_eq!(of(quiet).differences(), [LEAVE]);
    let sends = "<template><p @click=\"$root.socket.emit(name)\">x</p></template>\n";
    of(sends).is_not_compared(
        "server/io.ts:5 Receives /#order:leave",
        "run time could fit",
    );
}

// ── what a socket is called ──────────────────────────────────────────────────

const APP: &str = "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"order:paid\", show);\ns.on(\"stock:low\", show);\ns.emit(\"order:join\");\n";

fn beside(path: &str, text: &str) -> Seen {
    repo(&[("server/io.ts", SERVER), ("web/a.ts", APP), (path, text)])
}

#[test]
fn a_socket_out_of_a_store_or_a_class_is_known_by_its_name() {
    for text in [
        "import { get } from \"svelte/store\";\nimport { socket } from \"./stores\";\nconst line = get(socket);\nline?.emit(NAME);\n",
        "export class Order {\n  leave() { this.socket.emit(NAME); }\n}\n",
        "export const leave = (chatSocket) => chatSocket.timeout(5).volatile.emit(NAME);\n",
        "window.socket.emit(NAME);\n",
    ] {
        beside("web/b.ts", &text.replace("NAME", "\"order:leave\"")).is_right();
        let wrong = beside("web/b.ts", &text.replace("NAME", "\"order:exit\""));
        assert_eq!(wrong.differences().len(), 2, "{text}");
        beside("web/b.ts", text)
            .is_not_compared("server/io.ts:5 Receives /#order:leave", "run time could fit");
    }
}

/// `app.set("live", io)` and `req.app.get("live")` in another file.
#[test]
fn a_server_that_is_kept_under_a_key_meets_what_takes_it_out() {
    let of = |name: &str| {
        let server = "import express from \"express\";\nimport { Server } from \"socket.io\";\nconst app = express();\nconst io = new Server(1);\nio.on(\"connection\", (s) => s.on(\"order:join\", join));\napp.set(\"live\", io);\n";
        let route =
            format!("export const pay = (req, res) => req.app.get(\"live\").emit({name});\n");
        let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.emit(\"order:join\");\ns.on(\"order:paid\", show);\n";
        repo(&[
            ("server/io.ts", server),
            ("server/pay.ts", &route),
            ("web/a.ts", app),
        ])
    };
    of("\"order:paid\"").is_right();
    // What the route sends to isn't shown, so only the listener is a fault for sure.
    assert_eq!(
        of("\"order:late\"").differences(),
        ["NobodySends: web/a.ts:4 Receives /#order:paid"]
    );
}

/// Something else that calls its methods `on` and `emit` is not the other end of a message, and
/// no fault.
#[test]
fn something_else_with_the_same_methods_hides_nothing_and_is_no_fault() {
    for text in [
        "import { chromium } from \"playwright\";\nconst page = await chromium.launch();\npage.on(\"load\", go);\n",
        "export const play = (player) => player.on(\"ended\", next);\n",
        "export const tell = (bus, name) => bus.emit(name);\n",
    ] {
        let seen = beside("web/b.ts", text);
        assert_eq!(seen.differences(), [LEAVE], "{text}");
        assert_eq!(seen.not_compared(), Vec::<String>::new(), "{text}");
    }
}

/// A server that a function gets, and one that is handed to a class of the app.
#[test]
fn a_server_that_is_handed_in_is_known_by_what_it_does() {
    let server = |name: &str| {
        format!("export function start(args) {{\n  args.io.on(\"connection\", (socket) => {{ socket.on(\"order:join\", join); }});\n  args.io.emit(\"{name}\");\n}}\n")
    };
    let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"order:paid\", show);\ns.emit(\"order:join\");\n";
    let of = |name: &str| repo(&[("server/io.ts", &server(name)[..]), ("web/a.ts", app)]);
    of("order:paid").is_right();
    assert_eq!(of("order:late").differences().len(), 2);
}

/// `loop.start(io)` where `start` is code of the app: the package only gives the object.
#[test]
fn a_method_of_the_app_on_an_object_of_a_package_takes_the_server() {
    let of = |method: &str| {
        let server = format!("import {{ Server }} from \"socket.io\";\nimport {{ find }} from \"some-models\";\nconst io = new Server(1);\nio.on(\"connection\", (s) => {{ s.on(\"order:join\", join); s.on(\"order:gone\", go); }});\nio.emit(\"order:late\");\nconst loop = await find(\"loop\");\nloop.{method}(io);\n");
        let class = "export class Loop {\n  start(io) { io.emit(\"order:paid\"); }\n}\n";
        let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"order:paid\", show);\ns.emit(\"order:join\");\ns.emit(\"order:gone\");\ns.on(\"order:never\", show);\ns.on(\"order:late\", show);\n";
        repo(&[
            ("server/io.ts", &server),
            ("server/loop.ts", class),
            ("web/a.ts", app),
        ])
    };
    assert_eq!(
        of("start").differences(),
        ["NobodySends: web/a.ts:6 Receives /#order:never"]
    );
    of("listen").is_not_compared("web/a.ts:6 Receives /#order:never", "a package");
}

// ── names ────────────────────────────────────────────────────────────────────

#[test]
fn names_out_of_a_table_are_read_with_the_table() {
    for text in [
        "const all = { \"order:paid\": show, NAME: warn };\nfor (const [name, run] of Object.entries(all)) s.on(name, run);\n",
        "const all = { \"order:paid\": show, NAME: warn };\nfor (const name in all) s.on(name, all[name]);\n",
        "Object.entries({ \"order:paid\": show, NAME: warn }).forEach(([name, run]) => s.on(name, run));\n",
        "for (const [name, run] of [[\"order:paid\", show], [NAME, warn]]) s.on(name, run);\n",
    ] {
        let of = |name: &str| {
            let app = format!("import {{ io }} from \"socket.io-client\";\nconst s = io();\ns.emit(\"order:join\");\ns.emit(\"order:leave\");\n{}", text.replace("NAME", name));
            repo(&[("server/io.ts", SERVER), ("web/a.ts", &app)])
        };
        of("\"stock:low\"").is_right();
        assert_eq!(of("\"stock:high\"").differences().len(), 2, "{text}");
    }
    // Where the table comes from isn't shown.
    let app = "import { io } from \"socket.io-client\";\nimport { all } from \"some-package\";\nconst s = io();\ns.emit(\"order:join\");\ns.emit(\"order:leave\");\nfor (const [name, run] of Object.entries(all)) s.on(name, run);\n";
    repo(&[("server/io.ts", SERVER), ("web/a.ts", app)])
        .is_not_compared("server/io.ts:7 Sends /#order:paid", "run time could fit");
}

// ── files of others and of builds ────────────────────────────────────────────

/// What a build made of the code says nothing new. It hides an end only when the code that it was
/// made from is not there.
#[test]
fn a_file_that_a_build_wrote_hides_only_what_the_code_lacks() {
    let long = "a();".repeat(2000);
    let built = format!("{long}s.emit(\"order:leave\");s.emit(\"order:join\");s.on(\"order:paid\",a);s.on(\"stock:low\",a)");
    assert_eq!(beside("public/app-a1b2.js", &built).differences(), [LEAVE]);
    assert_eq!(
        beside("dist/a.js", "s.emit(\"order:leave\");\n").differences(),
        [LEAVE]
    );
    // The page is only there as it was built.
    let seen = repo(&[("server/io.ts", SERVER), ("public/app-a1b2.js", &built)]);
    assert_eq!(seen.differences(), Vec::<String>::new());
    // Somebody writes by hand in a folder of this name.
    beside("dist/order.js", "tell(\"order:leave\");\n")
        .is_not_compared("server/io.ts:5 Receives /#order:leave", "dist/order.js:1");
}

/// A translation that isn't text, and a script that no person writes.
#[test]
fn a_file_that_was_not_given_hides_only_when_somebody_may_have_written_code_in_it() {
    let files = [("server/io.ts", SERVER), ("web/a.ts", APP)];
    let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
    let of = |path: &str, why: &str| {
        let not_given = [(path.to_string(), why.to_string())];
        let source = Source {
            spec: "acme/shop",
            files: &files,
            not_given: &not_given,
        };
        let lists = read(&[source]);
        let found = compare(&lists);
        Seen { lists, found }.differences().len()
    };
    assert_eq!(of("web/de.mo", "it could not be read as text"), 1);
    assert_eq!(of("web/map.js", "it is too large to read"), 1);
    assert_eq!(of("web/map.js", "a line in it is too long"), 1);
    for path in [
        "web/de.po",
        "all.pot",
        "web/locales/de/main.json",
        "config/locales/de.yml",
    ] {
        assert_eq!(of(path, "it is too large to read"), 1, "{path}");
    }
    assert_eq!(of("web/settings.json", "it is too large to read"), 0);
    assert_eq!(of("web/locales/index.ts", "it is too large to read"), 0);
    assert_eq!(of("web/old.js", "it could not be read as text"), 0);
    assert_eq!(of("web/big.ts", "it is too large to read"), 0);
    assert_eq!(of("web/old.js", "excluded by agreement"), 0);
}

#[test]
fn a_translation_neither_sends_nor_receives() {
    let of = |path: &str| {
        let text = "msgid \"order:leave\"\n";
        repo(&[("server/io.ts", SERVER), ("web/a.ts", APP), (path, text)])
            .differences()
            .len()
    };
    assert_eq!(of("web/de.po"), 1);
    assert_eq!(of("web/locales/de.yml"), 1);
    // A setting may name it for a program.
    assert_eq!(of("deploy/worker.yml"), 0);
}

#[test]
fn a_copy_of_a_library_is_no_code_of_the_app() {
    let library = format!(
        "/*!\n * Player v3.7.1\n */\nplayer.emit(\"order:leave\");\n{}",
        "// more\n".repeat(2000)
    );
    assert_eq!(beside("public/player.js", &library).differences(), [LEAVE]);
    let own = library.replace("Player v3.7.1", "Our own player");
    beside("public/player.js", &own).is_not_compared(
        "server/io.ts:5 Receives /#order:leave",
        "public/player.js:4",
    );
}

/// The words of a page in another language run nothing.
#[test]
fn a_file_of_texts_hides_nothing() {
    let texts = "{ \"order:leave\": \"Leave the order\" }\n";
    assert_eq!(beside("web/locales/de.json", texts).differences(), [LEAVE]);
}

// ── Python ───────────────────────────────────────────────────────────────────

const LIVE: &str = "import { io } from \"socket.io-client\";\nconst s = io();\ns.emit(\"room:join\");\ns.emit(\"room:leave\");\ns.on(\"room:full\", show);\n";

fn python(server: &str) -> Seen {
    repo(&[("server/live.py", server), ("web/a.ts", LIVE)])
}

#[test]
fn the_ways_a_server_in_python_is_handed_on_are_followed() {
    let handlers = "\n@sio.on(\"room:join\")\nasync def join(sid):\n    pass\n\n\n@sio.on(\"room:leave\")\nasync def leave(sid):\n    pass\n";
    for (head, tail) in [
        // Two values in one line, and a mark on the server itself.
        ("import socketio\n\nsio = socketio.AsyncServer()\nsio.is_ready = True\n", "\n\nclass Relay:\n    def __init__(self, sio, store):\n        self.sio, self.store = sio, store\n\n    async def tell(self):\n        await self.sio.emit(NAME)\n\n\nRelay(sio, 1)\n"),
        ("import core\nimport socketio\n\ncore.sio = sio = socketio.AsyncServer()\n", "\n\nasync def tell():\n    await core.sio.emit(NAME)\n"),
        ("import socketio\n\n\ndef make():\n    server = socketio.AsyncServer()\n    return server\n\n\nsio = make()\n", "\n\nasync def tell():\n    await sio.emit(NAME)\n"),
        ("import socketio\n\n\nclass App(socketio.ASGIApp):\n    async def __call__(self, scope, receive, send):\n        await super().__call__(scope, receive, send)\n\n\nsio = socketio.AsyncServer()\napp = App(sio)\n", "\n\nasync def tell():\n    await sio.emit(NAME)\n"),
        // Names from the callers, and with a value of their own.
        ("import socketio\n\nsio = socketio.AsyncServer()\n", "\n\nasync def tell(name=NAME, data=None):\n    await sio.emit(name, data)\n\n\nasync def go():\n    await tell()\n"),
        ("import socketio\n\nsio = socketio.AsyncServer()\n", "\n\nclass Room:\n    async def tell_all(self, kind):\n        await sio.emit(kind)\n\n    async def go(self):\n        await self.tell_all(NAME)\n"),
        ("import socketio\n\nsio = socketio.AsyncServer()\n", "\n\nasync def tell(full):\n    name = NAME\n    if full:\n        name = \"room:full\"\n    await sio.emit(name)\n"),
    ] {
        let of = |name: &str| python(&format!("{head}{handlers}{}", tail.replace("NAME", name)));
        println!("{head}{tail}");
        of("\"room:full\"").is_right();
        let wrong = of("\"room:ful\"").differences();
        assert!(!wrong.is_empty());
        of("KIND").is_not_compared("server/live.py", "run time");
    }
}

#[test]
fn a_handler_for_each_name_of_a_list_in_python_is_read() {
    let server = |names: &str| {
        format!("import socketio\n\nsio = socketio.AsyncServer()\n\nfor action in {names}:\n\n    async def handler(sid, action=action):\n        await sio.emit(\"room:full\")\n\n    sio.on(f\"room:{{action}}\", handler)\n")
    };
    python(&server("(\"join\", \"leave\")")).is_right();
    assert_eq!(
        python(&server("(\"join\", \"exit\")")).differences().len(),
        2
    );
    assert_eq!(
        python(&server("ACTIONS")).differences(),
        Vec::<String>::new()
    );
}

/// The app is a client of somebody else's server on that namespace.
#[test]
fn a_namespace_whose_other_side_runs_elsewhere_is_said_to_have_none() {
    let client = "import socketio\n\nout = socketio.AsyncClient()\nout.on(\"app:request\", go, namespace=\"/apps\")\n";
    let seen = beside("server/apps.py", client);
    assert_eq!(seen.differences(), [LEAVE]);
    let open = seen.not_compared();
    assert!(
        open.iter().all(|line| line.contains("app:request")),
        "{open:?}"
    );
    assert!(
        open.iter().all(|line| line.contains("no other side")),
        "{open:?}"
    );
    // The server has a namespace that nobody uses, so one of the two is wrong.
    let server = format!("{SERVER}io.of(\"/app\").emit(\"app:request\");\n");
    let seen = repo(&[
        ("server/io.ts", &server),
        ("web/a.ts", APP),
        ("server/apps.py", client),
    ]);
    assert_eq!(seen.differences().len(), 3);
}

/// The client that a page gets from its server has the version of the server.
#[test]
fn the_version_of_the_server_counts_for_a_page_without_a_package() {
    let page = "<script src=\"/socket.io/socket.io.js\"></script>\n<script>\nconst s = io();\ns.on(\"order:paid\", show);\ns.on(\"stock:low\", show);\ns.emit(\"order:join\");\ns.emit(\"order:leave\");\ns.on(\"reconnect\", show);\n</script>\n";
    let of = |version: &str| {
        let package = format!("{{\"dependencies\":{{\"socket.io\":\"{version}\"}}}}");
        repo(&[
            ("server/io.ts", SERVER),
            ("public/a.html", page),
            ("package.json", &package),
        ])
    };
    of("^2.4.1").is_right();
    assert_eq!(
        of("^4.0.0").differences(),
        ["NobodySends: public/a.html:8 Receives /#reconnect"]
    );
    of("latest").is_not_compared("public/a.html:8 Receives /#reconnect", "version 2");
}
