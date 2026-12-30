//! The causes that the fourth review of the check named, each with its correct look-alike.

use super::repo;

const HELPER: &str = "class Helper {\n  connect(io) { this.io = io; }\n  tell(name, data) { this.io.of(this.room).emit(name, data); }\n}\nmodule.exports = Helper;\n";
const SERVER: &str = "const { Server } = require(\"socket.io\");\nconst Helper = require(\"./helper\");\nconst io = new Server(3000);\nconst helper = new Helper();\nhelper.connect(io);\nio.on(\"connection\", (socket) => socket.onAny((name, data) => helper.took(name, data)));\nfunction run() {\n  helper.tell(\"PAID\", { id: 1, day: 2 });\n  helper.tell(\"SENT\", { id: 1, day: 2 });\n  helper.tell(\"LOST\", { id: 1 });\n  helper.tell(\"BACK\", { id: 1 });\n  helper.tell(\"OVER\", { id: 1 });\n}\n";
const PAGE: &str = "import { live } from \"./app\";\nlive.sign((name, data) => {\n  if (name === \"PAID\") show(data.id, data.nick);\n  else if (name === \"SENT\") hide(data.id, data.day);\n  else if (name === \"LOST\") warn(data.id);\n  else if (name === \"BACK\") load(data.id);\n  else if (name === \"OVER\") stop(data.id);\n});\n";

/// The page reads `nick`, that nobody sends. `line` is what the receiving function does.
fn nick(line: &str, dress: &str) -> usize {
    let live = format!("import {{ io }} from \"socket.io-client\";\nimport {{ dress }} from \"./dress\";\nexport class Live {{\n  constructor() {{ this.socket = io(); this.all = []; }}\n  start() {{ this.socket.onAny((name, data) => {{ {line} }}); }}\n  sign(up) {{ this.all.push(up); }}\n}}\n");
    let seen = repo(&[
        ("server/helper.js", HELPER),
        ("server/index.js", SERVER),
        ("web/live.js", &live),
        ("web/page.js", PAGE),
        ("web/dress.js", dress),
    ]);
    let all = seen.found.lines(&seen.lists).concat();
    let count = seen.found.differences.len();
    assert!(all.contains("Can't tell"), "{all}");
    count
}

/// `one(name, { ...data, nick })`: what the page reads is made on the way.
#[test]
fn a_message_that_is_made_anew() {
    let to = |what: &str| format!("this.all.forEach((one) => one(name, {what}));");
    // The very message, or nothing but it.
    for what in ["data", "{ ...data }", "Object.assign({}, data)"] {
        assert_eq!(nick(&to(what), ""), 1, "{what}");
    }
    for what in [
        "Object.assign(data, { nick: names[data.id] })",
        "Object.assign({}, data, look(data.id))",
        "{ ...data, ...look(data.id) }",
        "{ id: data.id, nick: names[data.id] }",
        "{ id: data.id, [key]: names[data.id] }",
        "new Message(data)",
        "unknown(data)",
    ] {
        assert_eq!(nick(&to(what), ""), 0, "{what}");
    }
    for ahead in [
        "Object.assign(data, { nick: names[data.id] });",
        "data.nick = names[data.id];",
        "data[key] = names[data.id];",
    ] {
        assert_eq!(nick(&format!("{ahead} {}", to("data")), ""), 0, "{ahead}");
    }
    let map = "const m = new Map(Object.entries(data)); m.set(\"nick\", 1);";
    let line = format!("{map} {}", to("Object.fromEntries(m)"));
    assert_eq!(nick(&line, ""), 0);
}

#[test]
fn a_message_that_another_file_makes_anew() {
    let line = "this.all.forEach((one) => one(name, dress(data)));";
    let dress = |gives: &str| format!("export function dress(data) {{ return {gives}; }}\n");
    assert_eq!(nick(line, &dress("{ ...data, nick: names[data.id] }")), 0);
    assert_eq!(nick(line, &dress("Object.assign({}, data, more)")), 0);
    assert_eq!(nick(line, &dress("{ ...data }")), 1);
    // What the file does elsewhere has nothing to do with messages.
    let other = "export function dress(data) { return data; }\nexport const row = (list) => ({ nick: 1, all: Object.fromEntries(list) });\n";
    assert_eq!(nick(line, other), 1);
}

/// `watch(session)` sets `session.create` anew.
#[test]
fn a_method_that_another_file_wraps() {
    let run = |makes: &str, watch: &str, given: &str| {
        let server = format!("const {{ Server }} = require(\"socket.io\");\nconst Session = require(\"./session\");\nconst {{ watch }} = require(\"./watch\");\nconst io = new Server(1);\nio.on(\"connection\", (socket) => {{\n  const session = new Session();\n  watch({given});\n  socket.on(\"create\", (a, done) => session.create(a, done));\n}});\n");
        let page = "import { io } from \"socket.io-client\";\nconst socket = io();\nsocket.emit(\"create\", \"a\", (data) => show(data.name.trim()));\n";
        let watch = format!("exports.watch = (one) => {{ {watch} }};\n");
        let seen = repo(&[
            ("server.js", &server),
            ("session.js", makes),
            ("watch.js", &watch),
            ("web.js", page),
        ]);
        let all = seen.found.lines(&seen.lists).concat();
        (seen.found.differences.len(), all.contains("Can't tell"))
    };
    let proto = "function Session() {}\nSession.prototype.create = function (a, done) { done({ nme: a }); };\nmodule.exports = Session;\n";
    let class =
        "class Session { create(a, done) { done({ nme: a }); } }\nmodule.exports = Session;\n";
    for makes in [proto, class] {
        for (watch, given) in [
            ("one.create = (a, done) => done({ name: a });", "session"),
            (
                "for (const key of keys) one[key] = wrap(one[key]);",
                "session",
            ),
            ("Object.assign(one, more);", "session"),
            (
                "one.prototype.create = (a, done) => done({ name: a });",
                "Session",
            ),
        ] {
            assert_eq!(run(makes, watch, given), (0, true), "{watch}");
        }
        for watch in ["show(one.id);", "one.age = 3;", "one.close = () => {};"] {
            assert_eq!(run(makes, watch, "session"), (1, false), "{watch}");
        }
    }
}

const TASKS: &str = "from celery import Celery\napp = Celery(\"shop\")\n@app.task\ndef pay(order, day):\n    return order\n@app.task\ndef tell(order):\n    return order\n";

/// Differences, and the places of which the code does not show the task.
fn starts(more: &str, before: &str, line: &str) -> (usize, usize) {
    let run = format!("from celery import chain, chord, group\nfrom shop.tasks import app, pay, tell\nfrom shop import tasks\nimport kit\n{before}\n\ndef run():\n    {line}\n");
    let seen = repo(&[
        ("shop/__init__.py", ""),
        ("shop/tasks.py", &format!("{TASKS}{more}")),
        ("shop/run.py", &run),
    ]);
    let gaps = seen.lists.gaps.iter();
    let gaps = gaps.filter(|gap| gap.why.contains("which one"));
    (seen.found.differences.len(), gaps.count())
}

/// `pick(late).delay(1)`: the task is the result of a function.
#[test]
fn a_task_that_is_no_plain_name() {
    let pick = "def pick(late):\n    return pay";
    let jobs = "JOBS = {\"pay\": pay, \"tell\": tell}";
    for (before, task) in [
        (pick, "pick(1)"),
        (jobs, "JOBS[\"pay\"]"),
        ("", "getattr(tasks, \"pay\")"),
        ("", "(pay if late else pay)"),
    ] {
        assert_eq!(
            starts("", before, &format!("{task}.delay(1, 2)")),
            (0, 0),
            "{task}"
        );
        assert_eq!(
            starts("", before, &format!("{task}.delay(1)")),
            (1, 0),
            "{task}"
        );
        let job = format!("job = {task}\n    job.delay(1)");
        assert_eq!(starts("", before, &job), (1, 0), "{task}");
    }
    let one_of = "def pick(late):\n    if late:\n        return pay\n    return tell";
    for (before, line) in [
        (one_of, "pick(1).delay(1)"),
        (jobs, "JOBS[kind].delay(1)"),
        (
            &format!("{jobs}\nJOBS[\"pay\"] = tell"),
            "JOBS[\"pay\"].delay(1)",
        ),
        ("", "kit.pick(1).delay(1)"),
        ("", "getattr(tasks, name).delay(1)"),
        ("", "for job in (pay, tell):\n        job.delay(1)"),
    ] {
        assert_eq!(starts("", before, line), (0, 1), "{before} {line}");
    }
}

#[test]
fn a_task_in_a_chain() {
    for line in [
        "chain(pay.s(1, 2), tell.s())()",
        "chain([pay.s(1, 2), tell.s()])()",
        "group(pay.s(i, 1) for i in all)()",
        "chain(tell.s(1), group(pay.s(i) for i in all))()",
        "chord([pay.s(1, 2)])(tell.s())",
        "chord([pay.s(1, 2)], tell.s())()",
        "text.s(1)",
    ] {
        assert_eq!(starts("", "", line), (0, 0), "{line}");
    }
    for line in [
        "chain([pay.s(1), tell.s()])()",
        "chain(*[pay.s(1), tell.s()])()",
        "group(pay.s(i) for i in all)()",
        "chord([pay.s(1)])(tell.s())",
        "chord([pay.s(1, 2)])(tell.s(1))",
        "chain(pay.s(1, 2), tasks.gone.s())()",
        "tasks.gone.s(1).delay()",
    ] {
        assert_eq!(starts("", "", line), (1, 0), "{line}");
    }
    assert_eq!(starts("", "", "chain(kit.job.s(1), tell.s())()"), (0, 1));
}

/// A name that the module of the tasks doesn't have, or a function that is no task.
#[test]
fn a_task_that_is_not_there() {
    let plain = "def close(order):\n    return order\n";
    let line = "tasks.close.delay(1)";
    assert_eq!(starts("", "", line), (1, 0));
    assert_eq!(starts(plain, "", line), (1, 0));
    assert_eq!(
        starts("", "from shop.tasks import close", "close.delay(1)"),
        (1, 0)
    );
    for more in [
        "def close(order):\n    return order\nclose = app.task(close)\n",
        "@mine\ndef close(order):\n    return order\n",
        "class Close(app.Task):\n    pass\nclose = app.register_task(Close())\n",
        "from shop.more import *\n",
        "for name in names:\n    globals()[name] = app.task(make(name))\n",
    ] {
        assert_eq!(starts(more, "", line), (0, 1), "{more}");
    }
    let tried = "try:\n    from shop.tasks import close\nexcept ImportError:\n    close = None";
    assert_eq!(starts("", tried, "close.delay(1)"), (0, 1));
}
