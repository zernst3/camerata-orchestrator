//! A TOML file a stage after the walk refused for its depth is named in the not-read list once,
//! and never left under a reason that says its versions are checked (#990 review round 1).

use super::*;

fn row(path: &str, reason: SkipReason) -> SkippedFile {
    SkippedFile {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        reason,
        bytes: None,
    }
}

/// A ledger whose walk named `rows`, with the totals the walk would have counted.
fn ledger_with(rows: Vec<SkippedFile>) -> ScanLedger {
    let mut totals = SkippedTotals::default();
    for r in &rows {
        totals.add(r.reason);
    }
    let mut ledger = ScanLedger::new();
    ledger.record_input(ScanInputFacts {
        skipped_files: rows,
        skipped_totals: totals,
        ..ScanInputFacts::default()
    });
    ledger
}

fn named(ledger: &ScanLedger) -> Vec<(&str, SkipReason)> {
    ledger
        .input()
        .skipped_files
        .iter()
        .map(|s| (s.path.as_str(), s.reason))
        .collect()
}

#[test]
fn a_new_file_is_named_and_counted_ahead_of_the_type_rows() {
    let mut ledger = ledger_with(vec![
        row("big.json", SkipReason::Oversize),
        row("schema.zzz", SkipReason::UnrecognizedType),
        row("logo.png", SkipReason::BinaryFile),
    ]);
    ledger.record_too_deep_read("acme/app", "out/poetry.lock", Some(42));
    assert_eq!(
        named(&ledger),
        [
            ("big.json", SkipReason::Oversize),
            ("out/poetry.lock", SkipReason::TooDeeplyNested),
            ("schema.zzz", SkipReason::UnrecognizedType),
            ("logo.png", SkipReason::BinaryFile),
        ]
    );
    assert_eq!(ledger.input().skipped_files[1].bytes, Some(42));
    let totals = ledger.input().skipped_totals;
    assert_eq!(totals.too_deeply_nested, 1);
    assert_eq!(totals.total(), 4);
}

/// Compiled code and packaged builds (#996) are type rows too: `finish` puts them between the
/// unrecognized-type rows and the binary rows, so a too-deep file goes ahead of them.
#[test]
fn a_new_file_is_named_ahead_of_the_compiled_build_rows() {
    let mut ledger = ledger_with(vec![
        row("big.json", SkipReason::Oversize),
        row("dist/app.jar", SkipReason::CompiledBuild),
        row("logo.png", SkipReason::BinaryFile),
    ]);
    ledger.record_too_deep_read("acme/app", "out/poetry.lock", None);
    assert_eq!(
        named(&ledger),
        [
            ("big.json", SkipReason::Oversize),
            ("out/poetry.lock", SkipReason::TooDeeplyNested),
            ("dist/app.jar", SkipReason::CompiledBuild),
            ("logo.png", SkipReason::BinaryFile),
        ]
    );
}

#[test]
fn a_file_already_named_is_not_named_twice() {
    let mut ledger = ledger_with(vec![
        row("Cargo.lock", SkipReason::TooDeeplyNested),
        row("vendored/Cargo.toml", SkipReason::ExcludedByAgreement),
    ]);
    let before = ledger.input().clone();
    ledger.record_too_deep_read("acme/app", "Cargo.lock", None);
    ledger.record_too_deep_read("acme/app", "vendored/Cargo.toml", None);
    assert_eq!(*ledger.input(), before);
    // The same path in another repo is another file.
    ledger.record_too_deep_read("acme/other", "Cargo.lock", None);
    assert_eq!(ledger.input().skipped_files.len(), 3);
    assert_eq!(ledger.input().skipped_files[2].repo, "acme/other");
    assert_eq!(ledger.input().skipped_totals.too_deeply_nested, 2);
}

#[test]
fn a_file_named_as_versions_only_moves_to_too_deep() {
    let mut ledger = ledger_with(vec![row("Pipfile", SkipReason::NotInspectedVersionsOnly)]);
    ledger.record_too_deep_read("acme/app", "Pipfile", None);
    assert_eq!(named(&ledger), [("Pipfile", SkipReason::TooDeeplyNested)]);
    let totals = ledger.input().skipped_totals;
    assert_eq!(totals.not_inspected_versions_only, 0);
    assert_eq!(totals.too_deeply_nested, 1);
    assert_eq!(totals.total(), 1);
}

#[test]
fn past_the_bound_a_file_is_counted_not_named() {
    let rows: Vec<SkippedFile> = (0..SKIPPED_FILES_LISTED_PER_REASON)
        .map(|i| row(&format!("deep/{i}.toml"), SkipReason::TooDeeplyNested))
        .collect();
    let mut ledger = ledger_with(rows);
    ledger.record_too_deep_read("acme/app", "out/uv.lock", None);
    let input = ledger.input();
    assert_eq!(input.skipped_files.len(), SKIPPED_FILES_LISTED_PER_REASON);
    assert_eq!(input.skipped_beyond_cap_total, 1);
    assert_eq!(
        input.skipped_totals.too_deeply_nested,
        SKIPPED_FILES_LISTED_PER_REASON + 1
    );
}
