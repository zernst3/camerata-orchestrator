//! #1111: the detail and fix checks turn back a reply that uses a list 1 word, which asks the
//! model once more.

use super::detail_regen::{check_entry, Entry, Reject};
use super::*;

fn finding() -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: "src/export.rs".to_string(),
        line: 4,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "medium".to_string(),
        snippet: "run(query)".to_string(),
        detail: "The export writes every column".to_string(),
        ..Finding::default()
    }
}

fn entry(detail: &str) -> Entry {
    Entry {
        id: "a".to_string(),
        detail: detail.to_string(),
        why: None,
    }
}

#[test]
fn a_detail_reply_with_a_contract_word_fails_the_check_by_word() {
    let checked = check_entry(&finding(), &entry("The export is not certified."), "", &[]);
    assert_eq!(
        checked.failures,
        [Reject::ClaimWord("certified".to_string())]
    );
    let clean = check_entry(
        &finding(),
        &entry("The export writes every column."),
        "",
        &[],
    );
    assert!(clean.failures.is_empty(), "{:?}", clean.failures);
}

#[test]
fn a_fix_reply_with_a_contract_word_fails_the_check_by_word() {
    let files: Vec<(String, String)> = Vec::new();
    let names = fix_stage::RepoNames::new(&files);
    let failures = fix_stage::fix_failures("Make the export compliant.", &finding(), "", &names);
    assert_eq!(
        failures,
        [fix_stage::FixFailure::ClaimWord("compliant".to_string())]
    );
    assert!(fix_stage::fix_failures("Drop the column.", &finding(), "", &names).is_empty());
}
