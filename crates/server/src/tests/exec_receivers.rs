//! Shell commands in JavaScript through a whole inspection: the preview pass with the bundled Semgrep rule for
//! shell commands, the reading of the receiver, the merge and the exported report.
//!
//! Semgrep reports every line marked `// row` in [`FILES`], because `x` in `x.exec(value)` may be
//! `child_process` under any name. The first test hands the pass exactly these rows through a fake semgrep and
//! runs everywhere. The second runs the pinned semgrep over the same files where it is installed
//! and shows that the marks are what it really reports.

use std::path::Path;

use crate::pinned_tools::fixtures::FakeTools;

const REPO: &str = "acme/web";
const COMMAND_RULE: &str = "SEC-NO-COMMAND-INJECTION-1";
const COMMAND_CHECK: &str = "camerata.security.taint-command-injection-js";
const SQL_CHECK: &str = "camerata.security.taint-sql-injection-js";

/// The file that is written in Latin-1. Nobody can read it as text, so its rows stay.
const LATIN_1: &str = "src/latin.js";

/// Each file with what a client must read: `// row` is a row of semgrep, `command` and `sql` say
/// which finding it becomes. A plain `// row` (a search in a text) and `callback` make none, and
/// `again` belongs to the row above it.
const FILES: &[(&str, &str)] = &[
    (
        "src/parse.js",
        "const DATE = /^(\\d+)-(\\d+)$/;
const WORD = new RegExp('[a-z]+', 'g');
export function parse(text) {
  return DATE.exec(text); // row
}
export function first(text) {
  return /[a-z]+/i.exec(text); // row
}
export function words(text) {
  const found = [];
  let m;
  while ((m = WORD.exec(text)) !== null) found.push(m[0]); // row
  return found;
}
",
    ),
    (
        "src/price.ts",
        "export class Price {
  private readonly shape = /^\\d+(\\.\\d\\d)?$/;
  read(text: string) {
    return this.shape.exec(text); // row
  }
}
export function find(shape: RegExp, text: string) {
  return shape.exec(text); // row
}
",
    ),
    (
        "src/run.js",
        "import cp from 'node:child_process';
import { exec, exec as go } from 'child_process';
import { promisify } from 'util';
const old = require('child_process');
const run = promisify(exec);
const clean = /[a-z]+/;
export function one(name) {
  cp.exec('ls ' + name); // row command
}
export function two(name) {
  go(`ls ${name}`); // row command
}
export function three(name) {
  old.exec(name); // row command
}
export async function four(name) {
  await run(`ls ${name}`); // row command
}
export function five(shell, name) {
  shell.exec(name); // row command
}
export function six(clean, name) {
  clean.exec(name); // row command
}
export function seven(name) {
  let tool = /a/;
  tool = cp;
  tool.exec(name); // row command
}
export function eight(name) {
  const found = clean.exec(name); // row
  exec(found[0]); // row command
}
",
    ),
    (
        "src/store.js",
        "import Database from 'better-sqlite3';
const db = new Database('app.db');
export function wipe(table) {
  db.exec('DELETE FROM ' + table); // row sql
}
",
    ),
    (
        "src/forms.js",
        "import cp, { exec, execSync, spawn, execFile, spawn as start } from 'node:child_process';
import { promisify } from 'node:util';
const { execSync: now } = cp;
const runFile = promisify(execFile);
const quiet = { shell: true, stdio: 'ignore' };
export function one(name, done) { exec(name, done); } // row command
export function two(name) { exec(`ls ${name}`, { cwd: '/' }, () => {}); } // row command
export function three(name) { return cp.exec('ls ' + name, () => {}); } // row command
export function four(name) { return execSync(name).toString(); } // row command
export function five(name) { return cp.execSync(name, { encoding: 'utf8' }); } // row command
export function six(name) { return now(name); } // row command
export function seven(name) { return promisify(exec)(name, {}); } // row command
export function eight(name) { return spawn(name, { shell: true }); } // row command
export function nine(name) { return spawn('ls', [name], { shell: '/bin/bash' }); } // row command
export function ten(name) { return start(name, [], quiet); } // row command
export function eleven(name) { return runFile(name, [], { shell: true }); } // row command
export function twelve(name) { return spawn('sh', ['-c', name]); } // row command
export function thirteen(name) { return cp.execFileSync('/bin/bash', ['-lc', name]); } // row command
export function fourteen(name) { return spawn('docker', ['exec', 'web', 'sh', '-c', name]); } // row command
export function fifteen(name) { return spawn('cmd.exe', ['/d', '/c', 'dir', name]); } // row command
export function sixteen(name) {
  const given = ['-c', `ls ${name}`];
  return spawn('sh', given); // row command
}
export function seventeen(name) {
  return spawn('sh', [
    '-c',
    `ls ${/[a-z]+/.exec(name)[0]}`, // row command
  ]);
}
export function eighteen(name, folder) { return spawn(name, [folder], { shell: true }); } // row command
export function nineteen(name, folder) {
  return spawn(
    name, // row command
    [folder], // row again
    { shell: true },
  );
}
export function twenty(name) {
  exec(name, (error, out) => { // row command
    exec(name + out, () => {}); // row command
  });
}
",
    ),
    (
        "src/correct.js",
        "import cp, { exec, execSync, spawn, execFile } from 'node:child_process';
export function one(name, done) { exec('git status', done); }
export function two(name) { return execSync('git log', { cwd: name, input: name }); }
export function three(name) { return spawn('ls', [name], { stdio: 'inherit' }); }
export function four(name) { return execFile('ls', [name], { shell: false }, () => {}); }
export function five(name) { return spawn('npm run build', { shell: true, cwd: name }); }
export function six(name) { return spawn('sh', ['-c', 'ls \"$1\"', 'sh', name]); }
export function seven(name) { return spawn('sh', ['build.sh', name]); }
export function eight(name) { return cp.spawnSync('grep', ['-c', name]); }
export function nine(name) { return /[a-z]/.exec(name, 1); } // row
",
    ),
    // Calls beside a command. None of them runs the value, however close the name stands.
    (
        "src/neighbours.js",
        "import cp, { exec, execSync, spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
const build = (kind) => { execSync('make'); return kind; };
const parse = maker(/a/.exec('b')[0]);
const api = make({ exec: cp.exec });
export function one(name) { build(name); }
export function two(name) { parse(name); }
export function three(name) { api(name); }
export function four(name) { exec.on(name); execSync.mock(name); }
export function five(name) { expect(cp.execSync).toHaveBeenCalledWith(name); }
export function six(name) { exec('ls').stdout.pipe(name); }
export function seven(name) { promisify(exec)('ls').then(name); }
export function eight(name) { spawn('ls').stdin.write(name, { shell: true }); }
export function nine(name) { execFile('ls', [name], () => { spawn('npm x', { shell: true }); }); }
export function ten(name) { return spawn('./build.sh', ['-c', name]); }
export function eleven(name) { return spawn('ls', [name], { env: { shell: 'x' } }); }
export function twelve(name) {
  const given = ['-c', 'ls \"$1\"', 'sh', name];
  return spawn('sh', given);
}
",
    ),
    (
        "src/typed.ts",
        "import * as cp from 'node:child_process';
import { exec, spawn, type SpawnOptions } from 'node:child_process';
import { promisify } from 'node:util';
import legacy = require('child_process');
export function one(name: string) {
  cp
    .exec(name, () => {}); // row command
}
export function two(name?: string) { cp!.execSync(name!); } // row command
export function three(name: string) { return (cp as any).execSync(name as string); } // row command
export function four(name: string) { return (0, legacy.execSync)(name); } // row command
export function five(name: string) { return cp?.['execSync'](name); } // row command
export function six(name: string) { return new Promise((ok) => exec(name, ok)); } // row command
export function seven(name: string) {
  const given: SpawnOptions = {};
  given.shell = true;
  return spawn(name, [], given); // row command
}
export function eight(name: string) { return spawn('sh', ['-c', name] as const); } // row command
export async function nine(name: string) {
  const { exec: run } = await import('node:child_process');
  run(name, () => {}); // row command
}
export function ten(name: string) { exec<string>(name); } // row command
export async function eleven(name: string) { return await exec<string>(name); } // row command
export async function twelve(name: string) { await cp['exec']<string>(name); } // row command
export async function thirteen(name: string) { await promisify(cp.exec)<string>(name); } // row command
export async function fourteen(name: string) { await spawn<string>(name, { shell: true }); } // row command
export async function fifteen(name: string) { await spawn<string>('ls', [name]); }
export async function sixteen(name: string) { await promisify(cp.exec)<string>('ls'); }
",
    ),
    // Two commands that share a line, and a search that gives a command its text.
    (
        "src/beside.js",
        "import cp from 'node:child_process';
import { promisify } from 'node:util';
const tools = {};
tools.launch = promisify(cp.exec);
export function one(name, folder) {
  cp.exec(name).stdout.pipe(cp.exec( // row command
    folder).stdin); // row command
}
export function two(name) {
  tools.launch(/^[a-z]+/.exec(name)[0]); // row command
}
",
    ),
    (
        LATIN_1,
        "// Autor: J\u{fc}rgen
export function one(name) { cp.exec(name); } // row command
export function two(name) { spawn(name, { shell: true }); } // row command
",
    ),
    (
        "src/users.js",
        "export function find(id, done) {
  User.findOne({ id }).exec(done); // row callback
}
export function count(key, cb) {
  client.multi().incr(key).exec(cb); // row callback
}
",
    ),
];

fn write_files(dir: &Path) {
    for (path, text) in FILES {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().expect("a folder")).expect("folder");
        let bytes = if *path == LATIN_1 {
            text.chars()
                .map(|c| u8::try_from(u32::from(c)).expect("a letter of Latin-1"))
                .collect()
        } else {
            text.as_bytes().to_vec()
        };
        std::fs::write(at, bytes).expect("write");
    }
}

/// The lines whose mark `wanted` accepts, as `(path, line)`.
fn marked(wanted: &dyn Fn(&str) -> bool) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (path, text) in FILES {
        for (at, line) in text.lines().enumerate() {
            if line
                .split_once("// row")
                .is_some_and(|(_, k)| wanted(k.trim()))
            {
                out.push((path.to_string(), at + 1));
            }
        }
    }
    out.sort();
    out
}

/// The call with two values from outside on one line, which semgrep reports once for each.
const TWO_VALUES: &str = "spawn(name, [folder], { shell: true })";

fn sarif_of_the_marks() -> String {
    let twice = FILES.iter().filter_map(|(path, text)| {
        let at = text.lines().position(|line| line.contains(TWO_VALUES))?;
        Some((path.to_string(), at + 1))
    });
    let results: Vec<serde_json::Value> = marked(&|_| true)
        .into_iter()
        .chain(twice)
        .map(|(path, line)| {
            serde_json::json!({
                "ruleId": COMMAND_CHECK,
                "level": "error",
                "message": { "text": "Possible command injection" },
                "locations": [{ "physicalLocation": {
                    "artifactLocation": { "uri": path },
                    "region": { "startLine": line },
                } }],
            })
        })
        .collect();
    let late = serde_json::json!({
        "descriptor": { "id": "Timeout" },
        "level": "warning",
        "message": { "text": format!(
            "Timeout when running Users.a.tooling.{COMMAND_CHECK} on src/bundle.js:"
        ) },
    });
    let invocations = serde_json::json!([{
        "executionSuccessful": true,
        "toolExecutionNotifications": [late],
    }]);
    serde_json::json!({
        "version": "2.1.0",
        "runs": [{ "results": results, "invocations": invocations }],
    })
    .to_string()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_reports_shells_and_no_searches_in_a_text() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_files(dir.path());
    let sources = [(REPO.to_string(), dir.path().to_path_buf())];
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    // A rule of the corpus that semgrep runs for: the whole bundled rule set runs with it.
    let mut set = camerata_rules::RuleSet::default();
    let mut rule = corpus
        .get_by_id(COMMAND_RULE)
        .expect("the rule is in the corpus")
        .clone();
    rule.enforcement = camerata_rules::EnforcementKind::Mechanical;
    rule.sources = vec![camerata_rules::RuleSource {
        url: "https://cwe.mitre.org/data/definitions/78.html".to_string(),
        title: "CWE-78".to_string(),
        linter: Some("semgrep".to_string()),
        relevance: None,
    }];
    set.push(rule);
    let tools = FakeTools::with_semgrep_sarif(&sarif_of_the_marks());
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    crate::merge_scan_preview(
        &mut report,
        &sources,
        &[crate::onboard::SelectedRule {
            id: COMMAND_RULE.to_string(),
            directive: "no value in a shell command".to_string(),
            repos: Vec::new(),
        }],
        Some(&set),
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        &crate::onboard::scope::ScanScope::none(),
        &tools.env,
    )
    .await
    .expect("no provisioning stop");

    let places = |check: &str| {
        let mut found: Vec<(String, usize)> = report
            .findings
            .iter()
            .filter(|f| f.rule_id == check)
            .map(|f| (f.path.clone(), f.line))
            .collect();
        found.sort();
        found
    };
    assert_eq!(places(COMMAND_CHECK), marked(&|kind| kind == "command"));
    assert_eq!(places(SQL_CHECK), marked(&|kind| kind == "sql"));
    assert_eq!(
        report.findings.len(),
        marked(&|kind| kind == "command" || kind == "sql").len(),
        "{:#?}",
        report.findings
    );
    for row in &report.findings {
        assert_eq!(row.severity, "high", "{row:?}");
        assert!(!row.needs_review, "{row:?}");
    }

    // What makes no row is counted, so the reading can be checked.
    let searches = marked(&|kind| kind.is_empty()).len();
    let callbacks = marked(&|kind| kind == "callback").len();
    let note = report
        .coverage_notes
        .iter()
        .find(|n| n.tool == crate::scan_tools::RULE_TEXT_NOTE_TOOL)
        .expect("a note on the places left out");
    assert_eq!(
        note.message,
        format!(
            "{} places that semgrep `{COMMAND_CHECK}` reported left out, because `exec` of a \
             regular expression searches a text and starts no program ({searches}); `exec` that \
             gets only a callback sends a query and starts no program ({callbacks}).",
            searches + callbacks
        )
    );

    // A file on which the check ran out of time looks like a clean one, so the client is told.
    let late: Vec<_> = report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == crate::scan_tools::UNFINISHED_CHECK_NOTE_TOOL)
        .collect();
    assert_eq!(late.len(), 1, "{:#?}", report.coverage_notes);
    assert_eq!(late[0].repo.as_deref(), Some(REPO));
    assert_eq!(
        late[0].message,
        "The Semgrep check taint-command-injection-js ran out of time and did not finish on \
         src/bundle.js. A problem of its kind in there may be missing from this report."
    );
    for repo_count in [1, 2] {
        let told =
            crate::report_export::tool_coverage_disclosures(&report.coverage_notes, repo_count);
        assert!(
            told.iter().any(|line| line.ends_with(&late[0].message)),
            "{told:#?}"
        );
    }
    assert!(
        !report.coverage_notes.iter().any(|n| n.tool == "semgrep"),
        "semgrep did run: {:#?}",
        report.coverage_notes
    );

    // The report that a client reads.
    let dispositions = std::collections::HashMap::new();
    let json = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.clone().seal(), &dispositions),
        Some(&corpus),
        &crate::report_export::ReportOptions::default(),
    );
    let text = serde_json::to_string(&json.curated_findings).expect("serializes");
    for (path, _) in FILES {
        let is_reported = marked(&|kind| kind == "command" || kind == "sql")
            .iter()
            .any(|(at, _)| at == path);
        assert_eq!(text.contains(path), is_reported, "{path}: {text}");
    }
}

/// A `pattern-regex` reads the file as text, and Semgrep finds nothing with it in a file with one
/// letter that is not UTF-8. So it may stand only over the calls that name the method by a text
/// (`cp["exec"](command)`), which need it.
#[test]
fn the_command_rule_reads_plain_calls_in_a_file_of_any_encoding() {
    let rules = include_str!("../../assets/semgrep-rules/taint-security.yml");
    let rule = rules
        .split("\n  - id: ")
        .find(|rule| rule.starts_with(COMMAND_CHECK))
        .expect("the rule");
    let depth = |line: &str| line.len() - line.trim_start().len();
    let lines: Vec<&str> = rule.lines().collect();
    let mut under_a_filter: Vec<&str> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("- pattern-regex:") {
            let rest = lines[at + 1..].iter();
            under_a_filter.extend(
                rest.take_while(|other| depth(other) >= depth(line))
                    .filter(|other| other.contains("- pattern: "))
                    .copied(),
            );
        }
    }
    assert_eq!(under_a_filter.len(), 12, "{under_a_filter:#?}");
    for pattern in under_a_filter {
        assert!(
            pattern.contains("- pattern: $CP[\"") || pattern.contains("- pattern: (await $CP[\""),
            "{pattern}"
        );
    }
}

/// TypeScript's `await exec<string>(command)` reaches Semgrep as `(await exec)(command)`, so every
/// call that the rule names needs that form beside it. This reads the rule only, so it holds where
/// the pinned semgrep is not installed.
#[test]
fn the_command_rule_reads_every_call_with_a_type_argument() {
    let rules = include_str!("../../assets/semgrep-rules/taint-security.yml");
    let rule = rules
        .split("\n  - id: ")
        .find(|rule| rule.starts_with(COMMAND_CHECK))
        .expect("the rule");
    let has = |pattern: &str| {
        rule.lines()
            .any(|line| line.trim() == format!("- pattern: {pattern}"))
    };
    let mut wanted = Vec::new();
    for (names, arguments) in [
        (["exec", "execSync"].as_slice(), "($QUERY, ...)"),
        (
            ["spawn", "spawnSync", "execFile", "execFileSync"].as_slice(),
            "(...)",
        ),
    ] {
        for name in names {
            for called in [
                name.to_string(),
                format!("$CP.{name}"),
                format!("$CP[\"{name}\"]"),
            ] {
                wanted.push((called, arguments));
            }
        }
        // The two that take a callback are the ones that `promisify` turns into a promise.
        for name in names.iter().filter(|n| matches!(**n, "exec" | "execFile")) {
            for of in [name.to_string(), format!("$CP.{name}")] {
                wanted.push((format!("promisify({of})"), arguments));
                wanted.push((format!("$UTIL.promisify({of})"), arguments));
            }
        }
    }
    assert_eq!(wanted.len(), 26);
    for (called, arguments) in wanted {
        assert!(has(&format!("{called}{arguments}")), "{called}");
        assert!(
            has(&format!("(await {called}){arguments}")),
            "await {called}"
        );
    }
}

/// The marks are what the pinned semgrep reports with the bundled rules. Skips where it is not
/// installed; nothing is installed or written into the tooling folder.
#[tokio::test]
async fn live_semgrep_reports_every_marked_line() {
    let installed = crate::pinned_tools::ToolEnv::product()
        .ok()
        .filter(crate::pinned_tools::semgrep_is_installed);
    let Some(tools) = installed else {
        eprintln!("skipping live_semgrep_reports_every_marked_line: no pinned semgrep here");
        return;
    };
    let dir = tempfile::tempdir().expect("tempdir");
    write_files(dir.path());
    let home = tempfile::tempdir().expect("tempdir");
    let rules = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/semgrep-rules");
    let out = tokio::process::Command::new(crate::pinned_tools::semgrep_bin(&tools.tooling))
        .args([
            "--sarif",
            "--metrics=off",
            "--disable-nosem",
            "--no-git-ignore",
        ])
        .args(["--config", rules.to_str().expect("utf8"), "--quiet", "."])
        .current_dir(dir.path())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("SEMGREP_SETTINGS_FILE", home.path().join("settings.yml"))
        .env("SEMGREP_LOG_FILE", home.path().join("semgrep.log"))
        .env(
            camerata_core::semgrep_env::SEMGREP_VERSION_CHECK_ENV,
            camerata_core::semgrep_env::SEMGREP_VERSION_CHECK_OFF,
        )
        .output()
        .await
        .expect("semgrep starts");
    let rows = crate::scan_tools::parse_sarif(
        REPO,
        crate::scan_tools::ScanTool::Semgrep,
        &String::from_utf8_lossy(&out.stdout),
    )
    .expect("SARIF");
    let mut found: Vec<(String, usize)> = rows
        .iter()
        .filter(|f| f.rule_id == COMMAND_CHECK)
        .map(|f| (f.path.clone(), f.line))
        .collect();
    found.sort();
    found.dedup();
    assert_eq!(found, marked(&|_| true));
}
