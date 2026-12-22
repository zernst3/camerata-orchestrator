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
    fit_rows_to_rule_texts(dir, rows)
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
fn ruff_rows_on_correct_code_are_left_out_and_the_fault_stays() {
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
    assert_eq!(fitted(dir.path(), rows), [("S105".to_string(), 8, false)]);
}

#[test]
fn a_held_row_says_what_is_open_and_a_missing_file_keeps_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.js"), "if (a == b) {}\n").unwrap();
    let row =
        |path: &str| preview_finding("me/app", ScanTool::Eslint, path, 1, "eqeqeq", "error", "m");
    let rows = fit_rows_to_rule_texts(dir.path(), vec![row("a.js"), row("gone.js")]);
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
        keep_const_rows_of_a_mixed_codebase(rows, count).len()
    };
    // `let` is the habit, with a constant at the top.
    assert_eq!(ids("let a = 1;\nlet b = 2;\nconst C = 3;\n"), 1);
    // `const` is the habit and two bindings leave it.
    assert_eq!(
        ids("let a = 1;\nlet b = 2;\nconst c = 3;\nexport const d = 4;\nconst e = 5;\n"),
        3
    );
}
