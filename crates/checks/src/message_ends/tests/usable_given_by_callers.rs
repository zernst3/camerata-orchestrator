//! What a message carries when a function of the app sends it for others, when it is one of two
//! things, and when it changes its form.

use super::{repo, Seen};

/// Differences, and whether something can't be told.
fn count(seen: &Seen) -> (usize, bool) {
    let all = seen.found.lines(&seen.lists).concat();
    (seen.found.differences.len(), all.contains("Can't tell"))
}

fn js(server: &str, reads: &str) -> (usize, bool) {
    let server =
        format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(1);\n{server}\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"note\", (d) => {{ {reads}; }});\n");
    count(&repo(&[("server.js", &server), ("web.js", &page)]))
}

fn py(server: &str, reads: &str) -> (usize, bool) {
    let server = format!("import socketio\nsio = socketio.AsyncServer()\n{server}\n");
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"note\", (d) => {{ {reads}; }});\n");
    count(&repo(&[("server.py", &server), ("web.js", &page)]))
}

/// `const tell = (note) => io.emit("note", note)`
#[test]
fn a_function_that_sends_for_others() {
    for tell in [
        "const tell = (note) => io.emit(\"note\", note);",
        "const tell = (note) => io.emit(\"note\", { ...note, at: 1 });",
        "function tell({ body, text }) { io.emit(\"note\", body ? { body } : { text }); }",
        "function tell(note) { note.at = 1; io.emit(\"note\", note); }",
    ] {
        let with = |field: &str| js(&format!("{tell}\ntell({{ {field}: 1 }});"), "show(d.text)");
        if !tell.contains('?') {
            assert_eq!(with("text"), (0, false), "{tell}");
            assert_eq!(with("body"), (1, false), "{tell}");
        }
        // One of several callers leaves it out.
        let both = js(
            &format!("{tell}\ntell({{ text: 1 }});\ntell({{ body: 1 }});"),
            "show(d.text.trim())",
        );
        assert_eq!(both.0, 1, "{tell}");
    }
    let inner = "const tell = (note) => io.emit(\"note\", { note });\ntell({ body: 1 });";
    assert_eq!(js(inner, "show(d.note.text)"), (1, false));
    let class = "class Hub { tell(note) { io.emit(\"note\", note); } }\nconst hub = new Hub();\nhub.tell({ body: 1 });";
    assert_eq!(js(class, "show(d.text)"), (1, false));
}

/// It puts the field in, or a caller doesn't show what it gives.
#[test]
fn a_function_that_changes_what_it_sends() {
    for does in [
        "note.text = 1;",
        "if (late) note.text = 1;",
        "note.text ??= 1;",
        "note[key] = 1;",
        "Object.assign(note, more);",
        "dress(note);",
        "note = { ...note, text: 1 };",
        "note = dress(note);",
    ] {
        let tell = format!(
            "function tell(note) {{ {does} io.emit(\"note\", note); }}\ntell({{ body: 1 }});"
        );
        assert_eq!(js(&tell, "show(d.text)").0, 0, "{does}");
    }
    let handler = "bus.on(\"x\", (note) => io.emit(\"note\", note));";
    assert_eq!(js(handler, "show(d.text)"), (0, true));
    let unknown = "const tell = (note) => io.emit(\"note\", note);\ntell(make());";
    assert_eq!(js(unknown, "show(d.text)"), (0, true));
}

#[test]
fn a_function_in_python_that_sends_for_others() {
    let tell = |does: &str, gives: &str| {
        let text = format!("async def tell(note):\n    {does}\n    await sio.emit(\"note\", note)\nasync def run():\n    await tell({gives})\n");
        py(&text, "show(d.text)")
    };
    assert_eq!(tell("pass", "{\"text\": 1}"), (0, false));
    assert_eq!(tell("pass", "{\"body\": 1}"), (1, false));
    assert_eq!(tell("pass", "note={\"body\": 1}"), (1, false));
    assert_eq!(tell("note[\"at\"] = 1", "{\"body\": 1}"), (1, false));
    assert_eq!(tell("pass", "kit.make()"), (0, true));
    for does in [
        "note[\"text\"] = 1",
        "note.update(more)",
        "note.setdefault(\"text\", 1)",
        "note = {**note, \"text\": 1}",
        "dress(note)",
        "note = dress(note)",
    ] {
        assert_eq!(tell(does, "{\"body\": 1}").0, 0, "{does}");
    }
    // It is handed to another function where it isn't sent.
    let does = "if isinstance(note, bytes):\n        return await pack(note)";
    assert_eq!(tell(does, "{\"body\": 1}"), (1, false));
    assert_eq!(tell(does, "{\"text\": 1}"), (0, false));
    let route = "@app.post(\"/x\")\nasync def tell(note):\n    await sio.emit(\"note\", note)\n";
    assert_eq!(py(route, "show(d.text)"), (0, true));
}

/// `ready ? { ok: true, text } : { ok: false, why }`: each of them has to fit.
#[test]
fn one_of_two_messages() {
    let either = |one: &str, other: &str| format!("io.emit(\"note\", a ? {one} : {other});");
    let fits = either("{ ok: true, text: 1 }", "{ ok: false, why: 1 }");
    for reads in [
        "if (d.ok) show(d.text); else warn(d.why)",
        "if (d.why) return warn(d.why); show(d.text)",
        "if (d.text) return show(d.text); warn(d.why)",
        "show(d.text ? d.text : d.why)",
    ] {
        assert_eq!(js(&fits, reads), (0, false), "{reads}");
    }
    assert_eq!(js(&fits, "show(d.text.trim())").0, 1);
    assert!(js(&fits, "show(d.text)").1);
    assert_eq!(
        js(&either("{ text: 1 }", "null"), "if (d) show(d.text)"),
        (0, false)
    );
}

/// A list has no field that the app names itself.
#[test]
fn a_list_where_an_object_is_read() {
    let gives = |list: &str| format!("io.emit(\"note\", {list});");
    assert_eq!(js(&gives("[\"a\"]"), "show(d.text)"), (1, false));
    assert_eq!(js(&gives("{ all: [1] }"), "show(d.all.text)"), (1, false));
    for reads in [
        "show(d.length)",
        "show(d[0])",
        "d.forEach(show)",
        "show(d.toSorted())",
        "for (const one of d) show(one)",
        "show(Array.isArray(d) ? d[0] : d.text)",
    ] {
        assert_eq!(js(&gives("[\"a\"]"), reads), (0, false), "{reads}");
    }
    assert_eq!(
        py(
            "async def run():\n    await sio.emit(\"note\", [1])",
            "show(d.text)"
        ),
        (1, false)
    );
}

/// The fields of a broadcast stand in its `payload`.
#[test]
fn the_fields_of_a_broadcast() {
    let run = |handler: &str, sends: &str| {
        let text = format!("import {{ createClient }} from \"@supabase/supabase-js\";\nconst room = createClient(\"a\", \"b\").channel(\"room\");\nroom.on(\"broadcast\", {{ event: \"note\" }}, {handler}).subscribe();\n{sends}\n");
        count(&repo(&[
            (
                "package.json",
                "{\"dependencies\":{\"@supabase/supabase-js\":\"2\"}}",
            ),
            ("room.ts", &text),
        ]))
    };
    let send = |payload: &str| {
        format!("room.send({{ type: \"broadcast\", event: \"note\", payload: {payload} }});")
    };
    for handler in [
        "({ payload }) => show(payload.text)",
        "(m) => show(m.payload.text)",
    ] {
        assert_eq!(run(handler, &send("{ text: 1 }")), (0, false), "{handler}");
        assert_eq!(run(handler, &send("{ body: 1 }")), (1, false), "{handler}");
        assert_eq!(run(handler, &send("\"a\"")), (1, false), "{handler}");
        assert_eq!(run(handler, &send("make()")), (0, true), "{handler}");
        assert_eq!(
            run(handler, "room.httpSend(\"note\", { body: 1 });"),
            (1, false)
        );
        let tell =
            "const tell = (event, payload) => room.send({ type: \"broadcast\", event, payload });";
        assert_eq!(
            run(handler, &format!("{tell}\ntell(\"note\", {{ text: 1 }});")),
            (0, false)
        );
        assert_eq!(
            run(handler, &format!("{tell}\ntell(\"note\", {{ body: 1 }});")),
            (1, false)
        );
    }
}

/// `notify(order)` calls `tell("note", order)`, and that calls `io.emit(name, data)`.
#[test]
fn a_function_that_calls_the_one_that_sends() {
    let tell =
        "const tell = (name, data) => io.emit(name, data);\nconst make = (a) => ({ ...a, at: 2 });";
    for notify in [
        "const notify = (order) => tell(\"note\", order);",
        "const notify = (order) => tell(\"note\", make(order));",
        "const up = (order) => tell(\"note\", order);\nconst notify = (order) => up(order);",
    ] {
        let run = |gives: &str| {
            js(
                &format!("{tell}\n{notify}\nnotify({gives});"),
                "show(d.text)",
            )
        };
        assert_eq!(run("{ text: 1 }"), (0, false), "{notify}");
        assert_eq!(run("{ body: 1 }"), (1, false), "{notify}");
        assert_eq!(run("find()"), (0, true), "{notify}");
    }
    let adds = "const notify = (order) => { order.text = 1; tell(\"note\", order); };";
    let adds = format!("{tell}\n{adds}\nnotify({{ body: 1 }});");
    assert_eq!(js(&adds, "show(d.text)").0, 0);
    let run = |up: &str, gives: &str| {
        let text = format!("async def tell(name, note):\n    await sio.emit(name, note)\nasync def up(n):\n    {up}\nasync def run():\n    await up({gives})\n");
        py(&text, "show(d.text)")
    };
    for up in [
        "await tell(\"note\", n)",
        "await tell(\"note\", {**n, \"at\": 1})",
    ] {
        assert_eq!(run(up, "{\"text\": 1}"), (0, false), "{up}");
        assert_eq!(run(up, "{\"body\": 1}"), (1, false), "{up}");
    }
    let adds = "n[\"text\"] = 1\n    await tell(\"note\", n)";
    assert_eq!(run(adds, "{\"body\": 1}").0, 0);
}

/// The helper asks for a part of the message before it sends it, so it may keep back what one
/// caller gives.
#[test]
fn a_helper_that_may_keep_a_message_back() {
    let run = |helper: &str, gives: &str| {
        let text = format!("const tell = (o) => {{ {helper} }};\ntell({gives});");
        js(&text, "show(d.text)").0
    };
    let send = "io.emit(\"note\", o);";
    for helper in [
        "if (!o.text) return; SEND",
        "if (!(\"text\" in o)) return; SEND",
        "if (o.text) { SEND }",
        "o.text && SEND",
        "switch (o.kind) { case \"a\": SEND break; default: log(o); }",
    ] {
        let helper = helper.replace("SEND", send);
        assert_eq!(run(&helper, "{ kind: \"b\", body: 1 }"), 0, "{helper}");
    }
    for helper in ["if (!o) return; SEND", "if (busy) return; SEND"] {
        let helper = helper.replace("SEND", send);
        assert_eq!(run(&helper, "{ body: 1 }"), 1, "{helper}");
    }
    let up = "const tell = (o) => io.emit(\"note\", o);\nconst up = (o) => { if (o.text) tell(o); };\nup({ body: 1 });";
    assert_eq!(js(up, "show(d.text)").0, 0);
}

#[test]
fn a_helper_in_python_that_may_keep_a_message_back() {
    let run = |helper: &str, gives: &str| {
        let text = format!(
            "async def tell(m=None):\n    {helper}\nasync def run():\n    await tell({gives})\n"
        );
        py(&text, "show(d.text)").0
    };
    let send = "await sio.emit(\"note\", m)";
    for helper in [
        "if not m.get(\"text\"):\n        return\n    SEND",
        "if \"text\" not in m:\n        return\n    SEND",
        "if m[\"kind\"] == \"a\":\n        SEND",
        "match m[\"kind\"]:\n        case \"a\":\n            SEND",
    ] {
        let helper = helper.replace("SEND", send);
        let gives = "{\"kind\": \"b\", \"body\": 1}";
        assert_eq!(run(&helper, gives), 0, "{helper}");
    }
    for helper in [
        "if not m:\n        return\n    SEND",
        "if busy:\n        return\n    SEND",
        "SEND\n    if m.get(\"text\"):\n        show(m)",
    ] {
        let helper = helper.replace("SEND", send);
        assert_eq!(run(&helper, "{\"body\": 1}"), 1, "{helper}");
    }
    // It makes the message itself when it got none, or a text.
    let none = format!("m = m or {{\"text\": 1}}\n    {send}");
    assert_eq!(run(&none, ""), 0);
    let text = format!("if isinstance(m, str):\n        m = {{\"text\": m}}\n    {send}");
    assert_eq!(run(&text, "\"a\""), 0);
    assert_eq!(run(send, "\"a\""), 1);
}
