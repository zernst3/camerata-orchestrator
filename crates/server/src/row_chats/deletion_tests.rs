//! What the deletions leave of the conversations: the one of a repository's source takes the ones
//! about its rows, and the one of a project is never undone by a question that comes in meanwhile.

use std::sync::atomic::{AtomicBool, Ordering};

use camerata_api_types::row_chat::{ChatId, ChatRow, ExchangeId, RowAnswer};

use super::{NewQuestion, RowChatError, RowChatStore};
use crate::client_source::delete::{delete_source, DeleteOutcome, DeleteRequest};
use crate::client_source::delete_project::{delete_all, DeleteAllRequest};
use crate::client_source::status::{source_status, RepoSourceStatus};
use crate::client_source::test_support::{fixture, Fx, REPO};
use crate::client_source::{DeletionRecord, PurgeOutcome, PurgedItem, PurgedKind};

const QUOTED: &str = "let quoted_from_a_file = load();";

fn ask(store: &RowChatStore, project: &str, repo: &str) -> Result<(ChatId, ExchangeId), String> {
    let new = NewQuestion {
        chat: None,
        again: None,
        row: ChatRow {
            key: format!("{repo}\u{0}src/a.rs\u{0}f\u{0}0"),
            repo: repo.to_string(),
            ..ChatRow::default()
        },
        question: "Is it reachable?",
        inspection: "insp-1",
        line_before: None,
        now: "2026-12-01T10:00:00Z",
    };
    store.ask(project, new).map_err(|e| e.to_string())
}

fn answer(store: &RowChatStore, project: &str, to: &(ChatId, ExchangeId)) {
    let answer = RowAnswer {
        text: format!("No: {QUOTED}"),
        ..RowAnswer::default()
    };
    store.answer(project, &to.0, &to.1, answer).expect("kept");
}

async fn delete_the_source(fx: &Fx) -> (DeletionRecord, bool) {
    let request = DeleteRequest {
        confirm: REPO.to_string(),
        include_uncommitted: false,
    };
    match delete_source(&fx.state, &fx.project_id, REPO, &request).await {
        Ok(DeleteOutcome::Done {
            record, partial, ..
        }) => (*record, partial),
        Ok(DeleteOutcome::AlreadyDeleted(_)) => panic!("already deleted"),
        Err(refusal) => panic!("refused: {refusal}"),
    }
}

fn chats_item(record: &DeletionRecord) -> &PurgedItem {
    let mut items = record.items.iter();
    let item = items.find(|i| i.kind == PurgedKind::RowChats);
    item.expect("the record names the conversations")
}

#[tokio::test]
async fn deleting_the_source_takes_the_conversations_about_that_repository_only() {
    let fx = fixture();
    let (store, pid) = (&fx.state.row_chats, fx.project_id.as_str());
    let of_repo = ask(store, pid, REPO).expect("kept");
    answer(store, pid, &of_repo);
    let other = ask(store, pid, "acme/other").expect("kept");
    let file = store.file_for(pid).expect("on disk");
    // A copy that could not be read any more, and a write that never ended.
    let aside = file.with_extension("json.corrupt");
    std::fs::write(&aside, QUOTED).expect("written");
    let second = file.with_extension("json.corrupt-2");
    std::fs::write(&second, QUOTED).expect("written");
    let half = file.with_extension("json.tmp");
    std::fs::write(&half, QUOTED).expect("written");

    let (record, partial) = delete_the_source(&fx).await;

    assert!(!partial, "{:?}", record.items);
    let item = chats_item(&record);
    assert_eq!(item.outcome, PurgeOutcome::Removed);
    assert!(item.bytes > 0);
    let text = record.render_text();
    assert!(
        text.contains("chat conversations about its findings"),
        "{text}"
    );
    let on_disk = std::fs::read_to_string(&file).expect("the other repository's stay");
    assert!(!on_disk.contains(QUOTED), "{on_disk}");
    assert!(!aside.exists() && !second.exists() && !half.exists());
    let left = store.list(pid).expect("read").0;
    assert_eq!(left.iter().map(|c| &c.id).collect::<Vec<_>>(), [&other.0]);
    // An answer that was on its way when the source went.
    let late = store.answer(pid, &of_repo.0, &of_repo.1, RowAnswer::default());
    assert!(matches!(late, Err(RowChatError::NoSuchChat)), "{late:?}");
}

/// The record is the client's proof, so it never reads as done while the conversations are there.
#[tokio::test]
async fn conversations_that_could_not_be_removed_are_said_and_finished_by_asking_again() {
    let fx = fixture();
    let (store, pid) = (&fx.state.row_chats, fx.project_id.as_str());
    ask(store, pid, REPO).expect("kept");
    // A folder with something in it stands where the file is written first.
    let in_the_way = store
        .file_for(pid)
        .expect("on disk")
        .with_extension("json.tmp");
    std::fs::create_dir(&in_the_way).expect("in the way");

    let (record, partial) = delete_the_source(&fx).await;
    assert!(partial);
    let item = chats_item(&record);
    assert!(
        matches!(item.outcome, PurgeOutcome::Failed { .. }),
        "{item:?}"
    );
    assert_eq!(store.list(pid).expect("read").0.len(), 1);
    let status = source_status(&fx.state, pid, REPO).await;
    let RepoSourceStatus::Deleted { sessions_left, .. } = status else {
        panic!("{status:?}");
    };
    assert!(sessions_left, "the card offers to finish it");

    std::fs::remove_dir(&in_the_way).expect("out of the way");
    let (record, partial) = delete_the_source(&fx).await;
    assert!(!partial, "{:?}", record.items);
    assert_eq!(chats_item(&record).outcome, PurgeOutcome::Removed);
    assert!(store.list(pid).expect("read").0.is_empty());
}

/// Questions come in from several sides while the project is closed and its file is removed. None
/// of them brings it back.
#[test]
fn no_question_brings_the_file_of_a_deleted_project_back() {
    let dir = tempfile::tempdir().expect("a folder");
    let store = RowChatStore::at(dir.path());
    for n in 0..60 {
        let project = format!("proj-{n}");
        ask(&store, &project, REPO).expect("kept");
        let file = store.file_for(&project).expect("on disk");
        let stop = AtomicBool::new(false);
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        let _ = ask(&store, &project, REPO);
                        // Four threads that never pause can keep the deletion from its turn.
                        std::thread::sleep(std::time::Duration::from_micros(100));
                    }
                });
            }
            let closed = store.close(&project);
            std::fs::remove_file(&file).expect("the deletion removes it");
            closed.for_good();
            std::thread::sleep(std::time::Duration::from_millis(1));
            stop.store(true, Ordering::Relaxed);
        });
        assert!(!file.exists(), "{project} is back");
        let refused = ask(&store, &project, REPO).expect_err("closed for good");
        assert!(refused.contains("being deleted"), "{refused}");
    }
}

async fn delete_the_project(fx: &Fx) -> bool {
    let name = fx.state.projects.get(&fx.project_id).expect("there").name;
    let request = DeleteAllRequest { confirm: name };
    let done = delete_all(&fx.state, &fx.project_id, &request).await;
    !done.expect("not refused").partial
}

#[tokio::test]
async fn a_deleted_project_takes_no_question_and_one_that_was_kept_takes_them_again() {
    let fx = fixture();
    let (store, pid) = (&fx.state.row_chats, fx.project_id.as_str());
    ask(store, pid, REPO).expect("kept");
    // The folder is not a clone of the repository any more, so the project is kept for a retry.
    let git = fx.checkout.join(".git");
    let aside = fx.root.join("git-aside");
    std::fs::rename(&git, &aside).expect("moved");
    assert!(!delete_the_project(&fx).await);
    ask(store, pid, REPO).expect("the project is still there");

    std::fs::rename(&aside, &git).expect("moved back");
    assert!(delete_the_project(&fx).await);
    ask(store, pid, REPO).expect_err("the project is gone");
    assert!(!store.file_for(pid).expect("a path").exists());
}
