//! Two changes the resume's tree check must see between attempts (#987, #897): an untracked file
//! whose content was edited, and a repository folder reached through a link that was moved to
//! another folder. A resume over either would mix findings from two versions of the code (or from
//! a folder the run never read), so both are refused in plain words, never resumed.
//!
//! Each test makes its repository with the system git; where none is installed it says so and
//! returns (it is never marked ignored).

use std::path::Path;

use super::tree_state_tests::{
    add_submodule, check, git_fixture, git_tree_state, key, models, new_run, run, saved,
    skipped_without_git, state_dir, system, write,
};
use super::{open_for_resume, read_record, tree_state, RunStore, RunStoreError};

pub(super) fn pin() -> crate::run_store::engine_pin::EnginePin {
    crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default())
}

/// The refusal of a resume of the run `id` over `dir`, or a panic naming `what` when it resumed.
pub(super) fn refusal(id: &str, dir: &Path, what: &str) -> String {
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
    let dir = tmp.path().canonicalize().unwrap().join("acme-api");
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

/// Rewrite the saved run `id`'s one repository as a build before #897 wrote it: no `resolved`
/// field at all in `run.json`, the start digest `start` and no end digest.
pub(super) fn as_the_base_wrote_it(id: &str, start: &str) {
    let file = super::runs_dir().join(id).join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let repo = record["repos"][0].as_object_mut().unwrap();
    repo.remove("resolved");
    repo.insert("tree_at_start".into(), serde_json::json!(start));
    repo.insert("tree_at_end".into(), serde_json::Value::Null);
    std::fs::write(&file, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// Owner ruling on PR 1053 (decision 2), the plain side: a run saved before #897 recorded no
/// folder. On a path with no link in it, it is accepted and read under its own digest: a version 1
/// run on a clean tree resumes and one saved with changes is refused as before; a version 2 run
/// resumes on the same tree with no untracked file and is refused with one.
#[test]
#[serial_test::serial(process_env)]
fn a_run_saved_before_the_folder_was_recorded_resumes_on_a_path_with_no_link() {
    if skipped_without_git(
        "a_run_saved_before_the_folder_was_recorded_resumes_on_a_path_with_no_link",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().canonicalize().unwrap().join("acme-api");
    git_fixture(&dir);
    let sources = vec![("acme/api".to_string(), dir.clone())];
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    let mut problems = Vec::new();
    let resumes = |what: &str, problems: &mut Vec<String>| {
        if let Err(e) = open_for_resume(&id, &sources, &key(), &models(), &pin()) {
            problems.push(format!("{what}: refused: {e}"));
        }
    };

    // Version 1, saved on a clean tree: the clean tree resumes.
    let (_, _, clean_v1, _) = git_tree_state(&dir);
    as_the_base_wrote_it(&id, &clean_v1);
    resumes("a version 1 run on a clean tree", &mut problems);

    // Version 2, saved with a tracked edit: the same tree resumes.
    write(&dir, "a.txt", "two\n");
    as_the_base_wrote_it(&id, &tree_state(&dir).digest_v2);
    resumes("a version 2 run on the same tree", &mut problems);
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    // Version 2 with an untracked file: refused, its content was never recorded.
    write(&dir, "draft.rs", "fn draft() {}\n");
    as_the_base_wrote_it(&id, &tree_state(&dir).digest_v2);
    let message = refusal(&id, &dir, "a version 2 run with an untracked file");
    assert!(
        message.contains("recorded untracked files by name only"),
        "{message}"
    );

    // Version 1, saved with changes: refused as an earlier form.
    let (_, _, dirty_v1, _) = git_tree_state(&dir);
    as_the_base_wrote_it(&id, &dirty_v1);
    let message = refusal(&id, &dir, "a version 1 run saved with changes");
    assert!(message.contains("earlier version of Camerata"), "{message}");
}

/// Owner ruling on PR 1053 (decision 2), the link side: a run saved before #897 whose path goes
/// through a link today is refused, naming the path, because where the link led when the run was
/// made cannot be told. Its digest is never compared.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_run_saved_before_the_folder_was_recorded_is_refused_when_its_path_goes_through_a_link() {
    if skipped_without_git(
        "a_run_saved_before_the_folder_was_recorded_is_refused_when_its_path_goes_through_a_link",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let folder = root.join("acme-api-first");
    git_fixture(&folder);
    let link = root.join("acme-api");
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    let store = RunStore::create(new_run(&link)).unwrap();
    let id = store.run_id();
    drop(store);
    let (_, _, clean_v1, _) = git_tree_state(&link);
    as_the_base_wrote_it(&id, &clean_v1);

    let message = refusal(&id, &link, "an old run through a link");
    assert!(
        message.contains("saved before Camerata recorded the folder")
            && message.contains(&link.display().to_string())
            && message.contains("goes through a link")
            && message.contains(&folder.display().to_string()),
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

/// A byte-for-byte copy of the folder `from` (its `.git` included) at `to`. A failure panics
/// naming the path it failed on and the step, so a file that vanished mid-copy is named (#1208).
/// Nothing is skipped: a folder that changes while it is copied is a fixture bug, and the fixture
/// is made quiet (`test_git::DETERMINISTIC_GIT`) so that it cannot.
#[cfg(unix)]
pub(super) fn copy_folder(from: &Path, to: &Path) {
    if let Err(failure) = try_copy_folder(from, to) {
        panic!("copy_folder failed: {failure}");
    }
}

#[cfg(unix)]
fn try_copy_folder(from: &Path, to: &Path) -> Result<(), String> {
    let step = |what: &str, path: &Path, result: std::io::Result<()>| {
        result.map_err(|e| format!("{what} {}: {e}", path.display()))
    };
    step("create folder", to, std::fs::create_dir_all(to))?;
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("read folder {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read an entry of {}: {e}", from.display()))?;
        let source = entry.path();
        let dest = to.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|e| format!("read the type of {}: {e}", source.display()))?;
        if kind.is_dir() {
            try_copy_folder(&source, &dest)?;
        } else if kind.is_symlink() {
            let target = std::fs::read_link(&source)
                .map_err(|e| format!("read link {}: {e}", source.display()))?;
            step("link", &dest, std::os::unix::fs::symlink(target, &dest))?;
        } else {
            step("copy", &source, std::fs::copy(&source, &dest).map(|_| ()))?;
        }
    }
    Ok(())
}

/// Review round 1, must-fix 2: a submodule whose `.git` is not a repository of its own (an empty
/// `.git` folder; a `.git` file naming a gitdir that does not exist, as in a copied or unzipped
/// clone). Opening it searched upward and found the OUTER repository, whose status names the same
/// submodule again: with an empty `.git` folder the read recursed until the stack overflowed. The
/// tree is unread now, naming the submodule, and a run on it is refused. (The `.git` file case was
/// already refused: the status itself cannot read that submodule.)
#[test]
#[serial_test::serial(process_env)]
fn a_submodule_whose_git_is_not_a_repository_is_unread_never_the_outer_repository() {
    if skipped_without_git(
        "a_submodule_whose_git_is_not_a_repository_is_unread_never_the_outer_repository",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    type Break = (&'static str, fn(&Path));
    let breaks: [Break; 2] = [
        ("an empty .git folder", |sub: &Path| {
            std::fs::remove_file(sub.join(".git")).unwrap();
            std::fs::create_dir_all(sub.join(".git")).unwrap();
        }),
        (
            "a .git file naming a gitdir that does not exist",
            |sub: &Path| {
                std::fs::write(sub.join(".git"), "gitdir: ../missing/modules/sub\n").unwrap();
            },
        ),
    ];
    for (name, break_it) in breaks {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("acme-api");
        git_fixture(&dir);
        let first = add_submodule(&tmp.path().join("acme-lib"), &dir);
        // A staged move of the submodule: the status names it from the index.
        run(&dir.join("sub"), &["checkout", "-q", &first]);
        run(&dir, &["add", "sub"]);
        break_it(&dir.join("sub"));

        let state = tree_state(&dir);
        let why = state
            .unread
            .unwrap_or_else(|| panic!("{name}: the tree was read: digest {}", state.digest));
        assert!(
            why.contains("sub"),
            "{name}: the reason names the submodule: {why}"
        );
        let store = RunStore::create(new_run(&dir)).unwrap();
        let id = store.run_id();
        drop(store);
        let message = refusal(&id, &dir, name);
        assert!(message.contains("could not be read"), "{name}: {message}");
    }
}

/// The same for a folder holding an empty `.git` folder: its content is never the outer
/// repository's. Read as a repository, it is refused as unread; inside a tree it is never vouched
/// for by the outer repository's digest.
#[test]
#[serial_test::serial(process_env)]
fn a_folder_with_an_empty_git_folder_is_never_read_as_the_outer_repository() {
    if skipped_without_git(
        "a_folder_with_an_empty_git_folder_is_never_read_as_the_outer_repository",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let folder = dir.join("vendor").join("acme-lib");
    write(&folder, "lib.rs", "fn lib() {}\n");
    std::fs::create_dir_all(folder.join(".git")).unwrap();

    let content =
        super::tree_state::content_on_disk(&folder, gix::bstr::BStr::new(b"vendor/acme-lib"), true);
    let outer = tree_state(&dir);
    match &content {
        Err(why) => assert!(why.contains("vendor/acme-lib"), "{why}"),
        Ok(bytes) => panic!(
            "the folder was read as a repository: {} (the outer digest is {})",
            String::from_utf8_lossy(bytes),
            outer.digest
        ),
    }
    // Whatever the walk makes of it, an edit inside the folder is never invisible.
    let before = tree_state(&dir);
    write(&folder, "lib.rs", "fn lib() { edited() }\n");
    let after = tree_state(&dir);
    assert!(
        before.unread.is_some() || after.unread.is_some() || before.digest != after.digest,
        "an edit inside the folder changed nothing: {}",
        after.digest
    );
}

/// An untracked folder whose `.git` file names a gitdir that does not exist is not a repository:
/// the walk lists its files one by one and each counts by its content, so an edit inside it is a
/// change. It is never read as the outer repository.
#[test]
#[serial_test::serial(process_env)]
fn an_untracked_folder_whose_git_file_names_a_missing_gitdir_counts_its_files() {
    if skipped_without_git(
        "an_untracked_folder_whose_git_file_names_a_missing_gitdir_counts_its_files",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let folder = dir.join("vendor").join("acme-lib");
    write(&folder, "lib.rs", "fn lib() {}\n");
    std::fs::write(folder.join(".git"), "gitdir: ../missing/modules/acme-lib\n").unwrap();

    let before = tree_state(&dir);
    assert_eq!(before.unread, None);
    assert!(
        before.changed.iter().any(|p| p == "vendor/acme-lib/lib.rs"),
        "{:?}",
        before.changed
    );
    write(&folder, "lib.rs", "fn lib() { edited() }\n");
    assert_ne!(
        tree_state(&dir).digest,
        before.digest,
        "an edit inside it is a change"
    );
}

/// Review round 2 of #987: a staged submodule path that is a link now is never followed into a
/// repository. `sub` linked to `.` led back to the outer repository, whose status names `sub`
/// again: a read with no end. A link counts by its target and a file put in its place by its
/// bytes, so pointing the link elsewhere, or editing the file, is a change and a resume refuses.
/// A folder on the way to a staged submodule that is a link now (`up` linked to `..`, so
/// `up/acme-api` is the outer repository again) is never followed either.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_staged_submodule_path_that_is_a_link_or_a_file_now_counts_by_what_is_there() {
    if skipped_without_git(
        "a_staged_submodule_path_that_is_a_link_or_a_file_now_counts_by_what_is_there",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let first = add_submodule(&tmp.path().join("acme-lib"), &dir);
    // A staged move of the submodule: the status names it from the index.
    run(&dir.join("sub"), &["checkout", "-q", &first]);
    run(&dir, &["add", "sub"]);
    let outer = tree_state(&dir);
    std::fs::remove_dir_all(dir.join("sub")).unwrap();

    // The link back to the repository's own folder.
    std::os::unix::fs::symlink(".", dir.join("sub")).unwrap();
    let to_itself = tree_state(&dir);
    assert_eq!(to_itself.unread, None, "the tree is read");
    assert_ne!(to_itself.digest, outer.digest);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    std::fs::remove_file(dir.join("sub")).unwrap();
    std::os::unix::fs::symlink("../acme-lib", dir.join("sub")).unwrap();
    assert_ne!(
        tree_state(&dir).digest,
        to_itself.digest,
        "pointing the link at another folder is a change"
    );
    let message = refusal(&id, &dir, "the link pointed elsewhere");
    assert!(
        message.contains("changes that were not there") && message.contains("sub"),
        "{message}"
    );

    // A file in its place, then edited.
    std::fs::remove_file(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub"), "a file now\n").unwrap();
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    let file = tree_state(&dir);
    std::fs::write(dir.join("sub"), "a file now, edited\n").unwrap();
    assert_ne!(
        tree_state(&dir).digest,
        file.digest,
        "an edit to the file is a change"
    );
    let message = refusal(&id, &dir, "the file was edited");
    assert!(
        message.contains("changes that were not there") && message.contains("sub"),
        "{message}"
    );

    // A folder on the way that is a link now: `up/acme-api` leads back to the repository.
    let commit = String::from_utf8(system(&dir, &["rev-parse", "HEAD"]).unwrap()).unwrap();
    run(
        &dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{},up/acme-api", commit.trim()),
        ],
    );
    std::os::unix::fs::symlink("..", dir.join("up")).unwrap();
    let up = tree_state(&dir);
    assert_eq!(up.unread, None, "the tree is read");
    std::fs::remove_file(dir.join("up")).unwrap();
    std::os::unix::fs::symlink("../acme-lib", dir.join("up")).unwrap();
    assert_ne!(
        tree_state(&dir).digest,
        up.digest,
        "pointing the folder's link elsewhere is a change"
    );
}

/// #1787: a run saved before languages could be switched off has no list of them in its pin: it
/// left none out, so its resume does not either.
#[test]
fn a_pin_from_before_the_language_switch_leaves_no_language_out() {
    let mut pin = pin();
    pin.parked_languages = Vec::new();
    let saved = serde_json::to_value(&pin).unwrap();
    assert!(saved.get("parked_languages").is_none(), "{saved}");
    let opened: crate::run_store::engine_pin::EnginePin = serde_json::from_value(saved).unwrap();
    assert!(opened.language_parking().languages().is_empty());
    pin.parked_languages = vec!["go".to_string()];
    let saved = serde_json::to_value(&pin).unwrap();
    let opened: crate::run_store::engine_pin::EnginePin = serde_json::from_value(saved).unwrap();
    assert_eq!(opened.language_parking().groups(), ["go"]);
}
