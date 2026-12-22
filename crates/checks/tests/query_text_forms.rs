//! `docs/QUERY_INJECTION_CHECK.md` is the table of what the query injection check answers (#1741).
//! Every row is run here, so the page can't promise more than the check does.

use camerata_checks::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};
use camerata_checks::query_grammar_injection_checker::QueryGrammarInjectionChecker;

fn found(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    QueryGrammarInjectionChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
    })
}

/// The strongest answer for a file.
fn answer(path: &str, content: &str) -> &'static str {
    let found = found(path, content);
    for violation in &found {
        let held = violation.grade == ViolationGrade::Review;
        assert_eq!(violation.severity == "high", !held, "{violation:?}");
    }
    match found.iter().any(|v| v.grade == ViolationGrade::Defect) {
        true => "reported",
        false if found.is_empty() => "silent",
        false => "held",
    }
}

#[test]
fn every_row_of_the_page_is_true() {
    let page = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/QUERY_INJECTION_CHECK.md"
    );
    let text = std::fs::read_to_string(page).expect("the page");
    let mut rows = std::collections::BTreeMap::<&str, usize>::new();
    let mut wrong = Vec::new();
    for line in text.lines().filter(|line| line.ends_with("` |")) {
        let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
        let [_, language, expected, example] = cells.as_slice() else {
            panic!("not four cells: {line}");
        };
        let file = match *language {
            "JavaScript" => "a.ts",
            "Python" => "a.py",
            "Ruby" => "a.rb",
            "Java" => "A.java",
            "Go" => "a.go",
            "C#" => "A.cs",
            other => panic!("unknown language {other}: {line}"),
        };
        let code = example
            .strip_prefix("``")
            .and_then(|code| code.strip_suffix("``"))
            .unwrap_or_else(|| example.trim_matches('`'))
            .replace("\\n", "\n");
        *rows.entry(expected).or_default() += 1;
        let silent = if *expected == "not read" {
            "silent"
        } else {
            expected
        };
        let answer = answer(file, &code);
        if answer != silent {
            wrong.push(format!("{answer}: {line}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let rows: Vec<_> = rows.into_iter().collect();
    let expected = [
        ("held", 38),
        ("not read", 17),
        ("reported", 61),
        ("silent", 44),
    ];
    assert_eq!(rows, expected, "a row that is not read by this test");
}

/// A held row says what is not known and doesn't call the code a fault.
#[test]
fn a_held_row_is_honest() {
    let held = found("a.py", "q.or_(f\"user_id.eq.{user_id}\")\n");
    assert_eq!(held.len(), 1);
    let message = &held[0].message;
    assert!(message.contains("doesn't show where the value comes from"));
    assert!(message.contains("nothing is wrong here"));
    assert!(!message.contains("is an injection"));
}
