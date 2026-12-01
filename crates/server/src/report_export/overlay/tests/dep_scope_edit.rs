//! A reviewer's severity on a dependency row lowered for a development-only package (#692): the
//! "Severity lowered" sentence in the detail must not go stale.

use super::*;

const SENTENCE: &str = "Severity lowered from high to medium: development-only package.";

fn lowered_row(path: &str) -> Finding {
    let mut f = row(crate::dep_audit::DEP_AUDIT_RULE_ID, path, 0, "jest@29.0.0");
    f.severity = "medium".to_string();
    f.detail = format!("GHSA-x affects jest@29.0.0. Dependency scope: development. {SENTENCE}");
    f
}

#[test]
fn a_reviewer_severity_drops_the_lowered_sentence_and_an_untouched_row_keeps_it() {
    let sealed = sealed(vec![
        lowered_row("a/package-lock.json"),
        lowered_row("b/package-lock.json"),
    ]);
    let a = at(&sealed, "a/package-lock.json");
    let edits = vec![edit(1, &a, EditField::Severity, "medium", "critical")];
    let reviewed = apply_overlay(&sealed, &[], &edits, &[]);
    let edited = at(reviewed.report(), "a/package-lock.json");
    assert_eq!(edited.severity, "critical");
    assert!(
        !edited.detail.contains("Severity lowered"),
        "the sentence is dropped: {}",
        edited.detail
    );
    assert!(edited.detail.contains("Dependency scope: development."));
    let untouched = at(reviewed.report(), "b/package-lock.json");
    assert!(untouched.detail.contains(SENTENCE));
}
