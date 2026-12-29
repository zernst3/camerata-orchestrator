//! Faults that a review planted in real apps and that were passed over, each with the same code
//! written correctly.

use super::{repo, Seen};

fn socket(server: &str, app: &str) -> Seen {
    let server = format!(
        "import {{ Server }} from \"socket.io\";\nconst io = new Server(80);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"leave\", (msg) => stop(msg.id));\n  {server}\n}});\n"
    );
    let app = format!(
        "import {{ io }} from \"socket.io-client\";\nconst socket = io(\"/\");\nsocket.emit(\"leave\", {{ id: 1 }});\n{app}\n"
    );
    repo(&[("server/io.ts", &server), ("web/a.ts", &app)])
}

#[track_caller]
fn right(seen: &Seen) {
    let lines = seen.found.lines(&seen.lists);
    assert!(seen.found.differences.is_empty(), "{lines:#?}");
    assert_eq!(seen.not_compared(), Vec::<String>::new());
}

/// Right, and no line says that something was not compared.
#[track_caller]
fn right_and_read(seen: &Seen) {
    right(seen);
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(lines.len(), 1, "{lines:#?}");
}

#[track_caller]
fn wrong(seen: &Seen, part: &str) {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.found.differences.len(), 1, "{lines:#?}");
    assert!(lines.iter().any(|line| line.contains(part)), "{lines:#?}");
}

/// Neither right nor wrong: one line says that it was not compared.
#[track_caller]
fn unclear(seen: &Seen, part: &str) {
    right(seen);
    let lines = seen.found.lines(&seen.lists);
    assert!(lines.iter().any(|line| line.contains(part)), "{lines:#?}");
}

const JOIN: &str = "socket.emit(\"join\", { room: \"a\" });";
const OTHER: &str = "socket.emit(\"join\", { place: \"a\" });";

#[test]
fn a_handler_that_a_function_of_the_app_makes() {
    for handler in [
        "const onJoin = (io, socket) => (msg) => { enter(socket, msg.room.trim()); };\nsocket.on(\"join\", onJoin(io, socket));",
        "function onJoin(io, socket) { return async function (msg) { enter(socket, msg.room.trim()); }; }\nsocket.on(\"join\", onJoin(io, socket));",
        "function onJoin(socket) { const all = []; return ({ room }) => { enter(socket, room.trim()); }; }\nsocket.on(\"join\", onJoin(socket));",
        "const safe = (run) => async (...args) => { try { await run(...args); } catch (e) { log(e); } };\nsocket.on(\"join\", safe(async (msg) => { enter(msg.room.trim()); }));",
        "const safe = (run) => async (msg) => { try { await run(msg); } catch (e) { log(e); } };\nsocket.on(\"join\", safe(async (msg) => { enter(msg.room.trim()); }));",
        "function safe(run) { return function (...args) { return run.apply(this, args); }; }\nsocket.on(\"join\", safe((msg) => { enter(msg.room.trim()); }));",
    ] {
        println!("{handler}");
        right_and_read(&socket(handler, JOIN));
        wrong(&socket(handler, OTHER), "room");
    }
    // It gives the handler something else.
    for handler in [
        "const safe = (run) => (msg) => run(find(msg));\nsocket.on(\"join\", safe((msg) => { enter(msg.user.trim()); }));",
        "const safe = (run) => (msg) => run(socket, msg);\nsocket.on(\"join\", safe((socket, msg) => { enter(msg.room.trim()); }));",
        "const safe = (run) => (msg, done) => run({ ...msg, user: me }, done);\nsocket.on(\"join\", safe((msg) => { enter(msg.user.trim()); }));",
        "socket.on(\"join\", some.safe((msg) => { enter(msg.user.trim()); }));",
        "import { safe } from \"some-package\";\nsocket.on(\"join\", safe((msg) => { enter(msg.user.trim()); }));",
    ] {
        println!("{handler}");
        right(&socket(handler, JOIN));
    }
}

#[test]
fn a_message_that_a_schema_gives_back() {
    let run = |schema: &str, takes: &str, app: &str| {
        let handler =
            format!("const Join = {schema};\n  socket.on(\"join\", (raw) => {{ {takes} }});");
        println!("{handler}");
        socket(&handler, app)
    };
    let plain = "z.object({ room: z.string() })";
    for takes in [
        "const msg = Join.parse(raw); enter(msg.room.trim());",
        "const { room } = Join.parse(raw); enter(room.trim());",
        "const msg = Join.safeParse(raw); if (!msg.success) return; enter(msg.data.room.trim());",
    ] {
        right(&run(plain, takes, JOIN));
        wrong(&run(plain, takes, OTHER), "room");
    }
    let takes = "const msg = Join.parse(raw); enter(msg.room.trim());";
    // The schema makes something else of it, or fills it in.
    for schema in [
        "z.object({ room: z.string().default(\"a\") })",
        "z.object({ place: z.string() }).transform((m) => ({ room: m.place }))",
        "z.preprocess(rename, z.object({ room: z.string() }))",
        "make(\"join\")",
    ] {
        unclear(&run(schema, takes, OTHER), "fields of messages");
    }
}

#[test]
fn a_message_in_its_own_parameter() {
    let page = |takes: &str| {
        format!(
            "const ws = new WebSocket(`ws://${{location.host}}/live`);\nws.onmessage = {takes};\n"
        )
    };
    let server = |name: &str, field: &str| {
        format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.send(JSON.stringify({{ type: \"{name}\", {field}: 1 }}));\n  ws.send(JSON.stringify({{ type: \"open\" }}));\n}});\n")
    };
    let body =
        "if (msg.type === \"paid\") show(msg.order.toFixed()); if (msg.type === \"open\") start();";
    for takes in [
        format!("(msg) => {{ msg = JSON.parse(msg.data); {body} }}"),
        format!("({{ data: msg }}) => {{ msg = JSON.parse(msg); {body} }}"),
        format!("function (msg) {{ let raw = msg.data; msg = JSON.parse(raw); {body} }}"),
    ] {
        println!("{takes}");
        let page = page(&takes);
        let run = |name: &str, field: &str| {
            repo(&[
                ("web/a.ts", page.as_str()),
                ("server/ws.ts", &server(name, field)),
            ])
        };
        right_and_read(&run("paid", "order"));
        wrong(&run("paid", "orderId"), "order");
        assert!(!run("payed", "order").found.differences.is_empty());
    }
    // The server with the message as a text.
    let sends = "const ws = new WebSocket(`ws://${location.host}/live`);\nws.send(JSON.stringify({ type: \"paid\", order: 1 }));\nws.send(JSON.stringify({ type: \"open\" }));\n";
    let server = format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.on(\"message\", (msg) => {{ try {{ msg = JSON.parse(msg); }} catch {{ return; }} {body} }});\n}});\n");
    right_and_read(&repo(&[("web/a.ts", sends), ("server/ws.ts", &server)]));
    wrong(
        &repo(&[
            ("web/a.ts", &sends.replace("order:", "orderId:")),
            ("server/ws.ts", &server),
        ]),
        "order",
    );
}

#[test]
fn a_missing_answer_inside_try() {
    for body in [
        "try { enter(msg.room); done({ ok: true }); } catch (e) { done({ ok: false }); }",
        "try { await enter(msg.room); done({ ok: true }); } catch (e) { done({ ok: false }); }",
        "try { if (!msg.room) { throw new Error(\"no\"); } done({ ok: true }); } catch (e) { done({ ok: false }); }",
    ] {
        let server = format!("socket.on(\"join\", async (msg, count, done) => {{ {body} }});");
        println!("{server}");
        let right_app = "socket.emit(\"join\", { room: \"a\" }, 1, (res) => show(res));";
        right(&socket(&server, right_app));
        let wrong_app = "socket.emit(\"join\", { room: \"a\" }, (res) => show(res));";
        let seen = socket(&server, wrong_app);
        assert!(!seen.found.differences.is_empty(), "{:#?}", seen.notes());
    }
    // What is put into another object is read too.
    let kept = "socket.on(\"join\", (msg) => { const row = make(); row.room = msg.room; let user; user = msg.user; save(row, user); });";
    let app = "socket.emit(\"join\", { room: \"a\", user: 1 });";
    right_and_read(&socket(kept, app));
    wrong(&socket(kept, &app.replace("user", "person")), "user");
    let asked = "socket.on(\"join\", (msg, done) => { try { enter(msg.room); if (done) done(); } catch { log(1); } });";
    right(&socket(asked, JOIN));
}

fn celery(tasks: &str, app: &str) -> Seen {
    let tasks = format!("from celery import Celery, Task\napp = Celery(\"shop\")\n\n@app.task\ndef clean(day):\n    remove(day)\n\n{tasks}");
    let app = format!("from celery import chain\nfrom shop.tasks import clean, load, mail\n\ndef go():\n    clean.delay(1)\n    {app}\n");
    repo(&[("shop/tasks.py", &tasks), ("shop/views.py", &app)])
}

const TASKS: &str = "@app.task\ndef load(order):\n    return find(order)\n\n@app.task\ndef mail(order, text, copy=None):\n    send(order, text)\n";

#[test]
fn a_signature_that_leaves_out_a_value() {
    for start in [
        "chain(load.s(1), mail.s()).delay()",
        "chain(load.s(1), mail.s())()",
        "(load.s(1) | mail.s()).delay()",
        "load.apply_async(args=(1,), link=mail.s())",
        "mail.s(1).delay()",
        "mail.si(1).delay()",
    ] {
        println!("{start}");
        assert_eq!(celery(TASKS, start).found.differences.len(), 1);
    }
    for start in [
        "chain(load.s(1), mail.s(\"a\")).delay()",
        "(load.s(1) | mail.s(\"a\")).delay()",
        "(load.s(1) | mail.s(text=\"a\")).delay()",
        "chain(load.s(1), mail.si(1, \"a\")).delay()",
        "mail.s(1, \"a\").delay()",
        "one = mail.s(\"a\")\n    one.delay(1)",
        "one = mail.s()\n    keep(one)",
        "mail.s(\"a\").delay(1)",
    ] {
        println!("{start}");
        right(&celery(TASKS, start));
    }
}

#[test]
fn a_task_with_a_decorator_of_the_app() {
    let tasks = TASKS.replace("@app.task\ndef mail", "def once(run):\n    def inner(*args, **kwargs):\n        return run(*args, **kwargs)\n    return inner\n\n@app.task\n@once\ndef mail");
    right_and_read(&celery(&tasks, "mail.delay(1, \"a\")"));
    wrong(&celery(&tasks, "mail.delay(1)"), "text");
    let tasks = tasks.replace(
        "return run(*args, **kwargs)",
        "return run(tenant(), *args, **kwargs)",
    );
    unclear(&celery(&tasks, "mail.delay(1)"), "fields of messages");
}
