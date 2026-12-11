//! The key-value check's guards (#1005 review round 1): a project's exclusion list that now
//! leaves out a file the inspection read refuses the check, and every refusal the route and the
//! check make is held by a test that writes nothing. Every value is made up at runtime by
//! `camerata_secrets::fixtures`; a failing assertion never prints text that may hold one.

use axum::http::StatusCode;
use camerata_secrets::fixtures::wallet_hex_key;

use super::tests::{assert_refused_and_nothing_written, files_with_a_key, state_of, Saved, REPO};
use crate::key_values::{KeyValueRecord, RunKeyValues};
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

/// The bytes of the project's saved inspection file.
fn saved_file(saved: &Saved) -> Vec<u8> {
    let path = saved
        .state
        .inspections
        .file_for(&saved.project_id)
        .expect("a file store");
    std::fs::read(path).expect("the file reads")
}

// ── Must-fix 1: an exclusion list that now leaves out a file the inspection read ──────────────

#[tokio::test]
#[serial_test::serial(key_value_check)]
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
#[serial_test::serial(key_value_check)]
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
#[serial_test::serial(key_value_check)]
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
#[serial_test::serial(key_value_check)]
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

// ── Must-fix 2: every refusal the route and the check make, each writing nothing ─────────────

#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn an_inspection_that_read_uncommitted_changes_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(45)));
    resave(&saved, |report| {
        report.provenance.audited_refs[0].dirty = true
    });
    let message = assert_refused_and_nothing_written(
        &saved,
        "read acme/chain-donations with uncommitted changes",
    )
    .await;
    // The product owner's sentence, word for word (PR 1017 PO ruling).
    assert_eq!(
        message,
        "This inspection cannot be checked for key values: it read acme/chain-donations with \
         uncommitted changes, so Camerata cannot prove the code here is the code it read. A new \
         inspection of acme/chain-donations is the only way to make the record, and it costs \
         model calls."
    );
}

/// The guard that stops the check from replacing a run's own record.
#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn an_inspection_with_its_runs_own_record_is_not_checked_and_its_file_is_unchanged() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(46)));
    let record = RunKeyValues::start().into_record();
    assert!(
        matches!(record, KeyValueRecord::Recorded { backfill: None, .. }),
        "a run's record: {}",
        state_of(&record)
    );
    resave(&saved, |report| report.ledger.record_key_values(record));
    let before = saved_file(&saved);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::CONFLICT, "the check answered: {body}");
    assert!(
        body.contains("already has the key-value record its run made"),
        "the sentence does not say why: {body}"
    );
    assert!(
        saved_file(&saved) == before,
        "the saved inspection file changed"
    );
    assert!(
        matches!(
            saved.record(),
            KeyValueRecord::Recorded { backfill: None, .. }
        ),
        "the run's record was replaced: {}",
        state_of(&saved.record())
    );
}

#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn an_inspection_that_read_no_client_file_is_not_checked_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(47)));
    resave(&saved, |report| {
        report.ledger.record_key_values(KeyValueRecord::NotSearched)
    });
    let before = saved_file(&saved);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::CONFLICT, "the check answered: {body}");
    assert!(
        body.contains("read no client file"),
        "the sentence does not say why: {body}"
    );
    assert!(
        saved_file(&saved) == before,
        "the saved inspection file changed"
    );
}

#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn a_running_inspection_of_the_project_refuses_the_check_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(48)));
    let _running = saved
        .state
        .jobs
        .create("audit", Some(saved.project_id.clone()));
    let before = saved_file(&saved);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::CONFLICT, "the check answered: {body}");
    assert!(
        body.contains("An inspection of this project is running"),
        "the sentence does not say why: {body}"
    );
    assert!(
        saved_file(&saved) == before,
        "the saved inspection file changed"
    );
    assert_eq!(
        state_of(&saved.record()),
        "saved before recording",
        "a record was written"
    );
}

/// A newer inspection saved while the check ran: the record is for an inspection that is no
/// longer the latest, so it is written nowhere.
#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn a_record_for_an_inspection_that_is_no_longer_the_latest_is_written_nowhere() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(49)));
    let before = saved_file(&saved);
    let record = RunKeyValues::start().into_record();

    let written = saved
        .state
        .record_backfilled_key_values(&saved.project_id, "2026-11-01T08:00:00Z", &record)
        .expect("no write error");
    assert!(!written, "a record was saved for another inspection");
    assert!(
        saved_file(&saved) == before,
        "the saved inspection file changed"
    );
    assert_eq!(
        state_of(&saved.record()),
        "saved before recording",
        "a record was written"
    );
}

/// A record that cannot be read is made again by the check, and the export then passes.
#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn an_unreadable_record_is_replaced_by_the_checks_record_and_the_export_passes() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(50)));
    resave(&saved, |report| {
        report.ledger.record_key_values(KeyValueRecord::Unreadable {
            reason: "the record's digests did not load".to_string(),
        })
    });
    let (status, _) = saved.triage_log().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "refused before the check"
    );

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert!(
        matches!(
            saved.record_on_disk(),
            KeyValueRecord::Recorded {
                backfill: Some(_),
                ..
            }
        ),
        "the saved record is not the check's: {}",
        state_of(&saved.record_on_disk())
    );
    let (status, _) = saved.triage_log().await;
    assert_eq!(status, StatusCode::OK, "the triage log is still refused");
}

// ── An earlier inspection (#790) is never offered the check: the check reads the latest only ──

/// The triage log of an earlier inspection may be exported (#790), but the check makes the record
/// of the latest inspection only. A button there would check another inspection and leave this
/// refusal standing, so the refusal offers none and says why.
#[tokio::test]
#[serial_test::serial(key_value_check)]
async fn an_earlier_inspection_with_no_record_is_refused_without_the_offer() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(52)));
    let earlier = saved
        .state
        .inspections
        .latest(&saved.project_id)
        .expect("the saved inspection")
        .id;
    // A newer inspection, made by a build that keeps the record, is saved after it.
    let mut newer = saved
        .state
        .get_last_scan(&saved.project_id)
        .expect("an inspection");
    newer.provenance.started_at = "2026-11-03T09:00:00Z".to_string();
    newer.provenance.finished_at = "2026-11-03T09:04:00Z".to_string();
    newer
        .ledger
        .record_key_values(RunKeyValues::start().into_record());
    saved
        .state
        .inspections
        .append(crate::inspections::InspectionEntry::from_report(
            &saved.project_id,
            newer,
            crate::inspections::InspectionKind::Full,
        ))
        .expect("saved");
    assert_ne!(
        saved
            .state
            .inspections
            .latest(&saved.project_id)
            .expect("latest")
            .id,
        earlier,
        "the newer inspection is not the latest"
    );

    let resp = crate::export_triage_log(
        axum::extract::State(saved.state.clone()),
        axum::extract::Path(saved.project_id.clone()),
        axum::extract::Query(crate::served_inspection::InspectionQuery {
            inspection: Some(earlier),
        }),
    )
    .await;
    let (status, body) = super::tests::body_of(resp).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the earlier inspection's triage log: {body}"
    );
    let answer: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert!(
        answer["key_value_check"].is_null(),
        "an earlier inspection was offered a check that reads another inspection: {body}"
    );
    let message = answer["message"].as_str().expect("a message");
    assert!(
        !message.contains(super::ACTION_LABEL),
        "the sentence sends the operator to a check that cannot help: {message}"
    );
    assert!(
        message.contains(
            "The key-value check covers only the latest inspection of a project, so this earlier \
             one cannot be checked and its exports stay refused."
        ),
        "the sentence does not say why: {message}"
    );
}
