//! The key-value check's guards (#1005 review rounds 1 and 2): a project's exclusion list (or
//! `CAMERATA_SCAN_EXCLUDE_DIRS`) that now leaves out a file the inspection read or searched
//! refuses the check, and every refusal the route and the check make is held by a test that
//! writes nothing. Every value is made up at runtime by
//! `camerata_secrets::fixtures`; a failing assertion never prints text that may hold one.

use axum::http::StatusCode;
use camerata_secrets::fixtures::wallet_hex_key;

use super::tests::{
    assert_refused_and_nothing_written, assert_refused_for_the_repo_and_nothing_written,
    files_with_a_key, git, state_of, Saved, REPO,
};
use crate::key_values::{KeyValueRecord, RunKeyValues};
use crate::scan_ledger::{SkipReason, SkippedFile, SKIPPED_FILES_LISTED_PER_REASON};

/// The file of [`files_with_a_key`] that holds the key, repo-relative.
const KEY_FILE: &str = "src/payout/signer.ts";

/// Put `patterns` on the project's exclusion list, as the operator does in Settings.
pub(super) fn exclude(saved: &Saved, patterns: &[&str]) {
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_string()).collect();
    saved
        .state
        .projects
        .set_scan_exclusions(&saved.project_id, &patterns)
        .expect("the list is saved");
}

/// Change the saved inspection the way `edit` says and save it again in place.
pub(super) fn resave(saved: &Saved, edit: impl FnOnce(&mut crate::onboard::ScanReport)) {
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
pub(super) fn saved_file(saved: &Saved) -> Vec<u8> {
    let path = saved
        .state
        .inspections
        .file_for(&saved.project_id)
        .expect("a file store");
    std::fs::read(path).expect("the file reads")
}

// ── Must-fix 1: an exclusion list that now leaves out a file the inspection read ──────────────

#[tokio::test]
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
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

/// A saved inspection of a repository with a submodule that was not fetched, as a plain
/// `git clone` leaves it: an entry in the index and an empty folder.
fn saved_with_a_submodule(key: &str) -> Saved {
    let mut saved = Saved::new(&files_with_a_key(key));
    let link = "160000,1111111111111111111111111111111111111111,libs/shared";
    std::fs::create_dir_all(saved.checkout.join("libs/shared")).expect("the empty folder");
    git(
        &saved.checkout,
        &["update-index", "--add", "--cacheinfo", link],
    );
    git(&saved.checkout, &["commit", "-q", "-m", "A submodule"]);
    saved.sha = git(&saved.checkout, &["rev-parse", "HEAD"]);
    saved.save_inspection(Vec::new());
    saved
}

/// The exclusion list names a submodule that was not fetched, then and now. The inspection was
/// saved before submodules were named, so it doesn't list it: nothing changed, and the check
/// goes ahead.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_excluded_submodule_the_saved_inspection_never_named_lets_the_check_through() {
    let saved = saved_with_a_submodule(&wallet_hex_key(45));
    let list = ["chain-donations/libs/shared/**"];
    exclude(&saved, &list);
    let scope = crate::onboard::scope::ScanScope::from_patterns(&list.map(String::from)).unwrap();
    let walked =
        crate::onboard::files::read_local_repo_files(&saved.checkout, &scope.for_repo(REPO))
            .expect("the walk");
    assert_eq!(walked.excluded_by_agreement, ["libs/shared"]);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert_eq!(state_of(&saved.record()), "recorded", "no record was made");
}

/// The excluded submodule hides nothing: a file the inspection read and the list now leaves out
/// still refuses, and is the one named.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_file_excluded_now_beside_an_excluded_submodule_still_refuses() {
    let saved = saved_with_a_submodule(&wallet_hex_key(46));
    exclude(
        &saved,
        &[
            "chain-donations/libs/shared/**",
            "chain-donations/src/payout/**",
        ],
    );
    assert_refused_and_nothing_written(
        &saved,
        "the project's exclusion list now leaves out files the inspection read (first: \
         src/payout/signer.ts)",
    )
    .await;
}

/// A file excluded then and read now only records more: harmless, so the check goes ahead.
#[tokio::test]
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
async fn a_cut_list_of_excluded_files_that_cannot_tell_refuses_and_writes_nothing() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(44)));
    excluded_then(
        &saved,
        &["docs/archive/notes.md"],
        SKIPPED_FILES_LISTED_PER_REASON + 1,
    );
    exclude(&saved, &["chain-donations/src/payout/**"]);
    let message =
        assert_refused_for_the_repo_and_nothing_written(&saved, "src/payout/signer.ts").await;
    // The product owner's sentence (PR 1017 ruling, round 2), word for word, with the counts
    // from the ledger: one file named of the 1001 left out.
    assert_eq!(
        message,
        format!(
            "The project's exclusion list now leaves out src/payout/signer.ts, and the inspection \
             named only 1 of the {} files it left out, so the check cannot tell whether the \
             inspection read it. If the exclusion list changed since the inspection, put it back \
             as it was and try again. If it did not change, this inspection cannot be checked; a \
             new inspection can be, and it costs model calls.",
            SKIPPED_FILES_LISTED_PER_REASON + 1
        )
    );
}

// ── Must-fix 2: every refusal the route and the check make, each writing nothing ─────────────

#[tokio::test]
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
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
#[serial_test::serial(process_env)]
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

// ── An earlier inspection (#790) is offered the check of that inspection ─────────────────────

/// The triage log of an earlier inspection may be exported (#790). Its refusal offers the check
/// of that inspection, not of the latest, and after it the export passes.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_with_no_record_is_offered_its_own_check() {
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
            inspection: Some(earlier.clone()),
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
    let route = answer["key_value_check"]["route"]
        .as_str()
        .unwrap_or_else(|| panic!("no check offered: {body}"));
    assert_eq!(
        route,
        super::super::check_route::route_for_inspection(&saved.project_id, &earlier)
    );
    assert_eq!(
        answer["message"],
        format!(
            "This inspection was saved by a build that did not record the key values its secret \
             search found, so no export of it can be checked for them yet. {}",
            crate::key_values::KEY_VALUE_CHECK_WAY_OUT
        )
    );

    let (status, body) = saved.check_of(&earlier).await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    let resp = crate::export_triage_log(
        axum::extract::State(saved.state.clone()),
        axum::extract::Path(saved.project_id.clone()),
        axum::extract::Query(crate::served_inspection::InspectionQuery {
            inspection: Some(earlier),
        }),
    )
    .await;
    // Past the key-value gate. (This fixture's earlier entry has no saved run, so a later gate
    // of the export is not this test's subject.)
    let (_, body) = super::tests::body_of(resp).await;
    assert!(
        !body.contains("\"gate\":\"key_values\"") && !body.contains("key_value_check"),
        "still refused for the key values: {body}"
    );
}

// ── Round 2: files the walk leaves out without naming them ────────────────────────────────────

/// The saved inspection read `files_read` files and its secret search met `edit`'s counts of
/// build output, vendored files and lockfiles (and ran).
fn reached_then(
    saved: &Saved,
    files_read: usize,
    edit: impl FnOnce(&mut crate::scan_ledger::SecretOnlyTotals),
) {
    resave(saved, |report| {
        let mut input = report.ledger.input().clone();
        input.files_scanned = files_read;
        input.skipped_totals.secret_only.ran = true;
        edit(&mut input.skipped_totals.secret_only);
        report.ledger.record_input(input);
    });
}

/// The check refused for the whole inspection (no repository to blame, as the saved counts are
/// the inspection's): 422, `problem` said, nothing written in memory or on disk, the export
/// still refused.
pub(super) async fn assert_whole_refusal_and_nothing_written(
    saved: &Saved,
    problem: &str,
) -> String {
    let before = saved_file(saved);
    let (status, body) = saved.check().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the check answered: {body}"
    );
    let answer: serde_json::Value = serde_json::from_str(&body).expect("json");
    let message = answer["message"].as_str().expect("a message").to_string();
    assert!(
        message.contains(problem),
        "the sentence does not say `{problem}`: {message}"
    );
    assert!(
        saved_file(saved) == before,
        "the saved inspection file changed"
    );
    assert_eq!(
        state_of(&saved.record()),
        "saved before recording",
        "a record was written"
    );
    let (status, _) = saved.triage_log().await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the export passed"
    );
    message
}

/// What to do when the check reaches fewer files than the inspection did.
pub(super) const PUT_BACK: &str =
    "take the patterns added since the inspection off the project's exclusion \
                        list, or put CAMERATA_SCAN_EXCLUDE_DIRS back as it was if it changed, and \
                        try again";

/// A source map holding the key, and nothing else under `dist/`.
pub(super) fn a_source_map_with_a_key(seed: u64) -> Vec<(&'static str, String)> {
    let key = wallet_hex_key(seed);
    vec![
        ("package.json", "{\"name\":\"acme-chain-donations\"}\n".to_string()),
        (
            "dist/app.js.map",
            format!(
                "{{\"version\":3,\"sources\":[\"signer.ts\"],\"sourcesContent\":[\"const signer = \\\"{key}\\\";\"]}}\n"
            ),
        ),
    ]
}

/// The inspection searched a source map; the folder is put on the exclusion list afterwards.
/// The walk drops the map without naming it (a source map is neither read nor a type the
/// inspection lists), so only the class's count can tell.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_source_map_the_inspection_searched_and_the_list_now_leaves_out_refuses() {
    let saved = Saved::new(&a_source_map_with_a_key(61));
    reached_then(&saved, 0, |t| t.generated.files = 1);
    exclude(&saved, &["chain-donations/dist/**"]);
    assert_whole_refusal_and_nothing_written(
        &saved,
        &format!(
            "The key-value check could not run: it now reaches fewer generated files (by name or folder) than the inspection \
             searched (1 then, 0 now); {PUT_BACK}"
        ),
    )
    .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_lockfile_the_inspection_searched_and_the_list_now_leaves_out_refuses() {
    let key = wallet_hex_key(62);
    let saved = Saved::new(&[
        (
            "package.json",
            "{\"name\":\"acme-chain-donations\"}\n".to_string(),
        ),
        (
            "yarn.lock",
            format!("# yarn lockfile v1\n\nsigner-key \"{key}\"\n"),
        ),
    ]);
    reached_then(&saved, 0, |t| t.lockfile.files = 1);
    exclude(&saved, &["chain-donations/yarn.lock"]);
    assert_whole_refusal_and_nothing_written(
        &saved,
        &format!(
            "The key-value check could not run: it now reaches fewer lockfiles than the inspection searched (1 then, 0 now); \
             {PUT_BACK}"
        ),
    )
    .await;
}

/// The guard twin: the map was left out then (the inspection met none of the class) and is still
/// left out now. Nothing the inspection searched is missing, so the check goes ahead.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_source_map_left_out_then_and_now_lets_the_check_through() {
    let saved = Saved::new(&a_source_map_with_a_key(63));
    reached_then(&saved, 0, |t| t.generated.files = 0);
    exclude(&saved, &["chain-donations/dist/**"]);

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert_eq!(state_of(&saved.record()), "recorded", "no record was made");
}

/// `CAMERATA_SCAN_EXCLUDE_DIRS` read at walk time: naming the key file's folder now makes every
/// file under it noise, so the walk reads fewer files than the inspection read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_folder_named_by_the_scan_exclude_env_now_refuses() {
    let saved = Saved::new(&files_with_a_key(&wallet_hex_key(64)));
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let scope = crate::onboard::scope::ScanScope::none().for_repo(REPO);
    let read_then = crate::onboard::files::read_local_repo_files(&saved.checkout, &scope)
        .expect("the walk")
        .files
        .len();
    assert!(read_then >= 1, "the inspection read the key file");
    reached_then(&saved, read_then, |_| {});

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_SCAN_EXCLUDE_DIRS", "payout");
    assert_whole_refusal_and_nothing_written(
        &saved,
        &format!(
            "The key-value check could not run: it now reads fewer files than the inspection read ({read_then} then, {} now); \
             {PUT_BACK}",
            read_then - 1
        ),
    )
    .await;
}
