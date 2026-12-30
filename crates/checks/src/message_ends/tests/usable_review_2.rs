//! What the second review found: correct code that was reported, and faults that ended without a
//! word.

use super::{repo, Seen};

/// The page runs `page` with its socket, and the server `server` with each connection.
fn app(server: &str, page: &str) -> Seen {
    let server = format!("import {{ Server }} from \"socket.io\";\nimport {{ elsewhere }} from \"other-tool\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {{\n{server}\n}});\n");
    let page =
        format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\n{page}\n");
    repo(&[("server/live.ts", &server), ("web/live.ts", &page)])
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

#[track_caller]
fn quiet(seen: &Seen) {
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(seen));
}

#[track_caller]
fn reported(seen: &Seen, words: &str) {
    let lines = lines(seen);
    assert_eq!(seen.found.differences.len(), 1, "{lines:#?}");
    assert!(lines.concat().contains(words), "{lines:#?}");
}

/// Reading a field of a text gives nothing and breaks nothing, and then the text itself is shown.
#[test]
fn an_error_may_be_a_text_or_an_object() {
    let send = "  socket.emit(\"failed\", String(why));";
    for show in [
        "if (e.response) return show(e.response.data); else if (e.message) return show(e.message); show(e);",
        "if (e.response) { show(e.response.data); return; } if (e.message) { show(e.message); return; } show(e);",
        "const { response, message } = e; if (response) return show(response); show(message || e);",
        "show(e.message || e);",
        "show(e.message ?? e);",
        "show(e.message ? e.message : e);",
    ] {
        println!("{show}");
        quiet(&app(send, &format!("socket.on(\"failed\", (e) => {{ {show} }});")));
    }
    // Here nothing takes the text.
    for show in [
        "show(e.message);",
        "if (e.message) show(e.message);",
        "show(e.message.trim()); log(e);",
    ] {
        println!("{show}");
        let seen = app(
            send,
            &format!("socket.on(\"failed\", (e) => {{ {show} }});"),
        );
        reported(&seen, "`failed`");
    }
}

/// `resolve` belongs to the function inside, and gets nothing from the call of the one around it.
#[test]
fn a_promise_around_what_sends() {
    let server =
        "  socket.on(\"join\", (room, done) => { enter(room.id.trim()); done({ ok: true }); });";
    for ask in [
        "const ask = (name, data) => new Promise((resolve) => socket.emit(name, data, resolve));",
        "function ask(name, data) { return new Promise((resolve, reject) => { socket.emit(name, data, resolve); }); }",
        "const ask = async (name, data) => { return await new Promise((done) => { socket.emit(name, data, done); }); };",
        "class Api { ask(name, data) { return new Promise((resolve) => socket.emit(name, data, resolve)); } }\nconst api = new Api();\nconst ask = (name, data) => api.ask(name, data);",
    ] {
        println!("{ask}");
        quiet(&app(server, &format!("{ask}\nawait ask(\"join\", {{ id: \"a\" }});")));
        let wrong = app(server, &format!("{ask}\nawait ask(\"join\", {{ room: \"a\" }});"));
        assert!(!lines(&wrong)[1..].is_empty(), "{:#?}", lines(&wrong));
    }
    // The function around it does get the values of the call.
    let ask = "const ask = (name, data, done) => socket.emit(name, data, done);";
    quiet(&app(
        server,
        &format!("{ask}\nask(\"join\", {{ id: \"a\" }}, (answer) => show(answer.ok));"),
    ));
    let wrong = app(
        server,
        &format!("{ask}\nask(\"join\", {{ id: \"a\" }}, \"b\");"),
    );
    reported(&wrong, "`join`");
}

/// One more sender may exist, and none that is known gives the field.
#[test]
fn a_field_that_only_somebody_else_may_give_is_said() {
    let server = "  socket.emit(\"done\", { text: \"a\", success: true });\n  elsewhere(socket);";
    for show in [
        "if (d.message) show(d.message);",
        "if (d.success) show(d.operation);",
    ] {
        println!("{show}");
        let seen = app(
            server,
            &format!("socket.on(\"done\", (d) => {{ {show} }});"),
        );
        quiet(&seen);
        assert!(
            lines(&seen)
                .concat()
                .contains("whether a field that is read is sent"),
            "{:#?}",
            lines(&seen)
        );
    }
    // It is given, or another kind of the message has it.
    for show in ["if (d.text) show(d.text);", "if (d.success) show(d.text);"] {
        println!("{show}");
        let seen = app(
            server,
            &format!("socket.on(\"done\", (d) => {{ {show} }});"),
        );
        quiet(&seen);
        assert!(
            !lines(&seen)
                .concat()
                .contains("whether a field that is read is sent"),
            "{:#?}",
            lines(&seen)
        );
    }
}
