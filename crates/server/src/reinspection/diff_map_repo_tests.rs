//! The repository reader of the diff map (#896): the comparison runs in process through gitoxide,
//! so it starts no system git and works on a machine without one. The repositories here are made
//! with gitoxide too, so these tests need no git either.
//!
//! - No git command is built for a comparison, and the comparison works in a child process whose
//!   `PATH` is empty (the PR 886 round 2 note: today no test runs the map with git absent).
//! - A submodule that changed is refused: the files under it are not in the diff, so they would
//!   read as unchanged and every problem in them as still open at the same place.
//! - Each sha must name a commit (`<sha>^{commit}`): an annotated tag is peeled to its commit; a
//!   tree or a blob is refused.
//! - What gitoxide cannot read is refused in a plain sentence, never an empty map.

use std::path::Path;

use camerata_api_types::limits::{Limits, SavedLimits};
use gix::objs::tree::EntryKind;

use super::*;
use crate::client_source::remote::no_git_tests::{
    assert_no_git_on_path, delegated_to_empty_path_child,
};

fn defaults() -> Limits {
    SavedLimits::default()
        .resolve()
        .expect("the defaults resolve")
}

/// One entry of a commit: its path, kind and content. For a submodule the content is the hex id
/// of the commit it points at.
type Entry<'a> = (&'a str, EntryKind, &'a [u8]);

fn signature() -> gix::actor::Signature {
    gix::actor::Signature {
        name: "Acme Test".into(),
        email: "acme@example.com".into(),
        time: gix::date::Time::new(1_700_000_000, 0),
    }
}

/// A repository made with gitoxide in `dir`: one commit per entry list, each the child of the one
/// before and holding exactly those entries. Returns the commit ids, oldest first.
fn gix_repo(dir: &Path, commits: &[&[Entry<'_>]]) -> Vec<String> {
    let repo = gix::init(dir).expect("a repository");
    let mut ids: Vec<gix::ObjectId> = Vec::new();
    for entries in commits {
        let mut editor = repo.edit_tree(repo.empty_tree().id).expect("a tree editor");
        for (path, kind, bytes) in *entries {
            let id = match kind {
                EntryKind::Commit => gix::ObjectId::from_hex(bytes).expect("a commit id"),
                _ => repo.write_blob(bytes).expect("a blob").detach(),
            };
            editor.upsert(*path, *kind, id).expect("an entry");
        }
        let tree = editor.write().expect("a tree").detach();
        let sig = signature();
        let (mut t1, mut t2) = (
            gix::date::parse::TimeBuf::default(),
            gix::date::parse::TimeBuf::default(),
        );
        let id = repo
            .commit_as(
                sig.to_ref(&mut t1),
                sig.to_ref(&mut t2),
                "refs/heads/main",
                "acme",
                tree,
                ids.last().copied(),
            )
            .expect("a commit")
            .detach();
        ids.push(id);
    }
    ids.iter().map(ToString::to_string).collect()
}

fn numbered(prefix: &str, lines: std::ops::RangeInclusive<usize>) -> String {
    lines.map(|i| format!("{prefix} {i}\n")).collect()
}

fn kept(path: &str, line: usize) -> Result<LineFate, LineError> {
    Ok(LineFate::Kept {
        path: path.to_string(),
        line,
    })
}

/// Two commits: lines inserted above line 40 of one file, and another renamed with two lines
/// added near its top.
fn acme_app(dir: &Path) -> Vec<String> {
    let old_acme = numbered("acme", 1..=60);
    let mut new_acme = numbered("acme", 1..=39);
    new_acme.push_str(&numbered("inserted", 1..=10));
    new_acme.push_str(&numbered("acme", 40..=60));
    let old_billing = numbered("billing", 1..=40);
    let mut new_billing = numbered("billing", 1..=4);
    new_billing.push_str("added one\nadded two\n");
    new_billing.push_str(&numbered("billing", 5..=40));
    gix_repo(
        dir,
        &[
            &[
                ("src/acme.rs", EntryKind::Blob, old_acme.as_bytes()),
                ("src/billing.rs", EntryKind::Blob, old_billing.as_bytes()),
            ],
            &[
                ("src/acme.rs", EntryKind::Blob, new_acme.as_bytes()),
                ("src/payments.rs", EntryKind::Blob, new_billing.as_bytes()),
            ],
        ],
    )
}

fn assert_acme_app_map(m: &DiffMap) {
    assert_eq!(m.map_line("src/acme.rs", 39), kept("src/acme.rs", 39));
    assert_eq!(m.map_line("src/acme.rs", 40), kept("src/acme.rs", 50));
    assert_eq!(
        m.path_fate("src/billing.rs"),
        Ok(PathFate::RenamedTo("src/payments.rs".into()))
    );
    assert_eq!(m.map_line("src/billing.rs", 4), kept("src/payments.rs", 4));
    assert_eq!(m.map_line("src/billing.rs", 5), kept("src/payments.rs", 7));
}

#[tokio::test]
async fn a_comparison_starts_no_git_command() {
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let ids = acme_app(&dir);
    let built = crate::workspace::test_seams::commands_built();
    let m = diff_map_between(&dir, &ids[0], &ids[1], &defaults())
        .await
        .expect("the commits compare");
    assert_eq!(
        crate::workspace::test_seams::commands_built(),
        built,
        "a git command was built for the comparison"
    );
    assert_acme_app_map(&m);
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

#[test]
fn the_map_is_made_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "reinspection::diff_map::repo_tests::the_map_is_made_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let ids = acme_app(&dir);
    let m = runtime()
        .block_on(diff_map_between(&dir, &ids[0], &ids[1], &defaults()))
        .expect("the commits compare with no git on the machine");
    assert_acme_app_map(&m);
}

const SUB_A: &[u8] = b"1111111111111111111111111111111111111111";
const SUB_B: &[u8] = b"2222222222222222222222222222222222222222";

#[tokio::test]
async fn a_submodule_that_changed_is_refused() {
    let readme: Entry<'_> = ("README.md", EntryKind::Blob, b"acme\n");
    for (name, before, after) in [
        (
            "pointed at another commit",
            vec![readme, ("vendor/lib", EntryKind::Commit, SUB_A)],
            vec![readme, ("vendor/lib", EntryKind::Commit, SUB_B)],
        ),
        (
            // Found as a rename (the same pointer at a new path): the rename's own refusal.
            "moved to another path",
            vec![readme, ("vendor/lib", EntryKind::Commit, SUB_A)],
            vec![readme, ("vendor/acme-lib", EntryKind::Commit, SUB_A)],
        ),
        (
            "added",
            vec![readme],
            vec![readme, ("vendor/lib", EntryKind::Commit, SUB_A)],
        ),
        (
            "removed",
            vec![readme, ("vendor/lib", EntryKind::Commit, SUB_A)],
            vec![readme],
        ),
        (
            "replaced by a file",
            vec![readme, ("vendor/lib", EntryKind::Commit, SUB_A)],
            vec![readme, ("vendor/lib", EntryKind::Blob, b"a file now\n")],
        ),
    ] {
        let tmp = tempfile::TempDir::new().expect("a folder");
        let dir = tmp.path().join("acme-app");
        let ids = gix_repo(&dir, &[&before, &after]);
        let why = diff_map_between(&dir, &ids[0], &ids[1], &defaults())
            .await
            .expect_err("a changed submodule is refused");
        assert!(
            matches!(why, DiffMapError::Unsupported { .. }),
            "{name}: {why:?}"
        );
        let sentence = why.to_string();
        assert!(
            sentence.contains("submodule at vendor/lib"),
            "{name}: {sentence}"
        );
    }
    // A submodule that did not change is not in the diff: the comparison goes on.
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let ids = gix_repo(
        &dir,
        &[
            &[readme, ("vendor/lib", EntryKind::Commit, SUB_A)],
            &[
                ("README.md", EntryKind::Blob, b"acme\nshop\n"),
                ("vendor/lib", EntryKind::Commit, SUB_A),
            ],
        ],
    );
    let m = diff_map_between(&dir, &ids[0], &ids[1], &defaults())
        .await
        .expect("an unchanged submodule does not stop the comparison");
    assert_eq!(m.map_line("README.md", 1), kept("README.md", 1));
}

#[tokio::test]
async fn each_sha_must_name_a_commit_and_a_tag_is_peeled() {
    let tmp = tempfile::TempDir::new().expect("a folder");
    let dir = tmp.path().join("acme-app");
    let ids = acme_app(&dir);
    let repo = gix::open(&dir).expect("the repository");
    let commit = repo
        .find_commit(gix::ObjectId::from_hex(ids[1].as_bytes()).expect("an id"))
        .expect("the commit");
    let tree = commit.tree_id().expect("its tree").to_string();
    let blob = repo
        .write_blob(b"acme\n")
        .expect("a blob")
        .detach()
        .to_string();
    for not_a_commit in [&tree, &blob] {
        let why = diff_map_between(&dir, &ids[0], not_a_commit, &defaults())
            .await
            .expect_err("a sha that is not a commit is refused");
        assert_eq!(
            why,
            DiffMapError::NotACommit {
                given: not_a_commit.clone()
            }
        );
    }
    let sig = signature();
    let mut time = gix::date::parse::TimeBuf::default();
    let tag = repo
        .tag(
            "v2",
            commit.id,
            gix::objs::Kind::Commit,
            Some(sig.to_ref(&mut time)),
            "acme v2",
            gix::refs::transaction::PreviousValue::Any,
        )
        .expect("an annotated tag");
    let tag_id = tag.id().detach().to_string();
    assert_ne!(tag_id, ids[1], "the tag is its own object");
    let through_tag = diff_map_between(&dir, &ids[0], &tag_id, &defaults())
        .await
        .expect("a tag is peeled to its commit");
    let direct = diff_map_between(&dir, &ids[0], &ids[1], &defaults())
        .await
        .expect("the commits compare");
    assert_eq!(through_tag, direct);
}

#[tokio::test]
async fn what_gitoxide_cannot_read_is_refused_in_a_plain_sentence() {
    // A folder that is not a repository.
    let tmp = tempfile::TempDir::new().expect("a folder");
    let plain = tmp.path().join("not-a-repository");
    std::fs::create_dir_all(&plain).expect("a folder");
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let why = diff_map_between(&plain, sha, sha, &defaults())
        .await
        .expect_err("no repository is refused");
    assert!(matches!(why, DiffMapError::Git { .. }), "{why:?}");
    assert!(why.to_string().contains("is not a git repository"), "{why}");

    // A commit that is not there.
    let dir = tmp.path().join("acme-app");
    let ids = acme_app(&dir);
    let why = diff_map_between(&dir, &ids[0], sha, &defaults())
        .await
        .expect_err("a missing commit is refused");
    assert!(matches!(why, DiffMapError::Git { .. }), "{why:?}");
    assert!(why.to_string().contains(sha), "{why}");

    // A file whose content is missing from the object store: the comparison cannot read it.
    let repo = gix::open(&dir).expect("the repository");
    let new_tree = repo
        .find_commit(gix::ObjectId::from_hex(ids[1].as_bytes()).expect("an id"))
        .expect("the commit")
        .tree()
        .expect("its tree");
    let acme = new_tree
        .lookup_entry_by_path("src/acme.rs")
        .expect("the tree reads")
        .expect("src/acme.rs is there")
        .oid()
        .to_string();
    let loose = dir.join(".git/objects").join(&acme[..2]).join(&acme[2..]);
    std::fs::remove_file(&loose).expect("remove the loose object");
    let why = diff_map_between(&dir, &ids[0], &ids[1], &defaults())
        .await
        .expect_err("an unreadable file is refused, never mapped as unchanged");
    assert!(matches!(why, DiffMapError::Git { .. }), "{why:?}");
    assert!(
        why.to_string()
            .starts_with("git could not compare the two commits:"),
        "{why}"
    );
}
