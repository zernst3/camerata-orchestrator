use std::path::Path;

use super::*;
use crate::scan_tools::unfinished_checks_of;

const RULES: &str = "Users.a.tooling.semgrep-rules.camerata.security.";

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    std::fs::write(path, text).expect("write");
}

/// What a record with these files read, functions given up on and errors is told as, after a run
/// that was given the files of up to `read_up_to` bytes.
fn told_of(
    dir: &Path,
    read: &[&str],
    given_up: &[(&str, &str)],
    errors: serde_json::Value,
    read_up_to: usize,
) -> Vec<String> {
    let timeouts: Vec<_> = given_up
        .iter()
        .map(|(file, message)| {
            serde_json::json!({
                "error_type": "Fixpoint timeout",
                "severity": "warn",
                "message": message,
                "location": { "path": file, "start": {}, "end": {} },
            })
        })
        .collect();
    let record = serde_json::json!({
        "version": "1.185.0",
        "results": [],
        "errors": errors,
        "paths": { "scanned": read },
        "time": { "rules": [], "fixpoint_timeouts": timeouts },
    });
    let out = tempfile::tempdir().expect("tempdir");
    write(out.path(), "record.json", &record.to_string());
    let record = Record::read(&out.path().join("record.json")).expect("a whole record");
    let is_reported = |path: &str| !path.starts_with("dist/");
    let notes = not_looked_at(dir, &record, read_up_to as u64, is_reported).notes;
    notes.into_iter().map(|n| n.message).collect()
}

fn told(dir: &Path, read: &[&str], given_up: &[(&str, &str)]) -> Vec<String> {
    told_of(dir, read, given_up, serde_json::json!([]), MAX_FILE_BYTES)
}

fn stopped_at(file: &str, tries: usize, check: &str) -> String {
    format!(
        "Fixpoint timeout while performing taint analysis at {file}:1:0 [rules: {tries}, first: \
         {RULES}{check}]"
    )
}

/// The checks for JavaScript that follow values.
const FOLLOWING: [&str; 6] = [
    "taint-command-injection-js",
    "taint-log-pii-js",
    "taint-log-secret-js",
    "taint-open-redirect-js",
    "taint-sql-injection-js",
    "taint-xss-js",
];

/// The list of endings and the rule files say the same languages, so no file of a language with a
/// check can be left out of the comparison.
#[test]
fn every_language_of_a_bundled_check_has_its_files() {
    let checks = bundled_checks();
    assert!(checks.len() > 50, "{}", checks.len());
    let of_checks: BTreeSet<&str> = checks
        .iter()
        .flat_map(|c| c.languages.iter().map(String::as_str))
        .collect();
    let of_files: BTreeSet<&str> = LANGUAGES.iter().map(|(_, l)| *l).collect();
    assert_eq!(of_checks, of_files);
    for check in &checks {
        assert!(!check.languages.is_empty(), "{}", check.name);
        assert_eq!(check.follows_values, check.name.starts_with("taint-"));
    }
    let js = names(&checks, |c| {
        speaks(c, Some("javascript")) && c.follows_values
    });
    assert_eq!(js, FOLLOWING);
}

#[test]
fn a_file_that_semgrep_did_not_open_is_named_with_the_checks_for_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    for name in [
        "src/a.js",
        "src/b.mts",
        "src/c.go",
        "src/d.md",
        "dist/e.js",
        ".git/f.js",
        "src/G.JS",
    ] {
        write(dir.path(), name, "x\n");
    }
    let big = "x\n".repeat(MAX_FILE_BYTES / 2 + 1);
    write(dir.path(), "src/too-big.js", &big);
    write(dir.path(), "src/at-the-limit.js", &big[2..]);
    let read = ["src/a.js", "src/at-the-limit.js"];
    let told = told(dir.path(), &read, &[]);
    assert_eq!(told.len(), 2, "one for each language: {told:#?}");
    let looked = |path: &str| {
        let all = told.iter().filter(|m| m.contains(path));
        let one: Vec<_> = all.collect();
        assert_eq!(one.len(), 1, "{path}: {told:#?}");
        one[0].clone()
    };
    assert!(looked("src/c.go").contains("taint-sql-injection-go"));
    let of_js = looked("src/b.mts");
    assert!(of_js.contains(" did not look at src/G.JS, src/b.mts. A problem of their kind"));
    for check in FOLLOWING {
        assert!(of_js.contains(check), "{of_js}");
    }
    assert!(!of_js.contains("-go"), "{of_js}");
    let told = told.concat();
    for quiet in [
        "src/a.js",
        "d.md",
        "dist/",
        ".git",
        "too-big",
        "at-the-limit",
    ] {
        assert!(!told.contains(quiet), "{quiet}: {told}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_no_file_that_was_left_out() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "a.js", "x\n");
    std::os::unix::fs::symlink(dir.path().join("a.js"), dir.path().join("b.js")).expect("link");
    assert_eq!(told(dir.path(), &["a.js"], &[]), Vec::<String>::new());
}

/// With one try the named check is the only one. With more, Semgrep names the first and counts, so
/// the others that follow values are told as what they are: open.
#[test]
fn a_check_that_gave_up_on_a_function_is_named_and_the_others_are_open() {
    let dir = tempfile::tempdir().expect("tempdir");
    let one = stopped_at("src/one.js", 1, "taint-xss-js");
    let notes = told(
        dir.path(),
        &[],
        &[("src/one.js", &one), ("dist/x.js", &one)],
    );
    assert_eq!(
        notes,
        [
            "The Semgrep check taint-xss-js did not finish on every function in src/one.js. A \
             problem of its kind in there may be missing from this report."
        ]
    );

    let more = [
        stopped_at("src/two.js", 3, "taint-xss-js"),
        stopped_at("src/two.js", 1, "taint-log-pii-js"),
    ];
    let more: Vec<_> = more.iter().map(|m| ("src/two.js", m.as_str())).collect();
    let notes = told(dir.path(), &[], &more);
    assert_eq!(
        notes,
        [
            "The Semgrep check taint-log-pii-js did not finish on every function in src/two.js. A \
             problem of its kind in there may be missing from this report.",
            "The Semgrep check taint-xss-js did not finish on every function in src/two.js. A \
             problem of its kind in there may be missing from this report.",
            "The Semgrep checks taint-command-injection-js, taint-log-secret-js, \
             taint-open-redirect-js, taint-sql-injection-js may not have finished on every \
             function in src/two.js. A problem of their kind in there may be missing from this \
             report.",
        ]
    );
}

/// Without a check, the step before all of them ended early.
#[test]
fn a_function_given_up_on_without_a_check_leaves_every_check_of_the_language_open() {
    let dir = tempfile::tempdir().expect("tempdir");
    let message = "Fixpoint timeout while performing svalue-propagation at a.py:1:0";
    let notes = told(dir.path(), &[], &[("a.py", message)]);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    for check in names(&bundled_checks(), |c| speaks(c, Some("python"))) {
        assert!(notes[0].contains(&check), "{check}: {notes:#?}");
    }
    assert!(!notes[0].contains("-js"), "{notes:#?}");
}

#[test]
fn a_note_on_several_checks_gives_each_of_them_back() {
    let note = |message: &str| CoverageNote {
        tool: crate::scan_tools::UNFINISHED_CHECK_NOTE_TOOL.to_string(),
        message: message.to_string(),
        repo: None,
        tool_failed: false,
    };
    let several = notes_of(&BTreeMap::from([(
        Gap::NotOpened(vec!["a-js".to_string(), "b-js".to_string()]),
        BTreeSet::from(["src/a. b.mts".to_string(), "c, d.mts".to_string()]),
    )]));
    let note = note(&several[0].message);
    let expected = (
        vec!["a-js", "b-js"],
        "did not look at c, d.mts, src/a. b.mts",
    );
    assert_eq!(unfinished_checks_of(&note), Some(expected));
}

/// A file that Semgrep could read nothing of stands in its list of files read. Its rules had
/// nothing to look at. One with a mistake in one place was read around it.
#[test]
fn a_file_that_could_not_be_read_at_all_is_named_with_the_checks_for_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let files = [
        "src/a.rb",
        "src/b.rb",
        "src/c.rb",
        "dist/d.rb",
        "src/e.rb",
        "bin/tool",
    ];
    for name in files {
        write(dir.path(), name, "x\n");
    }
    // As Semgrep 1.185.0 writes them.
    let errors = serde_json::json!([
        { "code": 3, "level": "warn", "type": "Syntax error", "path": "src/a.rb", "message": "m" },
        { "code": 3, "type": ["PartialParsing", [{ "path": "src/b.rb" }]], "path": "src/b.rb" },
        { "code": 2, "type": "Timeout", "rule_id": format!("{RULES}taint-sql-injection-ruby"),
          "path": "src/c.rb" },
        { "code": 3, "type": "Syntax error", "path": "dist/d.rb" },
        { "code": 3, "type": "Lexical error", "path": "src/e.rb" },
        { "code": 2, "type": "Fatal error" },
    ]);
    let told = told_of(dir.path(), &files, &[], errors, MAX_FILE_BYTES);
    assert_eq!(told.len(), 1, "{told:#?}");
    let list = " could read nothing of src/a.rb, src/e.rb. A problem of their kind";
    assert!(told[0].contains(list), "{told:#?}");
    for check in names(&bundled_checks(), |c| speaks(c, Some("ruby"))) {
        assert!(told[0].contains(&check), "{check}: {told:#?}");
    }
    assert!(!told[0].contains("-js"), "{told:#?}");
    // A script without an ending may be of any language.
    let errors = serde_json::json!([{ "type": "Syntax error", "path": "bin/tool" }]);
    let told = told_of(dir.path(), &files, &[], errors, MAX_FILE_BYTES);
    for check in bundled_checks() {
        assert!(told[0].contains(&check.name), "{}: {told:#?}", check.name);
    }
}

/// Semgrep calls a file read in part too when the part it lacks is all of it.
#[test]
fn a_file_whose_missing_part_is_all_of_it_was_not_read_at_all() {
    let span = |from: (usize, usize), to: (usize, usize)| Span {
        start: Position {
            line: from.0,
            col: from.1,
        },
        end: Position {
            line: to.0,
            col: to.1,
        },
    };
    let text = b"# a comment\n\nclass A\n  def x(\nend\n\n";
    assert!(!has_code_beside(text, &[span((3, 1), (5, 4))]));
    assert!(!has_code_beside(
        text,
        &[span((3, 1), (4, 9)), span((5, 1), (5, 4))]
    ));
    assert!(!has_code_beside(text, &[span((1, 1), (7, 1))]));
    for a_part in [
        span((3, 2), (5, 4)),
        span((3, 1), (5, 3)),
        span((4, 1), (5, 4)),
        span((3, 1), (4, 9)),
    ] {
        assert!(has_code_beside(text, &[a_part]));
    }
    assert!(has_code_beside(text, &[]));

    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "src/all.rb", "def x(\n");
    write(dir.path(), "src/some.rb", "eval(a)\ndef x(\n");
    let error = |file: &str, line: usize| {
        serde_json::json!({ "type": ["PartialParsing", []], "path": file, "spans": [
            { "file": file, "start": { "line": line, "col": 1, "offset": 0 },
              "end": { "line": line, "col": 7, "offset": 6 } },
        ] })
    };
    let errors = serde_json::json!([error("src/all.rb", 1), error("src/some.rb", 2)]);
    let read = ["src/all.rb", "src/some.rb"];
    let told = told_of(dir.path(), &read, &[], errors, MAX_FILE_BYTES);
    assert_eq!(told.len(), 1, "{told:#?}");
    assert!(
        told[0].contains(" could read nothing of src/all.rb. "),
        "{told:#?}"
    );
}

/// What stands before the code in a file is no code either: a mark, and a comment of any kind, also
/// one whose lines have no sign.
#[test]
fn a_mark_and_a_comment_before_the_missing_part_are_no_code() {
    let rest = |line: usize, col: usize| {
        let start = Position { line, col };
        let end = Position { line: 99, col: 1 };
        [Span { start, end }]
    };
    for (start, at) in [
        ("\u{feff}", (1, 4)),
        ("\u{feff}# a comment\n", (2, 1)),
        ("=begin\nany text\n=end\n", (4, 1)),
        ("\"\"\"any text\nmore\n\"\"\"\n", (4, 1)),
        ("'''any text'''\n", (2, 1)),
        ("/*\nany text\n*/ ", (3, 4)),
        ("/* any text */\n// more\n\n# more\n", (5, 1)),
        ("/*\r\n * any text\r\n */\r\n", (4, 1)),
    ] {
        let missing = rest(at.0, at.1);
        let text = format!("{start}def x(\n").into_bytes();
        assert!(!has_code_beside(&text, &missing), "{start:?}");
        assert!(has_code_beside(&text, &[]), "{start:?}");
    }
    for code in [
        "/* a */ f()\n",
        "\"\"\"a\"\"\"\nf()\n",
        "=begin\n=end\nf\n",
        "=b\n",
    ] {
        assert!(has_code_beside(code.as_bytes(), &[]), "{code:?}");
    }
    assert!(!has_code_beside(b"/* never closed\nf()\n", &[]));
    // Semgrep 1.185.0 gives the end of a part in bytes, also after signs of several.
    for (after, is_code) in [("", false), (" f", true)] {
        let start = Position { line: 1, col: 1 };
        let end = Position { line: 1, col: 19 };
        let line = format!("x = = )) (( \"äö\"{after}\n");
        let left = has_code_beside(line.as_bytes(), &[Span { start, end }]);
        assert_eq!(left, is_code, "{line}");
    }
    // Only at the start of the file is it a mark.
    let later = "\n\u{feff}def x(\n";
    assert!(has_code_beside(later.as_bytes(), &rest(2, 4)));
}

/// Semgrep can read nothing in UTF-16 and often does not say so.
#[test]
fn a_file_in_utf_16_was_not_read_at_all() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "src/a.cs", "class A { }\n");
    let units = || "\u{feff}class B { }\n".encode_utf16();
    let little: Vec<u8> = units().flat_map(u16::to_le_bytes).collect();
    let big: Vec<u8> = units().flat_map(u16::to_be_bytes).collect();
    std::fs::write(dir.path().join("src/b.cs"), little).expect("write");
    std::fs::write(dir.path().join("src/c.cs"), big).expect("write");
    let told = told(dir.path(), &["src/a.cs", "src/b.cs", "src/c.cs"], &[]);
    assert_eq!(told.len(), 1, "{told:#?}");
    let what = "-csharp could read nothing of src/b.cs, src/c.cs. ";
    assert!(told[0].contains(what), "{told:#?}");
}

/// After a run that left the large files out, they are told as that, and the others as before.
#[test]
fn a_large_file_that_was_left_out_for_its_time_is_named_so() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "src/at-the-limit.js", &"x".repeat(100));
    write(dir.path(), "src/over.js", &"x".repeat(101));
    write(dir.path(), "src/a.vue", "x");
    let mut told = told_of(dir.path(), &[], &[], serde_json::json!([]), 100);
    told.sort();
    assert_eq!(told.len(), 2, "{told:#?}");
    assert!(told[0].contains("-js did not look at src/a.vue, src/at-the-limit.js. "));
    assert!(told[1].contains("-js ran out of time and did not look at src/over.js. "));
}

/// A run that does not say what it read is a run that failed, not one that read everything.
#[test]
fn a_run_without_a_whole_record_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let record = dir.path().join("record.json");
    let read = || Record::read(&record);
    assert!(read().is_err(), "there is none");
    for part in [
        "",
        "{}",
        r#"{"paths":{"scanned":[]},"errors":[]}"#,
        r#"{"paths":{"scanned":[]},"errors":[],"time":{}}"#,
        r#"{"paths":{},"errors":[],"time":{"fixpoint_timeouts":[]}}"#,
        r#"{"paths":{"scanned":[]},"time":{"fixpoint_timeouts":[]}}"#,
    ] {
        std::fs::write(&record, part).expect("write");
        assert!(read().is_err(), "{part}");
    }
    let whole = r#"{"paths":{"scanned":[]},"errors":[],"time":{"fixpoint_timeouts":[]}}"#;
    std::fs::write(&record, whole).expect("write");
    assert!(read().expect("whole").paths.scanned.is_empty());
}

/// Our ignore file stands in the private copy only, and the record is never in the folder that is
/// inspected.
#[test]
fn nothing_is_written_outside_the_private_copy() {
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/a.js", "x\n");
    let_our_lists_decide(client.path()).expect("nothing to do");
    let record = record_file(client.path()).expect("a place");
    assert!(!record.path.starts_with(client.path()));
    let folder = record.path.parent().expect("a folder").to_path_buf();
    drop(record);
    assert!(!folder.exists(), "it is removed again");
    assert!(!client.path().join(IGNORE_FILE).exists());

    let state = tempfile::tempdir().expect("tempdir");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let rels = ["src/a.js".to_string()];
    let mut copy =
        crate::scan_mirror::Mirror::build_blocking(client.path(), &rels, &run, "r", &|_| None)
            .expect("the copy");
    let_our_lists_decide(copy.path()).expect("write");
    assert!(copy.path().join(IGNORE_FILE).is_file());
    // A folder of the client's that has this name stays as it is.
    std::fs::remove_file(copy.path().join(IGNORE_FILE)).expect("removed");
    write(copy.path(), ".semgrepignore/a.js", "x\n");
    let_our_lists_decide(copy.path()).expect("nothing to do");
    assert!(copy.path().join(".semgrepignore/a.js").is_file());
    let record = record_file(copy.path()).expect("a place");
    std::fs::write(&record.path, "{}").expect("write");
    std::fs::write(record.temp.join("files"), "src/a.js").expect("write");
    for written in [&record.path, &record.temp] {
        assert!(!written.starts_with(copy.path()) && written.starts_with(copy.run_root()));
    }
    copy.remove_now().expect("removed");
    assert!(!run.exists(), "both go with the copy");
}

/// A run of the real Semgrep on the private copy of `client`: the files with a row of `check`, and
/// the notes.
async fn real_run(semgrep: &Path, client: &Path, run: &Path, check: &str) -> (Vec<String>, String) {
    let rels: Vec<String> = code_in(client).into_keys().collect();
    let copy = crate::scan_mirror::Mirror::build_blocking(client, &rels, run, "r", &|_| None)
        .expect("the copy");
    let rules = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/semgrep-rules");
    let_our_lists_decide(copy.path()).expect("write");
    let record = record_file(copy.path()).expect("a place");
    let args = crate::scan_tools::invoke::semgrep_args(
        &rules.to_string_lossy(),
        &record.path,
        MAX_FILE_BYTES as u64,
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let program = semgrep.to_string_lossy();
    let (out, _, err) =
        crate::scan_tools::invoke::run_capture_stdout(copy.path(), &program, &args, None)
            .await
            .expect("semgrep starts");
    let rows =
        crate::scan_tools::parse_sarif("acme/web", crate::scan_tools::ScanTool::Semgrep, &out)
            .unwrap_or_else(|e| panic!("{e}: {err}"));
    let found: BTreeSet<String> = rows
        .into_iter()
        .filter(|f| f.rule_id == format!("camerata.security.{check}"))
        .map(|f| f.path)
        .collect();
    let record = Record::read(&record.path).expect("the record");
    let notes = not_looked_at(copy.path(), &record, MAX_FILE_BYTES as u64, |_| true).notes;
    let notes: Vec<String> = notes.into_iter().map(|n| n.message).collect();
    (found.into_iter().collect(), notes.join("\n"))
}

const FAULT: &str =
    "import cp from 'node:child_process';\nexport const run = (name) => cp.exec(name);\n";

/// Each folder and name of Semgrep's own list, a file between its size limit and ours, and a
/// checkout around the private copy with an ignore file: the planted fault is found in all.
#[tokio::test]
async fn live_semgrep_reads_what_our_lists_admit() {
    let Some(semgrep) =
        crate::scan_tools::live_semgrep::program("live_semgrep_reads_what_our_lists_admit")
    else {
        return;
    };
    let client = tempfile::tempdir().expect("tempdir");
    let mut planted: Vec<String> = [
        "src",
        "CVS",
        "build",
        "vendor",
        "dist",
        ".env",
        ".tox",
        "node_modules",
        ".npm",
        ".yarn",
        ".venv",
        "_opam",
        "_build",
        "_cargo",
        "test",
        "tests",
        "testsuite",
        "web/tests/unit",
    ]
    .iter()
    .map(|folder| format!("{folder}/run.js"))
    .collect();
    planted.extend(["src/run.min.js", "src/run_test.go.js", "src/between.js"].map(String::from));
    for name in &planted {
        write(client.path(), name, FAULT);
    }
    // One comment: 60,000 of them take Semgrep 7 seconds to parse, and on a busy machine the check
    // runs out of its 30.
    let padding = format!("/*{}*/\n", "one more word\n".repeat(73_000));
    assert!((1_000_001..MAX_FILE_BYTES - FAULT.len()).contains(&padding.len()));
    write(
        client.path(),
        "src/between.js",
        &format!("{FAULT}{padding}"),
    );

    // The state folder in a checkout whose ignore file names everything.
    let state = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(state.path().join(".git")).expect("folder");
    write(state.path(), ".git/HEAD", "ref: refs/heads/main\n");
    write(state.path(), ".semgrepignore", "*\n");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let (found, notes) =
        real_run(&semgrep, client.path(), &run, "taint-command-injection-js").await;
    planted.sort();
    assert_eq!(found, planted, "{notes}");
    assert_eq!(notes, "");
}

/// A Go file with tests, which Semgrep's own list leaves out by its name.
#[tokio::test]
async fn live_semgrep_reads_the_test_files_of_go() {
    let test = "live_semgrep_reads_the_test_files_of_go";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    let client = tempfile::tempdir().expect("tempdir");
    let fault = "package a\n\nimport \"net/http\"\n\nfunc Go(w http.ResponseWriter, r \
                 *http.Request, to string) {\n\thttp.Redirect(w, r, to, 302)\n}\n";
    write(client.path(), "pkg/a_test.go", fault);
    let state = tempfile::tempdir().expect("tempdir");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let (found, _) = real_run(&semgrep, client.path(), &run, "taint-open-redirect-go").await;
    assert_eq!(found, ["pkg/a_test.go"]);
}

/// Every ending in our list: Semgrep reads the file, or the note names it.
#[tokio::test]
async fn live_semgrep_reads_every_kind_of_code_or_the_file_is_named() {
    let test = "live_semgrep_reads_every_kind_of_code_or_the_file_is_named";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    let client = tempfile::tempdir().expect("tempdir");
    for (ending, _) in LANGUAGES {
        write(client.path(), &format!("src/a.{ending}"), "");
    }
    let state = tempfile::tempdir().expect("tempdir");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let (_, notes) = real_run(&semgrep, client.path(), &run, "none").await;
    let named: Vec<&str> = LANGUAGES
        .iter()
        .map(|(ending, _)| *ending)
        .filter(|ending| {
            let file = format!("src/a.{ending}");
            notes.contains(&format!("{file},")) || notes.contains(&format!("{file}."))
        })
        .collect();
    assert_eq!(named, ["mts", "cts", "vue", "svelte", "astro"], "{notes}");
}

/// A function that Semgrep cannot follow in its time: 3,000 values that depend on each other.
#[tokio::test]
async fn live_semgrep_names_the_check_that_gave_up_on_a_function() {
    use std::fmt::Write;
    let test = "live_semgrep_names_the_check_that_gave_up_on_a_function";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    const VALUES: usize = 3_000;
    let mut code = String::from("const cp = require('child_process');\nfunction f(p) {\n");
    for n in 0..VALUES {
        writeln!(code, "  let v{n} = p;").expect("text");
    }
    code.push_str("  while (p.go) {\n");
    for n in 0..VALUES {
        let (a, b) = ((n * 7 + 1) % VALUES, (n * 13 + 5) % VALUES);
        writeln!(code, "    if (p.a{n}) v{n} = v{a} + v{b};").expect("text");
    }
    code.push_str("  }\n  cp.exec(v0);\n}\n");
    let client = tempfile::tempdir().expect("tempdir");
    write(client.path(), "src/tangled.js", &code);
    write(client.path(), "src/run.js", FAULT);
    let state = tempfile::tempdir().expect("tempdir");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let check = "taint-command-injection-js";
    let (found, notes) = real_run(&semgrep, client.path(), &run, check).await;
    assert!(found.contains(&"src/run.js".to_string()), "{found:?}");
    let sure = format!("The Semgrep check {check} did not finish on every function in src/");
    assert!(notes.contains(&sure), "{notes}");
    assert!(notes.contains("src/tangled.js") && !notes.contains("src/run.js"));
}

/// A folder of the client's that has the name of Semgrep's ignore file: nothing of ours can stand
/// there, and it switches Semgrep's own list off just as well.
#[tokio::test]
async fn live_semgrep_reads_a_repository_with_a_folder_named_like_its_ignore_file() {
    let test = "live_semgrep_reads_a_repository_with_a_folder_named_like_its_ignore_file";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    let client = tempfile::tempdir().expect("tempdir");
    let planted = [
        ".semgrepignore/run.js",
        "src/.semgrepignore/run.js",
        "tests/run.js",
    ];
    for name in planted {
        write(client.path(), name, FAULT);
    }
    let state = tempfile::tempdir().expect("tempdir");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let (found, notes) =
        real_run(&semgrep, client.path(), &run, "taint-command-injection-js").await;
    assert_eq!(found, planted, "{notes}");
    assert_eq!(notes, "");
}

/// A file that Semgrep can read nothing of, beside one with a mistake in one place.
#[tokio::test]
async fn live_semgrep_names_a_file_that_it_could_read_nothing_of() {
    let test = "live_semgrep_names_a_file_that_it_could_read_nothing_of";
    let Some(semgrep) = crate::scan_tools::live_semgrep::program(test) else {
        return;
    };
    let client = tempfile::tempdir().expect("tempdir");
    // Semgrep calls the first one read in part, and the part is all of it.
    let broken = "class A\n  def run(\n    eval(params[:x])\nend\n";
    write(client.path(), "src/broken.rb", broken);
    write(client.path(), "src/marked.rb", &format!("\u{feff}{broken}"));
    let notice = "=begin\nany text\n=end\n";
    write(client.path(), "src/notice.rb", &format!("{notice}{broken}"));
    let utf_16 = "\u{feff}class A { }\n".encode_utf16();
    let utf_16: Vec<u8> = utf_16.flat_map(u16::to_le_bytes).collect();
    std::fs::write(client.path().join("src/wide.cs"), utf_16).expect("write");
    write(
        client.path(),
        "src/open.js",
        &format!("{FAULT}function a() {{\n  if (x) {{\n    return 1;\n  }}\n  cp.exec(y);\n"),
    );
    write(
        client.path(),
        "src/part.js",
        &format!("{FAULT}const a = ;\n"),
    );
    let state = tempfile::tempdir().expect("tempdir");
    let run = state.path().join("scan-mirrors/scan-1-1-1");
    let check = "taint-command-injection-js";
    let (found, notes) = real_run(&semgrep, client.path(), &run, check).await;
    assert_eq!(found, ["src/part.js"], "{notes}");
    let of_ruby = "src/broken.rb, src/marked.rb, src/notice.rb";
    for (files, check) in [
        (of_ruby, "taint-ruby-eval-send"),
        ("src/open.js", check),
        ("src/wide.cs", "taint-sql-injection-csharp"),
    ] {
        let list = format!(" could read nothing of {files}. ");
        let note = notes.lines().find(|n| n.contains(&list));
        assert!(note.is_some_and(|n| n.contains(check)), "{files}: {notes}");
    }
    assert!(!notes.contains("part.js"), "{notes}");
}
