//! Connections behind functions of the app's own.

use super::{repo, Seen};

const HELPER: &str = "class Helper {\n  connect(io) { this.io = io; }\n  tell(name, data) { this.io.of(this.room).emit(name, data); }\n}\nmodule.exports = Helper;\n";
const SERVER: &str = "const { Server } = require(\"socket.io\");\nconst Helper = require(\"./helper\");\nconst io = new Server(3000);\nconst helper = new Helper();\nhelper.connect(io);\nio.on(\"connection\", (socket) => socket.onAny((name, data) => helper.took(name, data)));\nfunction run(order) {\n  helper.tell(\"PAID\", order);\n  helper.tell(\"SENT\", order);\n  helper.tell(\"LOST\", order);\n  helper.tell(\"BACK\", order);\n  helper.tell(\"OVER\", order);\n}\n";
const CLIENT: &str = "import { io } from \"socket.io-client\";\nexport class Live {\n  constructor() { this.socket = io(); this.all = []; }\n  start() { this.socket.onAny((name, data) => this.all.forEach((one) => one(name, data))); }\n  sign(up) { this.all.push(up); }\n}\n";
const PAGE: &str = "import { live } from \"./app\";\nlive.sign((name, data) => {\n  if (name === \"PAID\") show(data);\n  else if (name === \"SENT\") hide(data);\n  else if (name === \"LOST\") warn(data);\n  else if (name === \"BACK\") load(data);\n  else if (name === \"OVER\") stop(data);\n});\n";

fn shop(server: &str, page: &str) -> Seen {
    repo(&[
        ("server/helper.js", HELPER),
        ("server/index.js", server),
        ("web/live.js", CLIENT),
        ("web/page.js", page),
    ])
}

#[track_caller]
fn wrong(seen: &Seen, words: &[&str]) {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.differences().len(), 1, "{lines:#?}");
    for word in words {
        assert!(lines[1].contains(word), "{word}: {lines:#?}");
    }
}

#[test]
fn a_name_that_stands_nowhere_else() {
    assert_eq!(shop(SERVER, PAGE).differences(), Vec::<String>::new());
    let seen = shop(
        &SERVER.replace(
            "  helper.tell(\"OVER\", order);\n",
            "  helper.tell(\"OVER\", order);\n  helper.tell(\"GONE\", order);\n",
        ),
        PAGE,
    );
    wrong(
        &seen,
        &["`GONE`", "server/index.js:13", "nothing receives it"],
    );
}

#[test]
fn a_name_that_is_asked_for_and_never_sent() {
    let page = PAGE.replace(
        "  else if (name === \"OVER\")",
        "  else if (name === \"GONE\") go();\n  else if (name === \"OVER\")",
    );
    let seen = shop(SERVER, &page);
    wrong(&seen, &["`GONE`", "web/page.js:7", "nothing sends it"]);
    // As the cases of a `switch`.
    let cases = |last: &str| {
        format!("import {{ live }} from \"./app\";\nlive.sign((name, data) => {{\n  switch (name) {{\n    case \"PAID\": return show(data);\n    case \"SENT\": return hide(data);\n    case \"LOST\": return warn(data);\n    case \"BACK\": return load(data);\n    case \"OVER\": return stop(data);\n    {last}\n  }}\n}});\n")
    };
    wrong(
        &shop(SERVER, &cases("case \"GONE\": return go(data);")),
        &["`GONE`", "web/page.js:9"],
    );
    // It waits for nothing.
    let seen = shop(SERVER, &cases("case \"GONE\": return;"));
    assert_eq!(seen.differences(), Vec::<String>::new());
}

/// A mistake in one of the two makes both sides loose, and that is one row.
#[test]
fn one_name_that_changed_at_one_end() {
    let seen = shop(&SERVER.replace("\"OVER\"", "\"OVERS\""), PAGE);
    assert_eq!(seen.found.rows(), 1, "{:#?}", seen.found.lines(&seen.lists));
}

#[test]
fn what_nobody_can_tell_stays_open() {
    // The name also stands in a text that may take it.
    let more = SERVER.replace(
        "  helper.tell(\"OVER\", order);\n",
        "  helper.tell(\"OVER\", order);\n  helper.tell(\"GONE\", order);\n",
    );
    let page = format!("{PAGE}live.names = [\"GONE\"];\n");
    assert_eq!(shop(&more, &page).differences(), Vec::<String>::new());
    // Too many names stand nowhere: they are taken in a way that nobody sees here.
    let page = PAGE.replace("\"BACK\"", "one").replace("\"LOST\"", "two");
    assert_eq!(shop(&more, &page).differences(), Vec::<String>::new());
}
