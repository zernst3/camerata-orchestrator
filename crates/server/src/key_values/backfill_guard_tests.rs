//! The key-value check's guards (#1005 review round 1): a project's exclusion list that now
//! leaves out a file the inspection read refuses the check. Every value is made up at runtime by
//! `camerata_secrets::fixtures`; a failing assertion never prints text that may hold one.

use axum::http::StatusCode;
use camerata_secrets::fixtures::wallet_hex_key;

use super::tests::{assert_refused_and_nothing_written, files_with_a_key, state_of, Saved, REPO};
use crate::scan_ledger::{SkipReason, SkippedFile, SKIPPED_FILES_LISTED_PER_REASON};

/// The file of [`files_with_a_key`] that holds the key, repo-relative.
const KEY_FILE: &str = "src/payout/signer.ts";

/// Put `patterns` on the project's exclusion list, as the operator does in Settings.
fn exclude(saved: &Saved, patterns: &[&str]) {
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_string()).collect();
    saved
        .state
        .projects
        .set_scan_exclusions(&saved.project_id, &patterns)
        .expect("the list is saved");
}

/// Change the saved inspection the way `edit` says and save it again in place.
fn resave(saved: &Saved, edit: impl FnOnce(&mut crate::onboard::ScanReport)) {
    let mut report = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("an inspection");
    edit(&mut report);
    saved
        .state
        .inspections
        .update_latest_report(&saved.project_id, report)
        .expect("saved");
}

/// The saved inspection left `paths` of the repository out by the exclusion list, and `total`
/// files in all (more than the named ones when its list was cut at its limit).
fn excluded_then(saved: &Saved, paths: &[&str], total: usize) {
    resave(saved, |report| {
        let mut input = report.ledger.input().clone();
        for path in paths {
            input.skipped_files.push(SkippedFile {
                repo: REPO.to_string(),
                path: (*path).to_string(),
                reason: SkipReason::ExcludedByAgreement,
                bytes: None,
            });
        }
        input.skipped_totals.excluded_by_agreement = total;
        input.skipped_beyond_cap_total = total.saturating_sub(paths.len());
        report.ledger.record_input(input);
    });
}

// ── Must-fix 1: an exclusion list that now leaves out a file the inspection read ──────────────

#[tokio::test]
async fn a_file_excluded_now_that_the_inspection_read_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(41)));
    // The inspection read the key file. Afterwards its folder goes on the exclusion list, so the
    // check would never open it and would record nothing for a value a row may quote.
    exclude(&saved, &["chain-donations/src/payout/**"]);
    assert_refused_and_nothing_written(
        &saved,
        "the project's exclusion list now leaves out files the inspection read (first: \
         src/payout/signer.ts)",
    )
    .await;
}

#[tokio::test]
async fn a_file_excluded_then_and_still_excluded_now_lets_the_check_through() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(42)));
    excluded_then(&saved, &[KEY_FILE], 1);
    exclude(&saved, &["chain-donations/src/payout/**"]);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert_eq!(state_of(&saved.record()), "recorded", "no record was made");
    let (status, _) = saved.triage_log().await;
    assert_eq!(status, StatusCode::OK, "the triage log is still refused");
}

/// A file excluded then and read now only records more: harmless, so the check goes ahead.
#[tokio::test]
async fn a_file_excluded_then_and_read_now_lets_the_check_through() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(43)));
    excluded_then(&saved, &[KEY_FILE], 1);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert_eq!(state_of(&saved.record()), "recorded", "no record was made");
}

/// The inspection named only the first files it left out: a file excluded now that is not among
/// them may or may not have been read, so the check cannot tell and refuses.
#[tokio::test]
async fn a_cut_list_of_excluded_files_that_cannot_tell_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(44)));
    excluded_then(
        &saved,
        &["docs/archive/notes.md"],
        SKIPPED_FILES_LISTED_PER_REASON + 1,
    );
    exclude(&saved, &["chain-donations/src/payout/**"]);
    assert_refused_and_nothing_written(
        &saved,
        "the project's exclusion list now leaves out src/payout/signer.ts, and the inspection \
         named only part of the files it left out, so the check cannot tell whether the \
         inspection read it",
    )
    .await;
}
