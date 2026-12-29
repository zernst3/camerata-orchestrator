//! What a listener of Socket.IO answers with, `done({ ok: true })`, held against what the sender
//! does with the answer.

use super::{repo, Seen};

fn seen(listener: &str, sender: &str) -> Seen {
    let server = format!("import {{ Server }} from \"socket.io\";\nconst io = new Server(80);\nio.on(\"connection\", (socket) => {{\n  socket.on(\"leave\", (msg) => stop(msg.id));\n  {listener}\n}});\n");
    let app = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io(\"/\");\nsocket.emit(\"leave\", {{ id: 1 }});\n{sender}\n");
    repo(&[("server/io.ts", &server), ("web/a.ts", &app)])
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

#[track_caller]
fn right_and_read(seen: &Seen) {
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(seen));
    assert_eq!(lines(seen).len(), 1, "{:#?}", lines(seen));
}

/// No difference, and one line says that something was not compared.
#[track_caller]
fn unclear(seen: &Seen) {
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(seen));
    assert!(lines(seen).len() > 1, "{:#?}", lines(seen));
}

const LISTENER: &str =
    "socket.on(\"join\", (room, done) => { enter(room); done({ ok: true, members: [1] }); });";
const SENDER: &str =
    "socket.emit(\"join\", \"a\", (res) => { if (res.ok) show(res.members.length); });";

const LISTENERS: &[&str] = &[
    LISTENER,
    "socket.on(\"join\", async (room, done) => { try { done?.({ ok: true, members: await all(room) }); } catch (e) { done({ ok: false, error: e.message }); } });",
    "socket.on(\"join\", (room, done) => { if (typeof done === \"function\") done({ ok: true, members: [1] }); });",
    "socket.on(\"join\", (room, done) => join(room, done));\n  function join(room, ack) { ack({ ok: true, members: [room] }); }",
    "socket.on(\"join\", (room, done) => { all(room).then((members) => done({ ok: true, members })); });",
];

const SENDERS: &[&str] = &[
    SENDER,
    "socket.emit(\"join\", \"a\", ({ ok, members }) => { if (ok) show(members.length); });",
    "const res = await socket.emitWithAck(\"join\", \"a\");\nif (res.ok) show(res.members.length);",
    "socket.timeout(5000).emit(\"join\", \"a\", (err, res) => { if (!err && res.ok) show(res.members.length); });",
    "const joined = (res) => { if (res.ok) show(res.members.length); };\nsocket.emit(\"join\", \"a\", joined);",
    "function join(room, callback) { socket.emit(\"join\", room, callback); }\njoin(\"a\", (res) => { if (res.ok) show(res.members.length); });",
];

#[test]
fn an_answer_is_compared() {
    for listener in LISTENERS {
        for sender in SENDERS {
            println!("{listener}\n{sender}");
            right_and_read(&seen(listener, sender));
            let other = seen(&listener.replace("members", "people"), sender);
            assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
            assert!(
                lines(&other).concat().contains("`members` is read"),
                "{:#?}",
                lines(&other)
            );
        }
    }
}

/// The app answers the server.
#[test]
fn an_answer_of_the_app() {
    let asks = "socket.emit(\"ask\", 1, (res) => save(res.value.trim()));";
    let answers =
        |field: &str| format!("socket.on(\"ask\", (id, done) => done({{ {field}: \"a\" }}));");
    right_and_read(&seen(asks, &answers("value")));
    assert_eq!(seen(asks, &answers("text")).found.differences.len(), 1);
}

#[test]
fn an_answer_that_is_not_shown() {
    for listener in [
        "socket.on(\"join\", (room, done) => { elsewhere(room, done); });",
        "socket.on(\"join\", (room, done) => { enter(room).then(done); });",
        "socket.on(\"join\", (room, done) => { done(enter(room)); });",
        "socket.on(\"join\", (room, done) => { done({ ok: true, ...enter(room) }); });",
        "socket.on(\"join\", (room, done) => { waiting.push({ room, done }); });",
        "socket.on(\"join\", handlers.join);",
    ] {
        println!("{listener}");
        unclear(&seen(listener, SENDER));
    }
    // The sender hands the answer on.
    let other = LISTENER.replace("members", "people");
    for sender in [
        "socket.emit(\"join\", \"a\", (res) => elsewhere(res));",
        "socket.emit(\"join\", \"a\", onJoined);",
        "export const join = (room, callback) => socket.emit(\"join\", room, callback);",
        "export const join = (room) => socket.emitWithAck(\"join\", room);",
        "socket.emitWithAck(\"join\", \"a\").then((res) => show(res.members.length));",
    ] {
        println!("{sender}");
        unclear(&seen(&other, sender));
    }
}

/// One of several answers is about a failure. It is no fault that it holds something else, but
/// who reads without a look at it is told.
#[test]
fn several_answers() {
    let listener = "socket.on(\"join\", (room, done) => { if (!room) return done({ error: \"none\" }); done({ members: [1] }); });";
    unclear(&seen(
        listener,
        "socket.emit(\"join\", \"a\", (res) => { show(res.members.length); });",
    ));
    right_and_read(&seen(listener, "socket.emit(\"join\", \"a\", (res) => { if (res.error) return stop(res.error); show(res.members.length); });"));
    // Nobody waits for it.
    let listener = &listener.replace("done({", "done?.({");
    right_and_read(&seen(
        listener,
        "socket.emit(\"join\", \"a\");\n// a page that is older",
    ));
}

/// The answer says itself which part of the code gets it.
#[test]
fn what_is_read_of_a_failure() {
    let sender = |failure: &str| {
        format!("socket.emit(\"join\", \"a\", (res) => {{ if (res.ok) show(res.members.length); else stop(res.{failure}); }});")
    };
    // Nothing answers with a failure.
    right_and_read(&seen(LISTENER, &sender("msg")));
    let listener = "socket.on(\"join\", (room, done) => { try { done({ ok: true, members: all(), msg: \"in\" }); } catch (e) { done({ ok: false, error: e.message }); } });";
    right_and_read(&seen(listener, &sender("error")));
    let other = seen(listener, &sender("msg"));
    assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
    assert!(
        lines(&other).concat().contains("`msg` is read"),
        "{:#?}",
        lines(&other)
    );
    // What a successful one leaves out is missed, whatever the failure holds.
    let other = seen(
        &listener.replace("members: all()", "people: all()"),
        &sender("error"),
    );
    assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
}

fn python(answer: &str, sender: &str) -> Seen {
    let server = format!("import socketio\nsio = socketio.AsyncServer()\n\n\n@sio.event\nasync def leave(sid, msg):\n    stop(msg[\"id\"])\n\n\n@sio.event\nasync def join(sid, room):\n    {answer}\n");
    let app = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io(\"/\");\nsocket.emit(\"leave\", {{ id: 1 }});\n{sender}\n");
    repo(&[("server/live.py", &server), ("web/a.ts", &app)])
}

/// A listener in Python answers with what it returns.
#[test]
fn an_answer_in_python() {
    for answer in [
        "return {\"ok\": True, \"members\": [1]}",
        "if not room:\n        return {\"ok\": False}\n    return {\"ok\": True, \"members\": await everyone(room)}",
    ] {
        println!("{answer}");
        right_and_read(&python(answer, SENDER));
        let other = python(&answer.replace("members", "people"), SENDER);
        assert_eq!(other.found.differences.len(), 1, "{:#?}", lines(&other));
    }
    unclear(&python("return await enter(room)", SENDER));
}
