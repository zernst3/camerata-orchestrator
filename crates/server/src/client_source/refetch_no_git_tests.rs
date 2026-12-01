//! The WHOLE re-fetch on a machine with NO git (#587): the clone, the checkout of the inspected
//! commit, the record and the status it reports, and the checkout probes behind that status.
//!
//! The remote is a gitoxide-made repository served over git's smart HTTP protocol from a small
//! server inside the test (plain HTTP on 127.0.0.1: no network, no git on either side). Each test
//! runs again in a child process whose `PATH` is empty, so not one `git` binary can be found.

use std::path::{Path, PathBuf};

use super::git;
use super::refetch::{refetch_source_with_headroom, RefetchRequest, RefetchTarget};
use super::remote::no_git_tests::{
    assert_no_git_on_path, delegated_to_empty_path_child, serve_smart_http,
};
use super::remote::GitRemotes;
use super::status::RepoSourceStatus;
use super::storage::StorageRoots;
use super::test_support::{report_at, REPO};
use crate::AppState;

fn signature() -> gix::actor::Signature {
    gix::actor::Signature {
        name: "acme".into(),
        email: "acme@example.com".into(),
        time: gix::date::Time::new(1_700_000_000, 0),
    }
}

/// A bare repository made with gitoxide, three commits on `main`:
/// 1. `a.txt` = "1"
/// 2. `a.txt` = "2", and `docs/b.txt` added
/// 3. `a.txt` = "3"
///
/// Returns the commit ids, oldest first. Checking out the first must take `docs/` away again.
fn acme_remote(dir: &Path) -> Vec<gix::ObjectId> {
    let repo = gix::init_bare(dir).unwrap();
    let mut ids: Vec<gix::ObjectId> = Vec::new();
    for i in 1..=3 {
        let a = repo.write_blob(format!("{i}\n")).unwrap().detach();
        let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
        editor
            .upsert("a.txt", gix::objs::tree::EntryKind::Blob, a)
            .unwrap();
        if i >= 2 {
            let b = repo.write_blob("acme docs\n").unwrap().detach();
            editor
                .upsert("docs/b.txt", gix::objs::tree::EntryKind::Blob, b)
                .unwrap();
        }
        let tree = editor.write().unwrap().detach();
        let (mut t1, mut t2) = (
            gix::date::parse::TimeBuf::default(),
            gix::date::parse::TimeBuf::default(),
        );
        let sig = signature();
        let id = repo
            .commit_as(
                sig.to_ref(&mut t1),
                sig.to_ref(&mut t2),
                "refs/heads/main",
                format!("commit {i}"),
                tree,
                ids.last().copied(),
            )
            .unwrap()
            .detach();
        ids.push(id);
    }
    ids
}

/// An app state over `root` with one project holding `acme/app`, whose remote is `url`, and the
/// inspection of it recorded at `inspected`. Built with no git at all.
fn state_over(root: &Path, url: &str, inspected: &str) -> (AppState, String, PathBuf) {
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::from_data_dir(&root.join("data"))
        .with_storage_roots(StorageRoots::sandboxed(root))
        .with_git_remotes(GitRemotes::default().with_url(REPO, url));
    state
        .credential_store
        .set(
            crate::credentials::GITHUB_TOKEN,
            "test-token-never-sent-anywhere",
        )
        .unwrap();
    state
        .settings
        .set_workspace_root(Some(work.to_string_lossy().into_owned()));
    let project = state
        .projects
        .create("Acme", vec![REPO.to_string()])
        .unwrap();
    state.set_last_scan(project.id.clone(), report_at(REPO, inspected));
    (state, project.id, work.join("acme").join("app"))
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn the_refetch_of_the_inspected_commit_needs_no_git() {
    if delegated_to_empty_path_child(
        "client_source::refetch_no_git_tests::the_refetch_of_the_inspected_commit_needs_no_git",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ids = acme_remote(&root.join("remote.git"));
    let url = serve_smart_http(root.join("remote.git"), 200);
    let first = ids[0].to_string();
    let (state, project_id, checkout) = state_over(&root, &url, &first);
    let rt = runtime();

    let outcome = rt.block_on(refetch_source_with_headroom(
        &state,
        &project_id,
        REPO,
        &RefetchRequest {
            target: RefetchTarget::Commit { sha: first.clone() },
        },
        0,
    ));
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(refusal) => panic!("the re-fetch was refused: {refusal:?}"),
    };
    assert_eq!(outcome.commit_not_on_remote, None);

    // The inspected commit is checked out, detached, and the newer files are gone.
    assert_eq!(
        std::fs::read_to_string(checkout.join("a.txt")).unwrap(),
        "1\n"
    );
    assert!(
        !checkout.join("docs").exists(),
        "a file the inspected commit does not have is removed, its folder too"
    );
    let clone = gix::open(&checkout).unwrap();
    assert_eq!(clone.head_id().unwrap().detach(), ids[0]);
    assert!(clone.head_name().unwrap().is_none(), "HEAD is detached");
    assert!(!clone.is_dirty().unwrap(), "the index matches the commit");

    // The status a re-fetch reports, read with no git.
    match outcome.status {
        RepoSourceStatus::Present {
            head_sha,
            head_branch,
            dirty,
            newer_commits,
            inspected_commit_reachable,
            ..
        } => {
            assert_eq!(head_sha.as_deref(), Some(first.as_str()));
            assert_eq!(head_branch, None);
            assert!(!dirty);
            assert!(inspected_commit_reachable);
            assert_eq!(newer_commits, Some(0));
        }
        other => panic!("the source is not reported present: {other:?}"),
    }
    let records = state.source_records.refetches(&project_id);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].sha.as_deref(), Some(first.as_str()));
    assert_eq!(records[0].target, format!("commit:{first}"));
}

#[test]
fn the_refetch_of_the_latest_source_needs_no_git() {
    if delegated_to_empty_path_child(
        "client_source::refetch_no_git_tests::the_refetch_of_the_latest_source_needs_no_git",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ids = acme_remote(&root.join("remote.git"));
    let url = serve_smart_http(root.join("remote.git"), 200);
    let (state, project_id, checkout) = state_over(&root, &url, &ids[0].to_string());
    let rt = runtime();

    let outcome = rt.block_on(refetch_source_with_headroom(
        &state,
        &project_id,
        REPO,
        &RefetchRequest {
            target: RefetchTarget::Latest,
        },
        0,
    ));
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(refusal) => panic!("the re-fetch was refused: {refusal:?}"),
    };
    assert_eq!(
        std::fs::read_to_string(checkout.join("docs").join("b.txt")).unwrap(),
        "acme docs\n"
    );
    let latest = ids[2].to_string();
    match outcome.status {
        RepoSourceStatus::Present {
            head_sha,
            head_branch,
            newer_commits,
            inspected_commit_reachable,
            ..
        } => {
            assert_eq!(head_sha.as_deref(), Some(latest.as_str()));
            assert_eq!(head_branch.as_deref(), Some("main"));
            assert!(inspected_commit_reachable);
            assert_eq!(
                newer_commits,
                Some(2),
                "two commits newer than the inspection"
            );
        }
        other => panic!("the source is not reported present: {other:?}"),
    }
    let records = state.source_records.refetches(&project_id);
    assert_eq!(records[0].sha.as_deref(), Some(latest.as_str()));
    assert_eq!(records[0].target, "latest");
}

#[test]
fn the_checkout_probes_read_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "client_source::refetch_no_git_tests::the_checkout_probes_read_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let ids = acme_remote(&tmp.path().join("remote.git"));
    let repo = tmp.path().join("remote.git");
    let rt = runtime();
    let (first, last) = (ids[0].to_string(), ids[2].to_string());

    assert_eq!(rt.block_on(git::head_sha(&repo)), Some(last.clone()));
    assert_eq!(
        rt.block_on(git::head_branch(&repo)).as_deref(),
        Some("main")
    );
    assert!(rt.block_on(git::commit_exists(&repo, &first)));
    assert!(!rt.block_on(git::commit_exists(&repo, &"1".repeat(40))));
    // A tree is an object, but not a commit.
    let tree = gix::open(&repo)
        .unwrap()
        .find_commit(ids[0])
        .unwrap()
        .tree_id()
        .unwrap()
        .to_string();
    assert!(!rt.block_on(git::commit_exists(&repo, &tree)));
    assert_eq!(
        rt.block_on(git::commits_between(&repo, &first, "HEAD")),
        Some(2)
    );
    assert_eq!(
        rt.block_on(git::commits_between(&repo, &first, &last)),
        Some(2)
    );
    assert_eq!(
        rt.block_on(git::commits_between(&repo, &last, &first)),
        Some(0)
    );
    assert_eq!(
        rt.block_on(git::commits_between(&repo, &"1".repeat(40), "HEAD")),
        None
    );
    // The origin of a clone, read with no git (what the re-fetch's status and the deletion
    // guard check).
    let config = tmp.path().join("clone");
    gix::init(&config).unwrap();
    std::fs::write(
        config.join(".git").join("config"),
        "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\
         [remote \"origin\"]\n\turl = https://github.com/acme/app.git\n\
         \tfetch = +refs/heads/*:refs/remotes/origin/*\n",
    )
    .unwrap();
    assert_eq!(
        rt.block_on(crate::workspace::detect_origin(&config)),
        Ok("acme/app".to_string())
    );
    let bare = tmp.path().join("no-origin");
    gix::init(&bare).unwrap();
    assert_eq!(
        rt.block_on(crate::workspace::detect_origin(&bare)),
        Err(crate::workspace::OriginError::NoRemote)
    );
}

#[test]
fn the_detached_checkout_never_overwrites_or_removes_work() {
    use super::refetch::checkout_detached_blocking;
    let tmp = tempfile::TempDir::new().unwrap();
    let ids = acme_remote(&tmp.path().join("remote.git"));
    let url = serve_smart_http(tmp.path().join("remote.git"), 200);
    let rt = runtime();
    let clone = tmp.path().join("clone");
    rt.block_on(super::remote::clone_full_from(&url, REPO, &clone, ""))
        .unwrap();
    let (first, last) = (ids[0].to_string(), ids[2].to_string());

    // A changed tracked file: refused, and the change is kept.
    std::fs::write(clone.join("a.txt"), "acme edit\n").unwrap();
    let refused = checkout_detached_blocking(&clone, &first);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(
        std::fs::read_to_string(clone.join("a.txt")).unwrap(),
        "acme edit\n"
    );
    std::fs::write(clone.join("a.txt"), "3\n").unwrap();

    // An untracked file in a folder the commit does not have keeps its folder.
    std::fs::write(clone.join("docs").join("acme-notes.txt"), "mine\n").unwrap();
    assert_eq!(checkout_detached_blocking(&clone, &first), Ok(()));
    assert!(!clone.join("docs").join("b.txt").exists());
    assert_eq!(
        std::fs::read_to_string(clone.join("docs").join("acme-notes.txt")).unwrap(),
        "mine\n"
    );

    // An untracked file where the commit has one is never overwritten: the checkout fails.
    std::fs::write(clone.join("docs").join("b.txt"), "mine too\n").unwrap();
    let collided = checkout_detached_blocking(&clone, &last);
    assert!(collided.is_err(), "{collided:?}");
    assert_eq!(
        std::fs::read_to_string(clone.join("docs").join("b.txt")).unwrap(),
        "mine too\n"
    );
}

/// The deletion guard reads the checkout's uncommitted work, stashes, unpushed commits and
/// worktrees through the system git still (#587 follow-up). With no git, deleting a source must
/// stay refused, and nothing may be removed: those reads fail soft, so the worktree check is
/// what holds the line. A port of only some of them must not open the door.
#[test]
fn deleting_a_source_stays_refused_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "client_source::refetch_no_git_tests::deleting_a_source_stays_refused_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ids = acme_remote(&root.join("remote.git"));
    let url = serve_smart_http(root.join("remote.git"), 200);
    let (state, project_id, checkout) = state_over(&root, &url, &ids[2].to_string());
    let rt = runtime();
    rt.block_on(super::remote::clone_full_from(&url, REPO, &checkout, ""))
        .unwrap();

    let outcome = rt.block_on(super::delete::delete_source(
        &state,
        &project_id,
        REPO,
        &super::delete::DeleteRequest {
            confirm: REPO.to_string(),
            include_uncommitted: false,
        },
    ));
    match outcome {
        Err(refusal) => assert_eq!(refusal.code, "worktree_outside_refused", "{refusal:?}"),
        Ok(_) => panic!("a deletion went ahead with no git"),
    }
    assert_eq!(
        std::fs::read_to_string(checkout.join("a.txt")).unwrap(),
        "3\n",
        "nothing was removed"
    );
}
