//! Correct code that a review saw reported, each beside a pair that works, and the fault it hides.

use super::{repo, Seen};

fn socket(server: &str, app: &str) -> Seen {
    let server = format!(
        "import {{ Server }} from \"socket.io\";\nconst io = new Server(80);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"leave\", (msg) => stop(msg.id));\n{server}\n}});\n"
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
}

#[track_caller]
fn wrong(seen: &Seen, part: &str) {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.found.differences.len(), 1, "{lines:?}");
    assert!(lines.iter().any(|line| line.contains(part)), "{lines:?}");
}

const JOIN: &str = "socket.emit(\"join\", { room: \"a\" });";

#[test]
fn a_handler_with_values_of_its_own_before_the_message() {
    for handler in [
        "function onJoin(socket, msg) { enter(msg.room.trim()); }\nsocket.on(\"join\", onJoin.bind(null, socket));",
        "const onJoin = (socket, msg) => { enter(msg.room.trim()); };\nsocket.on(\"join\", onJoin.bind(undefined, socket));",
        "function onJoin(io, socket, { room }) { enter(room.trim()); }\nsocket.on(\"join\", onJoin.bind(this, io, socket));",
        "function onJoin(msg) { enter(msg.room.trim()); }\nsocket.on(\"join\", onJoin.bind(socket));",
    ] {
        println!("{handler}");
        right(&socket(handler, JOIN));
        wrong(&socket(handler, &JOIN.replace("room:", "place:")), "room");
    }
    right(&socket("function onJoin(socket, msg) { enter(msg.room.trim()); }\nsocket.on(\"join\", onJoin.bind(null, ...all));", JOIN));
}

#[test]
fn a_type_that_is_asked_for_by_its_start() {
    let sends = "const ws = new WebSocket(`ws://${location.host}/live`);\nws.send(JSON.stringify({ type: \"order.paid\", id: 1 }));\nws.send(JSON.stringify({ type: \"order.sent\", id: 1 }));\nws.send(JSON.stringify({ type: \"ping\" }));\nws.send(JSON.stringify({ type: \"open\" }));\nws.send(JSON.stringify({ type: \"stop\" }));\n";
    let run = |test: &str| {
        println!("{test}");
        let server = format!("import {{ WebSocketServer }} from \"ws\";\nconst wss = new WebSocketServer({{ port: 1 }});\nwss.on(\"connection\", (ws) => {{\n  ws.on(\"message\", (raw) => {{\n    const msg = JSON.parse(raw);\n    if (msg.type === \"ping\") answer();\n    if (msg.type === \"open\") answer();\n    if (msg.type === \"stop\") answer();\n    {test}\n  }});\n}});\n");
        repo(&[("web/a.ts", sends), ("server/ws.ts", &server)])
    };
    for test in [
        "if (msg.type.startsWith(\"order.\")) store(msg);",
        "else if (msg.type?.startsWith(\"order.\")) store(msg);",
        "if (/^order\\./.test(msg.type)) store(msg);",
        "if (msg.type.includes(\"order\")) store(msg);",
        "if (msg.type.indexOf(\"order.\") === 0) store(msg);",
        "if (msg.type.split(\".\")[0] === \"order\") store(msg);",
        "if (msg.type.match(/^order/)) store(msg);",
        "const [kind] = msg.type.split(\".\"); if (kind === \"order\") store(msg);",
        "if (isOrder(msg.type)) store(msg);",
        "if (ORDERS.includes(msg.type)) store(msg);",
    ] {
        right(&run(&test.replace("store(msg)", "count()")));
        right(&run(test));
    }
    // Two of them that are read whole are compared.
    let taken = "if (msg.type.startsWith(\"order.\")) show(msg.name.trim());";
    right(&run(taken));
    // A start that fits none of them hides none.
    let seen = run("if (msg.type.startsWith(\"user.\")) store(msg);");
    assert_eq!(seen.differences().len(), 3, "{:?}", seen.notes());
}

#[test]
fn a_type_that_is_asked_for_by_its_start_in_python() {
    let sends = "const ws = new WebSocket(`ws://${location.host}/live`);\nws.send(JSON.stringify({ type: \"order.paid\", id: 1 }));\nws.send(JSON.stringify({ type: \"order.sent\", id: 1 }));\nws.send(JSON.stringify({ type: \"ping\" }));\nws.send(JSON.stringify({ type: \"open\" }));\nws.send(JSON.stringify({ type: \"stop\" }));\n";
    let run = |test: &str| {
        println!("{test}");
        let server = format!("from fastapi import FastAPI, WebSocket\n\napp = FastAPI()\n\n\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    while True:\n        msg = await ws.receive_json()\n        if msg[\"type\"] == \"ping\":\n            answer()\n        elif msg[\"type\"] in (\"open\", \"stop\"):\n            answer()\n        {test}\n            store(msg)\n");
        repo(&[("web/a.ts", sends), ("server/live.py", &server)])
    };
    for test in [
        "elif msg[\"type\"].startswith(\"order.\"):",
        "if msg[\"type\"].startswith((\"order.\", \"user.\")):",
        "if msg[\"type\"].split(\".\")[0] == \"order\":",
        "if \"order\" in msg[\"type\"]:",
        "if re.match(\"^order\", msg[\"type\"]):",
        "if is_order(msg[\"type\"]):",
        "if msg[\"type\"] in ORDERS:",
    ] {
        right(&run(test));
        // What it does there doesn't matter.
        right(&run(&format!(
            "{test}\n            count()\n        if busy:"
        )));
    }
    let seen = run("elif msg[\"type\"].startswith(\"user.\"):");
    assert_eq!(seen.differences().len(), 3, "{:?}", seen.ends(""));
}

#[test]
fn code_on_the_way_that_changes_what_is_sent() {
    let reads = "  socket.on(\"join\", (msg) => enter(msg.room.trim(), msg.user.id));";
    for way in [
        "  socket.use(([name, msg], next) => { msg.user = find(socket); next(); });",
        "  socket.use((packet, next) => { packet[1].user = find(socket); next(); });",
        "  socket.use(addUser);",
    ] {
        println!("{way}");
        right(&socket(&format!("{way}\n{reads}"), JOIN));
    }
    for way in [
        "const send = socket.emit;\nsocket.emit = function (name, msg) { return send.call(socket, name, { ...msg, user: me }); };",
        "const send = socket.emit.bind(socket);\nsocket.emit = (name, msg) => send(name, { ...msg, user: me });",
    ] {
        println!("{way}");
        right(&socket(reads, &format!("{way}\n{JOIN}")));
    }
    wrong(&socket(reads, JOIN), "user");
    // One that only lets a message through or not adds nothing.
    let only = "  socket.use((packet, next) => { if (isBusy) return; next(); });";
    wrong(&socket(&format!("{only}\n{reads}"), JOIN), "user");
}

#[test]
fn an_object_of_the_app_around_the_connection() {
    let around = "import { io } from \"socket.io-client\";\nclass Live {\n  constructor() { this.socket = io(\"/\"); }\n  emit(name, msg) { this.socket.emit(name, { ...msg, user: me }); }\n}\nexport const live = new Live();\n";
    let app = "import { live } from \"./live\";\nlive.emit(\"join\", { room: \"a\" });\nlive.emit(\"leave\", { id: 1 });\n";
    let server = |reads: &str| {
        format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(80);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"leave\", (msg) => stop(msg.id));\n  socket.on(\"join\", (msg) => {reads});\n}});\n")
    };
    let run = |around: &str, reads: &str| {
        repo(&[
            ("server/io.ts", &server(reads)),
            ("web/live.ts", around),
            ("web/a.ts", app),
        ])
    };
    right(&run(around, "enter(msg.room.trim(), msg.user.id)"));
    let assigned = around.replace(
        "this.socket.emit(name, { ...msg, user: me });",
        "const all = Object.assign({}, msg, { user: me }); this.socket.emit(name, all);",
    );
    right(&run(&assigned, "enter(msg.room.trim(), msg.user.id)"));
    let set = around.replace(
        "this.socket.emit(name, { ...msg, user: me });",
        "msg.user = me; this.socket.emit(name, msg);",
    );
    right(&run(&set, "enter(msg.room.trim(), msg.user.id)"));
    let made = around.replace("{ ...msg, user: me }", "this.wrap(msg)");
    right(&run(&made, "enter(msg.room.trim(), msg.user.id)"));
    let plain = around.replace("{ ...msg, user: me }", "msg");
    wrong(&run(&plain, "enter(msg.room.trim(), msg.user.id)"), "user");
}

fn celery(tasks: &str, app: &str) -> Seen {
    let tasks = format!("from celery import Celery, Task\napp = Celery(\"shop\")\n\n@app.task\ndef clean(day):\n    remove(day)\n\n{tasks}");
    let app =
        format!("from shop.tasks import clean, mail\n\ndef go():\n    clean.delay(1)\n    {app}\n");
    repo(&[("shop/tasks.py", &tasks), ("shop/views.py", &app)])
}

#[test]
fn a_task_whose_class_changes_the_values() {
    let class = "class Own(Task):\n    def delay(self, *args, **kwargs):\n        return super().delay(tenant(), *args, **kwargs)\n\n";
    let task = "@app.task(base=Own)\ndef mail(tenant, order):\n    send(tenant, order)\n";
    right(&celery(&format!("{class}{task}"), "mail.delay(1)"));
    for name in ["apply_async", "__call__", "apply"] {
        right(&celery(
            &format!("{}{task}", class.replace("delay", name)),
            "mail.delay(1)",
        ));
    }
    // One that only says what happens after a failure changes nothing.
    let class =
        "class Own(Task):\n    def on_failure(self, *args, **kwargs):\n        log(args)\n\n";
    wrong(&celery(&format!("{class}{task}"), "mail.delay(1)"), "mail");
    // One that hands on what it gets changes nothing either.
    let class = "class Own(Task):\n    def __call__(self, *args, **kwargs):\n        with app.context():\n            return self.run(*args, **kwargs)\n\n    def apply_async(self, args=None, kwargs=None, **options):\n        log.info(args)\n        return super().apply_async(args, kwargs, **options)\n\n";
    wrong(&celery(&format!("{class}{task}"), "mail.delay(1)"), "mail");
    // Nor one that puts something else in the place of a value.
    let class = "class Own(Task):\n    def __call__(self, *args, **kwargs):\n        if \"order_id\" in kwargs:\n            kwargs[\"order_id\"] = find(kwargs.get(\"order_id\"))\n        else:\n            args = list(args)\n            args[0] = find(args[0])\n        return super().__call__(*args, **kwargs)\n\n    def delay_on_commit(self, *args, **kwargs):\n        later(partial(self.delay, *args, **kwargs))\n\n";
    wrong(&celery(&format!("{class}{task}"), "mail.delay(1)"), "mail");
    let class = "class Own(Task):\n    def __call__(self, *args, **kwargs):\n        args = [tenant()] + list(args)\n        return super().__call__(*args, **kwargs)\n\n";
    right(&celery(&format!("{class}{task}"), "mail.delay(1)"));
    let class = class.replace("[tenant()] + list(args)", "(tenant(), 1)");
    right(&celery(&format!("{class}{task}"), "mail.delay(1)"));
    // A class nobody can read.
    let class = "from some_package import Own\n\n";
    right(&celery(&format!("{class}{task}"), "mail.delay(1)"));
    let same = "Base = app.Task\n\nclass Own(Base):\n    def __call__(self, *args, **kwargs):\n        return Base.__call__(self, *args, **kwargs)\n\napp.Task = Own\n\n@app.task\ndef mail(tenant, order):\n    send(tenant, order)\n";
    wrong(&celery(same, "mail.delay(1)"), "mail");
    wrong(
        &celery(
            &same.replace("@app.task", "@app.task(base=Own)"),
            "mail.delay(1)",
        ),
        "mail",
    );
    let whole = "class Own(Task):\n    def __call__(self, *args, **kwargs):\n        return super().__call__(tenant(), *args, **kwargs)\n\napp.Task = Own\n\n@app.task\ndef mail(tenant, order):\n    send(tenant, order)\n";
    right(&celery(whole, "mail.delay(1)"));
}

#[test]
fn a_task_that_is_defined_twice() {
    let tasks = "try:\n    import fast\n\n    @app.task\n    def mail(order, fast):\n        fast.send(order, fast)\nexcept ImportError:\n    @app.task\n    def mail(order, slow=False):\n        send(order, slow)\n";
    right(&celery(tasks, "mail.delay(1)"));
    let tasks = tasks.replace("slow=False", "slow");
    assert!(!celery(&tasks, "mail.delay(1)").differences().is_empty());
    let tasks = "if FAST:\n    @app.task\n    def mail(order, fast):\n        fast.send(order, fast)\nelse:\n    @app.task\n    def mail(order):\n        send(order)\n";
    right(&celery(tasks, "mail.delay(1)"));
}
