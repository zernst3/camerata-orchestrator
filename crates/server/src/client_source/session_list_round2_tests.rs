//! #889 round 2: the order of a deletion and what a session list belongs to.
//!
//! The rules these tests hold:
//! - Session files are removed FIRST. A saved run folder or a session list is removed only when
//!   every session it names is clear, so a session file that cannot be removed leaves the ids a
//!   retry needs (both "Delete source" and "Delete project and all its data").
//! - Every run has its own list. A project's deletion removes the sessions of ITS runs only, never
//!   an unrelated run's, and "Delete source" on a run no project owns removes that run's alone.
//!
//! No `claude` is started: a session file is a plain file under the sandboxed Claude Code folder,
//! its id written to the run's list the way the CLI backend writes it, before the call.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use camerata_llm::session_sink::{ModelSession, SessionSink};

use super::delete::{delete_source, DeleteOutcome, DeleteRequest};
use super::delete_project::{delete_all, DeleteAllRequest};
use super::delete_project_tests::{put_run, put_run_covering};
use super::records::PurgedKind;
use super::run_sessions::delete_run_sessions;
use super::test_support::{fixture, Fx, REPO};

pub(super) const S1: &str = "11111111-1111-4111-8111-111111111111";
pub(super) const S2: &str = "22222222-2222-4222-8222-222222222222";
pub(super) const S3: &str = "33333333-3333-4333-8333-333333333333";

/// A session file with `id` under the sandbox's Claude Code folder, in a folder named `folder`.
pub(super) fn session_file(fx: &Fx, folder: &str, id: &str) -> PathBuf {
    let dir = fx
        .roots()
        .claude_projects_dir
        .unwrap()
        .join(format!("-{folder}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(&path, "the prompt, with client source").unwrap();
    path
}

/// Put `ids` on the list inside `run_json`'s folder, as the CLI backend does before each call.
pub(super) fn list_sessions(run_json: &Path, ids: &[&str]) -> PathBuf {
    let run_dir = run_json.parent().unwrap().to_path_buf();
    let list = camerata_llm::session_sink::SESSION_LIST_FILE;
    let sink = SessionSink::journaled(run_dir.join(list));
    for id in ids {
        sink.try_record(ModelSession {
            session_id: (*id).to_string(),
            cwd: "/work".to_string(),
            created_at: "2026-11-19T09:00:00Z".to_string(),
        })
        .unwrap();
    }
    run_dir
}

/// Make `dir` unwritable so a file in it cannot be removed; the returned guard restores it.
pub(super) struct Locked(PathBuf);
impl Locked {
    pub(super) fn new(dir: &Path) -> Self {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        Self(dir.to_path_buf())
    }
}
impl Drop for Locked {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

pub(super) fn delete_request() -> DeleteRequest {
    DeleteRequest {
        confirm: REPO.to_string(),
        include_uncommitted: false,
    }
}

#[tokio::test]
async fn delete_source_keeps_a_runs_list_and_folder_while_one_of_its_sessions_cannot_be_removed() {
    let fx = fixture();
    let run_json = put_run(&fx, "run-aaaaaaaaaaaa", None);
    let free = session_file(&fx, "free", S1);
    let stuck = session_file(&fx, "stuck", S2);
    let run_dir = list_sessions(&run_json, &[S1, S2]);

    let first = {
        let _locked = Locked::new(stuck.parent().unwrap());
        delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
            .await
            .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"))
    };
    let DeleteOutcome::Done { partial, .. } = first else {
        panic!("the purge ran");
    };
    assert!(partial, "a session file could not be removed");
    assert!(!free.exists(), "the removable session is gone");
    assert!(stuck.exists(), "the stuck session is still there");
    assert!(
        run_dir.join("model-sessions.jsonl").exists() && run_json.exists(),
        "the run's list and folder stay while a session it names remains"
    );

    // The retry finds the ids again and finishes.
    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    if let DeleteOutcome::Done {
        partial, record, ..
    } = second
    {
        assert!(!partial, "{:?}", record.items);
    }
    assert!(!stuck.exists(), "the retry removed the stuck session");
    assert!(
        !run_dir.exists(),
        "the run folder goes once its sessions are clear"
    );
}

#[tokio::test]
async fn delete_project_keeps_a_runs_list_and_folder_while_one_of_its_sessions_cannot_be_removed() {
    let fx = fixture();
    let run_json = put_run(&fx, "run-bbbbbbbbbbbb", Some(&fx.project_id));
    let free = session_file(&fx, "free", S1);
    let stuck = session_file(&fx, "stuck", S2);
    let run_dir = list_sessions(&run_json, &[S1, S2]);
    let req = DeleteAllRequest {
        confirm: "Acme".to_string(),
    };

    let first = {
        let _locked = Locked::new(stuck.parent().unwrap());
        delete_all(&fx.state, &fx.project_id, &req).await.unwrap()
    };
    assert!(first.partial, "a session file could not be removed");
    assert!(!free.exists());
    assert!(stuck.exists());
    assert!(
        run_dir.join("model-sessions.jsonl").exists(),
        "the list stays while a session it names remains"
    );
    assert!(
        fx.state.projects.get(&fx.project_id).is_some(),
        "the project is kept until everything is clear"
    );

    let second = delete_all(&fx.state, &fx.project_id, &req).await.unwrap();
    assert!(!second.partial, "{:?}", second.record.items);
    assert!(!stuck.exists());
    assert!(!run_dir.exists());
}

#[tokio::test]
async fn deleting_a_project_leaves_an_unrelated_no_project_runs_sessions_in_place() {
    let fx = fixture();
    // A run of this project's checkout, and a command line run over some other folder.
    let mine = put_run(&fx, "run-cccccccccccc", None);
    let mine_session = session_file(&fx, "mine", S1);
    list_sessions(&mine, &[S1]);
    let other = put_run(&fx, "run-dddddddddddd", None);
    let other_dir = fx.root.join("elsewhere").join("tool");
    std::fs::create_dir_all(&other_dir).unwrap();
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&other).unwrap()).unwrap();
    record["repos"][0]["dir"] = serde_json::json!(other_dir.to_string_lossy());
    std::fs::write(&other, serde_json::to_vec(&record).unwrap()).unwrap();
    let other_session = session_file(&fx, "other", S3);
    let other_dir_run = list_sessions(&other, &[S3]);

    let req = DeleteAllRequest {
        confirm: "Acme".to_string(),
    };
    let out = delete_all(&fx.state, &fx.project_id, &req).await.unwrap();

    assert!(!out.partial, "{:?}", out.record.items);
    assert!(
        !mine_session.exists(),
        "the project's own run's session is removed"
    );
    assert!(
        other_session.exists(),
        "an unrelated run's session is left in place"
    );
    assert!(
        other_dir_run.join("model-sessions.jsonl").exists(),
        "and so is its list"
    );
}

#[tokio::test]
async fn deleting_a_repos_source_leaves_an_unrelated_no_project_runs_sessions_in_place() {
    let fx = fixture();
    let mine = put_run(&fx, "run-eeeeeeeeeeee", None);
    let mine_session = session_file(&fx, "mine", S1);
    list_sessions(&mine, &[S1]);
    // A list from a call of some other project is never read by this deletion.
    let state_dir = fx.roots().cli_state_dir.unwrap();
    let other_list = crate::session_lists::loose_list_in(&state_dir, "some-other-project");
    std::fs::create_dir_all(other_list.parent().unwrap()).unwrap();
    let other_session = session_file(&fx, "other", S3);
    SessionSink::journaled(&other_list)
        .try_record(ModelSession {
            session_id: S3.to_string(),
            cwd: "/work".to_string(),
            created_at: String::new(),
        })
        .unwrap();

    delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"));

    assert!(!mine_session.exists());
    assert!(other_session.exists() && other_list.exists());
}

#[tokio::test]
async fn a_run_level_delete_removes_every_session_of_that_run_and_no_other() {
    let fx = fixture();
    let run = put_run(&fx, "run-ffffffffffff", None);
    let a = session_file(&fx, "one", S1);
    let b = session_file(&fx, "two", S2);
    let run_dir = list_sessions(&run, &[S1, S2]);
    let neighbour = put_run(&fx, "run-gggggggggggg", None);
    let c = session_file(&fx, "three", S3);
    let neighbour_dir = list_sessions(&neighbour, &[S3]);

    let done = delete_run_sessions(&fx.state, "run-ffffffffffff")
        .await
        .unwrap();

    assert_eq!(done.removed.sessions, 2);
    assert!(
        !a.exists() && !b.exists(),
        "both sessions of the run are removed"
    );
    assert!(
        !run_dir.join("model-sessions.jsonl").exists(),
        "its list goes once they are clear"
    );
    assert!(run.exists(), "the saved run itself and its findings stay");
    assert!(c.exists() && neighbour_dir.join("model-sessions.jsonl").exists());
    assert_eq!(
        done.message(),
        "The Claude Code session files of run run-ffffffffffff were removed from this machine. \
         Its findings, reports and any checkout stay."
    );
}

#[tokio::test]
async fn a_run_level_delete_that_cannot_remove_a_session_keeps_the_list_for_a_retry() {
    let fx = fixture();
    let run = put_run(&fx, "run-hhhhhhhhhhhh", None);
    let free = session_file(&fx, "free", S1);
    let stuck = session_file(&fx, "stuck", S2);
    let run_dir = list_sessions(&run, &[S1, S2]);
    {
        let _locked = Locked::new(stuck.parent().unwrap());
        let err = delete_run_sessions(&fx.state, "run-hhhhhhhhhhhh")
            .await
            .unwrap_err();
        assert_eq!(err.code, "sessions_not_removed", "{err}");
    }
    assert!(!free.exists() && stuck.exists());
    assert!(run_dir.join("model-sessions.jsonl").exists());
    delete_run_sessions(&fx.state, "run-hhhhhhhhhhhh")
        .await
        .unwrap();
    assert!(!stuck.exists());
}

#[tokio::test]
async fn a_run_level_delete_refuses_a_project_run_an_imported_run_and_a_bad_id() {
    let fx = fixture();
    let owned = put_run(&fx, "run-iiiiiiiiiiii", Some(&fx.project_id));
    list_sessions(&owned, &[S1]);
    let err = delete_run_sessions(&fx.state, "run-iiiiiiiiiiii")
        .await
        .unwrap_err();
    assert_eq!(err.code, "run_belongs_to_a_project", "{err}");

    // Imported: an inspection of a project carries the run's id.
    let imported = put_run(&fx, "run-jjjjjjjjjjjj", None);
    list_sessions(&imported, &[S2]);
    let mut report = super::test_support::report_at(REPO, &"0".repeat(40));
    report.run_id = Some("run-jjjjjjjjjjjj".to_string());
    fx.state.set_last_scan(fx.project_id.clone(), report);
    let err = delete_run_sessions(&fx.state, "run-jjjjjjjjjjjj")
        .await
        .unwrap_err();
    assert_eq!(err.code, "run_imported", "{err}");

    let err = delete_run_sessions(&fx.state, "../run-x")
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid_run_id", "{err}");
    let err = delete_run_sessions(&fx.state, "run-nope")
        .await
        .unwrap_err();
    assert_eq!(err.code, "unknown_run", "{err}");
}

#[tokio::test]
async fn an_unreadable_list_is_never_read_as_empty_by_a_run_level_delete() {
    let fx = fixture();
    let run = put_run(&fx, "run-kkkkkkkkkkkk", None);
    let file = session_file(&fx, "one", S1);
    let run_dir = list_sessions(&run, &[S1]);
    let list = run_dir.join("model-sessions.jsonl");
    // A damaged line in the middle.
    let good = std::fs::read_to_string(&list).unwrap();
    std::fs::write(&list, format!("{good}not json\n{good}")).unwrap();
    let err = delete_run_sessions(&fx.state, "run-kkkkkkkkkkkk")
        .await
        .unwrap_err();
    assert_eq!(err.code, "sessions_not_removed", "{err}");
    assert!(file.exists() && list.exists(), "nothing was removed");
}

/// #889: a job on the Claude Code backend whose run folder cannot be made has no place for its
/// session list, so it does not start and says why in plain words; nothing is sent to a model.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_job_with_no_run_folder_on_the_claude_code_backend_does_not_start() {
    let fx = fixture();
    let blocker = fx.root.join("not-a-folder");
    std::fs::write(&blocker, "a file where the state folder should be").unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &blocker);
    let job = crate::start_audit_job(
        &fx.state,
        super::stage2_sessions_tests::scan_request(),
        crate::AuditJobOptions {
            project_id: Some(fx.project_id.clone()),
            ..crate::AuditJobOptions::default()
        },
    )
    .await;
    let job = crate::cockpit_resume_tests::finished(&fx.state, &job).await;
    assert_eq!(job.status, "failed", "{:?}", job.message);
    let why = job.message.clone().unwrap_or_default();
    assert!(
        why.contains("cannot start on the Claude Code backend")
            && why.contains("Nothing was sent to the model")
            && why.contains("make the state folder writable"),
        "{why}"
    );
}

/// #889 (PO ruling): importing a run carries its list onto the project's inspection
/// ([`crate::session_lists::merge_run_sessions`], the step the import takes), so deleting the
/// project afterwards removes the imported run's sessions, whatever happened to the run's folder.
#[tokio::test]
async fn import_then_project_delete_removes_the_imported_runs_sessions() {
    let fx = fixture();
    let run_json = put_run(&fx, "run-llllllllllll", None);
    let a = session_file(&fx, "one", S1);
    let b = session_file(&fx, "two", S2);
    let run_dir = list_sessions(&run_json, &[S1, S2]);

    // The import: the run's list is merged into the report, which becomes the inspection.
    let mut report = super::test_support::report_at(REPO, &"0".repeat(40));
    report.run_id = Some("run-llllllllllll".to_string());
    crate::session_lists::merge_run_sessions(&mut report, &run_dir).unwrap();
    fx.state.set_last_scan(fx.project_id.clone(), report);
    let entry = fx.state.inspections.latest(&fx.project_id).unwrap();
    assert_eq!(
        entry.model_sessions.len(),
        2,
        "the inspection carries the ids"
    );
    // The run's own folder is gone (cleaned up, or moved): the inspection's ids are enough.
    std::fs::remove_dir_all(&run_dir).unwrap();

    let req = DeleteAllRequest {
        confirm: "Acme".to_string(),
    };
    let out = delete_all(&fx.state, &fx.project_id, &req).await.unwrap();

    assert!(!out.partial, "{:?}", out.record.items);
    assert!(
        !a.exists() && !b.exists(),
        "the imported run's sessions are removed"
    );
}

/// A partial delete (the checkout is gone, one session file is stuck) with `run_dir` listing both
/// sessions. Returns the stuck session file.
async fn a_partial_delete(fx: &Fx) -> PathBuf {
    let run_json = put_run(fx, "run-mmmmmmmmmmmm", None);
    let _free = session_file(fx, "free", S1);
    let stuck = session_file(fx, "stuck", S2);
    list_sessions(&run_json, &[S1, S2]);
    let _locked = Locked::new(stuck.parent().unwrap());
    let first = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"));
    let DeleteOutcome::Done { partial, .. } = first else {
        panic!("the purge ran");
    };
    assert!(partial, "a session file could not be removed");
    stuck
}

#[tokio::test]
async fn the_retry_never_removes_a_plain_folder_that_now_stands_at_the_checkout_path() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    assert!(
        !fx.checkout.exists(),
        "the first delete removed the checkout"
    );
    // Later a plain folder (no .git) with someone's files stands where the checkout was.
    std::fs::create_dir_all(&fx.checkout).unwrap();
    let keep = fx.checkout.join("keep.txt");
    std::fs::write(&keep, "not ours to delete").unwrap();

    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    assert!(
        keep.exists(),
        "a retry finishes the leftovers only: it never plans a checkout removal"
    );
    assert!(!stuck.exists(), "the stuck session is removed");
    if let DeleteOutcome::Done { record, .. } = second {
        // The one record still shows the first attempt's checkout line as removed.
        let checkout: Vec<_> = record
            .items
            .iter()
            .filter(|i| matches!(i.kind, PurgedKind::Checkout | PurgedKind::Worktree))
            .collect();
        assert_eq!(checkout.len(), 1, "{:?}", record.items);
        assert_eq!(checkout[0].outcome, super::records::PurgeOutcome::Removed);
    }
}

#[tokio::test]
async fn the_retry_still_needs_the_typed_name() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    let wrong = DeleteRequest {
        confirm: "something-else".to_string(),
        include_uncommitted: false,
    };
    let refused = delete_source(&fx.state, &fx.project_id, REPO, &wrong).await;
    let Err(refusal) = refused else {
        panic!("a retry with the wrong name must be refused");
    };
    assert_eq!(refusal.code, "confirmation_mismatch", "{refusal}");
    assert!(stuck.exists(), "nothing was removed by the refused retry");
}

#[tokio::test]
async fn a_run_level_delete_of_a_run_with_no_sessions_says_nothing_was_removed() {
    let fx = fixture();
    let _run = put_run(&fx, "run-nnnnnnnnnnnn", None);

    let done = delete_run_sessions(&fx.state, "run-nnnnnnnnnnnn")
        .await
        .unwrap();

    assert_eq!(done.removed.sessions, 0);
    assert_eq!(
        done.message(),
        "Run run-nnnnnnnnnnnn had no Claude Code session files on this machine. Nothing was removed."
    );
}

#[tokio::test]
async fn the_project_delete_confirmation_names_the_command_line_runs_it_will_also_remove() {
    use axum::extract::{Path as AxPath, State};
    let fx = fixture();
    // Two command line runs of the project's checkout (they belong to no project).
    let one = put_run(&fx, "run-oooooooooooo", None);
    let two = put_run(&fx, "run-pppppppppppp", None);
    let _ = (&one, &two);

    let resp = super::delete_project::delete_all_preview(
        State(fx.state.clone()),
        AxPath(fx.project_id.clone()),
    )
    .await;
    let body = axum::body::to_bytes(
        axum::response::IntoResponse::into_response(resp).into_body(),
        usize::MAX,
    )
    .await
    .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let said: Vec<String> = v["plan"]["extra_run_sentences"]
        .as_array()
        .expect("the plan carries the sentences")
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("This also removes 2 command line runs of the same checkout"),
        "{said:?}"
    );
    assert!(
        said[0].contains("run-oooooooooooo") && said[0].contains("run-pppppppppppp"),
        "{said:?}"
    );
    assert!(one.exists() && two.exists(), "a preview removes nothing");
}

#[tokio::test]
async fn the_source_status_says_when_a_deleted_repo_still_has_sessions_left() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    let status = super::status::source_status(&fx.state, &fx.project_id, REPO).await;
    let super::status::RepoSourceStatus::Deleted { sessions_left, .. } = status else {
        panic!("the repo reads as deleted");
    };
    assert!(sessions_left, "a session file is still on disk");

    // Finishing the delete clears it.
    delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    assert!(!stuck.exists());
    let status = super::status::source_status(&fx.state, &fx.project_id, REPO).await;
    let super::status::RepoSourceStatus::Deleted { sessions_left, .. } = status else {
        panic!("the repo reads as deleted");
    };
    assert!(!sessions_left, "nothing is left to finish");
}

/// A run whose list names sessions that had no file left says so in a sentence of its own.
#[tokio::test]
async fn a_run_level_delete_of_listed_sessions_with_no_files_left_says_so() {
    let fx = fixture();
    let two = put_run(&fx, "run-qqqqqqqqqqqq", None);
    list_sessions(&two, &[S1, S2]);
    let done = delete_run_sessions(&fx.state, "run-qqqqqqqqqqqq")
        .await
        .unwrap();
    assert_eq!(done.removed.sessions, 2);
    assert_eq!(done.removed.files_removed, 0);
    assert_eq!(
        done.message(),
        "The 2 Claude Code sessions listed for run run-qqqqqqqqqqqq had no files left on this machine. Nothing was removed."
    );

    let one = put_run(&fx, "run-rrrrrrrrrrrr", None);
    list_sessions(&one, &[S3]);
    let done = delete_run_sessions(&fx.state, "run-rrrrrrrrrrrr")
        .await
        .unwrap();
    assert_eq!(
        done.message(),
        "The Claude Code session listed for run run-rrrrrrrrrrrr had no file left on this machine. Nothing was removed."
    );
}

/// Build a mirror of `real` at `run_root` as a scan does, then leave it behind as a killed scan.
fn leave_mirror(real: &Path, run_root: &Path) {
    let mirror = crate::scan_mirror::Mirror::build_blocking(
        real,
        &["src/main.rs".to_string()],
        run_root,
        "other_lib",
        &|_| None,
    )
    .unwrap();
    std::mem::forget(mirror);
}

/// A folder that is not the repo's clone, with a saved run that covers it (and a session file on
/// the run's list) and a named scan mirror of it: things a retry keyed on the repo's folder
/// setting of today would take.
struct Bystander {
    run_dir: PathBuf,
    session: PathBuf,
    mirror: PathBuf,
    folder: PathBuf,
}

fn plant_a_bystander(fx: &Fx) -> Bystander {
    let folder = fx.root.join("work").join("somewhere-else");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("src/main.rs"), "pub fn not_this_repo() {}\n").unwrap();
    let run = put_run_covering(fx, "run-ssssssssssss", None, &folder);
    let session = session_file(fx, "bystander", S3);
    let run_dir = list_sessions(&run, &[S3]);
    let mirror = fx
        .root
        .join("cli-state")
        .join("camerata")
        .join("scan-mirrors/scan-9-9-0");
    leave_mirror(&folder, &mirror);
    Bystander {
        run_dir,
        session,
        mirror,
        folder,
    }
}

fn assert_bystander_untouched(b: &Bystander) {
    assert!(b.run_dir.exists(), "the other run's folder stays");
    assert!(b.session.exists(), "the other run's session file stays");
    assert!(b.mirror.exists(), "the unrelated scan mirror stays");
    assert!(b.folder.join("src/main.rs").exists(), "the folder stays");
}

#[tokio::test]
async fn the_retry_ignores_a_repo_path_that_was_changed_after_the_first_delete() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    let b = plant_a_bystander(&fx);
    // The repo's local path now points at the other folder.
    fx.state
        .settings
        .set_repo_path(REPO, Some(b.folder.to_string_lossy().into_owned()));

    delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));

    assert!(!stuck.exists(), "the first run's stuck session is removed");
    assert_bystander_untouched(&b);
}

#[tokio::test]
async fn the_retry_ignores_an_unresolvable_folder_and_never_matches_every_mirror() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    let b = plant_a_bystander(&fx);
    // No workspace root and no override: the folder cannot be resolved at all.
    fx.state.settings.set_workspace_root(None);
    fx.state.settings.set_repo_path(REPO, None);

    delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));

    assert!(!stuck.exists(), "the first run's stuck session is removed");
    assert_bystander_untouched(&b);
}

#[tokio::test]
async fn finishing_a_delete_carries_the_one_record_forward_and_keeps_both_attempts() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    let first = fx
        .state
        .source_records
        .latest_deletion(&fx.project_id, REPO)
        .expect("the first record");
    let first_files = first.total_files;

    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    let DeleteOutcome::Done { partial, .. } = second else {
        panic!("the retry ran");
    };
    assert!(!partial);
    assert!(!stuck.exists());

    let all = fx.state.source_records.deletions(&fx.project_id);
    assert_eq!(all.len(), 1, "no second record is written: {all:?}");
    let record = &all[0];
    assert_eq!(record.id, first.id, "it is the same record");
    assert_eq!(record.seq, first.seq);
    // The checkout line survived, and so did everything else the first attempt recorded.
    let checkout = record
        .items
        .iter()
        .find(|i| i.kind == PurgedKind::Checkout)
        .expect("the checkout line");
    assert_eq!(checkout.outcome, super::records::PurgeOutcome::Removed);
    assert_eq!(record.path, first.path);
    assert_eq!(record.head_sha_at_deletion, first.head_sha_at_deletion);
    assert!(record.total_files >= first_files, "{record:?}");
    // The retried session shows both attempts, and the header has the second attempt's date.
    assert_eq!(record.later_attempts.len(), 1);
    assert_eq!(record.retried.len(), 2, "{:?}", record.retried);
    let text = record.render_text();
    assert!(text.contains("First attempt "), "{text}");
    assert!(text.contains("not removed ("), "{text}");
    assert!(text.contains(": removed."), "{text}");
    assert!(text.contains("Finished again"), "{text}");
    assert!(!text.contains("NOT REMOVED"), "{text}");
}

#[tokio::test]
async fn a_checkout_the_first_delete_could_not_remove_still_reads_failed_after_the_retry() {
    let fx = fixture();
    let _stuck = a_partial_delete(&fx).await;
    let mut standing = fx
        .state
        .source_records
        .latest_deletion(&fx.project_id, REPO)
        .unwrap();
    for item in standing
        .items
        .iter_mut()
        .filter(|i| i.kind == PurgedKind::Checkout)
    {
        item.outcome = super::records::PurgeOutcome::Failed {
            error: "a folder is locked".to_string(),
        };
    }
    fx.state
        .source_records
        .replace_deletion(&fx.project_id, standing)
        .unwrap();

    delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));

    let record = fx
        .state
        .source_records
        .latest_deletion(&fx.project_id, REPO)
        .unwrap();
    let checkout = record
        .items
        .iter()
        .find(|i| i.kind == PurgedKind::Checkout)
        .expect("the checkout line is still there");
    assert!(
        matches!(&checkout.outcome, super::records::PurgeOutcome::Failed { error } if error == "a folder is locked"),
        "{checkout:?}"
    );
    assert!(record
        .render_text()
        .contains("NOT REMOVED: a folder is locked"));
}

/// The retry's outcome must never read clean while a session file is left.
fn assert_clean(fx: &Fx, record: &super::records::DeletionRecord) {
    assert!(
        !super::delete::left_session_items(record),
        "{:?}",
        record.items
    );
    assert!(!record.render_text().contains("NOT REMOVED"));
    let _ = fx;
}

#[tokio::test]
async fn a_session_the_retry_cannot_remove_and_the_record_never_listed_keeps_the_record_failed() {
    let fx = fixture();
    let stuck = a_partial_delete(&fx).await;
    // Before the retry the project's inspection gains an id the first attempt never saw.
    let mut report = super::test_support::report_at(REPO, &"0".repeat(40));
    report.provenance.model_sessions = vec![ModelSession {
        session_id: S3.to_string(),
        cwd: "/work".to_string(),
        created_at: "2026-11-19T09:00:00Z".to_string(),
    }];
    fx.state.set_last_scan(fx.project_id.clone(), report);
    let new_file = session_file(&fx, "newlocked", S3);

    let second = {
        let _locked = Locked::new(new_file.parent().unwrap());
        delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
            .await
            .unwrap_or_else(|r| panic!("the retry ran: {r:?}"))
    };
    let DeleteOutcome::Done {
        partial, record, ..
    } = second
    else {
        panic!("the retry ran");
    };
    assert!(!stuck.exists(), "the old stuck session is removed");
    assert!(new_file.exists(), "the new one could not be");
    assert!(partial, "{:?}", record.items);
    assert!(super::delete::left_session_items(&record));
    assert!(record.render_text().contains("NOT REMOVED"));
}

#[tokio::test]
async fn a_list_that_was_unreadable_and_is_repaired_clears_on_the_retry() {
    let fx = fixture();
    let run_json = put_run(&fx, "run-uuuuuuuuuuuu", None);
    let run_dir = list_sessions(&run_json, &[S1]);
    let list = run_dir.join("model-sessions.jsonl");
    let good = std::fs::read_to_string(&list).unwrap();
    std::fs::write(&list, format!("{good}this line is damaged\n{good}")).unwrap();

    let first = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"));
    let DeleteOutcome::Done { partial, .. } = first else {
        panic!("the purge ran");
    };
    assert!(partial, "an unreadable list is kept and recorded");
    // The operator repairs the list.
    std::fs::write(&list, &good).unwrap();

    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    let DeleteOutcome::Done {
        partial, record, ..
    } = second
    else {
        panic!("the retry ran");
    };
    assert!(!partial, "{:?}", record.items);
    assert_clean(&fx, &record);
    assert!(!run_dir.exists());
    assert!(matches!(
        delete_source(&fx.state, &fx.project_id, REPO, &delete_request()).await,
        Ok(DeleteOutcome::AlreadyDeleted(_))
    ));
}

#[tokio::test]
async fn a_session_folder_removed_by_hand_clears_on_the_retry() {
    let fx = fixture();
    let run_json = put_run(&fx, "run-vvvvvvvvvvvv", None);
    let run_dir = list_sessions(&run_json, &[S2]);
    // Only the session's folder exists (no .jsonl); it cannot be removed.
    let folder = fx
        .roots()
        .claude_projects_dir
        .unwrap()
        .join("-stuck")
        .join(S2);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes"), "x").unwrap();
    let first = {
        let _locked = Locked::new(folder.parent().unwrap());
        delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
            .await
            .unwrap_or_else(|r| panic!("the deletion ran: {r:?}"))
    };
    let DeleteOutcome::Done { partial, .. } = first else {
        panic!("the purge ran");
    };
    assert!(partial, "the folder could not be removed");
    std::fs::remove_dir_all(&folder).unwrap();

    let second = delete_source(&fx.state, &fx.project_id, REPO, &delete_request())
        .await
        .unwrap_or_else(|r| panic!("the retry ran: {r:?}"));
    let DeleteOutcome::Done {
        partial, record, ..
    } = second
    else {
        panic!("the retry ran");
    };
    assert!(!partial, "{:?}", record.items);
    assert_clean(&fx, &record);
    assert!(!run_dir.exists());
    assert!(matches!(
        delete_source(&fx.state, &fx.project_id, REPO, &delete_request()).await,
        Ok(DeleteOutcome::AlreadyDeleted(_))
    ));
}
