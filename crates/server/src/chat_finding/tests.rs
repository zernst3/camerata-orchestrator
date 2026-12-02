//! #454: the focused context of one finding, the wide code window and the scoped, redacted
//! repository read.

use camerata_api_types::audit::FindingKind;
use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;

use super::*;
use crate::onboard::{Finding, ScanReport};

fn plain_file(lines: usize) -> String {
    (1..=lines).map(|n| format!("let v{n} = {n};\n")).collect()
}

/// A Rust file with one function spanning lines `from..=to` (1-based) in `total` lines.
fn rust_file(total: usize, from: usize, to: usize) -> String {
    let mut out = String::new();
    for n in 1..=total {
        let line = if n == from {
            "fn long_handler() {".to_string()
        } else if n == to {
            "}".to_string()
        } else if n > from && n < to {
            format!("    let v{n} = {n};")
        } else {
            format!("const C{n}: u32 = {n};")
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[test]
fn the_window_is_eighty_lines_either_side_when_no_function_is_larger() {
    let w = wide_window("notes.txt", &plain_file(1000), 500).unwrap();
    assert_eq!((w.start, w.end), (420, 580));
    assert!(!w.function);
    assert!(
        w.text.contains("> 500: let v500 = 500;"),
        "the cited line is marked"
    );
    // Clamped at the top of the file.
    let top = wide_window("notes.txt", &plain_file(1000), 10).unwrap();
    assert_eq!((top.start, top.end), (1, 90));
    // A line past the end: the file changed.
    assert!(wide_window("notes.txt", &plain_file(10), 11).is_none());
}

#[test]
fn the_window_is_the_enclosing_function_when_it_is_larger() {
    let source = rust_file(600, 100, 399);
    let w = wide_window("src/handler.rs", &source, 150).unwrap();
    assert!(w.function, "{w:?}");
    assert_eq!((w.start, w.end), (100, 399), "the whole function");
}

#[test]
fn the_window_is_capped_at_four_hundred_lines_around_the_cited_line() {
    let source = rust_file(1200, 10, 1100);
    let w = wide_window("src/handler.rs", &source, 900).unwrap();
    assert_eq!(w.end - w.start + 1, WINDOW_CAP);
    assert!(w.start <= 900 && 900 <= w.end, "{w:?}");
    assert_eq!(w.start, 700, "the cited line sits in the middle");
}

#[test]
fn a_read_is_scoped_to_the_projects_clone() {
    let repos = vec!["acme/app".to_string()];
    assert_eq!(read_refusal(&repos, "acme/app", "src/a.rs"), None);
    assert_eq!(
        read_refusal(&repos, "acme/other", "src/a.rs"),
        Some("not_in_project")
    );
    for outside in [
        "../secret.env",
        "src/../../etc/passwd",
        "/etc/passwd",
        "\\\\server\\share",
        "C:\\Users\\auditor\\key",
        "./src/a.rs",
        "",
        "src/a\0.rs",
    ] {
        assert_eq!(
            read_refusal(&repos, "acme/app", outside),
            Some("outside_the_clone"),
            "{outside:?}"
        );
    }
}

/// The text the window is built from has gone through the model-input checkpoint: a secret value
/// in the file is not in the window.
#[test]
fn the_code_window_is_redacted_before_it_reaches_the_model() {
    let p = planted(SecretShape::SupabaseSecretKey);
    let raw = format!("fn config() {{\n    let key = \"{}\";\n}}\n", p.value);
    let redacted =
        crate::onboard::redact::files_for_model_with(&[("src/config.rs".to_string(), raw)], true);
    let w = wide_window("src/config.rs", &redacted[0].1, 2).unwrap();
    assert!(
        !w.text.contains(&p.value),
        "the secret reached the window: {}",
        w.text
    );
    assert!(w.text.contains("> 2:"), "{}", w.text);
}

fn reviewed_with(rule_id: &str) -> (ReviewedReport, String) {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![Finding {
        repo: "acme/app".to_string(),
        path: "src/handler.rs".to_string(),
        line: 150,
        rule_id: rule_id.to_string(),
        severity: "high".to_string(),
        snippet: "db.query(input)".to_string(),
        detail: "The query is built from the caller's input.".to_string(),
        fix_specific: Some("Bind the input as a parameter.".to_string()),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }];
    let sealed = report.seal();
    let key = sealed.findings[0].site_key.clone();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[], &[]);
    (reviewed, key)
}

#[tokio::test]
async fn the_focused_context_carries_the_rule_text_and_the_wide_code_window() {
    let (corpus, errs) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errs.is_empty(), "the shipped rule corpus reads: {errs:?}");
    let rule = corpus
        .iter()
        .find(|r| !r.options.is_empty() && !r.sources.is_empty() && r.decision_why.is_some())
        .expect("a rule with options, sources and a why");
    let (reviewed, key) = reviewed_with(rule.id.0.as_str());
    let source = rust_file(600, 100, 399);
    let window = wide_window("src/handler.rs", &source, 150).unwrap();
    let text = focused_context(&reviewed, &key, Some(rule), &[], Some(&window)).unwrap();
    assert!(
        text.contains(&format!("Rule {}: {}", rule.id.0, rule.title)),
        "{text}"
    );
    assert!(text.contains(rule.summary.trim()), "the directive: {text}");
    assert!(
        text.contains(&format!(
            "Kind (how it is enforced): {}",
            rule.enforcement.as_str()
        )),
        "the enforcement kind: {text}"
    );
    assert!(
        text.contains(rule.decision_why.as_deref().unwrap().trim()),
        "the why: {text}"
    );
    for o in &rule.options {
        assert!(text.contains(&o.label), "option {}: {text}", o.label);
    }
    for s in &rule.sources {
        assert!(text.contains(&s.url), "source {}: {text}", s.url);
    }
    assert!(
        text.contains("Evidence (the code the finding cites): db.query(input)"),
        "{text}"
    );
    assert!(
        text.contains("Suggested fix: Bind the input as a parameter."),
        "{text}"
    );
    assert!(text.contains("Why it is held:"), "{text}");
    assert!(
        text.contains("Earlier decisions on this rule: none."),
        "{text}"
    );
    assert!(
        text.contains("The code, lines 100 to 399 of src/handler.rs (the enclosing function)"),
        "{text}"
    );
    assert!(
        text.contains("> 150:"),
        "the cited line in the window: {text}"
    );
    // A key the report does not hold has no context.
    assert!(focused_context(&reviewed, "no-such-key", Some(rule), &[], None).is_none());
}
