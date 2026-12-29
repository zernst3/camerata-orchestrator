//! A name that stands in a text that isn't read as an end: nobody can tell what that text does
//! with it. No list of languages, libraries or words decides that.

use super::{repo, Seen};

const SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => { socket.on(\"join\", join); });\nio.emit(\"version\");\nio.emit(\"order:paid\");\n";
const APP: &str = "import { io } from \"socket.io-client\";\nconst s = io();\ns.emit(\"join\");\ns.on(\"version\", check);\n";
const FOUND: [&str; 1] = ["NobodyReceives: server/io.ts:5 Sends /#order:paid"];

fn with(path: &str, text: &str) -> Seen {
    repo(&[("server/io.ts", SERVER), ("web/a.ts", APP), (path, text)])
}

#[test]
fn a_name_in_any_text_that_is_not_read_as_an_end_means_that_nobody_can_tell() {
    assert_eq!(with("web/b.ts", "").differences(), FOUND);
    for (path, text) in [
        // Any language, whatever it calls its library.
        (
            "kiosk/Live.cs",
            "client.On(\"order:paid\", r => Show(r));\n",
        ),
        (
            "shop/pay.php",
            "$emitter->emit('order:paid', ['id' => $id]);\n",
        ),
        ("jobs/a.py", "Emitter(redis).Emit(\"order:paid\", 1)\n"),
        ("shop/pay.rb", "emitter.emit(:x) if kind == 'order:paid'\n"),
        ("lib/a.ex", "push(socket, \"order:paid\", %{})\n"),
        // The same name as that language writes the names of its functions.
        (
            "api/ns.py",
            "class Orders(Namespace):\n    def on_order_paid(self, sid):\n        pass\n",
        ),
        ("app/Live.kt", "fun onOrderPaid(id: String) {}\n"),
        // The name is put together there.
        ("jobs/b.py", "bus.send(f\"order:{kind}\")\n"),
        ("shop/b.php", "$bus->send('order:' . $kind);\n"),
        // Data, settings and what somebody runs by hand.
        (".github/workflows/a.yml", "run: node tell.js order:paid\n"),
        (
            "package.json",
            "{\"scripts\":{\"tell\":\"tell '{\\\"name\\\":\\\"order:paid\\\"}'\"}}\n",
        ),
        // Read code that does something else with it.
        (
            "web/b.ts",
            "import { useEvent } from \"some-package\";\nuseEvent(\"order:paid\", show);\n",
        ),
        (
            "web/c.ts",
            "export const component = { sockets: { \"order:paid\"(o) { show(o); } } };\n",
        ),
        (
            "web/d.ts",
            "db.run(sql`select tell('order:paid', ${id})`);\n",
        ),
    ] {
        let seen = with(path, text);
        seen.is_not_compared("server/io.ts:5 Sends /#order:paid", path);
    }
    // A socket that another script of the page made is read by its name.
    with("web/e.js", "socket.on(\"order:paid\", show);\n").is_right();
}

#[test]
fn a_text_that_does_not_name_it_or_can_do_nothing_hides_nothing() {
    for (path, text) in [
        // The library is there, and the name isn't.
        ("jobs/a.py", "import socketio\nsio = socketio.Server()\nsio.emit(\"order:late\")\n"),
        // Longer names, and a part of it.
        ("jobs/b.py", "f(\"order:paid:v2\", \"preorder:paid\", \"order\", \"paid\")\n"),
        // A type sends and receives nothing.
        ("web/types.ts", "export interface Events { \"order:paid\": (id: string) => void }\nexport type Name = \"order:paid\";\n"),
        ("web/types.d.ts", "interface Events { \"order:paid\": () => void }\n"),
        // It is no comment, and ends before the name.
        ("web/h.ts", "const a = `https://x.test/${b}/*`; order: paid();\n"),
        // The console sends nothing.
        ("web/i.ts", "console.log(\"order:paid\", `order:paid`);\n"),
        // No part of the app.
        ("web/a.test.ts", "expect(\"order:paid\");\n"),
        ("node_modules/x/a.js", "on(\"order:paid\");\n"),
    ] {
        // What Python sends is an end of its own.
        let mut found = with(path, text).differences();
        found.retain(|line| !line.contains("order:late"));
        assert_eq!(found, FOUND, "{path}");
    }
}

/// `paid` is a word of its own. In prose and in a sentence it says nothing.
#[test]
fn a_plain_word_counts_where_it_stands_as_a_name() {
    let server = SERVER.replace("order:paid", "paid");
    let with = |path: &str, text: &str| {
        repo(&[("server/io.ts", &server), ("web/a.ts", APP), (path, text)])
    };
    for (path, text) in [
        ("a.py", "@sio.event\ndef paid(sid):\n    pass\n"),
        ("a.py", "def on_paid(self, sid):\n    pass\n"),
        ("a.yml", "event: paid\n"),
        ("b.ts", "tell(\"paid\");\n"),
        ("b.ts", "db.run(\"select tell('paid')\");\n"),
        ("b.ts", "listen({ paid: show, late() {} });\n"),
        ("b.ts", "listen({ paid() { show(); } });\n"),
        ("b.ts", "table.paid = show;\n"),
    ] {
        with(path, text).is_not_compared("server/io.ts:5 Sends /#paid", path);
    }
    for (path, text) in [
        ("a.md", "Orders that are paid go to the kitchen.\n"),
        ("b.ts", "import \"./paid\";\nlog(\"The order is paid.\");\n// It is paid now.\nif (order.paid) go({ paid: true });\n"),
        ("a.py", "if order.paid: go()\n"),
    ] {
        assert_eq!(
            with(path, text).differences(),
            ["NobodyReceives: server/io.ts:5 Sends /#paid"],
            "{text}"
        );
    }
}

/// The names that ends are read from stand in the code too: constants, tables, helpers.
#[test]
fn the_text_that_an_end_is_read_from_is_no_other_text() {
    let names = "export const EVENTS = { paid: \"order:paid\", late: \"order:late\" } as const;\nexport enum Kind { Gone = \"order:gone\" }\n";
    let server = "import { Server } from \"socket.io\";\nimport { EVENTS, Kind } from \"./names\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => { socket.on(\"join\", join); });\nconst tell = (name, data) => io.emit(name, data);\nio.emit(\"version\");\ntell(EVENTS.paid, 1);\nio.emit(EVENTS.late);\nio.emit(Kind.Gone);\n[\"order:a\", \"order:b\"].forEach((name) => io.emit(name));\n";
    let seen = repo(&[
        ("server/names.ts", names),
        ("server/io.ts", server),
        ("web/a.ts", APP),
    ]);
    assert_eq!(
        seen.differences(),
        [
            "NobodyReceives: server/io.ts:10 Sends /#order:a",
            "NobodyReceives: server/io.ts:10 Sends /#order:b",
            "NobodyReceives: server/io.ts:7 Sends /#order:paid",
            "NobodyReceives: server/io.ts:8 Sends /#order:late",
            "NobodyReceives: server/io.ts:9 Sends /#order:gone",
        ]
    );
}

/// The other one of two spellings is told, also when nobody can tell what became of it.
#[test]
fn a_misspelled_name_is_still_found_when_the_right_one_stands_elsewhere() {
    let app = format!("{APP}s.on(\"order:payed\", show);\n");
    let seen = repo(&[
        ("server/io.ts", SERVER),
        ("web/a.ts", &app),
        ("docs/events.md", "`order:paid` tells the app.\n"),
    ]);
    // Since the third review a document alone leaves nothing open, so the sender is a difference
    // too.
    assert_eq!(
        seen.differences(),
        super::linked(
            "Spelling",
            "server/io.ts:5 Sends /#order:paid",
            "web/a.ts:5 Receives /#order:payed"
        )
    );
    assert!(seen.found.differences[0].is_held());
}

/// A worker may take every job of a queue, so a text that names the queue is enough.
#[test]
fn a_text_that_names_the_queue_or_the_channel_may_take_every_message() {
    let jobs = "import { Queue, Worker } from \"bullmq\";\nnew Queue(\"mail\").add(\"welcome\", {});\nnew Queue(\"stock\").add(\"count\", {});\nnew Worker(\"stock\", async (job) => { await count(job.data); });\n";
    assert_eq!(
        repo(&[("a.ts", jobs)]).differences(),
        ["NobodyReceives: a.ts:2 Sends mail#welcome"]
    );
    for (path, text) in [
        ("w.py", "Worker(\"mail\", process)\n"),
        (
            "services/build/w.ts",
            "start(\"mail\", async (job) => { await go(job.data); });\n",
        ),
        (
            "w.ts",
            "start(\"mail\", async (job) => { await go(job.data); });\n",
        ),
    ] {
        repo(&[("a.ts", jobs), (path, text)]).is_not_compared("a.ts:2 Sends mail#welcome", path);
    }
    let live = "import { createClient } from \"@supabase/supabase-js\";\nconst db = createClient(a, b);\ndb.channel(\"kitchen\").send({ type: \"broadcast\", event: \"Ready\", payload: 1 });\ndb.channel(\"hall\").on(\"broadcast\", { event: \"x\" }, go);\ndb.channel(\"hall\").send({ type: \"broadcast\", event: \"x\", payload: 1 });\n";
    assert_eq!(repo(&[("a.ts", live)]).differences().len(), 1);
    for text in [
        "<script>\nsupabase.channel('kitchen').on('broadcast', { event: '*' }, show)\n</script>\n",
        // The library takes no notice of capitals.
        "<script>\nline.on('broadcast', { event: 'READY' }, show)\n</script>\n",
    ] {
        repo(&[("a.ts", live), ("b.vue", text)]).is_not_compared("a.ts:3 Sends", "b.vue");
    }
}

/// Two loose ends on one queue with nearly the same name say more than a text that may be anything.
#[test]
fn two_spellings_on_one_queue_stay_for_a_person_whatever_else_names_the_queue() {
    let app = |queue: &str, sent: &str| {
        format!("import {{ Queue, Worker }} from \"bullmq\";\nconst env = process.env.APP_ENV;\nnew Queue({queue}).add(\"{sent}\", {{}});\nnew Worker({queue}, async (job) => {{\n  if (job.name === \"sendmail\") await go(job.data);\n}});\n")
    };
    for (queue, text) in [
        ("`mail-${env}`", "name: mail-worker\n"),
        ("\"mail\"", "queue: \"mail\"\n"),
    ] {
        let with = |sent: &str| repo(&[("a.ts", &app(queue, sent)[..]), ("deploy/a.yml", text)]);
        let seen = with("send_mail");
        assert_eq!(seen.differences().len(), 2, "{queue}");
        assert!(
            seen.found.differences.iter().all(|d| d.is_held()),
            "{queue}"
        );
        with("sendmail").is_right();
        // Two names are two pieces of work, and the text may stand for the other end of each.
        with("count_stock").is_not_compared("a.ts:3 Sends", "deploy/a.yml");
    }
    // A text that holds the name itself may well be its other end.
    let seen = repo(&[
        ("a.ts", &app("\"mail\"", "send_mail")),
        ("w.py", "Worker(\"mail\", {\"send_mail\": go})\n"),
    ]);
    let told = "NobodySends: a.ts:5 Receives mail#sendmail / Spelling: a.ts:3 Sends mail#send_mail";
    assert_eq!(seen.differences(), [told]);
    assert!(seen.found.differences[0].is_held());
    let open = seen.not_compared();
    assert!(open[0].starts_with("a.ts:3 Sends") && open[0].contains("w.py"));
}

/// Tools that no reader reads are named, so that nobody takes silence for "all is right".
#[test]
fn a_tool_that_is_not_read_is_named() {
    for (path, text, tool) in [
        ("a.ts", "import Pusher from \"pusher\";\nnew Pusher({}).trigger(\"orders\", \"paid\", {});\n", "Pusher"),
        ("a.ts", "import Pusher from \"pusher-js\";\nnew Pusher(key).subscribe(\"orders\").bind(\"paid\", show);\n", "Pusher"),
        ("a.ts", "import { WebSocketServer } from \"ws\";\nnew WebSocketServer({ port: 1 });\n", "Web sockets"),
        ("a.ts", "const ws = new WebSocket(\"wss://x\");\n", "Web sockets"),
        ("a.js", "const Bull = require(\"bull\");\nnew Bull(\"mail\").add(\"welcome\", {});\n", "Bull"),
        ("a.ts", "new EventSource(\"/api/a\").addEventListener(\"progress\", show);\n", "Server-sent events"),
    ] {
        let seen = repo(&[(path, text)]);
        let named = seen.lists.gaps.iter().any(|gap| {
            gap.road.is_some_and(|road| road.starts_with(tool)) && gap.why.contains("not read")
        });
        assert!(named, "{tool}: {:?}", seen.lists.gaps);
        // It hides nothing of the others.
        assert_eq!(with(path, text).differences(), FOUND, "{tool}");
    }
}

/// The text stands once, in a constant that an end is read from, and the constant goes elsewhere
/// too.
#[test]
fn a_constant_that_also_goes_elsewhere_means_that_nobody_can_tell() {
    let names = "export const EVENTS = { version: \"version\", paid: \"order:paid\" } as const;\nexport const PAID = EVENTS.paid;\n";
    let server = SERVER.replace("\"order:paid\"", "EVENTS.paid").replace(
        "const io =",
        "import { EVENTS } from \"../names\";\nconst io =",
    );
    let app = format!("import {{ EVENTS }} from \"../names\";\n{APP}")
        .replace("\"version\"", "EVENTS.version");
    let with = |path: &str, text: &str| {
        repo(&[
            ("names.ts", names),
            ("server/io.ts", &server),
            ("web/a.ts", &app),
            (path, text),
        ])
    };
    for (path, text) in [
        ("web/B.vue", "<script setup>\nimport { EVENTS } from \"../names\";\nuseEvent(EVENTS.paid, show);\n</script>\n"),
        ("web/B.vue", "<script setup>\nimport { PAID } from \"../names\";\nuseEvent(PAID, show);\n</script>\n"),
        ("web/B.vue", "<script setup>\nimport { EVENTS } from \"../names\";\nfor (const e in EVENTS) useEvent(EVENTS[e], show);\n</script>\n"),
        ("web/b.ts", "import { useEvent } from \"some-package\";\nimport { EVENTS } from \"../names\";\nuseEvent(EVENTS.paid, show);\n"),
        ("web/b.ts", "import { wire } from \"some-package\";\nimport { PAID } from \"../names\";\nwire({ events: [PAID] });\n"),
        ("web/b.ts", "import { wire } from \"some-package\";\nimport { EVENTS } from \"../names\";\nwire(EVENTS);\n"),
        ("web/b.ts", "import { wire } from \"some-package\";\nimport { PAID } from \"../names\";\nwire({ [PAID]: show });\n"),
        ("web/b.ts", "import { EVENTS } from \"../names\";\nexport const table = { [EVENTS.paid]: show };\n"),
    ] {
        let seen = with(path, text);
        println!("{path} {text}");
        seen.is_not_compared("server/io.ts:6 Sends /#order:paid", path);
    }
    for (path, text) in [
        ("web/B.vue", "<script setup>\nimport { EVENTS } from \"../names\";\nuseEvent(EVENTS.version, show);\n</script>\n"),
        ("web/b.ts", "import { EVENTS } from \"../names\";\nconsole.log(EVENTS.paid, \"order:paid\");\n"),
        ("web/b.ts", "import { EVENTS } from \"../names\";\nexport type Name = (typeof EVENTS)[\"paid\"];\n"),
    ] {
        println!("{path} {text}");
        assert_eq!(
            with(path, text).differences(),
            ["NobodyReceives: server/io.ts:6 Sends /#order:paid"]
        );
    }
}

/// Decision after the third review: prose shows nothing that runs, so it opens no difference. A
/// person decides it, with the line in front of them.
#[test]
fn a_name_that_only_prose_holds_is_a_difference_for_a_person() {
    assert!(!with("web/b.ts", "").found.differences[0].is_held());
    for (path, text) in [
        ("docs/run.md", "Then run `tell order:paid`.\n"),
        ("CHANGELOG", "New event order:paid.\n"),
        ("web/f.ts", "// The kiosk listens to order:paid.\nexport {};\n"),
        ("web/g.ts", "const a = \"https://x.test/*\";\n/**\n * The kiosk listens to order:paid.\n */\nexport const b = 1 / 2;\n"),
        // A line of its own that is a comment in the other language too.
        ("api/a.py", "# order:paid goes to the kiosk\nx = 1\n"),
        ("deploy/a.yml", "a: 1\n  # order:paid goes to the kiosk\n"),
        ("web/a.vue", "<!-- order:paid comes from the server -->\n<script>\n// order:paid\n</script>\n"),
        ("db/a.sql", "-- order:paid\nselect 1;\n"),
    ] {
        let seen = with(path, text);
        assert_eq!(seen.differences(), FOUND, "{path}");
        let difference = &seen.found.differences[0];
        assert!(difference.is_held(), "{path}");
    }
    // What runs still counts more than what is told beside it.
    for (path, text) in [
        (
            "web/b.ts",
            "// order:paid\nuseEvent(\"order:paid\", show);\n",
        ),
        ("api/a.py", "# order:paid\ntell(\"order:paid\")\n"),
    ] {
        with(path, text).is_not_compared("server/io.ts:5 Sends /#order:paid", path);
    }
}

/// A queue is often named like the project.
#[test]
fn only_the_scripts_of_a_package_file_count() {
    let jobs = "import { Queue, Worker } from \"bullmq\";\nnew Queue(\"news\").add(\"send\", {});\nnew Queue(\"stock\").add(\"count\", {});\nnew Worker(\"stock\", async (job) => { await count(job.data); });\n";
    let of = |package: &str| repo(&[("a.ts", jobs), ("package.json", package)]);
    let found = ["NobodyReceives: a.ts:2 Sends news#send"];
    for package in [
        "{\"name\":\"news\",\"scripts\":{\"dev\":\"tsx {a}.ts\"},\"keywords\":[\"news\"]}",
        "{\n  \"scripts\": { \"a\": \"b \\\"}\\\" c\" },\n  \"news\": { \"scripts\": \"news\" }\n}",
        "{\"config\":{\"scripts\":{\"a\":\"tell 'news'\"}}}",
    ] {
        assert_eq!(of(package).differences(), found, "{package}");
    }
    of("{\n  \"name\": \"x\",\n  \"scripts\": {\n    \"work\": \"start-worker 'news'\"\n  }\n}\n")
        .is_not_compared("a.ts:2 Sends news#send", "package.json:4");
}

/// A table or the label of a log with the name of a channel or an event is no other end.
#[test]
fn a_table_and_the_label_of_a_log_are_no_other_end() {
    let live = "import { createClient } from \"@supabase/supabase-js\";\nexport const db = createClient(a, b);\ndb.channel(\"spots\").send({ type: \"broadcast\", event: \"update\", payload: 1 });\ndb.channel(\"hall\").on(\"broadcast\", { event: \"x\" }, go);\ndb.channel(\"hall\").send({ type: \"broadcast\", event: \"x\", payload: 1 });\n";
    let found = ["NobodyReceives: a.ts:3 Sends spots#update"];
    let logger =
        "import pino from \"pino\";\nexport const createLogger = (name) => pino({ name });\n";
    let of = |path: &str, text: &str| repo(&[("a.ts", live), ("log.ts", logger), (path, text)]);
    for (path, text) in [
        ("b.ts", "import { db } from \"./a\";\nawait db.from(\"spots\").update({ free: 1 }).eq(\"id\", 1);\n"),
        ("b.ts", "export const load = (db) => db.from(\"spots\").select(\"*\");\n"),
        ("b.ts", "import { pgTable, text } from \"drizzle-orm/pg-core\";\nexport const spots = pgTable(\"spots\", { id: text(\"id\") });\n"),
        ("b.ts", "sql`select * from \"spots\" where id = 1`;\n"),
        ("a.sql", "create table if not exists \"spots\" (id int);\ncreate table public.\"spots\" (id int);\nupdate \"spots\" set free = true;\n"),
        ("b.prisma", "model Spot {\n  id Int\n  @@map(\"spots\")\n}\n"),
        ("b.ts", "import { createLogger } from \"./log\";\nconst log = createLogger(\"spots\");\nlog.info(\"started\");\nlog.error(\"no\");\n"),
        ("b.ts", "import pino from \"pino\";\nconst log = pino({ name: \"spots\" });\nlog.info(\"spots\");\n"),
        ("b.ts", "import { Logger } from \"@nestjs/common\";\nexport class A { private readonly log = new Logger(\"spots\"); go() { this.log.log(\"x\"); } }\n"),
        ("b.ts", "const make = (name: string) => (text: string) => console.log(name, text);\nexport const log = make(\"spots\");\n"),
    ] {
        println!("{path} {text}");
        assert_eq!(of(path, text).differences(), found);
    }
    for (path, text) in [
        ("b.ts", "import { wire } from \"./w\";\nwire.from(\"spots\").listen(show);\n"),
        ("b.ts", "import { open } from \"some-package\";\nconst line = open(\"spots\");\nline.info(\"x\");\nline.on(\"update\", show);\n"),
        ("a.sql", "select realtime.send('{}'::jsonb, 'update', 'spots', false);\n"),
        ("b.ts", "sql`select realtime.send('{}'::jsonb, 'update', 'spots', false) from \"spots\"`;\n"),
        ("b.ts", "import { wire } from \"./w\";\nconst make = (name: string) => { console.log(name); return wire(name); };\nexport const line = make(\"spots\");\n"),
    ] {
        println!("{path} {text}");
        of(path, text).is_not_compared("a.ts:3 Sends spots#update", path);
    }
}
