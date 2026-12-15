//! #1131: git's status never reads a tracked file whose index entry is marked assume-unchanged
//! (`git update-index --assume-unchanged`) or skip-worktree (`--skip-worktree`, as a sparse
//! checkout sets it), so an edit to such a file was invisible to the resume's tree check and a
//! resume went ahead over a changed file. The tree check now reads each such file by its content,
//! whatever the status says; a run saved by an earlier version, whose digest holds none of that
//! content, is refused while the index holds one, with the count in plain words.
//!
//! Each test makes its repository with the system git; where none is installed it says so and
//! returns (it is never marked ignored).

use std::path::Path;

use super::tree_moves_tests::{as_the_base_wrote_it, refusal};
use super::tree_state_tests::{
    add_submodule, git_fixture, git_tree_state, key, models, new_run, run, skipped_without_git,
    state_dir, write,
};
use super::{open_for_resume, tree_state, RunStore};

/// The two flags, as `git update-index` spells them and as the user guide names them.
const ASSUME_UNCHANGED: (&str, &str, &str) = (
    "--assume-unchanged",
    "--no-assume-unchanged",
    "assume-unchanged",
);
const SKIP_WORKTREE: (&str, &str, &str) =
    ("--skip-worktree", "--no-skip-worktree", "skip-worktree");

/// A repository at `tmp/acme-api` with `a.txt` flagged.
fn flagged_repository(tmp: &Path, flag: &str) -> std::path::PathBuf {
    let dir = tmp.join("acme-api");
    git_fixture(&dir);
    run(&dir, &["update-index", flag, "a.txt"]);
    dir
}

/// Red first: the file is flagged, a run is made, the file is edited, and the resume must refuse.
/// Before the fix the status never named the file, so the resume went ahead.
fn an_edit_to_a_flagged_file_is_refused(test: &str, flag: (&str, &str, &str)) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = flagged_repository(tmp.path(), flag.0);

    let before = tree_state(&dir);
    assert_eq!(before.unread, None, "the tree is read");
    let git_before = git_tree_state(&dir).2;
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);

    write(&dir, "a.txt", "one, edited\n");
    // git itself sees nothing (that is the bug): the digest must move on its own.
    assert_eq!(
        git_tree_state(&dir).2,
        git_before,
        "git's own status is expected to be blind to a {} file",
        flag.2
    );
    assert_ne!(
        tree_state(&dir).digest,
        before.digest,
        "an edited {} file left the digest unchanged",
        flag.2
    );
    let message = refusal(&id, &dir, &format!("an edited {} file", flag.2));
    assert!(message.contains("changes that were not there"), "{message}");
}

/// The twin: the same flagged file, unchanged (or written again with the same bytes), resumes.
/// It passes before the fix and after it: the fix must not refuse a flagged file nobody changed.
fn an_unchanged_flagged_file_resumes(test: &str, flag: (&str, &str, &str)) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = flagged_repository(tmp.path(), flag.0);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);

    let sources = vec![("acme/api".to_string(), dir.clone())];
    let resumes = |what: &str| {
        open_for_resume(
            &id,
            &sources,
            &key(),
            &models(),
            &super::tree_moves_tests::pin(),
        )
        .unwrap_or_else(|e| panic!("{what}: the resume was refused: {e}"));
    };
    resumes(&format!("a {} file, unchanged", flag.2));

    // Rewritten with the same content: still the tree the run read.
    write(&dir, "a.txt", "one\n");
    resumes(&format!("a {} file, written again as it was", flag.2));
}

/// The order of the brief: the run is made, THEN the flag is set and the file edited. The set of
/// flagged files changed since the run, so the tree is not as the run left it.
fn a_flag_set_and_an_edit_after_the_first_run_is_refused(test: &str, flag: (&str, &str, &str)) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);

    run(&dir, &["update-index", flag.0, "a.txt"]);
    write(&dir, "a.txt", "one, edited\n");
    let message = refusal(&id, &dir, &format!("a file flagged {} and edited", flag.2));
    assert!(message.contains("changes that were not there"), "{message}");
}

#[test]
#[serial_test::serial(process_env)]
fn an_edit_to_an_assume_unchanged_file_is_refused() {
    an_edit_to_a_flagged_file_is_refused(
        "an_edit_to_an_assume_unchanged_file_is_refused",
        ASSUME_UNCHANGED,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn an_edit_to_a_skip_worktree_file_is_refused() {
    an_edit_to_a_flagged_file_is_refused(
        "an_edit_to_a_skip_worktree_file_is_refused",
        SKIP_WORKTREE,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn an_assume_unchanged_file_left_alone_resumes() {
    an_unchanged_flagged_file_resumes(
        "an_assume_unchanged_file_left_alone_resumes",
        ASSUME_UNCHANGED,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_skip_worktree_file_left_alone_resumes() {
    an_unchanged_flagged_file_resumes("a_skip_worktree_file_left_alone_resumes", SKIP_WORKTREE);
}

#[test]
#[serial_test::serial(process_env)]
fn an_assume_unchanged_flag_set_and_an_edit_made_after_the_first_run_is_refused() {
    a_flag_set_and_an_edit_after_the_first_run_is_refused(
        "an_assume_unchanged_flag_set_and_an_edit_made_after_the_first_run_is_refused",
        ASSUME_UNCHANGED,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_skip_worktree_flag_set_and_an_edit_made_after_the_first_run_is_refused() {
    a_flag_set_and_an_edit_after_the_first_run_is_refused(
        "a_skip_worktree_flag_set_and_an_edit_made_after_the_first_run_is_refused",
        SKIP_WORKTREE,
    );
}

/// A sparse checkout leaves a skip-worktree file off the disk. Absent is a content like any
/// other: the run resumes while it stays absent, and refuses when it appears.
#[test]
#[serial_test::serial(process_env)]
fn a_skip_worktree_file_that_is_not_on_disk_counts_as_absent() {
    if skipped_without_git("a_skip_worktree_file_that_is_not_on_disk_counts_as_absent") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = flagged_repository(tmp.path(), SKIP_WORKTREE.0);
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);

    let sources = vec![("acme/api".to_string(), dir.clone())];
    open_for_resume(
        &id,
        &sources,
        &key(),
        &models(),
        &super::tree_moves_tests::pin(),
    )
    .unwrap_or_else(|e| panic!("a skip-worktree file that stays off the disk: {e}"));
    write(&dir, "a.txt", "one\n");
    refusal(&id, &dir, "a skip-worktree file that appeared on the disk");
}

/// A run saved by an earlier version holds no content of a flagged file, so it cannot vouch for
/// one. While the index holds any, the resume is refused with their count, whether the saved
/// digest is of version 1 (a clean tree) or version 2, and whether or not a flagged file was
/// edited: nothing can tell. Red first: both went ahead over the edit.
#[test]
#[serial_test::serial(process_env)]
fn an_earlier_version_run_is_refused_while_the_index_holds_flagged_files() {
    if skipped_without_git("an_earlier_version_run_is_refused_while_the_index_holds_flagged_files")
    {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().canonicalize().unwrap().join("acme-api");
    git_fixture(&dir);
    run(&dir, &["update-index", "--assume-unchanged", "a.txt"]);
    run(&dir, &["update-index", "--skip-worktree", "b.txt"]);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    let (_, _, clean_v1, _) = git_tree_state(&dir);
    let digest_v2 = tree_state(&dir).digest_v2;
    write(&dir, "a.txt", "one, edited\n");
    write(&dir, "b.txt", "bee, edited\n");

    for (what, digest) in [("version 1", clean_v1), ("version 2", digest_v2)] {
        as_the_base_wrote_it(&id, &digest);
        let message = refusal(&id, &dir, &format!("a {what} run over flagged files"));
        assert!(
            message.contains("2 tracked files")
                && message.contains("assume-unchanged or skip-worktree")
                && message.contains("start a new run"),
            "{what}: {message}"
        );
    }
}

/// The twin: the same earlier-version runs resume once no file is flagged, as before.
#[test]
#[serial_test::serial(process_env)]
fn an_earlier_version_run_resumes_when_no_file_is_flagged() {
    if skipped_without_git("an_earlier_version_run_resumes_when_no_file_is_flagged") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().canonicalize().unwrap().join("acme-api");
    git_fixture(&dir);
    run(&dir, &["update-index", ASSUME_UNCHANGED.0, "a.txt"]);
    run(&dir, &["update-index", SKIP_WORKTREE.0, "b.txt"]);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    // Both flags taken off again: the index holds no flagged file now.
    run(&dir, &["update-index", ASSUME_UNCHANGED.1, "a.txt"]);
    run(&dir, &["update-index", SKIP_WORKTREE.1, "b.txt"]);

    let (_, _, clean_v1, _) = git_tree_state(&dir);
    let digest_v2 = tree_state(&dir).digest_v2;
    let sources = vec![("acme/api".to_string(), dir.clone())];
    for (what, digest) in [("version 1", clean_v1), ("version 2", digest_v2)] {
        as_the_base_wrote_it(&id, &digest);
        open_for_resume(
            &id,
            &sources,
            &key(),
            &models(),
            &super::tree_moves_tests::pin(),
        )
        .unwrap_or_else(|e| panic!("a {what} run with no flagged file was refused: {e}"));
    }
}

/// Whether the resume of run `id` over `dir` goes ahead.
fn resumes(id: &str, dir: &Path) -> Result<(), String> {
    let sources = vec![("acme/api".to_string(), dir.to_path_buf())];
    open_for_resume(
        id,
        &sources,
        &key(),
        &models(),
        &super::tree_moves_tests::pin(),
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// A flagged file that is there at the first run and deleted after it is a change: the content
/// goes from the file's bytes to absent. Red first: git's status skips the entry, so the
/// deletion was never seen and the resume went ahead. The twin puts the file back as it was.
fn a_flagged_file_deleted_after_the_run_is_refused(test: &str, flag: (&str, &str, &str)) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = flagged_repository(tmp.path(), flag.0);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    resumes(&id, &dir).unwrap_or_else(|e| panic!("the {} file, unchanged: {e}", flag.2));

    std::fs::remove_file(dir.join("a.txt")).unwrap();
    let message = refusal(&id, &dir, &format!("a deleted {} file", flag.2));
    assert!(message.contains("changes that were not there"), "{message}");

    // The twin: put back as it was, the resume goes ahead again.
    write(&dir, "a.txt", "one\n");
    resumes(&id, &dir)
        .unwrap_or_else(|e| panic!("the deleted {} file put back was refused: {e}", flag.2));
}

#[test]
#[serial_test::serial(process_env)]
fn an_assume_unchanged_file_deleted_after_the_run_is_refused() {
    a_flagged_file_deleted_after_the_run_is_refused(
        "an_assume_unchanged_file_deleted_after_the_run_is_refused",
        ASSUME_UNCHANGED,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_skip_worktree_file_deleted_after_the_run_is_refused() {
    a_flagged_file_deleted_after_the_run_is_refused(
        "a_skip_worktree_file_deleted_after_the_run_is_refused",
        SKIP_WORKTREE,
    );
}

/// A flagged file inside a submodule: the submodule is read with the same reader, so its own
/// flagged files count in its nested digest, and the outer digest holds that. Red first: the
/// nested read skipped the file too. The twin: left alone, or written again with the same bytes,
/// the resume goes ahead.
fn a_flagged_file_inside_a_submodule_is_read(test: &str, flag: (&str, &str, &str)) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    add_submodule(&tmp.path().join("acme-lib"), &dir);
    let sub = dir.join("sub");
    run(&sub, &["update-index", flag.0, "lib.rs"]);

    let before = tree_state(&dir);
    assert_eq!(before.unread, None, "the tree is read");
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    resumes(&id, &dir)
        .unwrap_or_else(|e| panic!("a {} file in a submodule, unchanged: {e}", flag.2));
    write(&sub, "lib.rs", "pub fn acme() { two() }\n");
    resumes(&id, &dir).unwrap_or_else(|e| {
        panic!(
            "a {} file in a submodule, written again as it was: {e}",
            flag.2
        )
    });

    write(&sub, "lib.rs", "pub fn acme() { edited() }\n");
    assert_ne!(
        tree_state(&dir).digest,
        before.digest,
        "an edited {} file in a submodule left the outer digest unchanged",
        flag.2
    );
    let message = refusal(
        &id,
        &dir,
        &format!("an edited {} file in a submodule", flag.2),
    );
    assert!(message.contains("changes that were not there"), "{message}");
}

#[test]
#[serial_test::serial(process_env)]
fn an_edit_to_an_assume_unchanged_file_inside_a_submodule_is_refused() {
    a_flagged_file_inside_a_submodule_is_read(
        "an_edit_to_an_assume_unchanged_file_inside_a_submodule_is_refused",
        ASSUME_UNCHANGED,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn an_edit_to_a_skip_worktree_file_inside_a_submodule_is_refused() {
    a_flagged_file_inside_a_submodule_is_read(
        "an_edit_to_a_skip_worktree_file_inside_a_submodule_is_refused",
        SKIP_WORKTREE,
    );
}

/// A repository with the folders `in` and `out`, cut to `in` by a real `git sparse-checkout` in
/// cone mode (with a sparse index when `sparse_index`). Git marks everything out of the cone
/// skip-worktree and takes it off the disk; a sparse index stores `out/` as one directory entry.
fn sparse_repository(dir: &Path, sparse_index: bool) {
    git_fixture(dir);
    write(dir, "in/x.txt", "ex\n");
    write(dir, "out/y.txt", "why\n");
    run(dir, &["add", "-A"]);
    run(dir, &["commit", "-q", "-m", "folders"]);
    let mut init = vec!["sparse-checkout", "init", "--cone"];
    if sparse_index {
        init.push("--sparse-index");
    }
    run(dir, &init);
    run(dir, &["sparse-checkout", "set", "in"]);
}

/// A real sparse checkout, as a person makes one. Whatever the index looks like (a skip-worktree
/// entry for each file out of the cone, or one directory entry for the folder), a resume must
/// never pass silently over a change in the part left off the disk.
///
/// - Without a sparse index, git marks each file out of the cone skip-worktree and takes it off
///   the disk: the tree is read, the files count as absent, and a file that appears there or an
///   edit in the cone is refused, while the checkout as the run read it resumes.
/// - With a sparse index, `out/` is one directory entry, and gitoxide's status cannot diff such
///   an index ("Cannot diff indices that contain sparse entries"): the tree is read as unread,
///   which the check refuses before any comparison. So no resume ever goes ahead on it, changed
///   or not (fail closed; the same on every earlier version, as the status fails there too).
fn a_sparse_checkout_never_passes_a_change_silently(test: &str, sparse_index: bool) {
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    sparse_repository(&dir, sparse_index);
    assert!(
        !dir.join("out").exists(),
        "the folder out of the cone is off the disk"
    );

    let state = tree_state(&dir);
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);

    if sparse_index {
        let why = state.unread.expect("a sparse index is read as unread");
        assert!(why.contains("sparse"), "{why}");
        let refused = |what: &str| {
            let message = resumes(&id, &dir).expect_err(&format!("{what}: the resume went ahead"));
            assert!(
                message.contains("could not be read") && message.contains("sparse"),
                "{what}: {message}"
            );
        };
        refused("a sparse index, unchanged");
        write(&dir, "out/y.txt", "why, edited\n");
        refused("a file written out of the cone");
        return;
    }

    assert_eq!(state.unread, None, "the tree is read");
    resumes(&id, &dir).unwrap_or_else(|e| panic!("{test}: the unchanged checkout: {e}"));
    // A file appears in the part left off the disk: refused.
    write(&dir, "out/y.txt", "why, edited\n");
    refusal(&id, &dir, "a file written out of the cone");
    std::fs::remove_dir_all(dir.join("out")).unwrap();
    resumes(&id, &dir).unwrap_or_else(|e| panic!("{test}: the part taken off again: {e}"));
    // A file in the cone is edited: refused (git's status sees that one).
    write(&dir, "in/x.txt", "ex, edited\n");
    refusal(&id, &dir, "a file edited in the cone");
    write(&dir, "in/x.txt", "ex\n");
    resumes(&id, &dir).unwrap_or_else(|e| panic!("{test}: the sparse checkout put back: {e}"));
    assert_eq!(state.flagged, 1, "the one file out of the cone is flagged");
}

#[test]
#[serial_test::serial(process_env)]
fn a_cone_sparse_checkout_never_passes_a_change_silently() {
    a_sparse_checkout_never_passes_a_change_silently(
        "a_cone_sparse_checkout_never_passes_a_change_silently",
        false,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_cone_sparse_checkout_with_a_sparse_index_never_passes_a_change_silently() {
    a_sparse_checkout_never_passes_a_change_silently(
        "a_cone_sparse_checkout_with_a_sparse_index_never_passes_a_change_silently",
        true,
    );
}
