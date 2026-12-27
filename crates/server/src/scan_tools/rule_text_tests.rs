//! The rows of ESLint and Ruff, from the tool's own JSON to what the scan keeps.

use super::*;

const TS: &str = "\
if (x == null) {}
if (qty == '') {}
if (a == b) {}
const u = document.getElementById('root')!;
const p: any = JSON.parse(s);
";

const PY: &str = "\
def load(name):
    try:
        go()
    except Exception as e:
        logger.error('no: %s', e)
        return None
TOKEN_URL = \"https://auth.example.com/token\"
PASSWORD = \"hunter2\"
cur.execute(f\"SELECT * FROM {User._meta.db_table} WHERE id = %s\", [i])
";

fn eslint_json(dir: &Path, messages: &[(&str, usize)]) -> String {
    let messages: Vec<serde_json::Value> = messages
        .iter()
        .map(|(rule, line)| {
            serde_json::json!({ "ruleId": rule, "severity": 2, "message": "m", "line": line })
        })
        .collect();
    serde_json::json!([{ "filePath": dir.join("src/app.ts"), "messages": messages }]).to_string()
}

fn ruff_json(dir: &Path, rows: &[(&str, usize)]) -> String {
    let rows: Vec<serde_json::Value> = rows
        .iter()
        .map(|(code, line)| {
            serde_json::json!({ "code": code, "message": "m", "filename": dir.join("app/a.py"),
                                "location": { "row": line } })
        })
        .collect();
    serde_json::Value::from(rows).to_string()
}

fn no_rules() -> std::collections::HashMap<String, String> {
    std::collections::HashMap::new()
}

/// A repository with both sample files, and the rows with paths inside it.
fn fitted(dir: &Path, mut rows: Vec<Finding>) -> Vec<(String, usize, bool)> {
    for (path, text) in [("src/app.ts", TS), ("app/a.py", PY)] {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    for row in &mut rows {
        row.path = repo_relative_path(dir, &row.path);
    }
    fit_rows_to_rule_texts(dir, rows, &no_rules())
        .0
        .into_iter()
        .map(|f| (f.rule_id, f.line, f.needs_review))
        .collect()
}

#[test]
fn eslint_rows_on_correct_code_are_left_out_and_the_fault_stays() {
    let dir = tempfile::tempdir().unwrap();
    let json = eslint_json(
        dir.path(),
        &[
            ("eqeqeq", 1),
            ("eqeqeq", 2),
            ("eqeqeq", 3),
            ("@typescript-eslint/no-non-null-assertion", 4),
            ("@typescript-eslint/no-explicit-any", 5),
        ],
    );
    let (rows, _) = parse_eslint_json("me/app", &json).unwrap();
    assert_eq!(
        fitted(dir.path(), rows),
        [
            ("eqeqeq".to_string(), 2, false),
            ("eqeqeq".to_string(), 3, true),
            ("@typescript-eslint/no-explicit-any".to_string(), 5, false),
        ]
    );
}

#[test]
fn ruff_rows_on_correct_code_are_left_out_or_held_and_the_fault_stays() {
    let dir = tempfile::tempdir().unwrap();
    let json = ruff_json(
        dir.path(),
        &[
            ("ANN001", 1),
            ("ANN201", 1),
            ("BLE001", 4),
            ("S105", 7),
            ("S105", 8),
            ("S608", 9),
        ],
    );
    let rows = parse_ruff_json("me/app", &json).unwrap();
    // Hints and handlers may go. The address of a public page is held as correct; a statement of
    // fixed parts is asserted, because nothing shows what is put into its text later.
    assert_eq!(
        fitted(dir.path(), rows),
        [
            ("S105".to_string(), 7, true),
            ("S105".to_string(), 8, false),
            ("S608".to_string(), 9, false),
        ]
    );
}

#[test]
fn a_held_row_says_what_is_open_and_a_missing_file_keeps_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.js"), "if (a == b) {}\n").unwrap();
    let row =
        |path: &str| preview_finding("me/app", ScanTool::Eslint, path, 1, "eqeqeq", "error", "m");
    let (rows, _) =
        fit_rows_to_rule_texts(dir.path(), vec![row("a.js"), row("gone.js")], &no_rules());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].confidence.as_deref(), Some("needs-review"));
    assert!(rows[0].detail.contains("To be checked by a reader"));
    assert!(!rows[1].needs_review);
}

#[test]
fn prefer_const_speaks_only_about_a_codebase_that_mixes_the_habits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("src/app.ts");
    let json = eslint_json(
        dir.path(),
        &[("prefer-const", 1), ("prefer-const", 2), ("eqeqeq", 3)],
    );
    let ids = |source: &str| {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, source).unwrap();
        let (rows, _) = parse_eslint_json("me/app", &json).unwrap();
        let count = count_const_declarations(&eslint_file_paths(&json));
        let mut left_out = LeftOut::default();
        let rows = keep_const_rows_of_a_mixed_codebase(rows, count, &mut left_out);
        (rows.len(), left_out.notes(&no_rules()).len())
    };
    // `let` is the habit, with a constant at the top.
    assert_eq!(ids("let a = 1;\nlet b = 2;\nconst C = 3;\n"), (1, 1));
    // `const` is the habit and two bindings leave it.
    assert_eq!(
        ids("let a = 1;\nlet b = 2;\nconst c = 3;\nexport const d = 4;\nconst e = 5;\n"),
        (3, 0)
    );
}

#[test]
fn semgrep_rows_on_correct_code_are_held_and_the_traced_fault_stays() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("a.py"),
        "subprocess.run(\"ls -la\", shell=True)\n\
         cur.execute(f\"SELECT * FROM t LIMIT {int(n)}\")\n\
         cur.execute(\"SELECT * FROM t WHERE a = '\" + q + \"'\")\n\
         with open(path) as f: pass\n",
    )
    .unwrap();
    let row = |id: &str, line| {
        let id = format!("camerata.security.{id}");
        preview_finding("me/app", ScanTool::Semgrep, "a.py", line, &id, "error", "m")
    };
    let (kept, left_out) = fit_rows_to_rule_texts(
        dir.path(),
        vec![
            row("subprocess-shell-true", 1),
            row("taint-sql-injection-python", 2),
            row("taint-sql-injection-python", 3),
            row("sql-string-concat-python", 3),
            row("path-traversal-python", 4),
        ],
        &no_rules(),
    );
    assert_eq!(
        left_out,
        LeftOut::default(),
        "a security row is never left out"
    );
    assert!(kept[0].detail.contains(
        "the rule text calls this correct because every part of the command and its options is fixed"
    ));
    let kept: Vec<(usize, bool)> = kept.iter().map(|f| (f.line, f.needs_review)).collect();
    assert_eq!(
        kept,
        [(1, true), (2, false), (3, false), (3, true), (4, true)]
    );
}

/// The text search holds what it can't see; the taint search has followed the value.
#[test]
fn a_traced_row_answers_what_a_held_row_of_the_same_rule_left_open() {
    let code = "def f(name):\n    cur.execute(f\"SELECT * FROM t WHERE a = '{name}'\")\n";
    let mut floor = crate::onboard::audit_content("me/app", "a.py", code);
    assert_eq!(floor.len(), 1, "{floor:#?}");
    assert!(floor[0].needs_review);
    let detail = floor[0].detail.clone();
    let row = |id: &str| preview_finding("me/app", ScanTool::Semgrep, "a.py", 2, id, "error", "m");
    let mut held = row("camerata.security.sql-string-concat-python");
    hold_for_review(&mut held, "x");
    crate::dedup_scan_previews(&mut floor, vec![held]);
    assert!(floor[0].needs_review, "a second open row answers nothing");
    crate::dedup_scan_previews(
        &mut floor,
        vec![row("camerata.security.taint-sql-injection-python")],
    );
    assert!(!floor[0].needs_review);
    assert_eq!(floor[0].confidence, None);
    assert!(detail.starts_with(&floor[0].detail) && !floor[0].detail.contains("reader"));
}

#[test]
fn every_place_left_out_is_counted_in_one_note_for_each_check() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("a.js"),
        "if (a == null) {}\nif (b == null) {}\nif (typeof c == 'string') {}\nif (d == '') {}\n",
    )
    .unwrap();
    let row = |line| {
        preview_finding(
            "me/app",
            ScanTool::Eslint,
            "a.js",
            line,
            "eqeqeq",
            "error",
            "m",
        )
    };
    let rules = std::collections::HashMap::from([(
        "eqeqeq".to_string(),
        "JAVASCRIPT-STRICT-EQUALITY-1".to_string(),
    )]);
    let (kept, left_out) = fit_rows_to_rule_texts(dir.path(), (1..=4).map(row).collect(), &rules);
    assert_eq!(kept.len(), 1);
    let notes = left_out.notes(&rules);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].tool, RULE_TEXT_NOTE_TOOL);
    assert!(!notes[0].tool_failed);
    assert_eq!(
        notes[0].message,
        "3 places that eslint `eqeqeq` reported for JAVASCRIPT-STRICT-EQUALITY-1 left out, \
         because the rule text calls such code correct: the comparison with null or undefined \
         covers both (2); both sides have the same type (1)."
    );
    // The client reads the count itself, never that a tool did not run.
    let lines = crate::report_export::tool_coverage_disclosures(&notes, 1);
    assert_eq!(lines, [notes[0].message.clone()]);
}

/// The heading of a line follows from what the line says: places left out are not a tool that did
/// not run.
#[test]
fn a_line_about_the_tools_says_which_kind_of_line_it_is() {
    use crate::report_export::{tool_coverage_notes, ToolNoteKind};
    let note = |tool: &str, message: &str, tool_failed| crate::onboard::CoverageNote {
        tool: tool.to_string(),
        message: message.to_string(),
        repo: Some("me/app".to_string()),
        tool_failed,
    };
    for repos in [1, 2] {
        for (tool, failed, kind) in [
            (RULE_TEXT_NOTE_TOOL, false, ToolNoteKind::LeftPlacesOut),
            (
                crate::scan_mirror::MIRROR_NOTE_TOOL,
                false,
                ToolNoteKind::LeftPlacesOut,
            ),
            ("eslint", true, ToolNoteKind::DidNotRun),
        ] {
            let lines = tool_coverage_notes(&[note(tool, "3 places left out.", failed)], repos);
            assert!(!lines.is_empty(), "{tool}");
            for line in lines {
                assert_eq!(line.kind, kind, "{tool}, {repos} repos: {}", line.text);
            }
        }
    }
}

/// Every row about security, access, secrets, injection, money or data loss reaches a reader.
#[test]
fn a_row_of_a_weighty_rule_is_held_where_a_style_row_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.js"), "if (a == null) {}\n").unwrap();
    let kept = |corpus_rule: &str| {
        let rules =
            std::collections::HashMap::from([("eqeqeq".to_string(), corpus_rule.to_string())]);
        let row = preview_finding(
            "me/app",
            ScanTool::Eslint,
            "a.js",
            1,
            "eqeqeq",
            "error",
            "m",
        );
        fit_rows_to_rule_texts(dir.path(), vec![row], &rules).0
    };
    for weighty in [
        "SEC-NO-RAW-SQL-CONCAT-1",
        "SUPABASE-RLS-ENABLED-1",
        "FIREBASE-RULES-OPEN-1",
        "ARCH-SERVER-AUTHZ-1",
        "ARCH-PAYMENT-RECONCILIATION-1",
        "ARCH-DESTRUCTIVE-MIGRATION-1",
    ] {
        let rows = kept(weighty);
        assert!(rows.len() == 1 && rows[0].needs_review, "{weighty}");
    }
    assert!(kept("JAVASCRIPT-STRICT-EQUALITY-1").is_empty());
}
