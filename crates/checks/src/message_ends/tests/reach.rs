//! A name that a helper gets from its callers is known only when every caller was read.

use super::{linked, repo, repos, Seen};

const SERVER: &str = "import { Server } from \"socket.io\";\n\
     const io = new Server(http);\n\
     io.on(\"connection\", (socket) => {\n\
     \x20 socket.on(\"order:join\", join);\n\
     });\n\
     io.emit(\"stock:low\", 1);\n\
     io.emit(\"order:paid\", 1);\n";
const CLIENT: &str = "import { io } from \"socket.io-client\";\nexport const live = io();\nlive.emit(\"order:join\");\n";
const CALLER: &str =
    "import { useEvent } from \"./use-event\";\nuseEvent(\"stock:low\", (n) => warn(n));\n";
const HELPER: &str = "import { live } from \"./live\";\nexport function useEvent(name, run) {\n  live.on(name, run);\n}\n";

/// The server, the client, the helper, a caller that is read, and what else is given.
fn with(helper: &str, more: &[(&str, &str)]) -> Seen {
    let mut files = vec![
        ("server/io.ts", SERVER),
        ("web/live.ts", CLIENT),
        ("web/use-event.ts", helper),
        ("web/stock.ts", CALLER),
    ];
    files.extend_from_slice(more);
    repo(&files)
}

const FOUND: [&str; 1] = ["NobodyReceives: server/io.ts:7 Sends /#order:paid"];

#[test]
fn a_file_that_is_not_read_may_call_the_helper() {
    assert_eq!(with(HELPER, &[]).differences(), FOUND);
    let vue = "<script setup>\nimport { useEvent } from \"./use-event\";\nuseEvent(\"order:paid\", show);\n</script>\n";
    for path in [
        "web/order.mdx",
        // Folders that builds write to, and that some apps keep their own code in.
        "web/build/order.ts",
        "dist/order.js",
        "vendor/order.js",
    ] {
        with(HELPER, &[(path, vue)])
            .is_not_compared("server/io.ts:7 Sends /#order:paid", "web/use-event.ts:3");
    }
    // The code of a component is read.
    for path in ["web/Order.vue", "web/Order.svelte"] {
        with(HELPER, &[(path, vue)]).is_right();
    }
    // It names no helper, or it is a test, or a package of somebody else.
    for (path, text) in [
        ("web/Order.vue", "<template><p>paid</p></template>\n"),
        ("web/tests/order.ts", vue),
        ("node_modules/x/order.js", vue),
    ] {
        assert_eq!(with(HELPER, &[(path, text)]).differences(), FOUND, "{path}");
    }
}

#[test]
fn the_helper_may_have_another_name_there() {
    let vue = |call: &str| format!("<script setup>\n{call}(\"order:paid\", show);\n</script>\n");
    let helpers = [
        // A default export has the name that its reader gives it.
        (
            "import { live } from \"./live\";\nexport default function (name, run) {\n  live.on(name, run);\n}\n",
            None,
            "import listen from \"./use-event\";\nlisten",
        ),
        (
            "import { live } from \"./live\";\nconst useEvent = (name, run) => live.on(name, run);\nexport default useEvent;\n",
            None,
            "import listen from \"./use-event\";\nlisten",
        ),
        (
            HELPER,
            Some("export { useEvent as listen } from \"./use-event\";\n"),
            "listen",
        ),
        (
            HELPER,
            Some("import { useEvent } from \"./use-event\";\nexport const api = { listen: useEvent };\n"),
            "api.listen",
        ),
        (
            HELPER,
            Some("import { useEvent } from \"./use-event\";\nexport const listen = useEvent;\n"),
            "listen",
        ),
    ];
    for (helper, index, call) in helpers {
        let vue = vue(call);
        let mut more = vec![("web/order.mdx", vue.as_str())];
        more.extend(index.map(|text| ("web/index.ts", text)));
        with(helper, &more)
            .is_not_compared("server/io.ts:7 Sends /#order:paid", "at run time could fit");
    }
}

#[test]
fn a_function_that_a_hook_gives_back_may_be_called_there_too() {
    let helper = "import { live } from \"./live\";\nexport function useLive() {\n  const listen = (name, run) => live.on(name, run);\n  return [listen];\n}\n";
    let caller = "import { useLive } from \"./use-event\";\nconst [listen] = useLive();\nlisten(\"stock:low\", warn);\n";
    let vue = "<script setup>\nconst [on] = useLive();\non(\"order:paid\", show);\n</script>\n";
    with(helper, &[("web/more.ts", caller), ("web/order.mdx", vue)])
        .is_not_compared("server/io.ts:7 Sends /#order:paid", "at run time could fit");
}

/// The connection itself, not a helper around it.
#[test]
fn a_file_that_is_not_read_may_use_the_connection_whatever_its_name_is() {
    let vue = "<script setup>\nimport { live } from \"./live\";\nlive.on(\"order:paid\", show);\n</script>\n";
    with(HELPER, &[("web/order.mdx", vue)])
        .is_not_compared("server/io.ts:7 Sends /#order:paid", "web/order.mdx:2");
}

#[test]
fn another_repository_may_call_the_helper() {
    let package = "{ \"name\": \"@acme/live\" }";
    let own = [
        ("package.json", package),
        ("server/io.ts", SERVER),
        ("web/live.ts", CLIENT),
        ("web/use-event.ts", HELPER),
        ("web/stock.ts", CALLER),
    ];
    let other = [(
        "src/a.ts",
        "import { useEvent } from \"@acme/live\";\nuseEvent(\"order:paid\", show);\n",
    )];
    repos(&[("acme/live", &own), ("acme/admin", &other)])
        .is_not_compared("server/io.ts:7 Sends /#order:paid", "at run time could fit");
    // The same name in a repository that doesn't use the package.
    let other = [(
        "src/a.ts",
        "import { useEvent } from \"some-package\";\nuseEvent(\"order:late\", show);\n",
    )];
    assert_eq!(
        repos(&[("acme/live", &own), ("acme/admin", &other)]).differences(),
        FOUND
    );
}

#[test]
fn a_sender_and_an_event_of_the_other_libraries_have_open_callers_too() {
    let supabase = "import { createClient } from \"@supabase/supabase-js\";\nconst c = createClient(a, b).channel(\"kitchen\");\nc.on(\"broadcast\", { event: \"ready\" }, go).on(\"broadcast\", { event: \"late\" }, go);\nexport const tell = (event) => c.send({ type: \"broadcast\", event, payload: 1 });\n";
    let calls = "import { tell } from \"./a\";\ntell(\"ready\");\n";
    let files = [("app/a.ts", supabase), ("app/b.ts", calls)];
    assert_eq!(
        repo(&files).differences(),
        ["NobodySends: app/a.ts:3 Receives kitchen#late"]
    );
    let vue = "<script setup>\ntell(\"late\");\n</script>\n";
    repo(&[files[0], files[1], ("app/c.mdx", vue)])
        .is_not_compared("app/a.ts:3 Receives kitchen#late", "at run time could fit");

    let inngest = "import { Inngest } from \"inngest\";\nconst c = new Inngest({ id: \"x\" });\nc.createFunction({ id: \"a\" }, { event: \"shop/ready\" }, go);\nc.createFunction({ id: \"b\" }, { event: \"shop/late\" }, go);\nexport const tell = (event) => c.send(event);\n";
    let calls = "import { tell } from \"./a\";\ntell({ name: \"shop/ready\", data: {} });\n";
    let files = [("app/a.ts", inngest), ("app/b.ts", calls)];
    assert_eq!(
        repo(&files).differences(),
        ["NobodySends: app/a.ts:4 Receives shop/late"]
    );
    repo(&[files[0], files[1], ("app/c.mdx", vue)])
        .is_not_compared("app/a.ts:4 Receives shop/late", "at run time could fit");
}

/// The fix hides nothing that the read files show whole.
#[test]
fn a_misspelled_name_is_found_beside_files_that_reach_nothing() {
    let caller = CALLER.replace("stock:low", "stock:lwo");
    let vue = "<template><p>Order</p></template>\n";
    let files = [
        ("server/io.ts", SERVER),
        ("web/live.ts", CLIENT),
        ("web/use-event.ts", HELPER),
        ("web/stock.ts", caller.as_str()),
        ("web/Order.vue", vue),
    ];
    let mut expected = linked(
        "Spelling",
        "server/io.ts:6 Sends /#stock:low",
        "web/stock.ts:2 Receives /#stock:lwo",
    );
    expected.extend(FOUND.map(str::to_string));
    expected.sort();
    assert_eq!(repo(&files).differences(), expected);
}

/// What the unread code names is not the connection, or is out of its reach.
#[test]
fn a_word_that_only_looks_like_the_connection_hides_nothing() {
    // A classic app: the page loads the library and the app's own script.
    let server = "const io = require(\"socket.io\")(http);\nio.on(\"connection\", (socket) => {\n  socket.on(\"chat\", (m) => io.emit(\"chatt\", m));\n});\n";
    let app = "const socket = io();\nsocket.emit(\"chat\", 1);\nsocket.on(\"chat\", go);\n";
    let page =
        "<script src=\"/socket.io/socket.io.js\"></script>\n<script src=\"/app.js\"></script>\n";
    let files = [
        ("index.js", server),
        ("public/app.js", app),
        ("public/index.html", page),
    ];
    assert_eq!(repo(&files).differences().len(), 2);

    // A name that only the function around it sees.
    let ready = "import { createClient } from \"@supabase/supabase-js\";\nconst db = createClient(a, b);\nexport async function tell() {\n  const line = db.channel(\"kitchen\");\n  await line.send({ type: \"broadcast\", event: \"redy\", payload: 1 });\n}\n";
    let screen = "import { createClient } from \"@supabase/supabase-js\";\ncreateClient(a, b).channel(\"kitchen\").on(\"broadcast\", { event: \"ready\" }, go);\n";
    let vue = "<script setup>\nconst line = 1;\nawait tell();\n</script>\n";
    let files = [
        ("app/ready.ts", ready),
        ("app/screen.ts", screen),
        ("app/A.vue", vue),
    ];
    assert_eq!(repo(&files).differences().len(), 2);
}

#[test]
fn a_method_of_a_class_may_be_called_there() {
    let class = "import { io } from \"socket.io-client\";\nclass Live {\n  constructor() { this.line = io(); }\n  join() { this.line.emit(\"order:join\"); }\n  listen(name, run) { this.line.on(name, run); }\n}\nexport const live = new Live();\n";
    let caller = "import { live } from \"./live\";\nlive.listen(\"stock:low\", warn);\n";
    let files = [
        ("server/io.ts", SERVER),
        ("web/live.ts", class),
        ("web/stock.ts", caller),
    ];
    assert_eq!(repo(&files).differences(), FOUND);
    let vue = |text: &str| {
        let text =
            format!("<script setup>\nimport {{ live }} from \"./live\";\n{text}\n</script>\n");
        repo(&[files[0], files[1], files[2], ("web/a.mdx", &text)])
    };
    vue("live.listen(\"order:paid\", show);")
        .is_not_compared("server/io.ts:7 Sends /#order:paid", "at run time could fit");
    assert_eq!(vue("live.join();").differences(), FOUND);
}

/// A file with a mistake in it can't be read, and may call the helper like any other.
#[test]
fn a_file_that_cannot_be_read_may_call_the_helper() {
    let broken = "import { useEvent } from \"./use-event\";\nuseEvent(\"order:paid\", show);\nfunction ( { { ] = ;;; <<<<<<< HEAD\n}}}} ) class = 5 const (((\n";
    assert_eq!(
        with(HELPER, &[("web/order.ts", broken)]).differences(),
        Vec::<String>::new()
    );
}

/// `docker.io` and a setting are no use of the connection `io`.
#[test]
fn a_setting_with_the_word_of_the_connection_hides_nothing() {
    let server = "import { Server } from \"socket.io\";\nexport const io = new Server(1);\nio.on(\"connection\", (s) => { s.on(\"join\", go); });\nio.emit(\"order:paid\");\n";
    let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.emit(\"join\");\ns.on(\"order:late\", go);\n";
    for (path, text) in [
        ("Dockerfile", "FROM docker.io/node:22\n"),
        ("infra/main.tf", "image = \"docker.io/node\"\n"),
        (".gitignore", "io\n"),
        (
            "package.json",
            "{\"dependencies\":{\"socket.io\":\"^4.8.0\"}}\n",
        ),
    ] {
        let seen = repo(&[("server/io.ts", server), ("web/a.ts", app), (path, text)]);
        assert_eq!(seen.differences().len(), 2, "{path}");
    }
}
