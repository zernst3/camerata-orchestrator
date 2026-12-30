//! Rows of the JavaScript command rule that stay because more than one thing on the line, or a
//! name that stands for something else, could be the command.

use super::*;

const RULE: &str = "camerata.security.taint-command-injection-js";
const HEAD: &str = "const cp = require('child_process');
const { exec, spawn, execSync } = cp;
const { promisify } = require('util');
";

/// The answer for the line marked `<-`, in a file that starts with [`HEAD`].
fn receiver(marked: &str) -> Option<ExecReceiver> {
    let marked = format!("{HEAD}{marked}");
    let line = marked
        .lines()
        .position(|l| l.contains("<-"))
        .expect("one marked line");
    let source = marked.replace(" // <-", "");
    FileText::new("src/a.js", &source).exec_receiver(RULE, line + 1)
}

fn assert_all(expected: Option<ExecReceiver>, samples: &[&str]) {
    let wrong: Vec<_> = samples
        .iter()
        .map(|code| (receiver(code), code))
        .filter(|(got, _)| *got != expected)
        .collect();
    assert!(wrong.is_empty(), "not {expected:?}: {wrong:#?}");
}

/// The regular expression gives a real command its text, whatever name the command has.
#[test]
fn a_command_under_another_name_keeps_the_row_of_a_search_beside_it() {
    assert_all(
        None,
        &[
            // A key of an object, a class or the module.
            "const tools = {};\ntools.launch = promisify(exec);\nfunction f(q) { tools.launch(/^a/.exec(q)[0]); } // <-",
            "const tools = { launch: promisify(exec) };\nfunction f(q) { tools.launch(/^a/.exec(q)[0]); } // <-",
            "module.exports.launch = promisify(exec);\nfunction f(q) { module.exports.launch(/^a/.exec(q)[0]); } // <-",
            "class A {\n  launch = promisify(exec);\n  m(q) { return this.launch(/^a/.exec(q)[0]); } // <-\n}",
            "class A {\n  constructor() { this.launch = promisify(exec); }\n  m(q) { return this.launch(/^a/.exec(q)[0]); } // <-\n}",
            "const launch = exec;\nconst tools = { launch };\nfunction f(q) { tools.launch(/^a/.exec(q)[0]); } // <-",
            "const tools = {};\ntools['launch'] = exec;\nfunction f(q) { tools['launch'](/^a/.exec(q)[0]); } // <-",
            "const tools = {};\n[tools.launch] = [exec];\nfunction f(q) { tools.launch(/^a/.exec(q)[0]); } // <-",
            "const tools = { launch: exec };\nconst { launch } = tools;\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            // A name without a declaration.
            "launch = promisify(exec);\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "[launch] = [exec];\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            // A name for a name.
            "const r = promisify(exec);\nconst launch = r;\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "const a = exec;\nconst b = a;\nconst c = b;\nconst d = c;\nconst e = d;\nconst g = e;\nconst h = g;\nconst i = h;\nfunction f(q) { i(/^a/.exec(q)[0]); } // <-",
            "const r = exec;\nconst launch = fast ? r : other;\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "function f(q, launch = exec) { launch(/^a/.exec(q)[0]); } // <-",
            // The function runs through a method of its own.
            "function f(q) { cp.exec.call(cp, /^a/.exec(q)[0]); } // <-",
            "function f(q) { cp.exec.apply(cp, [/^a/.exec(q)[0]]); } // <-",
            "function f(q) { cp.exec.bind(cp)(/^a/.exec(q)[0]); } // <-",
            "const launch = exec;\nfunction f(q) { launch.call(null, /^a/.exec(q)[0]); } // <-",
            // A key that is not known, and a name with several values.
            "function f(q, k) { cp[k](/^a/.exec(q)[0]); } // <-",
            "let launch = exec;\nlaunch = other;\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            // The function is handed to a call that runs it.
            "function f(q) { /^a/.exec(q) && [q].forEach(exec); } // <-",
            "function f(q) { /^a/.exec(q) && [q].map(cp.execSync); } // <-",
            // A part of the module, and a method whose name says it.
            "const { execSync: launch } = cp;\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "import tools from './tools';\nconst { exec: { launch } } = tools;\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "function f(q, tools) { tools.run(/^a/.exec(q)[0]); } // <-",
        ],
    );
}

/// The names above must not make every call beside a search a command.
#[test]
fn a_harmless_call_beside_a_search_hides_nothing() {
    assert_all(
        Some(ExecReceiver::RegularExpression),
        &[
            "function f(q) { use(/^a/.exec(q)[0]); } // <-",
            "import { launch } from './rocket';\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "function launch(x) { return x; }\nfunction f(q) { launch(/^a/.exec(q)[0]); } // <-",
            "const tools = { launch: (x) => x, stop: exec };\nfunction f(q) { tools.launch(/^a/.exec(q)[0]); } // <-",
            "const tools = { launch(x) { return x; } };\nfunction f(q) { tools.launch(/^a/.exec(q)[0]); } // <-",
            "const a = b;\nconst b = a;\nfunction f(q) { a(/^a/.exec(q)[0]); } // <-",
            "function f(q) { return /^a/.exec(q)[0].trim().split('/'); } // <-",
            "function f(q, out) { out.push(String(/^a/.exec(q)[0])); } // <-",
        ],
    );
}

/// What makes a regular expression something else in ways that no name shows.
#[test]
fn a_changed_built_in_answers_nothing() {
    assert_all(
        None,
        &[
            "const re = /a/;\nre.__proto__ = cp;\nfunction f(q) { re.exec(q); } // <-",
            "Object.assign(RegExp.prototype, cp);\nfunction f(q) { /a/.exec(q); } // <-",
            "import sqlite3 from 'sqlite3';\nsqlite3.Database = Shell;\nconst db = new sqlite3.Database('a');\nfunction f(q) { db.exec(q); } // <-",
            // A field that a child class or a copied object gives another value.
            "class A { re = /a/; m(q) { this.re.exec(q); } } // <-\nObject.assign(new A(), { re: cp });",
        ],
    );
    let child = "class A { re = /a/; m(q: string) { return this.re.exec(q); } }
class B extends A { constructor(public re: any) { super(); } }
";
    let file = FileText::new("src/a.ts", child);
    assert_eq!(file.exec_receiver(RULE, 1), None, "{child}");
}

/// One condition less, and each of these would pass for a regular expression or a database.
#[test]
fn a_name_that_only_partly_stands_for_a_search_answers_nothing() {
    assert_all(
        None,
        &[
            "RegExp.prototype.execSync = execSync;\nfunction f(q) { /a/.execSync(q); } // <-",
            "function f({ re = /a/ }, q) { re.exec(q); } // <-",
            "for (RegExp of [Shell]) {}\nfunction f(q) { new RegExp('a').exec(q); } // <-",
            "function f(q) { for (let re of [/a/]) { re.exec(q); } } // <-",
            "function f(q) { for (const re in [/a/]) { re.exec(q); } } // <-",
            "function f(q) { for (const { re } of [/a/]) { re.exec(q); } } // <-",
            "function f(q) { use([/a/], (re) => re.exec(q)); } // <-",
            "function f(q) { [/a/].some(use, (re) => re.exec(q)); } // <-",
            "const N = use({ a: /a/ });\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/ };\nfunction f(q) { M.N.a.exec(q); } // <-",
            "let N = { a: /a/ };\nfor (N of [cp]) {}\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/, get a() { return cp; } };\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/, get 'a'() { return cp; } };\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/, get ['a']() { return cp; } };\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/, 'a'() { return cp; } };\nfunction f(q) { N.a.exec(q); } // <-",
            "const a = cp;\nconst N = { a: /a/, a };\nfunction f(q) { N.a.exec(q); } // <-",
            "const Database = require('better-sqlite3');\nlet db = new Database('a');\nfor (db of [cp]) {}\nfunction f(q) { db.exec(q); } // <-",
            // The other call on the line is a command under a name that does not say so.
            "import go from 'execa';\nfunction f(q) { go(/a/.exec(q)[0]); } // <-",
            "import { exec as go } from './tools';\nfunction f(q) { go(/a/.exec(q)[0]); } // <-",
            "const { go } = require('shelljs');\nfunction f(q) { go(/a/.exec(q)[0]); } // <-",
            "tools.go += exec;\nfunction f(q) { tools.go(/a/.exec(q)[0]); } // <-",
        ],
    );
    assert_all(
        Some(ExecReceiver::RegularExpression),
        &[
            // The same with nothing in doubt.
            "function f(q) { for (const re of [/a/]) { re.exec(q); } } // <-",
            "const N = { a: /a/, b };\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/, get b() { return cp; } };\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/ };\nuse({ a: cp });\nfunction f(q) { N.a.exec(q); } // <-",
            "const N = { a: /a/ };\nObject.assign(M, { b: cp });\nfunction f(q) { N.a.exec(q); } // <-",
            "Object.assign(M, { b: 1 });\nfunction f(q) { /a/.exec(q); } // <-",
        ],
    );
    let is_regex = |source: &str| FileText::new("src/a.ts", source).exec_receiver(RULE, 2);
    let typed = "function f(q: string, re: RegExp) { re.exec(q); }";
    let regex = Some(ExecReceiver::RegularExpression);
    assert_eq!(is_regex(&format!("interface Other {{}}\n{typed}")), regex);
    assert_eq!(is_regex(&format!("type RegExp = Shell;\n{typed}")), None);
    let kept = "class A { constructor(public other: any) {} re = /a/;\n m(q: string) { this.re.exec(q); } }";
    assert_eq!(is_regex(kept), regex);
}

/// `find("a")` of a list of jobs is no `find` of a database.
#[test]
fn a_find_by_a_text_is_no_query() {
    assert_all(
        None,
        &["function f(jobs, next) { jobs.find('a').exec(next); } // <-"],
    );
}

/// The rows of one call are one row, and those of two calls are two, also where the calls share a
/// line.
#[test]
fn two_commands_on_a_line_are_not_one() {
    for code in [
        "function f(q) {\n  cp.exec(q.a).stdout.pipe(cp.exec(\n    q.b).stdin);\n}",
        "function f(q) {\n  return Promise.all([exec(q.a), exec(\n    q.b)]);\n}",
        "function f(q) {\n  q.ok ? exec(`a ${q.a}`) : exec(\n    `b ${q.b}`);\n}",
    ] {
        let source = format!("{HEAD}{code}");
        let file = FileText::new("src/a.js", &source);
        let (first, second) = (file.command_call(RULE, 5), file.command_call(RULE, 6));
        assert_eq!(first, None, "either could be meant: {code}");
        assert!(second.is_some(), "{code}");
    }
    for code in [
        "function f(q) {\n  spawn(q.a,\n    [q.b], { shell: true });\n}",
        "function f(q) {\n  promisify(exec)(q.a,\n    [q.b], { shell: true });\n}",
        "function f(q) {\n  cp.exec.bind(cp)(q.a,\n    [q.b], { shell: true });\n}",
        "function f(q) {\n  spawn(/^a/.exec(q.a)[0],\n    [q.b], { shell: true });\n}",
    ] {
        let source = format!("{HEAD}{code}");
        let file = FileText::new("src/a.js", &source);
        let first = file.command_call(RULE, 5);
        assert!(first.is_some(), "{code}");
        assert_eq!(first, file.command_call(RULE, 6), "{code}");
    }
}
