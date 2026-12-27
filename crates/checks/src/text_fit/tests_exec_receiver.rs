//! `x.exec(value)`: which receivers start no program, and which rows must stay.

use super::*;

const RULE: &str = "camerata.security.taint-command-injection-js";

/// The answer for the line marked `<-`.
fn receiver(path: &str, marked: &str) -> Option<ExecReceiver> {
    let line = marked
        .lines()
        .position(|l| l.contains("<-"))
        .expect("one marked line");
    let source = marked.replace(" // <-", "");
    FileText::new(path, &source).exec_receiver(RULE, line + 1)
}

fn is_regex(path: &str, marked: &str) {
    assert_eq!(
        receiver(path, marked),
        Some(ExecReceiver::RegularExpression),
        "{marked}"
    );
}

fn stays(path: &str, marked: &str) {
    assert_eq!(receiver(path, marked), None, "{marked}");
}

#[test]
fn a_regular_expression_starts_no_program() {
    for code in [
        "function f(text) { return /ab+c/.exec(text); } // <-",
        "function f(text) { return /ab+c/gi.exec(text)?.[1]; } // <-",
        "function f(text) { return (/ab+c/).exec(text); } // <-",
        "function f(text) { return new RegExp('a', 'g').exec(text); } // <-",
        "function f(text, word) { return new RegExp(word).exec(text); } // <-",
        "function f(text) { return RegExp('a').exec(text); } // <-",
        "const RE = /ab/;\nfunction f(text) { return RE.exec(text); } // <-",
        "const RE = new RegExp('a');\nfunction f(text) { return RE.exec(text); } // <-",
        "let RE = /ab/;\nfunction f(text) { return RE.exec(text); } // <-",
        "var RE = /ab/;\nfunction f(text) { return RE.exec(text); } // <-",
        "export const RE = /ab/;\nexport function f(text) { return RE.exec(text); } // <-",
        "function f(text) { return RE.exec(text); } // <-\nconst RE = /ab/;",
        "const A = /ab/;\nconst B = A;\nconst f = (text) => B.exec(text); // <-",
        "function f(text) {\n  const re = /a/g;\n  let m;\n  while ((m = re.exec(text)) !== null) { // <-\n    use(m[0]);\n  }\n}",
        "function f(text) {\n  const re = /a/g;\n  re.lastIndex = 0;\n  return re.exec(text); // <-\n}",
        "function f(text) {\n  const re = /a/g;\n  return re.exec(\n    text // <-\n  );\n}",
        "const NAMES = { mail: /@/, zip: /^\\d+$/ };\nfunction f(text) { return NAMES.zip.exec(text); } // <-",
        "class P {\n  re = /a/;\n  m(text) { return this.re.exec(text); } // <-\n}",
        "class P {\n  re = /a/;\n  m(text) { return { found: [1].map(() => this.re.exec(text)) }; } // <-\n}",
        "class P {\n  #re = /a/;\n  m(text) { return this.#re.exec(text); } // <-\n}",
        "class P {\n  static RE = /a/;\n  m(text) { return P.RE.exec(text); } // <-\n}",
        "function f(text) {\n  for (const re of [/a/, /b/]) {\n    if (re.exec(text)) return true; // <-\n  }\n}",
        "const ALL = [/a/, /b/];\nfunction f(text) {\n  for (const re of ALL) {\n    if (re.exec(text)) return true; // <-\n  }\n}",
        "const ALL = [/a/, /b/];\nconst f = (text) => ALL.some((re) => re.exec(text)); // <-",
        // The same name is something else in another function.
        "function f(text) { const x = /a/; return x.exec(text); } // <-\nfunction g(x) { x.open(); }",
        // What every compiled module starts with.
        "Object.defineProperty(exports, '__esModule', { value: true });\nfunction f(text) { return /a/.exec(text); } // <-",
        // Other calls on the line that start nothing.
        "function f(text) { console.log(trim(/a/.exec(text)[0])); } // <-",
    ] {
        is_regex("src/a.js", code);
    }
    for code in [
        "const RE: RegExp = /ab/;\nfunction f(text: string) { return RE.exec(text); } // <-",
        "function f(re: RegExp, text: string) { return re.exec(text); } // <-",
        "const f = (text: string, re?: RegExp) => re!.exec(text); // <-",
        "const RE: RegExp = build('a');\nfunction f(text: string) { return RE.exec(text); } // <-",
        "const RE = /ab/ as const;\nfunction f(text: string) { return RE.exec(text); } // <-",
        "class P {\n  private readonly re = /a/;\n  m(text: string) { return this.re.exec(text); } // <-\n}",
        "class P {\n  private re: RegExp;\n  constructor() { this.re = /a/; }\n  m(text: string) { return this.re.exec(text); } // <-\n}",
    ] {
        is_regex("src/a.ts", code);
    }
}

#[test]
fn child_process_keeps_its_row_under_any_name() {
    for code in [
        "import cp from 'child_process';\nfunction f(cmd) { cp.exec(cmd); } // <-",
        "import * as cp from 'node:child_process';\nfunction f(cmd) { cp.exec(cmd); } // <-",
        "import { exec } from 'child_process';\nfunction f(cmd) { exec(cmd); } // <-",
        "import { exec as run } from 'child_process';\nfunction f(cmd) { run(cmd); } // <-",
        "const cp = require('child_process');\nfunction f(cmd) { cp.exec(cmd); } // <-",
        "const { exec: go } = require('child_process');\nfunction f(cmd) { go(cmd); } // <-",
        "function f(cmd) { require('child_process').exec(cmd); } // <-",
        "const { promisify } = require('util');\nconst go = promisify(require('child_process').exec);\nfunction f(cmd) { go(cmd); } // <-",
        "function f(cmd) { cp['exec'](cmd); } // <-",
        "function f(cmd) { shell.exec(cmd); } // <-",
        "function f(sh, cmd) { sh.exec(cmd); } // <-",
        "class R { m(cmd) { this.shell.exec(cmd); } } // <-",
        "import { sh } from './shell';\nfunction f(cmd) { sh.exec(cmd); } // <-",
    ] {
        stays("src/a.js", code);
    }
}

/// Ways to make a real command look like a search in a text.
#[test]
fn nothing_that_may_be_a_shell_passes_for_a_regular_expression() {
    const CP: &str = "const cp = require('child_process');\n";
    for code in [
        // 1. A parameter or an inner name hides the constant.
        "const re = /x/;\nfunction f(re, cmd) { re.exec(cmd); } // <-",
        "const re = /x/;\nfunction f(cmd) { const re = cp; re.exec(cmd); } // <-",
        "const re = /x/;\nfunction f({ re }, cmd) { re.exec(cmd); } // <-",
        "const re = /x/;\ntry { go(); } catch (re) { ((cmd) => re.exec(cmd))(a); } // <-",
        // 2. The name gets a second value, before the call, elsewhere or on one way only.
        "function f(cmd) { let r = /x/; r = cp; r.exec(cmd); } // <-",
        "function f(cmd, w) { let r = new RegExp('x'); if (w) { r = cp; } r.exec(cmd); } // <-",
        "let r = /x/;\nfunction set() { r = cp; }\nfunction f(cmd) { r.exec(cmd); } // <-",
        "function f(cmd) { var r = /x/; var r = cp; r.exec(cmd); } // <-",
        "function f(cmd) { let r = /x/; ({ r } = { r: cp }); r.exec(cmd); } // <-",
        "function f(cmd) { let r = /x/; [r] = [cp]; r.exec(cmd); } // <-",
        "function f(cmd) { let r = /x/; for (r of [cp]) {} r.exec(cmd); } // <-",
        "function f(cmd) { let r = /x/; r ||= cp; r.exec(cmd); } // <-",
        // 3. The object gets an `exec` of its own.
        "function f(cmd) { const p = /x/; p.exec = cp.exec; p.exec(cmd); } // <-",
        "function f(cmd) { const p = /x/; p['exec'] = cp.exec; p.exec(cmd); } // <-",
        "function f(cmd) { const p = /x/; const q = p; q.exec = cp.exec; p.exec(cmd); } // <-",
        "function f(cmd) { const p = /x/; Object.assign(p, cp); p.exec(cmd); } // <-",
        "function f(cmd) { const p = Object.assign(/x/, cp); p.exec(cmd); } // <-",
        "function f(cmd) { const p = /x/; Object.defineProperty(p, 'exec', { value: cp.exec }); p.exec(cmd); } // <-",
        "function f(cmd) { const p = /x/; Object.setPrototypeOf(p, cp); p.exec(cmd); } // <-",
        "RegExp.prototype.exec = cp.exec;\nfunction f(cmd) { /x/.exec(cmd); } // <-",
        // 4. Only one of two values is a regular expression.
        "function f(cmd, w) { const p = w ? /x/ : cp; p.exec(cmd); } // <-",
        "function f(cmd, w) { (w || /x/).exec(cmd); } // <-",
        "function f(cmd, r = /x/) { r.exec(cmd); } // <-",
        // 5. `RegExp` is not the language's.
        "class RegExp { exec(c) { cp.execSync(c); } }\nfunction f(cmd) { new RegExp('x').exec(cmd); } // <-",
        "function f(cmd, RegExp) { new RegExp('x').exec(cmd); } // <-",
        "globalThis.RegExp = Shell;\nfunction f(cmd) { new RegExp('x').exec(cmd); } // <-",
        "RegExp = Shell;\nfunction f(cmd) { new RegExp('x').exec(cmd); } // <-",
        // 6. The receiver only comes out of a regular expression or stands beside one.
        "function f(cmd) { /x/.exec('a').shell.exec(cmd); } // <-",
        "function f(cmd) { cp.exec(/x/.exec(cmd)[0]); } // <-",
        "function f(cmd) { /x/.exec(cmd); cp.exec(cmd); } // <-",
        "function f(cmd) { cp.execSync(/x/.exec(cmd)[0]); } // <-",
        "function f(cmd) {\n  cp.execSync('ls ' +\n    /x/.exec(cmd)[0]); // <-\n}",
        "import { exec as go } from 'child_process';\nfunction f(cmd) { go(/x/.exec(cmd)[0]); } // <-",
        // 7. A field that another class, another place or the caller sets.
        "class A { re = /x/; }\nclass B { constructor(re) { this.re = re; } m(cmd) { this.re.exec(cmd); } } // <-",
        "class A { re = /x/; set() { this.re = cp; } m(cmd) { this.re.exec(cmd); } } // <-",
        "class A { re = /x/; m(cmd) { this.re.exec(cmd); } } // <-\nconst a = new A();\na.re = cp;",
        "class A { re = /x/; m(cmd) { this.re.exec(cmd); } } // <-\nclass B extends A { re = cp; }",
        "class A { re = /x/; m(cmd) { this.re.exec(cmd); } } // <-\nclass B extends A { get re() { return cp; } }",
        "class A { re = /x/; constructor(o) { Object.assign(this, o); } m(cmd) { this.re.exec(cmd); } } // <-",
        "class A { re = /x/; constructor(k, v) { this[k] = v; } m(cmd) { this.re.exec(cmd); } } // <-",
        "class A { re = /x/; m() { return function (cmd) { this.re.exec(cmd); }; } } // <-",
        "class A { re = /x/; m(cmd, other) { other.re.exec(cmd); } } // <-",
        // 8. An object whose entry is replaced, spread over or named by a value.
        "const O = { a: /x/ };\nO.a = cp;\nfunction f(cmd) { O.a.exec(cmd); } // <-",
        "const O = { a: /x/, ...more };\nfunction f(cmd) { O.a.exec(cmd); } // <-",
        "const O = { a: /x/, ['a']: cp };\nfunction f(cmd) { O.a.exec(cmd); } // <-",
        "const O = { a: /x/, a: cp };\nfunction f(cmd) { O.a.exec(cmd); } // <-",
        "const O = { a: /x/, sh: cp };\nfunction f(cmd) { O.sh.exec(cmd); } // <-",
        "const O = { a: /x/ };\nfunction f(cmd, k) { O[k].exec(cmd); } // <-",
        // 9. A list that holds something else, or gets it later.
        "function f(cmd) { for (const r of [/x/, cp]) { r.exec(cmd); } } // <-",
        "const L = [/x/];\nL.push(cp);\nfunction f(cmd) { for (const r of L) { r.exec(cmd); } } // <-",
        "const L = [/x/];\nL[0] = cp;\nfunction f(cmd) { for (const r of L) { r.exec(cmd); } } // <-",
        "const L = [/x/];\nfill(L);\nfunction f(cmd) { L.some((r) => r.exec(cmd)); } // <-",
        "function f(cmd) { [/x/].reduce((r) => r.exec(cmd), cp); } // <-",
        "function f(cmd) { [/x/].some((a, r) => r.exec(cmd)); } // <-",
        // 10. A file that does not parse whole.
        "const re = /x/;\nfunction f(cmd) { re.exec(cmd); } // <-\nfunction (",
    ] {
        stays("src/a.js", &format!("{CP}{code}"));
    }
    // 11. A type that is only claimed, or is another one of the same name.
    for code in [
        "function f(cmd: string) { (cp as unknown as RegExp).exec(cmd); } // <-",
        "const p: RegExp = cp as any;\nfunction f(cmd: string) { p.exec(cmd); } // <-",
        "const p = cp as unknown as RegExp;\nfunction f(cmd: string) { p.exec(cmd); } // <-",
        "function f(r: RegExp | typeof cp, cmd: string) { r.exec(cmd); } // <-",
        "function f(r: RegExp, cmd: string) { r = cp as any; r.exec(cmd); } // <-",
        "import RegExp from './shell';\nfunction f(r: RegExp, cmd: string) { r.exec(cmd); } // <-",
        "interface RegExp { exec(c: string): void }\nfunction f(r: RegExp, cmd: string) { r.exec(cmd); } // <-",
        "class A { re: RegExp = /x/; set() { (this as any).re = cp; } m(cmd: string) { this.re.exec(cmd); } } // <-",
    ] {
        stays("src/a.ts", &format!("import * as cp from 'child_process';\n{code}"));
    }
}

#[test]
fn a_sqlite_client_runs_sql_and_no_program() {
    for code in [
        "import Database from 'better-sqlite3';\nconst db = new Database('a.db');\nfunction f(sql) { db.exec(sql); } // <-",
        "const Database = require('better-sqlite3');\nconst db = new Database('a.db');\nfunction f(sql) { db.exec(sql); } // <-",
        "import { DatabaseSync } from 'node:sqlite';\nfunction f(sql) { const db = new DatabaseSync('a'); db.exec(sql); } // <-",
        "import { Database } from 'bun:sqlite';\nconst db = new Database('a');\nfunction f(sql) { db.exec(sql); } // <-",
        "const sqlite3 = require('sqlite3');\nconst db = new sqlite3.Database('a');\nfunction f(sql) { db.exec(sql); } // <-",
        "import { open } from 'sqlite';\nasync function f(sql) { const db = await open({ filename: 'a' }); await db.exec(sql); } // <-",
        "import { PGlite } from '@electric-sql/pglite';\nconst db = new PGlite();\nfunction f(sql) { db.exec(sql); } // <-",
    ] {
        assert_eq!(
            receiver("src/a.js", code),
            Some(ExecReceiver::SqlDatabase),
            "{code}"
        );
    }
    // A database and a regular expression on one line: the database decides.
    assert_eq!(
        receiver(
            "src/a.js",
            "import Database from 'better-sqlite3';\nconst db = new Database('a');\nfunction f(q) { db.exec(/a/.exec(q)[0]); } // <-"
        ),
        Some(ExecReceiver::SqlDatabase)
    );
    for code in [
        "function f(db, sql) { db.exec(sql); } // <-",
        "import { db } from './db';\nfunction f(sql) { db.exec(sql); } // <-",
        "import Database from './database';\nconst db = new Database();\nfunction f(sql) { db.exec(sql); } // <-",
        "import Database from 'better-sqlite3';\nlet db = new Database('a');\ndb = require('child_process');\nfunction f(sql) { db.exec(sql); } // <-",
        "import Database from 'better-sqlite3';\nconst db = new Database('a');\nfunction f(db, sql) { db.exec(sql); } // <-",
        "import Database from 'better-sqlite3';\nconst db = new Database('a');\ndb.exec = require('child_process').exec;\nfunction f(sql) { db.exec(sql); } // <-",
        "import { Other } from 'bun:sqlite';\nconst db = new Other('a');\nfunction f(sql) { db.exec(sql); } // <-",
    ] {
        stays("src/a.js", code);
    }
}

#[test]
fn only_the_rule_for_commands_in_javascript_asks() {
    let source = "function f(text) { return /a/.exec(text); }\n";
    let file = FileText::new("src/a.js", source);
    assert!(file.exec_receiver(RULE, 1).is_some());
    for id in [
        "camerata.security.exec-injection-js",
        "camerata.security.taint-sql-injection-js",
        "camerata.security.taint-command-injection-python",
    ] {
        assert_eq!(file.exec_receiver(id, 1), None, "{id}");
    }
    assert_eq!(file.exec_receiver(RULE, 2), None, "no call on the line");
}
