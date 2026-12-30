//! More ways to the causes that the fourth review of the check named.

use super::repo;
use crate::message_ends::notes::notes;

/// `line` stands in the file that makes the object, after the object's file and `watch` are read.
fn wrapped(makes: &str, watch: &str, line: &str) -> (usize, bool) {
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst Session = require(\"./session\");\nconst wrap = require(\"kit\");\nconst util = require(\"util\");\nconst io = new Server(1);\n{line}\nio.on(\"connection\", (socket) => {{\n  const session = new Session();\n  socket.on(\"create\", (a, done) => session.create(a, done));\n}});\n");
    let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nsocket.emit(\"create\", \"a\", (data) => show(data.name.trim()));\n";
    let watch = format!("module.exports = (of) => {{ {watch} }};\n");
    let seen = repo(&[
        ("server.js", &server),
        ("session.js", makes),
        ("watch.js", &watch),
        ("web.js", page),
    ]);
    let all = seen.found.lines(&seen.lists).concat();
    (seen.found.differences.len(), all.contains("Can't tell"))
}

#[test]
fn a_method_that_is_wrapped_on_its_class() {
    let proto = "function Session() {}\nSession.prototype.create = function (a, done) { done({ nme: a }); };\nmodule.exports = Session;\n";
    let class =
        "class Session { create(a, done) { done({ nme: a }); } }\nmodule.exports = Session;\n";
    let sets = "of.prototype.create = function (a, done) { done({ name: a }); };";
    for makes in [proto, class] {
        for (watch, line) in [
            (sets, "require(\"./watch\")(Session);"),
            ("", "wrap(Session.prototype, \"create\", more);"),
            ("", "wrap(Session);"),
            ("", "for (const key of keys) { const old = Session.prototype[key]; Session.prototype[key] = more(old); }"),
            ("", "Session.prototype.create = function (a, done) { done({ name: a }); };"),
        ] {
            assert_eq!(wrapped(makes, watch, line), (0, true), "{line}");
        }
        for (watch, line) in [
            ("", "require(\"./watch\")(Session);"),
            (
                "of.prototype.stop = () => {};",
                "require(\"./watch\")(Session);",
            ),
            ("", "util.inherits(Session, Base);"),
            ("", "console.log(Session.prototype);"),
        ] {
            assert_eq!(wrapped(makes, watch, line), (1, false), "{line}");
        }
    }
}

/// An older page: the name of the message is that of a method and of an event of the page too.
fn older(sent: &str, listens: &str, keeps: &str) -> (usize, bool) {
    let server = format!("const io = require(\"socket.io\")(server);\nconst Session = require(\"./session\");\nio.sockets.on(\"connection\", function (socket) {{\n  const session = new Session(socket);\n  socket.on(\"{listens}\", function (id, cols, rows) {{ return session.resize(id, cols, rows); }});\n  socket.on(\"kill\", function (id) {{ return session.kill(id); }});\n}});\n");
    let session = "function Session(socket) { this.socket = socket; }\nSession.prototype.resize = function (id, cols, rows) { this.terms[id].resize(cols, rows); };\nSession.prototype.kill = function (id) { this.terms[id].stop(); };\nmodule.exports = Session;\n";
    let page = format!("var tty = {{}};\nEventEmitter(tty);\ntty.open = function () {{ tty.socket = io.connect(location.host); }};\nfunction Tab(win, socket) {{ this.win = win; this.line = {keeps}; }}\nTab.prototype.resize = function (cols, rows) {{\n  this.line.emit({sent});\n  tty.emit(\"resize\", cols, rows);\n}};\ntty.on(\"resize\", function (cols, rows) {{ show(cols, rows); }});\ntty.socket.emit(\"kill\", 1);\n");
    let seen = repo(&[
        ("lib/server.js", &server),
        ("lib/session.js", session),
        ("static/tty.js", &page),
    ]);
    let all = seen.found.lines(&seen.lists).concat();
    (seen.found.differences.len(), all.contains("Can't tell"))
}

#[test]
fn a_name_that_the_page_uses_for_itself_too() {
    for keeps in ["tty.socket", "socket"] {
        let right = older("\"resize\", this.id, cols, rows", "resize", keeps);
        assert_eq!(right, (0, false), "{keeps}");
        // The value in front is left out, or one side has another name.
        for (sent, listens) in [
            ("\"resize\", cols, rows", "resize"),
            ("\"resized\", this.id, cols, rows", "resize"),
            ("\"resize\", this.id, cols, rows", "resized"),
        ] {
            let (differences, doubt) = older(sent, listens, keeps);
            assert!(differences > 0 || doubt, "{keeps} {sent} {listens}");
        }
    }
}

/// `/* eslint no-use: ... */` speaks of no message, and a sentence may.
#[test]
fn a_comment_that_is_a_setting_for_a_tool() {
    let run = |comment: &str| {
        let page = format!("{comment}\nimport {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"note\", (d) => show(d));\nsocket.on(\"exit\", (d) => show(d));\n");
        let seen = repo(&[
            ("server.js", "const { Server } = require(\"socket.io\");\nconst io = new Server(1);\nio.emit(\"note\", 1);\n"),
            ("web.js", &page),
        ]);
        let all = seen.found.differences.iter();
        all.map(|difference| difference.is_held())
            .collect::<Vec<_>>()
    };
    for comment in [
        "",
        "/* eslint \"exit\": 2 */",
        "// eslint-disable-next-line \"exit\"",
        "/* global \"exit\" */",
    ] {
        assert_eq!(run(comment), [false], "{comment}");
    }
    for comment in [
        "// The older server sends \"exit\" too.",
        "// global \"exit\" is sent by the older server",
    ] {
        assert_eq!(run(comment), [true], "{comment}");
    }
}

/// The name of a sender can't be read. What it gives says which messages it can't be.
#[test]
fn a_place_without_a_name_that_gives_other_fields() {
    let run = |sends: &str, takes: &str| {
        let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\nexports.tell = (kind) => io.emit(names[kind]{sends});\nio.emit(\"SENT\", {{ id: 1, day: 2 }});\n");
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"SENT\", (d) => show(d.id, d.day));\nsocket.on(\"PAID\", (d) => {{ {takes} }});\n");
        let seen = repo(&[("server.js", &server), ("web.js", &page)]);
        seen.found.differences.len()
    };
    let nick = ", { id: 1, nick: 2 }";
    assert_eq!(run(nick, "show(d.total);"), 1);
    assert_eq!(run(nick, "show(d.id, d.total);"), 1);
    for (sends, takes) in [
        (nick, "show(d.id, d.nick);"),
        (nick, "show(d.id);"),
        (nick, "show(d);"),
        (nick, "if (d.total) show(d.total);"),
        (", { id: 1 }", "show(d.id, d.note);"),
        (", { id: 1, ...more }", "show(d.id, d.note);"),
        (", make(kind)", "show(d.total);"),
        ("", "show(d.total);"),
    ] {
        assert_eq!(run(sends, takes), 0, "{sends} {takes}");
    }
}

/// One sender hands on a whole object: the line names it, and not each place that reads.
#[test]
fn the_line_names_the_one_sender() {
    let run = |more: &str| {
        let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\n\nexports.tell = (row) => io.emit(\"note\", row.data);\n{more}");
        let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"note\", (d) => {\n  show(d.text);\n  show(d.nick);\n});\n";
        let seen = repo(&[("server.js", &server), ("web.js", page)]);
        let notes = notes(&seen.lists, &seen.found);
        let places = notes.into_iter().flat_map(|note| note.places);
        let places = places.map(|(_, place)| format!("{}:{}", place.file, place.line));
        places.collect::<Vec<_>>()
    };
    assert_eq!(run(""), ["server.js:4"]);
    let two = "exports.more = (row) => io.emit(\"note\", row.more);\n";
    assert_eq!(run(two), ["web.js:4", "web.js:5"]);
}

/// `d.slice(0, 2)` is right for a text and for a list, and fails for an object.
#[test]
fn an_object_where_a_text_or_a_list_is_read() {
    let run = |sends: &str, takes: &str| {
        let server = format!("const {{ Server }} = require(\"socket.io\");\nconst io = new Server(1);\nio.emit(\"note\", {sends});\n");
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"note\", (d) => {{ {takes} }});\n");
        let seen = repo(&[("server.js", &server), ("web.js", &page)]);
        seen.found.differences.len()
    };
    for takes in [
        "show(d.slice(0, 2));",
        "show(d.includes(\"a\"));",
        "show(d.slice(1).trim());",
    ] {
        assert_eq!(run("{ text: \"a\" }", takes), 1, "{takes}");
        assert_eq!(run("\"a\"", takes), 0, "{takes}");
        assert_eq!(run("find()", takes), 0, "{takes}");
    }
    for takes in ["show(d.slice(0, 2));", "show(d.slice(0, 2)); d.map(show);"] {
        assert_eq!(run("[1, 2]", takes), 0, "{takes}");
    }
    assert_eq!(
        run("{ text: \"a\" }", "show(d?.slice?.(0, 2) || d.text);"),
        0
    );
    assert_eq!(
        run(
            "{ text: \"a\" }",
            "show(typeof d === \"string\" ? d.slice(0, 2) : d.text);"
        ),
        0
    );
}

/// `Array.prototype.last = ...`: a list of this app has more than others.
#[test]
fn a_list_that_the_app_gives_more() {
    let run = |more: &str| {
        let page = format!("import {{ io }} from \"socket.io-client\";\n{more}\nconst socket = io();\nsocket.on(\"note\", (d) => show(d.last()));\n");
        let server = "const { Server } = require(\"socket.io\");\nconst io = new Server(1);\nio.emit(\"note\", [1, 2]);\n";
        let seen = repo(&[("server.js", server), ("web.js", &page)]);
        seen.found.differences.len()
    };
    let last = "function () { return this[this.length - 1]; }";
    assert_eq!(run(""), 1);
    assert_eq!(run(&format!("Array.prototype.at = {last};")), 1);
    assert_eq!(run("const all = Array.prototype.slice.call(rows);"), 1);
    assert_eq!(run(&format!("Array.prototype.last = {last};")), 0);
    let defined = "Object.defineProperty(Array.prototype, \"last\", { value: last });";
    assert_eq!(run(defined), 0);
}
