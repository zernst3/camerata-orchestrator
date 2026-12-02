//! The janitor's git reads on a machine with NO git (#587).
//!
//! Every repository here is made with gitoxide alone, and the test that matters runs again in a
//! child process whose `PATH` is empty, so not one `git` binary can be found. What it proves is
//! the janitor's own reads (is this folder ignored, which worktrees are registered) need none.

use super::*;
use std::fs;

/// The marker the child process is started with, so the test knows it is the child.
const EMPTY_PATH_CHILD: &str = "CAMERATA_TEST_EMPTY_PATH_CHILD";

fn tmpdir(label: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "cam-janitor-nogit-{label}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Run the test `name` (a path inside this crate's test binary) again in a child whose `PATH`
/// is empty. Returns the child's output; the caller asserts on it.
fn rerun_with_empty_path(name: &str) -> std::process::Output {
    let exe = std::env::current_exe().unwrap();
    // The child's own state folder, so it can never resolve the real one of the machine.
    let state = tmpdir("state");
    let out = std::process::Command::new(exe)
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env("PATH", "")
        .env("CAMERATA_STATE_DIR", &state)
        .env(EMPTY_PATH_CHILD, "1")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&state);
    out
}

/// In the parent: start the child and require that it ran exactly the one test and passed.
/// Returns `true` in the parent (the caller returns), `false` in the child (the caller tests).
fn delegated_to_child(name: &str) -> bool {
    if std::env::var_os(EMPTY_PATH_CHILD).is_some() {
        return false;
    }
    let out = rerun_with_empty_path(name);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "the empty PATH child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    true
}

/// A worktree repository made with gitoxide: `tracked` is committed and written to the index,
/// `.gitignore` holds `ignore` (when given).
fn gix_repo(dir: &Path, ignore: Option<&str>, tracked: &[(&str, &str)]) {
    let repo = gix::init(dir).unwrap();
    if let Some(rules) = ignore {
        fs::write(dir.join(".gitignore"), rules).unwrap();
    }
    let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
    for (rel, text) in tracked {
        let full = dir.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
        let blob = repo.write_blob(text.as_bytes()).unwrap().detach();
        editor
            .upsert(*rel, gix::objs::tree::EntryKind::Blob, blob)
            .unwrap();
    }
    let tree = editor.write().unwrap().detach();
    let sig = gix::actor::Signature {
        name: "acme".into(),
        email: "acme@example.com".into(),
        time: gix::date::Time::new(1_700_000_000, 0),
    };
    let mut time = gix::date::parse::TimeBuf::default();
    let mut time2 = gix::date::parse::TimeBuf::default();
    let commit = repo
        .commit_as(
            sig.to_ref(&mut time),
            sig.to_ref(&mut time2),
            "HEAD",
            "acme seed",
            tree,
            gix::commit::NO_PARENT_IDS,
        )
        .unwrap()
        .detach();
    let mut index = repo.index_from_tree(&tree).unwrap();
    index.write(Default::default(), Default::default()).unwrap();
    // The head commit, for worktrees registered against it.
    fs::write(dir.join(".git").join("acme-head"), commit.to_string()).unwrap();
}

/// Register `checkout` as a linked worktree of `clone` the way `git worktree add` records one:
/// `.git/worktrees/<name>/gitdir` names the checkout's `.git` file, which points back.
fn register_worktree(clone: &Path, checkout: &Path, name: &str) {
    let admin = clone.join(".git").join("worktrees").join(name);
    fs::create_dir_all(&admin).unwrap();
    fs::create_dir_all(checkout).unwrap();
    let head = fs::read_to_string(clone.join(".git").join("acme-head")).unwrap();
    fs::write(
        admin.join("gitdir"),
        format!("{}\n", checkout.join(".git").display()),
    )
    .unwrap();
    fs::write(admin.join("commondir"), "../..\n").unwrap();
    fs::write(admin.join("HEAD"), format!("{head}\n")).unwrap();
    fs::write(
        checkout.join(".git"),
        format!("gitdir: {}\n", admin.display()),
    )
    .unwrap();
}

/// In the child: prove there is no git to start.
fn assert_no_git_on_path() {
    assert!(
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err(),
        "the child must not be able to start git"
    );
}

#[test]
fn the_janitor_reads_ignore_rules_with_no_git_on_path() {
    if delegated_to_child(
        "janitor::no_git_tests::the_janitor_reads_ignore_rules_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();

    // An ignored build folder is reclaimable; an unignored one is not.
    let root = tmpdir("ignored");
    gix_repo(&root, Some("/target\n"), &[("README.md", "acme\n")]);
    fs::create_dir_all(root.join("target")).unwrap();
    assert_eq!(
        evaluate_reclaim(&root.join("target"), &root, &[], false).map(|m| m.dir_name),
        Ok("target".to_string())
    );
    let plain = tmpdir("not-ignored");
    gix_repo(&plain, None, &[("README.md", "acme\n")]);
    fs::create_dir_all(plain.join("target")).unwrap();
    assert_eq!(
        evaluate_reclaim(&plain.join("target"), &plain, &[], false),
        Err(RefusalReason::NotGitignored)
    );

    // A folder with no repository around it cannot be verified, so it is refused.
    let bare_dir = tmpdir("no-repo");
    fs::create_dir_all(bare_dir.join("target")).unwrap();
    assert!(matches!(
        evaluate_reclaim(&bare_dir.join("target"), &bare_dir, &[], false),
        Err(RefusalReason::CannotVerifyGitignore(_))
    ));
}

#[test]
fn the_janitor_lists_worktrees_with_no_git_on_path() {
    if delegated_to_child("janitor::no_git_tests::the_janitor_lists_worktrees_with_no_git_on_path")
    {
        return;
    }
    assert_no_git_on_path();
    // A registered worktree is live and never an orphan; a stray folder is an orphan. With no
    // git, a failed `git worktree list` used to read as "no worktrees", which made the live one
    // an orphan too.
    let clone = tmpdir("worktrees");
    gix_repo(&clone, None, &[("README.md", "acme\n")]);
    let worktrees = clone.join(".camerata-worktrees");
    register_worktree(
        &clone,
        &worktrees.join("camerata-story-live"),
        "camerata-story-live",
    );
    fs::create_dir_all(worktrees.join("stray-crash-leftover")).unwrap();
    let mut orphans: Vec<String> = list_orphan_worktree_dirs(&clone)
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    orphans.sort();
    assert_eq!(orphans, vec!["stray-crash-leftover".to_string()]);
    assert!(has_live_worktrees(&clone));

    // With none registered there is no live worktree.
    let empty = tmpdir("no-worktrees");
    gix_repo(&empty, None, &[("README.md", "acme\n")]);
    assert!(!has_live_worktrees(&empty));
}

#[test]
fn an_ignored_folder_that_still_holds_a_tracked_file_is_never_reclaimed() {
    // `git check-ignore` answers "not ignored" for a folder that holds a tracked file, even when
    // a rule ignores the folder. The janitor keeps that answer: deleting the folder would delete
    // tracked source.
    let root = tmpdir("tracked-inside-ignored");
    gix_repo(
        &root,
        Some("/target\n"),
        &[
            ("README.md", "acme\n"),
            ("target/real_source.rs", "fn main() {}\n"),
        ],
    );
    assert_eq!(
        evaluate_reclaim(&root.join("target"), &root, &[], false),
        Err(RefusalReason::NotGitignored)
    );
    assert!(root.join("target/real_source.rs").exists());
}
