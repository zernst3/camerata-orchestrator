//! Review round 3 of #987: a submodule's `ignore` setting (in `.gitmodules`, a file in the client's
//! own tree, or `diff.ignoreSubmodules` in the config) hides edits inside the submodule from git's
//! status, and a nested submodule is read with its own settings. Version 3 reads every submodule in
//! the index by its content whatever the status says, so an edit inside one between attempts is a
//! change and a resume refuses, naming the submodule. A real folder with no `.git` at a submodule's
//! path counts by its files too.
//!
//! Each test makes its repository with the system git; where none is installed it says so and
//! returns (it is never marked ignored).

use std::path::Path;

use super::tree_moves_tests::{as_the_base_wrote_it, refusal};
use super::tree_state_tests::{
    add_submodule, git_fixture, git_tree_state, new_run, run, skipped_without_git, state_dir, write,
};
use super::{tree_state, RunStore};

/// A repository at `tmp/acme-api` with the submodule `sub` (from `tmp/acme-lib`) committed, and
/// `settle` run on it before a last commit of everything.
fn with_submodule(tmp: &Path, settle: impl Fn(&Path)) -> std::path::PathBuf {
    let dir = tmp.join("acme-api");
    git_fixture(&dir);
    add_submodule(&tmp.join("acme-lib"), &dir);
    settle(&dir);
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "--allow-empty", "-m", "settled"]);
    dir
}

/// A run made over `dir` now, then `edit`: the digest moves and a resume refuses, naming `sub`.
/// `what` names the case in a failure.
fn edit_refuses(dir: &Path, what: &str, edit: impl Fn(&Path)) {
    let before = tree_state(dir);
    assert_eq!(before.unread, None, "{what}: the tree is read");
    let store = RunStore::create(new_run(dir)).unwrap();
    let id = store.run_id();
    drop(store);
    edit(dir);
    let after = tree_state(dir);
    assert_ne!(
        after.digest, before.digest,
        "{what}: the edit changed nothing in the digest"
    );
    let message = refusal(&id, dir, what);
    assert!(
        message.contains("changes that were not there") && message.contains("sub"),
        "{what}: {message}"
    );
}

/// An untracked file added inside the submodule, then a tracked file in it edited (the untracked
/// file removed again first, so each edit is shown alone).
fn both_edits_refuse(dir: &Path, what: &str) {
    edit_refuses(dir, &format!("{what}: an untracked file"), |dir| {
        write(&dir.join("sub"), "notes.rs", "fn notes() {}\n");
    });
    std::fs::remove_file(dir.join("sub").join("notes.rs")).unwrap();
    edit_refuses(dir, &format!("{what}: a tracked file edited"), |dir| {
        write(&dir.join("sub"), "lib.rs", "pub fn acme() { edited() }\n");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_submodule_ignore_setting_never_hides_an_edit_inside_it() {
    if skipped_without_git("a_submodule_ignore_setting_never_hides_an_edit_inside_it") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    for setting in ["untracked", "dirty", "all"] {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = with_submodule(tmp.path(), |dir| {
            run(
                dir,
                &[
                    "config",
                    "-f",
                    ".gitmodules",
                    "submodule.sub.ignore",
                    setting,
                ],
            );
        });
        both_edits_refuse(&dir, &format!("ignore = {setting} in .gitmodules"));
    }
}

#[test]
#[serial_test::serial(process_env)]
fn diff_ignore_submodules_never_hides_an_edit_inside_a_submodule() {
    if skipped_without_git("diff_ignore_submodules_never_hides_an_edit_inside_a_submodule") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = with_submodule(tmp.path(), |dir| {
        run(dir, &["config", "diff.ignoreSubmodules", "all"]);
    });
    both_edits_refuse(&dir, "diff.ignoreSubmodules = all");
}

/// A submodule inside the submodule, hidden by `ignore = all` in the submodule's own
/// `.gitmodules`: the outer repository's settings say nothing, and git's status of the outer
/// repository names nothing when a file inside the inner one is edited.
#[test]
#[serial_test::serial(process_env)]
fn a_nested_submodule_hidden_by_its_own_setting_is_read_by_content() {
    if skipped_without_git("a_nested_submodule_hidden_by_its_own_setting_is_read_by_content") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = with_submodule(tmp.path(), |dir| {
        let sub = dir.join("sub");
        // `add_submodule` puts the inner one at `sub/sub` and commits it in `sub`.
        add_submodule(&tmp.path().join("acme-inner"), &sub);
        run(
            &sub,
            &["config", "-f", ".gitmodules", "submodule.sub.ignore", "all"],
        );
        run(&sub, &["commit", "-q", "-am", "hide the inner one"]);
    });
    edit_refuses(&dir, "a file inside the inner submodule edited", |dir| {
        write(
            &dir.join("sub").join("sub"),
            "lib.rs",
            "pub fn acme() { edited() }\n",
        );
    });
}

/// A real folder with no `.git` at a submodule's path (a staged move, then the submodule's folder
/// replaced by a plain one): its files count, so editing one is a change.
#[test]
#[serial_test::serial(process_env)]
fn a_plain_folder_at_a_submodule_path_counts_by_its_files() {
    if skipped_without_git("a_plain_folder_at_a_submodule_path_counts_by_its_files") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let first = add_submodule(&tmp.path().join("acme-lib"), &dir);
    run(&dir.join("sub"), &["checkout", "-q", &first]);
    run(&dir, &["add", "sub"]);
    std::fs::remove_dir_all(dir.join("sub")).unwrap();
    write(&dir.join("sub"), "lib.rs", "pub fn acme() {}\n");
    edit_refuses(&dir, "a file in the plain folder edited", |dir| {
        write(&dir.join("sub"), "lib.rs", "pub fn acme() { edited() }\n");
    });
}

/// A run saved with a version 2 digest (git's view: a submodule's commit and whether it is dirty,
/// or nothing under an `ignore` setting) cannot vouch for the files in a submodule. When a
/// submodule is not what the index records now, such a run is refused in plain words; with every
/// submodule as the index records it, it resumes.
#[test]
#[serial_test::serial(process_env)]
fn a_version_2_run_is_refused_while_a_submodule_differs_from_the_index() {
    if skipped_without_git("a_version_2_run_is_refused_while_a_submodule_differs_from_the_index") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = with_submodule(&tmp.path().canonicalize().unwrap(), |dir| {
        run(
            dir,
            &["config", "-f", ".gitmodules", "submodule.sub.ignore", "all"],
        );
    });
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    as_the_base_wrote_it(&id, &tree_state(&dir).digest_v2);
    let sources = vec![("acme/api".to_string(), dir.clone())];
    let resume = || {
        super::open_for_resume(
            &id,
            &sources,
            &super::tree_state_tests::key(),
            &super::tree_state_tests::models(),
            &super::tree_moves_tests::pin(),
        )
    };
    let (reopened, _) = resume().unwrap_or_else(|e| panic!("the unchanged tree was refused: {e}"));
    drop(reopened);

    write(&dir.join("sub"), "lib.rs", "pub fn acme() { edited() }\n");
    let message = refusal(&id, &dir, "a version 2 run over an edited submodule");
    assert!(
        message.contains("submodule") && message.contains("earlier version"),
        "{message}"
    );
}

/// A run saved with a version 1 digest of a clean tree, git's own output, which an `ignore = all`
/// setting keeps clean whatever changes inside the submodule. The tree matches it only when every
/// submodule is what the index records too: an edit inside the submodule, tracked or untracked, is
/// refused, naming it.
#[test]
#[serial_test::serial(process_env)]
fn a_version_1_clean_run_is_refused_after_a_hidden_edit_inside_a_submodule() {
    if skipped_without_git(
        "a_version_1_clean_run_is_refused_after_a_hidden_edit_inside_a_submodule",
    ) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = with_submodule(&tmp.path().canonicalize().unwrap(), |dir| {
        run(
            dir,
            &["config", "-f", ".gitmodules", "submodule.sub.ignore", "all"],
        );
    });
    let store = RunStore::create(new_run(&dir)).unwrap();
    let id = store.run_id();
    drop(store);
    let (_, _, clean_v1, _) = git_tree_state(&dir);
    as_the_base_wrote_it(&id, &clean_v1);
    let sources = vec![("acme/api".to_string(), dir.clone())];
    let (reopened, _) = super::open_for_resume(
        &id,
        &sources,
        &super::tree_state_tests::key(),
        &super::tree_state_tests::models(),
        &super::tree_moves_tests::pin(),
    )
    .unwrap_or_else(|e| panic!("the unchanged tree was refused: {e}"));
    drop(reopened);

    write(&dir.join("sub"), "lib.rs", "pub fn acme() { edited() }\n");
    let message = refusal(
        &id,
        &dir,
        "a version 1 run over a tracked edit in the submodule",
    );
    assert!(
        message.contains("changes that were not there") && message.contains("sub"),
        "{message}"
    );
    run(&dir.join("sub"), &["checkout", "-q", "--", "lib.rs"]);
    write(&dir.join("sub"), "notes.rs", "fn notes() {}\n");
    let message = refusal(
        &id,
        &dir,
        "a version 1 run over an untracked file in the submodule",
    );
    assert!(
        message.contains("changes that were not there") && message.contains("sub"),
        "{message}"
    );
}
