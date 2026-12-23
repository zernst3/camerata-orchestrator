//! #815: a project delete and a checkout purge take each saved run's lock before they delete its
//! folder, so a delete never removes a folder a live run is writing.
//!
//! Before this, both checked that no run was live and then deleted: a run that started or resumed
//! between the check and the delete lost its folder while it held the run's lock (the checkout
//! purge did not even check). Now every run folder a delete covers is locked first, a live run
//! refuses the whole delete with the run named and nothing removed, and each folder is removed
//! under its lock, `run.json` marked first, the lock let go only once the folder is gone.
//!
//! Every race here is put at an exact point (a lock held before the delete, or taken by a hook
//! between the plan and the delete): no test sleeps or races a thread.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::delete::{delete_source, DeleteOutcome};
use super::delete_project::{delete_all, DeleteAllRequest, AFTER_PLAN};
use super::delete_project_tests::put_run;
use super::purge::{remove_saved_run, HeldRuns, FAIL_FOLDER_REMOVAL};
use super::records::PurgeOutcome;
use super::session_list_round2_tests::{delete_request, list_sessions, session_file, S1};
use super::status::{source_status, RepoSourceStatus};
use super::test_support::{fixture, Fx, REPO};
use crate::run_store::{set_lock_hook, LockPoint, RunLock};

const RUN: &str = "run-aaaaaaaaaaaa";

fn delete_all_request() -> DeleteAllRequest {
    DeleteAllRequest {
        confirm: "Acme".to_string(),
    }
}

/// The run folder of the saved run whose `run.json` is `run_json`.
fn folder_of(run_json: &Path) -> PathBuf {
    run_json.parent().unwrap().to_path_buf()
}

/// The fixture's source is not recorded as deleted.
async fn source_not_deleted(fx: &Fx) -> bool {
    !matches!(
        source_status(&fx.state, &fx.project_id, REPO).await,
        RepoSourceStatus::Deleted { .. }
    )
}

#[tokio::test]
async fn a_checkout_purge_refuses_while_a_run_it_covers_is_live_and_removes_nothing() {
    let fx = fixture();
    let run_json = put_run(&fx, RUN, None);
    let run_dir = folder_of(&run_json);
    // The run's worker holds its lock: it is writing into the folder right now.
    let lock = RunLock::acquire(&run_dir).expect("the worker takes the run's lock");

    let outcome = delete_source(&fx.state, &fx.project_id, REPO, &delete_request()).await;
    let record_left = run_json.is_file();
    let lock_file_left = run_dir.join("lock.json").is_file();
    drop(lock);

    let refusal = match outcome {
        Err(refusal) => refusal,
        Ok(_) => panic!(
            "the purge went ahead while the run was live (its run.json {})",
            if record_left {
                "is still there"
            } else {
                "is gone"
            }
        ),
    };
    assert_eq!(refusal.code, "scan_in_progress", "{refusal:?}");
    assert!(
        refusal.message.contains(RUN),
        "the refusal names the live run: {}",
        refusal.message
    );
    assert!(
        record_left && lock_file_left,
        "the live run's folder stays whole"
    );
    assert!(
        fx.checkout.exists(),
        "nothing was removed: the checkout stays"
    );
    assert!(source_not_deleted(&fx).await, "no deletion was recorded");

    // Once the run has finished, the same delete goes ahead and removes the folder.
    let done = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the delete ran once the run finished: {r:?}"));
    assert!(matches!(done, DeleteOutcome::Done { partial: false, .. }));
    assert!(
        !run_dir.exists(),
        "the run folder goes once nothing holds it"
    );
}

#[tokio::test]
async fn a_project_delete_refuses_a_run_that_turns_live_after_its_check_and_removes_nothing() {
    let fx = fixture();
    let run_json = put_run(&fx, RUN, Some(&fx.project_id));
    let run_dir = folder_of(&run_json);
    // The plan looks at the run's lock and finds nothing working on it; then, before anything is
    // deleted, the run is resumed and its worker takes the lock.
    let held: Rc<RefCell<Option<RunLock>>> = Rc::new(RefCell::new(None));
    {
        let held = held.clone();
        let run_dir = run_dir.clone();
        AFTER_PLAN.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                *held.borrow_mut() =
                    Some(RunLock::acquire(&run_dir).expect("the resume takes the run's lock"));
            }))
        });
    }

    let outcome = delete_all(&fx.state, &fx.project_id, &delete_all_request()).await;
    let record_left = run_json.is_file();
    let resumed = held.borrow_mut().take();
    assert!(
        resumed.is_some(),
        "the run turned live between the plan and the delete"
    );
    drop(resumed);

    let refusal = match outcome {
        Err(refusal) => refusal,
        Ok(out) => panic!(
            "the delete went ahead while the run was live (its run.json {}): {:?}",
            if record_left {
                "is still there"
            } else {
                "is gone"
            },
            out.record.items
        ),
    };
    assert_eq!(refusal.code, "scan_in_progress", "{refusal:?}");
    assert!(
        refusal.message.contains(RUN),
        "the refusal names the live run: {}",
        refusal.message
    );
    assert!(record_left, "the live run's folder stays whole");
    assert!(
        fx.checkout.exists(),
        "nothing was removed: the checkout stays"
    );
    assert!(
        fx.state.projects.get(&fx.project_id).is_some(),
        "the project stays"
    );

    // Once the run has finished, the same delete goes ahead and removes the folder.
    let out = delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("the delete ran once the run finished: {r:?}"));
    assert!(!out.partial, "{:?}", out.record.items);
    assert!(
        !run_dir.exists(),
        "the run folder goes once nothing holds it"
    );
}

#[tokio::test]
async fn the_retry_of_a_checkout_purge_refuses_while_the_run_it_kept_is_live() {
    let fx = fixture();
    let run_json = put_run(&fx, RUN, None);
    let session = session_file(&fx, "kept", S1);
    let run_dir = list_sessions(&run_json, &[S1]);
    // The run's list is damaged in the middle, so it cannot be read: the first delete keeps the
    // run folder (and the session it may name) for the retry. (A damaged list, not a folder made
    // unwritable, so the test holds for every user, root included.)
    let list = run_dir.join(camerata_llm::session_sink::SESSION_LIST_FILE);
    let good = std::fs::read_to_string(&list).unwrap();
    std::fs::write(&list, format!("not a session\n{good}")).unwrap();
    let first = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the first delete ran: {r:?}"));
    assert!(matches!(first, DeleteOutcome::Done { partial: true, .. }));
    assert!(run_json.is_file(), "the run folder was kept for the retry");
    std::fs::write(&list, good).unwrap();

    // The retry, while a worker holds the run's lock.
    let lock = RunLock::acquire(&run_dir).expect("the worker takes the run's lock");
    let outcome = delete_source(&fx.state, &fx.project_id, REPO, &delete_request()).await;
    let record_left = run_json.is_file();
    drop(lock);
    let refusal = match outcome {
        Err(refusal) => refusal,
        Ok(_) => panic!(
            "the retry went ahead while the run was live (its run.json {})",
            if record_left {
                "is still there"
            } else {
                "is gone"
            }
        ),
    };
    assert!(refusal.message.contains(RUN), "{}", refusal.message);
    assert!(record_left, "the live run's folder stays whole");
    assert!(session.exists(), "nothing was removed by the refused retry");

    let done = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran once the run finished: {r:?}"));
    assert!(matches!(done, DeleteOutcome::Done { partial: false, .. }));
    assert!(!run_dir.exists() && !session.exists());
}

/// What the lock hook saw of the run in `run_dir`: whether `run.json` was there when the delete
/// took the lock, and whether the folder was there when it began to let the lock go.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Seen {
    record_at_take: Option<bool>,
    folder_at_release: Option<bool>,
}

fn watch(run_dir: &Path) -> (Rc<RefCell<Seen>>, crate::run_store::LockHookGuard) {
    let seen = Rc::new(RefCell::new(Seen::default()));
    let watched = run_dir.to_path_buf();
    let guard = {
        let seen = seen.clone();
        set_lock_hook(Box::new(move |point, at| {
            if at != watched {
                return;
            }
            let mut seen = seen.borrow_mut();
            match point {
                LockPoint::BeforeTake => {
                    seen.record_at_take
                        .get_or_insert(at.join("run.json").is_file());
                }
                LockPoint::DropStep("heartbeat stopped") => {
                    seen.folder_at_release.get_or_insert(at.exists());
                }
                _ => {}
            }
        }))
    };
    (seen, guard)
}

#[tokio::test]
async fn a_checkout_purge_deletes_a_run_folder_under_its_lock() {
    let fx = fixture();
    let run_dir = folder_of(&put_run(&fx, RUN, None));
    let (seen, _hook) = watch(&run_dir);

    delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the delete ran: {r:?}"));

    assert_eq!(
        *seen.borrow(),
        Seen {
            record_at_take: Some(true),
            folder_at_release: Some(false),
        },
        "the lock is taken while the run is whole and let go only once its folder is gone"
    );
}

#[tokio::test]
async fn a_project_delete_deletes_a_run_folder_under_its_lock() {
    let fx = fixture();
    let run_dir = folder_of(&put_run(&fx, RUN, Some(&fx.project_id)));
    let (seen, _hook) = watch(&run_dir);

    delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("the delete ran: {r:?}"));

    assert_eq!(
        *seen.borrow(),
        Seen {
            record_at_take: Some(true),
            folder_at_release: Some(false),
        },
        "the lock is taken while the run is whole and let go only once its folder is gone"
    );
}

#[tokio::test]
async fn a_run_folder_whose_lock_is_not_held_is_never_removed() {
    let fx = fixture();
    let run_dir = folder_of(&put_run(&fx, RUN, None));
    // No lock was taken for it: the folder stays and the item reads failed.
    let mut none = HeldRuns::default();
    let outcome = remove_saved_run(&mut none, None, run_dir.clone(), Vec::new(), None).await;
    assert!(
        matches!(outcome, PurgeOutcome::Failed { .. }),
        "{outcome:?}"
    );
    assert!(run_dir.join("run.json").is_file(), "the folder stays");

    // A path whose lock cannot be taken (a file where a run folder should be) is kept, named.
    let not_a_folder = run_dir.parent().unwrap().join("run-bbbbbbbbbbbb");
    std::fs::write(&not_a_folder, "not a run folder").unwrap();
    let mut held = HeldRuns::take([not_a_folder.clone()]).expect("no run is live");
    let outcome = remove_saved_run(&mut held, None, not_a_folder.clone(), Vec::new(), None).await;
    let PurgeOutcome::Failed { error } = outcome else {
        panic!("removed without its lock: {outcome:?}");
    };
    assert!(error.contains("lock could not be taken"), "{error}");
    assert!(not_a_folder.is_file(), "it stays");
}

/// Make the removal of the run folder at `run_dir` fail once, after its record step.
fn fail_folder_removal_once(run_dir: &Path) {
    FAIL_FOLDER_REMOVAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(run_dir.to_path_buf());
}

#[tokio::test]
async fn a_project_delete_retried_after_a_run_folder_was_half_removed_removes_the_rest() {
    let fx = fixture();
    let run_dir = folder_of(&put_run(&fx, RUN, Some(&fx.project_id)));
    fail_folder_removal_once(&run_dir);

    let first = delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("the first delete ran: {r:?}"));
    assert!(first.partial, "{:?}", first.record.items);
    let run_path = run_dir.to_string_lossy().into_owned();
    assert!(
        first
            .record
            .items
            .iter()
            .any(|i| i.path == run_path && matches!(i.outcome, PurgeOutcome::Failed { .. })),
        "the run folder reads failed: {:?}",
        first.record.items
    );
    assert!(
        run_dir.exists(),
        "the half-removed run folder is still there"
    );
    assert!(
        fx.state.projects.get(&fx.project_id).is_some(),
        "the project is kept for the retry"
    );

    // Delete again: the half-removed folder is listed, locked and removed, and only then is the
    // project reported removed.
    let second = delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    assert!(
        !run_dir.exists(),
        "the retry reported the project removed ({}) while the run folder is still on disk, \
         named in no record: {:?}",
        if second.partial {
            "partial"
        } else {
            "complete"
        },
        second.record.items
    );
    assert!(!second.partial, "{:?}", second.record.items);
    assert!(
        second.record.items.iter().any(|i| i.path == run_path),
        "the retry's record names the run folder: {:?}",
        second.record.items
    );
}

#[tokio::test]
async fn a_checkout_purge_retried_after_a_run_folder_was_half_removed_removes_the_rest() {
    let fx = fixture();
    let run_dir = folder_of(&put_run(&fx, RUN, None));
    fail_folder_removal_once(&run_dir);

    let first = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the first delete ran: {r:?}"));
    assert!(matches!(first, DeleteOutcome::Done { partial: true, .. }));
    assert!(
        run_dir.exists(),
        "the half-removed run folder is still there"
    );

    // A second full delete (the standing record's retry) removes the rest.
    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    assert!(matches!(second, DeleteOutcome::Done { partial: false, .. }));
    assert!(
        !run_dir.exists(),
        "the retry removed the rest of the run folder"
    );
}

/// #1011: a saved-run cleanup whose folder removal fails part way leaves a folder the next project
/// delete finds and removes: what is left keeps its record, marked as a delete marks it, and the
/// cleanup reports the run failed instead of removed.
#[tokio::test]
async fn a_project_delete_after_a_cleanup_half_removed_a_run_folder_removes_the_rest() {
    let fx = fixture();
    let run_dir = folder_of(&put_run(&fx, RUN, Some(&fx.project_id)));
    let runs_root = run_dir.parent().unwrap().to_path_buf();
    fail_folder_removal_once(&run_dir);

    let cleanup = crate::run_store::prune_runs_report_in(&runs_root, "k", 0, None);

    assert!(
        cleanup.failed.iter().any(|(id, _)| id == RUN) && cleanup.deleted.is_empty(),
        "the cleanup reports the run it could not remove: {cleanup:?}"
    );
    assert!(
        run_dir.exists(),
        "the half-removed run folder is still there"
    );

    let out = delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("the project delete ran: {r:?}"));
    assert!(
        !run_dir.exists(),
        "the project delete removed what the cleanup left: {:?}",
        out.record.items
    );
    assert!(!out.partial, "{:?}", out.record.items);
    let run_path = run_dir.to_string_lossy().into_owned();
    assert!(
        out.record.items.iter().any(|i| i.path == run_path),
        "its record names the run folder: {:?}",
        out.record.items
    );
}
