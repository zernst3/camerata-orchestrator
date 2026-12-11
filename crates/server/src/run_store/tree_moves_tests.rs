//! Two changes the resume's tree check must see between attempts (#987, #897): an untracked file
//! whose content was edited, and a repository folder reached through a link that was moved to
//! another folder. A resume over either would mix findings from two versions of the code (or from
//! a folder the run never read), so both are refused in plain words, never resumed.
//!
//! Each test makes its repository with the system git; where none is installed it says so and
//! returns (it is never marked ignored).

use std::path::Path;

use super::tree_state_tests::{
    check, git_fixture, key, models, new_run, run, saved, skipped_without_git, state_dir, write,
};
use super::{open_for_resume, read_record, tree_state, RunStore, RunStoreError};

fn pin() -> crate::run_store::engine_pin::EnginePin {
    crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default())
}

/// The refusal of a resume of the run `id` over `dir`, or a panic naming `what` when it resumed.
fn refusal(id: &str, dir: &Path, what: &str) -> String {
    let sources = vec![("acme/api".to_string(), dir.to_path_buf())];
    match open_for_resume(id, &sources, &key(), &models(), &pin()) {
        Err(RunStoreError::Refused(message)) => message,
        Err(other) => panic!("{what}: refused for another reason: {other}"),
        Ok(_) => panic!("{what}: the resume went ahead"),
    }
}

/// Red first for #987: an untracked file whose content is edited between two attempts is a
/// change. Before, the digest named an untracked file by its path only (git's status does the
/// same), so the resume went ahead on code the run never read.
#[test]
#[serial_test::serial(process_env)]
fn an_untracked_file_edited_between_attempts_is_refused() {
    if skipped_without_git("an_untracked_file_edited_between_attempts_is_refused") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    write(&dir, "notes/draft.rs", "fn draft() {}\n");

    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);

    // The same untracked file, as the run read it: the resume goes ahead.
    let sources = vec![("acme/api".to_string(), dir.clone())];
    let (reopened, _) = open_for_resume(&id, &sources, &key(), &models(), &pin())
        .unwrap_or_else(|e| panic!("the unchanged tree was refused: {e}"));
    drop(reopened);

    // Edited between attempts: refused, naming the file.
    write(&dir, "notes/draft.rs", "fn draft() { edited() }\n");
    let message = refusal(&id, &dir, "an untracked file edited between attempts");
    assert!(
        message.contains("changes that were not there") && message.contains("notes/draft.rs"),
        "{message}"
    );

    // Put back as it was: the resume goes ahead again.
    write(&dir, "notes/draft.rs", "fn draft() {}\n");
    let (reopened, _) = open_for_resume(&id, &sources, &key(), &models(), &pin())
        .unwrap_or_else(|e| panic!("the untracked file put back was refused: {e}"));
    drop(reopened);
}

/// Red first for #897: the repository folder is reached through a link, and the link is moved to
/// another folder between start and resume. The other folder holds the same commit and the same
/// tree, so the tree check alone passed it; but the run read the first folder. Refused, naming
/// both folders.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_repository_link_moved_to_another_folder_is_refused() {
    if skipped_without_git("a_repository_link_moved_to_another_folder_is_refused") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let first = tmp.path().join("acme-api-first");
    git_fixture(&first);
    let second = tmp.path().join("acme-api-second");
    copy_folder(&first, &second);
    let link = tmp.path().join("acme-api");
    std::os::unix::fs::symlink(&first, &link).unwrap();

    let store = RunStore::create(new_run(&link)).unwrap();
    let id = store.run_id();
    drop(store);

    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&second, &link).unwrap();
    let message = refusal(&id, &link, "a link moved to another folder");
    let first = first.canonicalize().unwrap();
    let second = second.canonicalize().unwrap();
    assert!(
        message.contains(&first.display().to_string())
            && message.contains(&second.display().to_string())
            && message.contains(&link.display().to_string()),
        "the refusal names the link and both folders: {message}"
    );

    // Moved back: the resume goes ahead.
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&first, &link).unwrap();
    let sources = vec![("acme/api".to_string(), link.clone())];
    let (reopened, _) = open_for_resume(&id, &sources, &key(), &models(), &pin())
        .unwrap_or_else(|e| panic!("the link moved back was refused: {e}"));
    drop(reopened);
}

/// A run saved between #735 and #987 holds version 2 digests: untracked files by path only. It is
/// compared under its own rule, then read under the content rule: it resumes only when the tree
/// has no untracked file now; with one it is refused in plain words (its content was never
/// recorded), never called a change and never resumed.
#[test]
#[serial_test::serial(process_env)]
fn a_version_2_digest_resumes_only_without_untracked_files() {
    if skipped_without_git("a_version_2_digest_resumes_only_without_untracked_files") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);

    // Saved with a tracked edit: the same edit resumes, another is a change.
    write(&dir, "a.txt", "two\n");
    let then = tree_state(&dir);
    let record = saved(&dir, then.commit.clone(), &then.digest_v2, None);
    assert_eq!(check(&record, &dir), Ok(()));
    write(&dir, "a.txt", "three\n");
    let changed = check(&record, &dir);
    assert!(
        matches!(&changed, Err(RunStoreError::Refused(m)) if m.contains("changes that were not there")),
        "{changed:?}"
    );

    // Saved with an untracked file: refused even when nothing changed, because version 2 holds
    // no content to compare.
    write(&dir, "a.txt", "one\n");
    write(&dir, "draft.rs", "fn draft() {}\n");
    let then = tree_state(&dir);
    let record = saved(&dir, then.commit.clone(), &then.digest_v2, None);
    let refused = check(&record, &dir);
    let Err(RunStoreError::Refused(message)) = &refused else {
        panic!("a version 2 digest with an untracked file resumed: {refused:?}");
    };
    assert!(
        message.contains("recorded untracked files by name only")
            && message.contains("start a new run"),
        "{message}"
    );
    assert!(
        !message.contains("changes that were not there"),
        "{message}"
    );

    // A tree the run left behind in version 3 is enough on its own.
    let record = saved(
        &dir,
        then.commit.clone(),
        &then.digest_v2,
        Some(&then.digest),
    );
    assert_eq!(check(&record, &dir), Ok(()));
}

/// An untracked repository inside the tree (git names it as one folder) counts by its content too:
/// an edit inside it is a change, and so is a new untracked file in an untracked folder.
#[test]
#[serial_test::serial(process_env)]
fn an_untracked_repository_inside_the_tree_counts_by_its_content() {
    if skipped_without_git("an_untracked_repository_inside_the_tree_counts_by_its_content") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let nested = dir.join("vendor").join("acme-lib");
    git_fixture(&nested);
    let before = tree_state(&dir);
    assert!(
        before.changed.iter().any(|p| p == "vendor/acme-lib"),
        "git names the nested repository as one folder: {:?}",
        before.changed
    );

    write(&nested, "a.txt", "edited\n");
    let edited = tree_state(&dir);
    assert_eq!(before.digest_v2, edited.digest_v2, "git's view is the same");
    assert_ne!(
        before.digest, edited.digest,
        "an edit inside it is a change"
    );

    write(&nested, "a.txt", "one\n");
    assert_eq!(
        tree_state(&dir).digest,
        before.digest,
        "put back, it is the same"
    );
    write(&nested, "notes/new.rs", "fn new() {}\n");
    assert_ne!(
        tree_state(&dir).digest,
        before.digest,
        "an untracked file inside it is a change"
    );
    run(&nested, &["add", "-A"]);
    run(&nested, &["commit", "-q", "-m", "more"]);
    assert_ne!(
        tree_state(&dir).digest,
        before.digest,
        "a commit inside it is a change"
    );
}

/// A run saved before #897 recorded no folder its repository path leads to. Whether the path still
/// leads to the folder the run read cannot be told, so the run is refused in plain words.
#[test]
#[serial_test::serial(process_env)]
fn a_run_saved_without_its_folder_is_refused() {
    if skipped_without_git("a_run_saved_without_its_folder_is_refused") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let now = tree_state(&dir);
    let mut record = saved(&dir, now.commit.clone(), &now.digest, None);
    assert_eq!(check(&record, &dir), Ok(()));
    record.repos[0].resolved = None;
    let refused = check(&record, &dir);
    let Err(RunStoreError::Refused(message)) = &refused else {
        panic!("a run with no recorded folder resumed: {refused:?}");
    };
    assert!(
        message.contains("saved before Camerata recorded the folder")
            && message.contains(&dir.display().to_string())
            && message.contains("start a new run"),
        "{message}"
    );
}

/// The run records the folder its repository path led to at the start, every link followed.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_new_run_records_the_folder_its_path_leads_to() {
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let folder = tmp.path().join("acme-api-first");
    std::fs::create_dir_all(&folder).unwrap();
    let link = tmp.path().join("acme-api");
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    let store = RunStore::create(new_run(&link)).unwrap();
    let id = store.run_id();
    drop(store);
    let repo = &read_record(&id).unwrap().repos[0];
    assert_eq!(repo.dir, link.to_string_lossy());
    assert_eq!(
        repo.resolved.as_deref(),
        Some(folder.canonicalize().unwrap().to_string_lossy().as_ref())
    );
}

/// A byte-for-byte copy of the folder `from` (its `.git` included) at `to`.
#[cfg(unix)]
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            copy_folder(&entry.path(), &dest);
        } else if kind.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(entry.path()).unwrap(), dest).unwrap();
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}
