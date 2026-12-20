//! The code view at the inspected commit (#733): the file as it was at the commit, read through
//! gitoxide.
//!
//! Two kinds of test, as in `onboard::git_reads_tests`:
//! - beside the system git, on a fixture built inside the test, every path reads as git stores
//!   it: a regular file and an executable one are shown, a link, a submodule and a folder are
//!   not, a file over the cap is refused and a commit that is not in the clone is unavailable.
//!   The reference is git's own full listing of the commit (`ls-tree -r --full-tree`, no path
//!   argument) and `cat-file blob` of the listed object, so a name git would read as a pathspec
//!   (`:colon.rs`) is compared as the name it is. That test needs a system git to compare
//!   against: where none is installed it says so and returns (it is never marked ignored);
//! - with an EMPTY `PATH` (a child process, as in `client_source::remote::no_git_tests`), the same
//!   reads answer on a repository made with gitoxide, and an object the commit names but the
//!   clone does not hold is refused, never read as an empty file.

use std::path::Path;
use std::process::Command;

use super::{read_git_blob_at, GitReadError, VerifiedCommit};
use crate::client_source::remote::no_git_tests::{
    assert_no_git_on_path, delegated_to_empty_path_child,
};

/// A small cap, so "over the cap" needs no large file.
const CAP: usize = 64;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// System git in `dir` with the test identity and none of the machine's configuration: stdout
/// as bytes, when it succeeds.
fn system(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("GIT_CONFIG_COUNT")
        .args([
            "-c",
            "user.name=Acme Test",
            "-c",
            "user.email=acme@example.com",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn run(dir: &Path, args: &[&str]) {
    assert!(system(dir, args).is_some(), "git {args:?} failed");
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn skipped_without_git(test: &str) -> bool {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED {test}: it needs a system git to compare against, and none is installed"
        );
        return true;
    }
    false
}

/// Every name the fixtures hold, and the paths a reader may ask for that are not files.
const ODD_NAMES: [&str; 7] = [
    "with space.rs",
    ":colon.rs",
    ":(top)odd.rs",
    "-dash.rs",
    "a*b.rs",
    "ünïcode.rs",
    "dir:with/colon.rs",
];

const NOT_FILES: [&str; 12] = [
    "src",
    "src/",
    "src/lib.rs/",
    "./src/lib.rs",
    "src//lib.rs",
    "link.rs",
    "linkdir/lib.rs",
    "vendor/sub",
    "vendor/sub/inner.rs",
    "nope.rs",
    "SRC/lib.rs",
    "",
];

/// A repository made with the system git: a regular file, an executable, links to a file and to
/// a folder, a submodule entry, a folder, files at and over the cap, an empty file and odd names.
fn git_fixture(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    run(dir, &["init", "-q"]);
    write(dir, "src/lib.rs", b"pub fn acme() {}\n");
    write(dir, "bin/run.sh", b"#!/bin/sh\necho acme\n");
    write(dir, "big.txt", &[b'x'; CAP + 1]);
    write(dir, "exact.txt", &[b'y'; CAP]);
    write(dir, "empty.txt", b"");
    for name in ODD_NAMES {
        write(dir, name, format!("// {name}\n").as_bytes());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("bin/run.sh");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("src/lib.rs", dir.join("link.rs")).unwrap();
        std::os::unix::fs::symlink("src", dir.join("linkdir")).unwrap();
    }
    run(dir, &["add", "-A"]);
    // A submodule is a commit in the tree; it need not exist here.
    run(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{},vendor/sub", "1".repeat(40)),
        ],
    );
    run(dir, &["commit", "-q", "-m", "acme fixture"]);
    String::from_utf8(system(dir, &["rev-parse", "HEAD"]).unwrap())
        .unwrap()
        .trim()
        .to_string()
}

/// What the system git says `rel_path` is at `sha`, from its full listing of the commit: the
/// bytes of a regular file (mode 100644 or 100755) within the cap, `TooLarge` over it, and
/// `NotFound` for anything else (a link, a submodule, a folder, no such name).
fn reference(dir: &Path, sha: &str, rel_path: &str) -> Result<Vec<u8>, GitReadError> {
    if system(dir, &["cat-file", "-e", &format!("{sha}^{{commit}}")]).is_none() {
        return Err(GitReadError::CommitUnavailable);
    }
    let listing = system(dir, &["ls-tree", "-r", "-z", "--full-tree", sha]).unwrap();
    for entry in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let tab = entry.iter().position(|b| *b == b'\t').unwrap();
        let (meta, path) = (&entry[..tab], &entry[tab + 1..]);
        if path != rel_path.as_bytes() {
            continue;
        }
        let meta = std::str::from_utf8(meta).unwrap();
        let mut fields = meta.split(' ');
        let (mode, _kind, oid) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        if mode != "100644" && mode != "100755" {
            return Err(GitReadError::NotFound);
        }
        let bytes = system(dir, &["cat-file", "blob", oid]).unwrap();
        return if bytes.len() > CAP {
            Err(GitReadError::TooLarge)
        } else {
            Ok(bytes)
        };
    }
    Err(GitReadError::NotFound)
}

/// Read `rel_path` at `sha` as the code view does: the commit checked, then the blob read.
fn read(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    sha: &str,
    rel_path: &str,
) -> Result<Vec<u8>, GitReadError> {
    rt.block_on(async {
        let commit = VerifiedCommit::verify(dir, sha).await?;
        read_git_blob_at(&commit, rel_path, CAP).await
    })
}

#[test]
#[serial_test::serial(process_env)]
fn the_code_view_reads_the_commit_as_the_system_git_stores_it() {
    if skipped_without_git("the_code_view_reads_the_commit_as_the_system_git_stores_it") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-app");
    let sha = git_fixture(&dir);
    let rt = runtime();

    let files = [
        "src/lib.rs",
        "bin/run.sh",
        "big.txt",
        "exact.txt",
        "empty.txt",
    ];
    let mut disagreements = Vec::new();
    for path in files.iter().chain(ODD_NAMES.iter()).chain(NOT_FILES.iter()) {
        let (got, want) = (read(&rt, &dir, &sha, path), reference(&dir, &sha, path));
        if got != want {
            disagreements.push(format!("{path:?}: read {got:?}, git stores {want:?}"));
        }
    }
    assert!(
        disagreements.is_empty(),
        "the code view disagrees with git:\n{}",
        disagreements.join("\n")
    );
    // Spelled out, so the reference cannot drift with the reader.
    assert_eq!(
        read(&rt, &dir, &sha, "src/lib.rs"),
        Ok(b"pub fn acme() {}\n".to_vec())
    );
    assert_eq!(
        read(&rt, &dir, &sha, ":colon.rs"),
        Ok(b"// :colon.rs\n".to_vec())
    );
    assert_eq!(read(&rt, &dir, &sha, "empty.txt"), Ok(Vec::new()));
    assert_eq!(
        read(&rt, &dir, &sha, "big.txt"),
        Err(GitReadError::TooLarge)
    );
    assert_eq!(
        read(&rt, &dir, &sha, "link.rs"),
        Err(GitReadError::NotFound)
    );
    assert_eq!(
        read(&rt, &dir, &sha, "vendor/sub"),
        Err(GitReadError::NotFound)
    );
    assert_eq!(read(&rt, &dir, &sha, "src"), Err(GitReadError::NotFound));

    // A commit that is not in this clone.
    let missing = "2".repeat(40);
    assert_eq!(
        read(&rt, &dir, &missing, "src/lib.rs"),
        reference(&dir, &missing, "src/lib.rs")
    );
    assert_eq!(
        read(&rt, &dir, &missing, "src/lib.rs"),
        Err(GitReadError::CommitUnavailable)
    );
    // The working tree moves on: the answer is still the commit's.
    write(&dir, "src/lib.rs", b"pub fn changed() {}\n");
    run(&dir, &["commit", "-q", "-a", "-m", "later"]);
    assert_eq!(
        read(&rt, &dir, &sha, "src/lib.rs"),
        Ok(b"pub fn acme() {}\n".to_vec())
    );
}

fn signature() -> gix::actor::Signature {
    gix::actor::Signature {
        name: "acme".into(),
        email: "acme@example.com".into(),
        time: gix::date::Time::new(1_700_000_000, 0),
    }
}

/// A repository with a working tree made with gitoxide (no git anywhere): the same kinds of
/// entry as [`git_fixture`], plus `ghost.rs`, a file whose object the clone does not hold.
fn gix_fixture(dir: &Path) -> String {
    use gix::objs::tree::EntryKind;
    let repo = gix::init(dir).unwrap();
    let mut editor = repo.edit_tree(repo.empty_tree().id).unwrap();
    let mut put = |path: &str, kind: EntryKind, bytes: &[u8]| {
        let id = repo.write_blob(bytes).unwrap().detach();
        editor.upsert(path, kind, id).unwrap();
    };
    put("src/lib.rs", EntryKind::Blob, b"pub fn acme() {}\n");
    put("bin/run.sh", EntryKind::BlobExecutable, b"#!/bin/sh\n");
    put(":colon.rs", EntryKind::Blob, b"// :colon.rs\n");
    put("big.txt", EntryKind::Blob, &[b'x'; CAP + 1]);
    put("empty.txt", EntryKind::Blob, b"");
    put("link.rs", EntryKind::Link, b"src/lib.rs");
    editor
        .upsert(
            "vendor/sub",
            EntryKind::Commit,
            gix::ObjectId::from_hex("1".repeat(40).as_bytes()).unwrap(),
        )
        .unwrap();
    let ghost = repo.write_blob(b"held by no clone\n").unwrap().detach();
    editor.upsert("ghost.rs", EntryKind::Blob, ghost).unwrap();
    let tree = editor.write().unwrap().detach();
    let (mut t1, mut t2) = (
        gix::date::parse::TimeBuf::default(),
        gix::date::parse::TimeBuf::default(),
    );
    let sig = signature();
    let commit = repo
        .commit_as(
            sig.to_ref(&mut t1),
            sig.to_ref(&mut t2),
            "HEAD",
            "acme fixture",
            tree,
            None::<gix::ObjectId>,
        )
        .unwrap()
        .detach();
    // The object is written loose; removing it leaves the commit naming an object the clone
    // does not hold.
    let hex = ghost.to_string();
    std::fs::remove_file(
        repo.git_dir()
            .join("objects")
            .join(&hex[..2])
            .join(&hex[2..]),
    )
    .unwrap();
    commit.to_string()
}

#[test]
fn the_code_view_reads_the_commit_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "onboard::finding_context::commit_blob_tests::the_code_view_reads_the_commit_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-app");
    let sha = gix_fixture(&dir);
    let rt = runtime();

    assert_eq!(
        read(&rt, &dir, &sha, "src/lib.rs"),
        Ok(b"pub fn acme() {}\n".to_vec())
    );
    assert_eq!(
        read(&rt, &dir, &sha, "bin/run.sh"),
        Ok(b"#!/bin/sh\n".to_vec())
    );
    assert_eq!(
        read(&rt, &dir, &sha, ":colon.rs"),
        Ok(b"// :colon.rs\n".to_vec())
    );
    assert_eq!(read(&rt, &dir, &sha, "empty.txt"), Ok(Vec::new()));
    assert_eq!(
        read(&rt, &dir, &sha, "big.txt"),
        Err(GitReadError::TooLarge)
    );
    for not_a_file in [
        "link.rs",
        "vendor/sub",
        "vendor/sub/inner.rs",
        "src",
        "nope.rs",
    ] {
        assert_eq!(
            read(&rt, &dir, &sha, not_a_file),
            Err(GitReadError::NotFound),
            "{not_a_file}"
        );
    }
    // An object the commit names but the clone does not hold is refused, never an empty file.
    assert_eq!(
        read(&rt, &dir, &sha, "ghost.rs"),
        Err(GitReadError::NotFound)
    );
    assert_eq!(
        read(&rt, &dir, &"2".repeat(40), "src/lib.rs"),
        Err(GitReadError::CommitUnavailable)
    );
}

/// The code view's read starts no process: the commit's file comes from gitoxide.
#[test]
fn the_code_view_read_starts_no_git_process() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-app");
    let sha = gix_fixture(&dir);
    let rt = runtime();
    let before = crate::workspace::test_seams::commands_built();
    assert_eq!(
        read(&rt, &dir, &sha, "src/lib.rs"),
        Ok(b"pub fn acme() {}\n".to_vec())
    );
    assert_eq!(
        read(&rt, &dir, &sha, "link.rs"),
        Err(GitReadError::NotFound)
    );
    assert_eq!(crate::workspace::test_seams::commands_built(), before);
}
