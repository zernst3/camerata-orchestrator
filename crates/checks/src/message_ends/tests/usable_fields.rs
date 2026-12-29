//! What a message holds: each fault, the same code written correctly, and the case where nobody
//! can tell.

use super::{repo, Seen};

/// A server that sends `order:paid` and takes `order:join`, and a page at the other end.
fn both(sends: &str, takes: &str) -> Seen {
    let server = format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(1);\nexport function pay(order, extra) {{\n  {sends}\n}}\n");
    let app = format!("import {{ io }} from \"socket.io-client\";\nconst s = io();\n{takes}\n");
    repo(&[("server/io.ts", &server), ("web/a.ts", &app)])
}

/// The words of the one difference there is.
#[track_caller]
fn wrong(seen: &Seen) -> String {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.differences().len(), 1, "{lines:#?}");
    lines[1].clone()
}

#[track_caller]
fn doubts(seen: &Seen) -> usize {
    assert_eq!(seen.differences(), Vec::<String>::new());
    seen.found.doubts.len()
}

#[track_caller]
fn right(seen: &Seen) {
    seen.is_right();
    assert_eq!(doubts(seen), 0, "{:?}", seen.found.lines(&seen.lists));
}

const ONE: &str = "io.emit(\"order:paid\", { orderId: order.id, total: 5 });";

#[test]
fn a_field_that_is_read_and_sent_under_another_name() {
    for takes in [
        "s.on(\"order:paid\", (msg) => show(msg.orderId, msg.total));",
        "s.on(\"order:paid\", ({ orderId, total }) => show(orderId, total));",
        "s.on(\"order:paid\", (msg) => {\n  const { orderId, ...rest } = msg;\n  show(orderId);\n});",
        "const paid = (msg) => { const id = msg.orderId; show(id); };\ns.on(\"order:paid\", paid);",
        "s.on(\"order:paid\", (msg) => save(msg));\nfunction save(order) { show(order.orderId); }",
        "s.on(\"order:paid\", (msg) => { if (open) { show(msg.orderId); } });",
        "s.on(\"order:paid\", (msg) => { show(msg?.orderId.length); });",
        "interface Paid { orderId: string; note?: string }\ns.on(\"order:paid\", (msg: Paid) => show(msg.orderId, msg.note ?? \"\"));",
    ] {
        println!("{takes}");
        let good = both(ONE, takes);
        assert_eq!(good.differences(), Vec::<String>::new());
        let line = wrong(&both(&ONE.replace("orderId", "order_id"), takes));
        assert!(line.contains("`orderId` is read in acme/shop web/a.ts:"), "{line}");
        assert!(line.contains("in acme/shop server/io.ts:4"), "{line}");
    }
    // The other name is said when nobody reads it.
    let takes = "s.on(\"order:paid\", (msg) => show(msg.orderId, msg.total));";
    let line = wrong(&both(&ONE.replace("orderId", "order_id"), takes));
    assert!(
        line.contains("`order_id` is given, and it is not read there."),
        "{line}"
    );
}

#[test]
fn the_ways_to_give_an_object_are_read() {
    let takes = "s.on(\"order:paid\", (msg) => show(msg.orderId, msg.total));";
    for sends in [
        "const msg = { orderId: order.id, total: 5 };\n  io.emit(\"order:paid\", msg);",
        "const msg = { total: 5 };\n  msg.orderId = order.id;\n  io.emit(\"order:paid\", msg);",
        "const orderId = order.id;\n  io.emit(\"order:paid\", { orderId, total: 5 });",
        "const some = { orderId: 1 };\n  io.emit(\"order:paid\", { ...some, total: 5 });",
        "io.emit(\"order:paid\", { orderId: 1, ...(extra && { note: 1 }), total: 5 });",
        "io.emit(\"order:paid\", extra ? { orderId: 1, total: 2 } : { orderId: 2, total: 3 });",
        "const build = () => ({ orderId: 1, total: 5 });\n  io.emit(\"order:paid\", build());",
        "const tell = (name, data) => io.emit(name, data);\n  tell(\"order:paid\", { orderId: 1, total: 5 });",
        "const tell = (name, ...rest) => io.emit(name, ...rest);\n  tell(\"order:paid\", { orderId: 1, total: 5 });",
    ] {
        println!("{sends}");
        right(&both(sends, takes));
        let sends = sends.replace("orderId", "order_id");
        assert_eq!(both(&sends, takes).differences().len(), 1);
    }
    // Something in it isn't shown: it may hold the field.
    for sends in [
        "io.emit(\"order:paid\", { ...extra, total: 5 });",
        "io.emit(\"order:paid\", { [extra]: 1, total: 5 });",
        "const msg = { total: 5 };\n  Object.assign(msg, extra);\n  io.emit(\"order:paid\", msg);",
        "const msg = { total: 5 };\n  fill(msg);\n  io.emit(\"order:paid\", msg);",
    ] {
        println!("{sends}");
        assert_eq!(doubts(&both(sends, takes)), 1);
    }
}

#[test]
fn a_field_with_a_way_without_it_is_no_fault() {
    for takes in [
        "({ total, note = \"\" }) => show(total, note)",
        "(msg) => show(msg.total, msg.note ?? \"\")",
        "(msg) => { if (msg.note) show(msg.note.length); show(msg.total); }",
        "(msg) => show(msg.total, msg.note?.length)",
        "(msg) => show(msg.total, \"note\" in msg ? msg.note : 1)",
        "(msg: { total: number; note?: string }) => show(msg.total, msg.note)",
        "(msg) => { if (!msg.note) return; show(msg.total, msg.note.id); }",
    ] {
        println!("{takes}");
        let takes = format!("s.on(\"order:paid\", {takes});");
        // The receiver asks for it, and nobody sends it: worth a word, and no fault.
        assert_eq!(
            doubts(&both("io.emit(\"order:paid\", { total: 5 });", &takes)),
            1
        );
        right(&both(
            "io.emit(\"order:paid\", { total: 5, note: \"a\" });",
            &takes,
        ));
        // A name like it that nobody reads is a fault.
        let misnamed = both(
            "io.emit(\"order:paid\", { total: 5, notes: \"a\" });",
            &takes,
        );
        assert_eq!(misnamed.differences().len(), 1);
    }
}

#[test]
fn one_sender_of_two_leaves_out_what_is_needed() {
    let two = |second: &str| {
        format!("io.emit(\"order:paid\", {{ id: 1, items: [] }});\n  io.emit(\"order:paid\", {second});")
    };
    let needs = "s.on(\"order:paid\", (msg) => msg.items.forEach(show));";
    right(&both(&two("{ id: 2, items: [1] }"), needs));
    let line = wrong(&both(&two("{ id: 2 }"), needs));
    assert!(line.contains("`items` is read in acme/shop web/a.ts:3, and it is not given in acme/shop server/io.ts:5."), "{line}");
    // It goes on as nothing, which may be meant.
    let hands_on = "s.on(\"order:paid\", (msg) => show(msg.items));";
    assert_eq!(doubts(&both(&two("{ id: 2 }"), hands_on)), 1);
    // The message says itself which of its forms it is.
    let by_kind =
        "s.on(\"order:paid\", (msg) => { if (msg.id === 1) { msg.items.forEach(show); } });";
    right(&both(&two("{ id: 2 }"), by_kind));
}

#[test]
fn a_value_of_another_kind() {
    let list = "s.on(\"order:paid\", (msg) => msg.items.map(show));";
    let of = |items: &str| {
        both(
            &format!("io.emit(\"order:paid\", {{ items: {items} }});"),
            list,
        )
    };
    right(&of("[1, 2]"));
    right(&of("order.items"));
    let line = wrong(&of("{}"));
    assert!(line.contains("`items` is an object in acme/shop server/io.ts:4, and acme/shop web/a.ts:3 takes a list."), "{line}");
    assert!(wrong(&of("\"a\"")).contains("is a text"));
    // A text is sent, and a field of it is read.
    let field = "s.on(\"order:paid\", (msg) => show(msg.id));";
    assert_eq!(
        both("io.emit(\"order:paid\", \"a\");", field)
            .differences()
            .len(),
        1
    );
    assert!(wrong(&both(
        "io.emit(\"order:paid\", {});",
        "s.on(\"order:paid\", (msg) => show(JSON.parse(msg)));"
    ))
    .contains("takes a text"));
}

#[test]
fn an_answer_that_is_waited_for_and_never_given() {
    let of = |waits: &str, takes: &str| {
        let server = format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(1);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"order:join\", {takes});\n}});\n");
        let app = format!("import {{ io }} from \"socket.io-client\";\nconst s = io();\n{waits}\n");
        repo(&[("server/io.ts", &server), ("web/a.ts", &app)])
    };
    let answers = "(id, done) => { save(id); done(\"ok\"); }";
    let silent = "(id) => { save(id); }";
    for waits in [
        "s.emit(\"order:join\", 1, (answer) => show(answer));",
        "await s.emitWithAck(\"order:join\", 1);",
        "await s.timeout(500).emitWithAck(\"order:join\", 1);",
    ] {
        right(&of(waits, answers));
        assert!(wrong(&of(waits, silent)).contains("waits for an answer"));
    }
    // The server calls a function that nobody gives, and one that asks first.
    let plain = "s.emit(\"order:join\", 1);";
    right(&of(plain, silent));
    assert!(wrong(&of(plain, answers)).contains("value 2 is read"));
    right(&of(plain, "(id, done) => { save(id); done?.(\"ok\"); }"));
    right(&of(
        plain,
        "(id, done) => { save(id); if (typeof done === \"function\") done(\"ok\"); }",
    ));
}

// ── Python ───────────────────────────────────────────────────────────────────

fn python(server: &str, app: &str) -> Seen {
    let server = format!("import socketio\n\nsio = socketio.AsyncServer()\n\n\n{server}");
    let app = format!("import {{ io }} from \"socket.io-client\";\nconst s = io();\n{app}\n");
    repo(&[("api/main.py", &server), ("web/a.ts", &app)])
}

#[test]
fn a_handler_in_python_reads_what_the_app_gives() {
    let given = "s.emit(\"room:join\", { roomId: 1, name: \"a\" });";
    for body in [
        "    save(data[\"roomId\"])\n",
        "    room = data[\"roomId\"]\n    save(room)\n",
        "    if is_open:\n        save(data[\"roomId\"])\n",
        "    keep(data)\n\n\ndef keep(room):\n    save(room[\"roomId\"])\n",
    ] {
        let server = format!("@sio.on(\"room:join\")\nasync def join(sid, data):\n{body}");
        println!("{body}");
        right(&python(&server, given));
        let line = wrong(&python(&server, &given.replace("roomId", "room_id")));
        assert!(
            line.contains("`roomId` is read in acme/shop api/main.py:"),
            "{line}"
        );
    }
    // It asks first.
    for body in [
        "    save(data.get(\"note\"))\n",
        "    if \"note\" in data:\n        save(data[\"note\"])\n",
        "    try:\n        save(data[\"note\"])\n    except KeyError:\n        pass\n",
    ] {
        let server = format!("@sio.on(\"room:join\")\nasync def join(sid, data):\n{body}");
        println!("{body}");
        assert_eq!(doubts(&python(&server, given)), 1);
        let misnamed = given.replace("name:", "notes:");
        assert_eq!(python(&server, &misnamed).differences().len(), 1);
    }
}

#[test]
fn a_handler_in_python_fails_with_another_number_of_values() {
    let of = |parameters: &str, values: &str| {
        let server = format!("@sio.on(\"room:join\")\nasync def join({parameters}):\n    pass\n");
        python(&server, &format!("s.emit(\"room:join\"{values});"))
    };
    right(&of("sid, data", ", 1"));
    right(&of("sid, data", ", 1, (answer) => show(answer)"));
    right(&of("sid, data=None", ""));
    right(&of("sid, *values", ", 1, 2"));
    assert!(wrong(&of("sid, data", "")).contains("value 1 (`data`) is read"));
    assert!(wrong(&of("sid", ", 1")).contains("fails with so many values"));
    // A decorator of our own may give it others.
    let server = "def checked(run):\n    return lambda sid, data: run(sid, USER, data)\n\n\n@sio.on(\"room:join\")\n@checked\nasync def join(sid, user, data):\n    pass\n";
    right(&python(server, "s.emit(\"room:join\", 1);"));
}

#[test]
fn a_server_in_python_gives_what_the_app_reads() {
    let takes = "s.on(\"room:full\", (msg) => show(msg.roomId));";
    for sends in [
        "    await sio.emit(\"room:full\", {\"roomId\": 1})\n",
        "    await sio.emit(\"room:full\", dict(roomId=1))\n",
        "    data = {}\n    data[\"roomId\"] = 1\n    await sio.emit(\"room:full\", data)\n",
        "    await sio.emit(\"room:full\", {**{\"roomId\": 1}, \"a\": 2}, to=1)\n",
        "    await say(\"room:full\", {\"roomId\": 1})\n\n\nasync def say(event, data):\n    await sio.emit(event, data)\n",
        "    await sio.emit(\"room:full\", build())\n\n\ndef build():\n    return {\"roomId\": 1}\n",
    ] {
        println!("{sends}");
        let of = |sends: &str| python(&format!("async def tell(more):\n{sends}"), takes);
        right(&of(sends));
        assert_eq!(of(&sends.replace("roomId", "room_id")).differences().len(), 1);
    }
    for sends in [
        "    await sio.emit(\"room:full\", {**more})\n",
        "    data = {}\n    data.update(more)\n    await sio.emit(\"room:full\", data)\n",
        "    await sio.emit(\"room:full\", more.dict())\n",
    ] {
        println!("{sends}");
        let seen = python(&format!("async def tell(more):\n{sends}"), takes);
        assert_eq!(doubts(&seen), 1);
    }
}
