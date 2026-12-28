//! A repository outside GitHub is named without the owner that is ours.

use super::*;

#[test]
fn only_a_repository_outside_github_is_shortened() {
    assert_eq!(client_repo_name("non_github/orders"), "orders");
    assert_eq!(client_repo_name("acme/orders"), "acme/orders");
    assert_eq!(client_repo_name("orders"), "orders");
    assert_eq!(client_repo_name("non_github/"), "non_github/");
}

#[test]
fn every_text_of_a_saved_value_reads_the_short_name_and_no_key_changes() {
    let key = "non_github/orders\u{0}src/a.ts\u{0}SEC-1";
    let saved = serde_json::json!({
        "repo": "non_github/orders",
        "detail": "In non_github/orders and non_github/billing: two calls.",
        "path": "src/non_github/orders.ts",
        "site_key": key,
        "by_repo": {"non_github/orders": 3, "acme/api": 1},
    });
    let short: Value = renamed(&saved, &ClientPaths::default()).expect("a value");
    assert_eq!(
        short,
        serde_json::json!({
            "repo": "orders",
            "detail": "In orders and billing: two calls.",
            "path": "src/non_github/orders.ts",
            "site_key": key,
            "by_repo": {"orders": 3, "acme/api": 1},
        })
    );
}

/// A folder of the client's at the top of the repository may have the name of our owner.
#[test]
fn a_folder_with_the_name_of_our_owner_stays_in_the_clients_paths() {
    let paths = ClientPaths::of(["non_github/a.ts"]);
    let saved = serde_json::json!({
        "repo": "non_github/orders",
        "path": "non_github/a.ts",
        "detail": "non_github/a.ts of non_github/orders reads it.",
    });
    let short: Value = renamed(&saved, &paths).expect("a value");
    assert_eq!(
        short,
        serde_json::json!({
            "repo": "orders",
            "path": "non_github/a.ts",
            "detail": "non_github/a.ts of orders reads it.",
        })
    );
}

/// The files that only the ledger or a note names keep such a folder too.
#[test]
fn a_folder_with_the_name_of_our_owner_stays_in_a_file_no_row_is_about() {
    use crate::onboard::CoverageNote;
    use crate::scan_ledger::AuditedDependencyFile;
    const REPO: &str = "non_github/orders";
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report
        .ledger
        .record_audited_dependency_files(vec![AuditedDependencyFile {
            repo: REPO.to_string(),
            path: "non_github/yarn.lock".to_string(),
            vendored: false,
        }]);
    let left_out = vec!["non_github/bundle.js".to_string()];
    report.ledger.record_left_out_for_time(REPO, left_out);
    let files = ["non_github/a.ts".to_string()];
    report.coverage_notes =
        vec![crate::scan_mirror::not_copied_note(REPO, "private-copy", &files).unwrap()];
    let paths = crate::client_wording::names_of_files(&report);
    let named: ScanReport = renamed(&report, &paths).expect("a report");
    let checked = &named.ledger.audited_dependency_files()[0];
    assert_eq!(checked.repo, "orders");
    assert_eq!(checked.path, "non_github/yarn.lock");
    let left_out = &named.ledger.left_out_for_time()[0];
    assert_eq!(left_out.repo, "orders");
    assert_eq!(left_out.path, "non_github/bundle.js");
    let note: &CoverageNote = &named.coverage_notes[0];
    assert_eq!(note.repo.as_deref(), Some("orders"));
    assert!(note.message.ends_with(": non_github/a.ts."), "{note:?}");
}
