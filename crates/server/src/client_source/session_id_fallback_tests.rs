//! #923: "Finish deleting" folds each retried session file into the standing deletion record by
//! its exact path. Only a pattern item (`<claude dir>/*/<id>.jsonl`, written when no file of the id
//! is left) stands for every file of its id. A retried file at a path the record never listed is
//! its own item, so its failure can never land on another file of the same id and then be
//! overwritten by that file's own "removed": the record never reads clean while a file remains.
//!
//! No `claude` is started: a session file is a plain synthetic file under the sandboxed Claude Code
//! folder, and its id is on the project's saved inspection only (no run list names it, so nothing
//! else keeps the record failed).

use std::path::PathBuf;

use camerata_llm::session_sink::ModelSession;

use super::delete::{delete_source, left_session_items, DeleteOutcome};
use super::records::{DeletionRecord, PurgedKind};
use super::session_list_round2_tests::{delete_request, session_file, Locked, S3};
use super::status::{source_status, RepoSourceStatus};
use super::test_support::{report_at, Fx, REPO};

/// Put `id` on the project's saved inspection, as a finished scan records its sessions.
fn record_on_inspection(fx: &Fx, id: &str) {
    let mut report = report_at(REPO, &"0".repeat(40));
    report.provenance.model_sessions = vec![ModelSession {
        session_id: id.to_string(),
        cwd: "/work".to_string(),
        created_at: "2026-11-19T09:00:00Z".to_string(),
    }];
    fx.state.set_last_scan(fx.project_id.clone(), report);
}

/// A first delete that cannot remove the session file of `S3` in the folder `-stuck`. Returns
/// that file.
async fn first_delete_leaves_a_session(fx: &Fx) -> PathBuf {
    record_on_inspection(fx, S3);
    let stuck = session_file(fx, "stuck", S3);
    let _locked = Locked::new(stuck.parent().unwrap());
    let first = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"));
    let DeleteOutcome::Done { partial, .. } = first else {
        panic!("the purge ran");
    };
    assert!(partial, "the session file could not be removed");
    assert!(stuck.exists());
    stuck
}

async fn finish_deleting(fx: &Fx) -> (bool, DeletionRecord) {
    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    let DeleteOutcome::Done {
        partial, record, ..
    } = second
    else {
        panic!("the retry ran: the record still had a session left");
    };
    (partial, *record)
}

async fn sessions_left(fx: &Fx) -> bool {
    match source_status(&fx.state, &fx.project_id, REPO).await {
        RepoSourceStatus::Deleted { sessions_left, .. } => sessions_left,
        other => panic!("the repo reads as deleted: {other:?}"),
    }
}

/// The acceptance case of #923: the same id in two Claude Code project folders. The file the first
/// attempt could not remove is removable now; a NEW file of that id appeared in a folder that
/// sorts first, and it cannot be removed. The record keeps the new file as failed.
#[tokio::test]
async fn a_new_file_of_a_recorded_id_that_the_retry_cannot_remove_keeps_the_record_failed() {
    let fx = super::test_support::fixture();
    let stuck = first_delete_leaves_a_session(&fx).await;
    // Between the first delete and "Finish deleting" a file of the same id appears in a second
    // project folder ("-a-new" sorts before "-stuck"), and it cannot be removed.
    let new_file = session_file(&fx, "a-new", S3);
    let (partial, record) = {
        let _locked = Locked::new(new_file.parent().unwrap());
        finish_deleting(&fx).await
    };

    assert!(!stuck.exists(), "the first attempt's file is removed now");
    assert!(new_file.exists(), "the new file could not be removed");
    assert!(
        partial,
        "the retry left a file, so it is partial: {:?}",
        record.items
    );
    let new_path = new_file.to_string_lossy().into_owned();
    let listed: Vec<_> = record
        .items
        .iter()
        .filter(|i| i.kind == PurgedKind::ModelSessionFile && i.path == new_path)
        .collect();
    assert_eq!(
        listed.len(),
        1,
        "the record lists the new file as an item of its own: {:?}",
        record.items
    );
    assert!(
        !listed[0].outcome.is_clear(),
        "and as not removed: {:?}",
        listed[0]
    );
    let old_path = stuck.to_string_lossy().into_owned();
    assert!(
        record
            .items
            .iter()
            .any(|i| i.path == old_path && i.outcome.is_clear()),
        "the first attempt's file reads removed: {:?}",
        record.items
    );
    assert!(left_session_items(&record));
    assert!(record.render_text().contains("NOT REMOVED"));
    assert!(
        sessions_left(&fx).await,
        "the card keeps Finish deleting while a file is left"
    );
}

/// The other side of the same rule: a file the first attempt could not remove was removed by hand,
/// and a new file of the same id in another folder is removed by the retry. The old item is gone
/// from disk, so it settles as already gone and the record reads clean (it never stays stuck).
#[tokio::test]
async fn a_recorded_file_removed_by_hand_settles_when_the_retry_clears_its_id_elsewhere() {
    let fx = super::test_support::fixture();
    let stuck = first_delete_leaves_a_session(&fx).await;
    std::fs::remove_file(&stuck).unwrap();
    let new_file = session_file(&fx, "b-new", S3);

    let (partial, record) = finish_deleting(&fx).await;

    assert!(!new_file.exists(), "the new file is removed");
    assert!(!partial, "nothing is left: {:?}", record.items);
    assert!(!left_session_items(&record), "{:?}", record.items);
    assert!(!record.render_text().contains("NOT REMOVED"));
    let old_path = stuck.to_string_lossy().into_owned();
    assert!(
        record
            .retried
            .iter()
            .any(|r| r.path == old_path && r.kind == PurgedKind::ModelSessionFile),
        "the old item shows both attempts: {:?}",
        record.retried
    );
    assert!(!sessions_left(&fx).await);
}

/// A recorded file that is still on disk is never settled by another file of its id: if the retry
/// cannot reach it (its folder is no longer a plain folder the walk enters), it stays failed.
#[tokio::test]
async fn a_recorded_file_still_on_disk_is_never_settled_by_another_file_of_its_id() {
    let fx = super::test_support::fixture();
    let stuck = first_delete_leaves_a_session(&fx).await;
    // The folder of the stuck file now lives outside the Claude Code folder and is reached only
    // through a link, which the walk never follows; the file itself is still there.
    let folder = stuck.parent().unwrap().to_path_buf();
    let moved = fx.root.join("outside-the-claude-folder");
    std::fs::rename(&folder, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &folder).unwrap();
    assert!(stuck.exists(), "the recorded file is still on disk");
    let new_file = session_file(&fx, "c-new", S3);

    let (partial, record) = finish_deleting(&fx).await;

    assert!(!new_file.exists(), "the new file is removed");
    assert!(
        partial,
        "the recorded file is still there, so the record is not clean: {:?}",
        record.items
    );
    let old_path = stuck.to_string_lossy().into_owned();
    assert!(
        record
            .items
            .iter()
            .any(|i| i.path == old_path && !i.outcome.is_clear()),
        "{:?}",
        record.items
    );
}

/// A pattern item (no file of the id found by the walk) never settles a recorded file that is
/// still on disk (EM round 1, must-fix 1): here the file's folder sits behind a link the walk never
/// follows, and no other file of the id exists.
#[tokio::test]
async fn a_pattern_item_never_settles_a_recorded_file_still_on_disk_behind_a_link() {
    let fx = super::test_support::fixture();
    let stuck = first_delete_leaves_a_session(&fx).await;
    let folder = stuck.parent().unwrap().to_path_buf();
    let moved = fx.root.join("outside-the-claude-folder");
    std::fs::rename(&folder, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &folder).unwrap();
    assert!(stuck.exists(), "the recorded file is still on disk");

    let (partial, record) = finish_deleting(&fx).await;

    assert!(stuck.exists());
    assert!(
        partial,
        "the walk found no file of the id, yet the recorded one is still there: {:?}",
        record.items
    );
    let old_path = stuck.to_string_lossy().into_owned();
    assert!(
        record
            .items
            .iter()
            .any(|i| i.path == old_path && !i.outcome.is_clear()),
        "{:?}",
        record.items
    );
    assert!(sessions_left(&fx).await);
}

/// Make `dir` unreadable (mode 000) for as long as the guard lives.
struct Unreadable(PathBuf);
impl Unreadable {
    fn new(dir: &std::path::Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
        Self(dir.to_path_buf())
    }
}
impl Drop for Unreadable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// The same with the Claude Code folder itself unreadable at retry time: the walk finds nothing,
/// and nothing proves the recorded file gone, so the record stays failed.
#[tokio::test]
async fn a_pattern_item_never_settles_a_recorded_file_when_the_claude_folder_cannot_be_read() {
    let fx = super::test_support::fixture();
    let stuck = first_delete_leaves_a_session(&fx).await;
    let claude = fx.roots().claude_projects_dir.unwrap();

    let (partial, record) = {
        let _unreadable = Unreadable::new(&claude);
        finish_deleting(&fx).await
    };

    assert!(stuck.exists());
    assert!(
        partial,
        "the Claude Code folder could not be read, so nothing is settled: {:?}",
        record.items
    );
    assert!(sessions_left(&fx).await);
}
