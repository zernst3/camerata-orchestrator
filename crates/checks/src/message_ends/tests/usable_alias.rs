//! Socket.IO under a name of the app's own.

use super::{repo, Seen};

const SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {\n  socket.on(\"join\", (room) => enter(room.id.trim()));\n  socket.emit(\"joined\", { id: 1 });\n});\n";

fn page(from: &str) -> String {
    format!("import {{ io }} from \"{from}\";\nconst socket = io(\"/\");\nsocket.emit(\"join\", {{ id: \"a\" }});\nsocket.on(\"joined\", (msg) => show(msg.id));\n")
}

fn app(page: &str, settings: (&str, &str)) -> Seen {
    repo(&[
        ("server/live.ts", SERVER),
        ("web/live.ts", page),
        (
            "package.json",
            "{\"dependencies\":{\"socket.io\":\"^4.0.0\",\"other-io\":\"^1.0.0\"}}",
        ),
        settings,
    ])
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

const SETTINGS: &[(&str, &str)] = &[
    ("webpack.config.js", "module.exports = {\n  resolve: {\n    alias: {\n      live: path.resolve(\"node_modules/socket.io-client/dist/socket.io.js\"),\n    },\n  },\n};\n"),
    ("vite.config.ts", "export default { resolve: { alias: { \"live\": \"socket.io-client\" } } };\n"),
    ("vite.config.ts", "export default { resolve: { alias: [{ find: \"live\", replacement: \"socket.io-client\" }] } };\n"),
    ("tsconfig.json", "{ \"compilerOptions\": { \"paths\": { \"live\": [\"./node_modules/socket.io-client\"] } } }\n"),
    ("web/package.json", "{ \"dependencies\": { \"live\": \"npm:socket.io-client@^4.0.0\" } }\n"),
];

#[test]
fn an_alias_in_the_settings() {
    for settings in SETTINGS {
        println!("{settings:?}");
        let right = app(&page("live"), *settings);
        right.is_right();
        assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
        let wrong = app(
            &page("live").replace("{ id: \"a\" }", "{ room: \"a\" }"),
            *settings,
        );
        assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
        // It is the place in the file as it is written.
        assert!(
            lines(&wrong).concat().contains("web/live.ts:3"),
            "{:#?}",
            lines(&wrong)
        );
    }
}

/// No settings say it, but no package of that name is asked for and it is used like the library.
#[test]
fn an_alias_that_only_its_use_shows() {
    let none = ("README.md", "");
    app(&page("socketio"), none).is_right();
    let wrong = app(&page("socketio").replace("\"join\"", "\"jion\""), none);
    assert!(!wrong.found.differences.is_empty(), "{:#?}", lines(&wrong));
}

/// Another package, or a file of the app, is not the library.
#[test]
fn what_is_no_alias() {
    // Only of the library is it known that nobody receives this. No name here is one that the
    // server has, and nothing is called a socket: both would show it too. So would `io` out of
    // `@/lib/live` when nothing shows where that is, by its own name and without any alias.
    let of = |from: &str, settings: (&str, &str)| -> Vec<String> {
        let page = format!("import {{ io }} from \"{from}\";\nconst bus = io(\"/\");\nbus.emit(\"basket:empty\", {{ id: \"a\" }});\n");
        let found = app(&page, settings).differences().into_iter();
        found.filter(|line| line.contains("basket:empty")).collect()
    };
    let none = ("README.md", "");
    assert_eq!(of("socketio", none).len(), 1);
    let own = "export const io = (at) => make(at);\n";
    let global = "module.exports = { externals: { \"socket.io-client\": \"io\" } };\n";
    for (from, settings) in [
        ("other-io", none),
        ("./of-ours", ("web/of-ours.ts", own)),
        ("lib/live", ("web/lib/live.ts", own)),
        ("io", ("webpack.config.js", global)),
    ] {
        assert_eq!(of(from, settings), Vec::<String>::new(), "{from}");
    }
}

/// Both packages of the library on one line, and other lines that name it beside others.
#[test]
fn packages_beside_each_other_are_no_alias() {
    for settings in [
        ("web/package.json", "{ \"dependencies\": { \"socket.io\": \"^4\", \"socket.io-client\": \"^4\" } }\n"),
        ("web/package.json", "{\"dependencies\":{\"live\":\"^1\",\"socket.io-client\":\"^4\",\"zod\":\"3\"}}"),
        ("rollup.config.js", "export default { output: { globals: { \"socket.io\": \"io\", \"socket.io-client\": \"io\" } } };\n"),
        ("vite.config.ts", "export default { optimizeDeps: { include: [\"socket.io\", \"socket.io-client\"] } };\n"),
    ] {
        println!("{settings:?}");
        let right = app(&page("socket.io-client"), settings);
        right.is_right();
        assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
        let wrong = page("socket.io-client").replace("{ id: \"a\" }", "{ room: \"a\" }");
        let wrong = app(&wrong, settings);
        assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
    }
    // The alias stands behind another package on the same line, and in a call with two values.
    for settings in [
        ("web/package.json", "{\"dependencies\":{\"zod\":\"3\",\"socket.io-client\":\"^4\",\"live\":\"npm:socket.io-client@^4\"}}"),
        ("vite.config.ts", "export default { resolve: { alias: { zod: \"z\", live: path.resolve(__dirname, \"node_modules/socket.io-client\") } } };\n"),
    ] {
        let wrong = page("live").replace("{ id: \"a\" }", "{ room: \"a\" }");
        let wrong = app(&wrong, settings);
        assert_eq!(wrong.found.differences.len(), 1, "{:#?}", lines(&wrong));
    }
}
