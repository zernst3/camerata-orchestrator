//! More ways to the causes that the fourth review of the check named.

use super::repo;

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
