//! Commands with a callback or options, `execSync`, and `spawn` and `execFile` with a shell: which
//! rows of the JavaScript command rule must stay, and which calls start no program.

use super::*;

const RULE: &str = "camerata.security.taint-command-injection-js";

fn unmark(marked: &str) -> (String, usize) {
    let line = marked
        .lines()
        .position(|l| l.contains("<-"))
        .expect("one marked line");
    (marked.replace(" // <-", ""), line + 1)
}

/// The answer for the line marked `<-`.
fn receiver(path: &str, marked: &str) -> Option<ExecReceiver> {
    let (source, line) = unmark(marked);
    FileText::new(path, &source).exec_receiver(RULE, line)
}

fn fit(marked: &str) -> Fit {
    let (source, line) = unmark(marked);
    FileText::new("src/a.js", &source).semgrep_row(RULE, line)
}

const FORMS: &[&str] = &[
    "function f(cmd, cb) { exec(cmd, cb); } // <-",
    "function f(cmd) { exec(cmd, { cwd: '/' }, () => {}); } // <-",
    "function f(cmd) { cp.exec(cmd, () => {}); } // <-",
    "function f(cmd) { execSync(cmd); } // <-",
    "function f(cmd) { return cp.execSync(cmd, { encoding: 'utf8' }).trim(); } // <-",
    "function f(cmd) { require('child_process').execSync(cmd); } // <-",
    "import { exec as go } from 'child_process';\nfunction f(cmd) { go(cmd, () => {}); } // <-",
    "import cp from 'child_process';\nconst { execSync: go } = cp;\nfunction f(cmd) { go(cmd); } // <-",
    "const go = promisify(cp.exec);\nfunction f(cmd) { return go(cmd, {}); } // <-",
    "function f(cmd) { return promisify(cp.exec)(cmd, {}); } // <-",
    "function f(cmd) { spawn(cmd, { shell: true }); } // <-",
    "function f(cmd) { cp.spawnSync('ls', [cmd], { shell: '/bin/bash' }); } // <-",
    "function f(cmd) { execFile('sh', ['-c', cmd], () => {}); } // <-",
    "function f(cmd) { execFileSync('cmd', ['/c', cmd]); } // <-",
    "import { spawn as go } from 'child_process';\nfunction f(cmd) { go('sh', ['-c', cmd]); } // <-",
];

#[test]
fn every_form_of_a_command_keeps_its_row() {
    for code in FORMS {
        assert_eq!(receiver("src/a.js", code), None, "{code}");
        assert_eq!(fit(code), Fit::Fault, "{code}");
    }
}

/// Ways to hide a command behind a search in a text, a database or a callback.
#[test]
fn nothing_beside_a_command_takes_its_row_away() {
    for code in [
        // 1. The command comes out of a search on the same line.
        "function f(q) { exec(/a/.exec(q)[0], () => {}); } // <-",
        "function f(q) { execSync(/a/.exec(q)[0]); } // <-",
        "function f(q) { spawn(/a/.exec(q)[0], { shell: true }); } // <-",
        "function f(q) { spawn('sh', ['-c', /a/.exec(q)[0]]); } // <-",
        // 2. The same on a line of its own.
        "function f(q) {\n  exec(\n    /a/.exec(q)[0], // <-\n    () => {},\n  );\n}",
        "function f(q) {\n  spawn('sh', [\n    '-c',\n    /a/.exec(q)[0], // <-\n  ]);\n}",
        // 3. With a function among the values that ends before that line, or stands on it.
        "function f(q, all) {\n  spawn('sh', [\n    '-c',\n    /a/.exec(all.map((a) => a.b)[0])[0], // <-\n  ]);\n}",
        "function f(q, all) {\n  go(\n    all.map((a) => a.b), // no command\n  );\n  exec(\n    all.map((a) => a.b)[0] +\n      /a/.exec(q)[0], // <-\n  );\n}",
        // 4. A search and a command one after the other.
        "function f(q) { /a/.exec(q); execSync(q); } // <-",
        "function f(q) { const m = /a/.exec(q); spawn(m[0], { shell: true }); } // <-",
        // 5. A regular expression has no `execSync`: the file gave it one somewhere.
        "const re = /a/;\nfunction f(q) { re.execSync(q); } // <-",
        // 6. A database gets the method of another module.
        "import * as SQLite from 'expo-sqlite';\nconst db = SQLite.openDatabaseSync('a');\ndb.execSync = require('child_process').execSync;\nfunction f(q) { db.execSync(q); } // <-",
        // 7. A database and a command on one line.
        "import Database from 'better-sqlite3';\nconst db = new Database('a');\nfunction f(q) { db.exec('x', () => {}); execSync(q); } // <-",
        // 8. The name of a callback with a text in it.
        "function f(callback) { cp.exec(callback); } // <-",
        "function f(callback) { runner.exec(callback); } // <-",
        "function f(callback) { exec(callback); } // <-",
        "function f(cb) { hooks.get('x').exec(cb); } // <-",
        "function f(cb) { require('child_process').exec(cb); } // <-",
        "function f(cb) { shell.find('.').exec(cb); } // <-",
        "function f(cb) { runners.find((r) => r.ok).exec(cb); } // <-",
        "function f(cb) { let q = User.find(); q = cp; q.exec(cb); } // <-",
        "function f({ cb }) { User.find().exec(cb); } // <-",
        "function f(cb) { cb = 'ls'; User.find().exec(cb); } // <-",
        // 9. More than a callback.
        "function f(cb) { User.find().exec(cb, {}); } // <-",
        "function f(cmd) { User.find().exec(cmd); } // <-",
        "function f(cb) { User.find().exec(...cb); } // <-",
        // 10. A callback and a command on one line.
        "function f(q, cb) { User.find().exec(cb); execSync(q); } // <-",
    ] {
        assert_eq!(receiver("src/a.js", code), None, "{code}");
    }
    for code in [
        "function f(callback: string) { User.find().exec(callback); } // <-",
        "function f(run: string | (() => string)) { cp.exec(run); } // <-",
        "function f(callback: Hook) { hooks.exec(callback); } // <-",
    ] {
        assert_eq!(receiver("src/a.ts", code), None, "{code}");
    }
}

#[test]
fn more_arguments_do_not_change_what_a_receiver_is() {
    for (code, wanted) in [
        (
            "const RE = /a/;\nfunction f(q) { return RE.exec(q, 1); } // <-",
            ExecReceiver::RegularExpression,
        ),
        // The search is inside the callback of a command, on a line of its own.
        (
            "function f(cmd) {\n  exec('ls', (error, out) => {\n    const m = /a/.exec(out); // <-\n    use(m);\n  });\n}",
            ExecReceiver::RegularExpression,
        ),
        (
            "import sqlite3 from 'sqlite3';\nconst db = new sqlite3.Database('a');\nfunction f(q) { db.exec(q, () => {}); } // <-",
            ExecReceiver::SqlDatabase,
        ),
        (
            "import * as SQLite from 'expo-sqlite';\nconst db = SQLite.openDatabaseSync('a');\nfunction f(q) { db.execSync(q); } // <-",
            ExecReceiver::SqlDatabase,
        ),
        (
            "import { openDatabaseSync } from 'expo-sqlite';\nfunction f(q) { openDatabaseSync('a').execSync(q); } // <-",
            ExecReceiver::SqlDatabase,
        ),
    ] {
        assert_eq!(receiver("src/a.js", code), Some(wanted), "{code}");
    }
}

#[test]
fn a_callback_alone_is_no_command() {
    for code in [
        "function f(id, cb) { User.findOne({ id }).exec(cb); } // <-",
        "function f(id, cb) { return this.users.find({ id }).sort('a').lean().exec(cb); } // <-",
        "function f(key, done) { client.multi().incr(key).expire(key, 9).exec(done); } // <-",
        "function f(id, callback) { const query = User.find({ id }); query.exec(callback); } // <-",
        "function f(id) { User.find({ id }).exec((error, all) => use(all)); } // <-",
    ] {
        assert_eq!(
            receiver("src/a.js", code),
            Some(ExecReceiver::OnlyACallback),
            "{code}"
        );
    }
    for code in [
        "function f(then: (error: Error) => void) { query.exec(then); } // <-",
        "function f(then?: Function) { query.exec(then); } // <-",
        "function f(id: string, cb: Callback<User>) { User.findById(id).exec(cb); } // <-",
    ] {
        assert_eq!(
            receiver("src/a.ts", code),
            Some(ExecReceiver::OnlyACallback),
            "{code}"
        );
    }
}

/// A number can't carry a command, whichever call runs it.
#[test]
fn a_number_in_a_command_is_correct_in_every_form() {
    for code in [
        "function f(pid) { exec(`kill ${Number(pid)}`, () => {}); } // <-",
        "function f(pid) { execSync('kill ' + parseInt(pid, 10)); } // <-",
        "function f(pid) { spawn(`kill ${Number(pid)}`, { shell: true }); } // <-",
        "function f(pid) { spawnSync('sh', ['-c', `kill ${Number(pid)}`]); } // <-",
        "function f(pid) { execFile('sh', ['-c', `kill ${Number(pid)}`], () => {}); } // <-",
        "function f(pid) { cp.execFileSync('kill', [Number(pid)], { shell: true }); } // <-",
    ] {
        assert!(matches!(fit(code), Fit::Correct(_)), "{code}");
    }
}

/// The row has followed a value to its line, so a fixed command there is not the one it names.
#[test]
fn a_fixed_command_does_not_answer_for_its_neighbour() {
    for code in [
        "function f(cmd) { exec('ls', () => go(cmd)); } // <-",
        "function f(cmd) {\n  exec('ls', () => {\n    go(cmd, { shell: true }); // <-\n  });\n}",
        "function f(cmd) { spawn('sh', ['-c', 'ls']); go(cmd); } // <-",
        "function f(cmd) { execSync('ls', { stdio: 'inherit' }); go(cmd); } // <-",
        "function f(cmd) { exec(`kill ${Number(cmd)}`); exec(cmd, () => {}); } // <-",
    ] {
        assert_eq!(fit(code), Fit::Fault, "{code}");
    }
}

/// The command and its arguments are one call. A command in its callback is another one.
#[test]
fn a_call_is_told_from_the_next_one() {
    let source = "import { exec as go } from 'child_process';
function f(cmd, folder) {
  spawn(
    cmd,
    [folder],
    { shell: true },
  );
  spawn(cmd, { shell: true });
  exec(cmd, (error, out) => {
    go(out, () => {});
    use(out);
  });
  exec(cmd, (error, out) => {
    cp.exec(out, () => {}); });
}
"; // The last command stands on the line on which the callback around it ends.
    let file = FileText::new("src/a.js", source);
    let call = |line| file.command_call(RULE, line);
    assert!(call(4).is_some());
    assert_eq!(call(4), call(5));
    let others = [call(4), call(8), call(9), call(10), call(13), call(14)];
    for (at, one) in others.iter().enumerate() {
        assert!(one.is_some() && !others[..at].contains(one), "{others:?}");
    }
    assert_eq!(call(11), None, "no command on the line");
    assert_eq!(
        file.command_call("camerata.security.taint-sql-injection-js", 4),
        None
    );
}
