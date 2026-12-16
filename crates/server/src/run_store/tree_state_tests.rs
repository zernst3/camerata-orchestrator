//! The resume's tree check (#735, #987): the tree state read through gitoxide, under a versioned
//! digest.
//!
//! - Beside the system git: over a sequence of tree states made in one repository, two states
//!   get the same version 2 digest exactly when the digest saved runs used to store (git's own
//!   status and diff output, hashed) is the same for them, and the same version 3 digest exactly
//!   when that and the content of every untracked file git lists are the same (#987): an edit, a
//!   second edit, an edit put back, a new untracked file, that file edited, a new ignored file
//!   (never counted), a staged change, a change staged again while the working file stays, a mode
//!   change, a deletion, a submodule moved to another commit, that move staged, an untracked file
//!   inside the submodule, that file edited, an edit inside the submodule and a file replaced by a
//!   link. The clean flag and the changed paths agree too. That test needs a system git to compare
//!   against: where none is installed it says so and returns (it is never marked ignored).
//! - A run saved before the change holds a digest of the earlier form. It is recognised and
//!   re-read, not compared as if it were the new form: a tree that was clean is compared as
//!   clean, and a tree that had changes is refused in plain words (git's output bytes cannot be
//!   rebuilt), never reported as "has changes".
//! - A repository that is there but cannot be read (a garbage index, a `.git` file naming a
//!   gitdir that does not exist) is refused, naming why, before any comparison.
//! - With an EMPTY `PATH` (a child process, as in `client_source::remote::no_git_tests`), a run
//!   is saved and resumed on a clone made with gitoxide, and a change is still refused.

use std::path::Path;
use std::process::Command;

use super::{
    check_repo_trees, open_for_resume, read_record, tree_state, ModelsRecord, NewRun, RepoRecord,
    RunOrigin, RunRecord, RunStore, RunStoreError, TreeState,
};
use crate::client_source::remote::no_git_tests::{
    assert_no_git_on_path, delegated_to_empty_path_child, gix_remote_with_files, serve_smart_http,
};

/// System git in `dir` with the test identity and none of the machine's configuration.
pub(super) fn system(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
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
            // No detached `gc` after a commit: it rewrites `.git` while a test copies it.
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
        ])
        .args(args)
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

pub(super) fn run(dir: &Path, args: &[&str]) {
    assert!(system(dir, args).is_some(), "git {args:?} failed");
}

pub(super) fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn skipped_without_git(test: &str) -> bool {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED {test}: it needs a system git to compare against, and none is installed"
        );
        return true;
    }
    false
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The tree state as runs saved before #735 read it: git's status and diff output, hashed. A
/// copy of the earlier reader, kept here as the reference the new one is held to.
pub(super) fn git_tree_state(dir: &Path) -> (Option<String>, bool, String, Vec<String>) {
    use sha2::{Digest, Sha256};
    let commit = system(dir, &["rev-parse", "HEAD"])
        .map(|b| String::from_utf8_lossy(&b).trim().to_string())
        .filter(|c| !c.is_empty());
    let status = system(
        dir,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    );
    let diff = system(dir, &["diff", "HEAD", "--no-ext-diff"]);
    let clean = status.as_ref().is_some_and(Vec::is_empty);
    let mut changed = Vec::new();
    if let Some(status) = &status {
        let text = String::from_utf8_lossy(status);
        let mut tokens = text.split('\0').filter(|t| !t.is_empty());
        while let Some(entry) = tokens.next() {
            let Some(path) = entry.get(3..) else { continue };
            changed.push(path.to_string());
            if matches!(entry.as_bytes().first(), Some(b'R' | b'C')) {
                tokens.next();
            }
        }
    }
    changed.sort();
    changed.dedup();
    let mut hasher = Sha256::new();
    hasher.update(status.unwrap_or_default());
    hasher.update([0u8]);
    hasher.update(diff.unwrap_or_default());
    (commit, clean, hex(&hasher.finalize()), changed)
}

/// The reference for the version 3 digest beside git's digest (#987): every untracked file git
/// lists (`ls-files --others --exclude-standard`), each with its executable bit and its bytes or
/// link target, and the same for a checked-out submodule `sub`, with that submodule's git digest.
fn untracked_contents(dir: &Path) -> Vec<u8> {
    let listed = system(dir, &["ls-files", "--others", "--exclude-standard", "-z"])
        .expect("git lists the untracked files");
    let mut out = Vec::new();
    for path in listed.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        out.extend_from_slice(path);
        out.push(0);
        let full = dir.join(String::from_utf8_lossy(path).as_ref());
        let meta = std::fs::symlink_metadata(&full).unwrap();
        if meta.file_type().is_symlink() {
            out.extend_from_slice(b"link ");
            out.extend_from_slice(
                std::fs::read_link(&full)
                    .unwrap()
                    .as_os_str()
                    .as_encoded_bytes(),
            );
        } else {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                out.push(u8::from(meta.permissions().mode() & 0o111 != 0));
            }
            out.extend_from_slice(&std::fs::read(&full).unwrap());
        }
        out.push(0);
    }
    let sub = dir.join("sub");
    if sub.join(".git").exists() {
        out.extend_from_slice(b"submodule ");
        out.extend_from_slice(git_tree_state(&sub).2.as_bytes());
        out.extend_from_slice(&untracked_contents(&sub));
    }
    out
}

/// A repository made with the system git: three tracked files and a `.gitignore`.
pub(super) fn git_fixture(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    run(dir, &["init", "-q"]);
    write(dir, "a.txt", "one\n");
    write(dir, "b.txt", "bee\n");
    write(dir, "c.txt", "sea\n");
    write(dir, ".gitignore", "*.log\nbuild/\n");
    run(dir, &["add", "-A"]);
    run(dir, &["commit", "-q", "-m", "acme"]);
}

/// A library repository at `lib` with two commits, added to `dir` as the submodule `sub` at the
/// second and committed. Returns the first commit, for a move.
pub(super) fn add_submodule(lib: &Path, dir: &Path) -> String {
    std::fs::create_dir_all(lib).unwrap();
    run(lib, &["init", "-q"]);
    write(lib, "lib.rs", "pub fn acme() {}\n");
    run(lib, &["add", "-A"]);
    run(lib, &["commit", "-q", "-m", "one"]);
    let first = String::from_utf8(system(lib, &["rev-parse", "HEAD"]).unwrap())
        .unwrap()
        .trim()
        .to_string();
    write(lib, "lib.rs", "pub fn acme() { two() }\n");
    run(lib, &["commit", "-q", "-am", "two"]);
    run(
        dir,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            &lib.to_string_lossy(),
            "sub",
        ],
    );
    run(dir, &["commit", "-q", "-m", "the library"]);
    first
}

#[test]
#[serial_test::serial(process_env)]
fn the_digest_changes_exactly_when_the_git_digest_would() {
    if skipped_without_git("the_digest_changes_exactly_when_the_git_digest_would") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    let first_lib_commit = add_submodule(&tmp.path().join("acme-lib"), &dir);

    type Step = (&'static str, Box<dyn Fn(&Path)>);
    let steps: Vec<Step> = vec![
        ("clean", Box::new(|_: &Path| {})),
        ("an edit", Box::new(|d: &Path| write(d, "a.txt", "two\n"))),
        (
            "a second edit",
            Box::new(|d: &Path| write(d, "a.txt", "three\n")),
        ),
        (
            "the edit put back",
            Box::new(|d: &Path| write(d, "a.txt", "one\n")),
        ),
        (
            "a new untracked file",
            Box::new(|d: &Path| write(d, "new.txt", "new\n")),
        ),
        (
            "the untracked file edited",
            Box::new(|d: &Path| write(d, "new.txt", "newer\n")),
        ),
        (
            "new untracked files in a folder",
            Box::new(|d: &Path| {
                write(d, "fresh/x.txt", "x\n");
                write(d, "fresh/deeper/y.txt", "y\n");
            }),
        ),
        (
            "an ignored file and folder",
            Box::new(|d: &Path| {
                write(d, "debug.log", "noise\n");
                write(d, "build/out.bin", "noise\n");
            }),
        ),
        (
            "the new file staged",
            Box::new(|d: &Path| run(d, &["add", "new.txt"])),
        ),
        (
            "an edit staged",
            Box::new(|d: &Path| {
                write(d, "a.txt", "four\n");
                run(d, &["add", "a.txt"]);
            }),
        ),
        (
            "another version staged, the working file kept",
            Box::new(|d: &Path| {
                write(d, "a.txt", "five\n");
                run(d, &["add", "a.txt"]);
                write(d, "a.txt", "four\n");
            }),
        ),
        (
            "a third version staged, the working file kept",
            Box::new(|d: &Path| {
                write(d, "a.txt", "six\n");
                run(d, &["add", "a.txt"]);
                write(d, "a.txt", "four\n");
            }),
        ),
        (
            "a mode change",
            Box::new(|d: &Path| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(
                        d.join("b.txt"),
                        std::fs::Permissions::from_mode(0o755),
                    )
                    .unwrap();
                }
            }),
        ),
        (
            "a deleted file",
            Box::new(|d: &Path| std::fs::remove_file(d.join("c.txt")).unwrap()),
        ),
        (
            "the deletion staged",
            Box::new(|d: &Path| run(d, &["rm", "-q", "--cached", "c.txt"])),
        ),
        (
            "the file back, untracked",
            Box::new(|d: &Path| write(d, "c.txt", "sea\n")),
        ),
        (
            "the submodule moved to another commit",
            Box::new(move |d: &Path| {
                run(&d.join("sub"), &["checkout", "-q", &first_lib_commit]);
            }),
        ),
        (
            "the move staged",
            Box::new(|d: &Path| run(d, &["add", "sub"])),
        ),
        (
            "an untracked file inside the submodule",
            Box::new(|d: &Path| write(d, "sub/new.rs", "new\n")),
        ),
        (
            "the untracked file inside the submodule edited",
            Box::new(|d: &Path| write(d, "sub/new.rs", "newer\n")),
        ),
        (
            "an edit inside the submodule",
            Box::new(|d: &Path| write(d, "sub/lib.rs", "pub fn acme() { edited() }\n")),
        ),
        (
            "the submodule's own changes taken back",
            Box::new(|d: &Path| {
                std::fs::remove_file(d.join("sub/new.rs")).unwrap();
                run(&d.join("sub"), &["checkout", "-q", "--", "lib.rs"]);
            }),
        ),
        (
            "a file replaced by a link",
            Box::new(|d: &Path| {
                std::fs::remove_file(d.join("a.txt")).unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink("b.txt", d.join("a.txt")).unwrap();
            }),
        ),
    ];

    // Each state with git's digest (the reference for version 2) and the content of every
    // untracked file (with git's digest, the reference for version 3, #987).
    let mut seen: Vec<(&str, String, Vec<u8>, TreeState)> = Vec::new();
    let mut disagreements = Vec::new();
    for (name, step) in &steps {
        step(&dir);
        let (commit, clean, digest, changed) = git_tree_state(&dir);
        let contents = untracked_contents(&dir);
        let now = tree_state(&dir);
        if (now.commit.as_ref(), now.clean, &now.changed) != (commit.as_ref(), clean, &changed) {
            disagreements.push(format!(
                "{name}: read {:?} {} {:?}, git {commit:?} {clean} {changed:?}",
                now.commit, now.clean, now.changed
            ));
        }
        for (earlier, git_digest, then_contents, then) in &seen {
            let git_same = *git_digest == digest;
            let same = then.digest_v2 == now.digest_v2;
            if git_same != same {
                disagreements.push(format!(
                    "{earlier} and {name}: git's digest same {git_same}, version 2 same {same}"
                ));
            }
            let content_same = git_same && *then_contents == contents;
            let same = then.digest == now.digest;
            if content_same != same {
                disagreements.push(format!(
                    "{earlier} and {name}: git's digest and the untracked contents same \
                     {content_same}, version 3 same {same}"
                ));
            }
        }
        seen.push((name, digest, contents, now));
    }
    assert!(
        disagreements.is_empty(),
        "the tree state disagrees with git:\n{}",
        disagreements.join("\n")
    );
    // Spelled out, so the reference cannot drift with the reader.
    assert_eq!(
        seen[0].3.digest, seen[3].3.digest,
        "an edit put back is clean again"
    );
    assert_ne!(seen[0].3.digest, seen[1].3.digest, "an edit");
    assert_ne!(seen[3].3.digest, seen[4].3.digest, "a new untracked file");
    assert_eq!(
        seen[6].3.digest, seen[7].3.digest,
        "ignored files never count"
    );
    assert_ne!(seen[7].3.digest, seen[8].3.digest, "a staged change");
    assert!(seen[0].3.clean && !seen[1].3.clean);
    let at = |name: &str| {
        &seen
            .iter()
            .find(|(n, _, _, _)| *n == name)
            .unwrap_or_else(|| panic!("no step {name}"))
            .3
    };
    // #987: an untracked file edited is a change to version 3, never to version 2 (git's view).
    for (before, after) in [
        ("a new untracked file", "the untracked file edited"),
        (
            "an untracked file inside the submodule",
            "the untracked file inside the submodule edited",
        ),
    ] {
        assert_eq!(
            at(before).digest_v2,
            at(after).digest_v2,
            "{after}: version 2"
        );
        assert_ne!(at(before).digest, at(after).digest, "{after}: version 3");
    }
    assert_ne!(
        at("the file back, untracked").digest,
        at("the submodule moved to another commit").digest,
        "a submodule moved"
    );
    assert_ne!(
        at("the submodule moved to another commit").digest,
        at("the move staged").digest,
        "the move staged"
    );
    assert_ne!(
        at("the move staged").digest,
        at("an untracked file inside the submodule").digest,
        "an untracked file inside the submodule"
    );
    assert_eq!(
        at("the move staged").digest,
        at("the submodule's own changes taken back").digest,
        "the submodule's own changes taken back"
    );
    assert_ne!(
        at("the submodule's own changes taken back").digest,
        at("a file replaced by a link").digest,
        "a file replaced by a link"
    );
    for name in [
        "the submodule moved to another commit",
        "an edit inside the submodule",
    ] {
        assert!(
            at(name).changed.iter().any(|p| p == "sub"),
            "{name}: {:?}",
            at(name).changed
        );
    }
}

/// A run saved with repository `acme/api` (folder `dir`), its record then given `commit` and
/// the digests `start` and `end`, as a run saved by an earlier version would hold them. Needs
/// the state folder of [`state_dir`].
pub(super) fn saved(
    dir: &Path,
    commit: Option<String>,
    start: &str,
    end: Option<&str>,
) -> RunRecord {
    let store = RunStore::create(new_run(dir)).unwrap();
    let id = store.run_id();
    drop(store);
    let mut record = read_record(&id).unwrap();
    record.repos = vec![RepoRecord {
        name: "acme/api".to_string(),
        dir: dir.to_string_lossy().into_owned(),
        commit,
        clean: true,
        tree_at_start: start.to_string(),
        tree_at_end: end.map(str::to_string),
        // As an earlier version wrote it: no folder recorded (#897). `dir` must have no link
        // in it for the record to pass the folder check (owner ruling on PR 1053).
        resolved: None,
    }];
    record
}

pub(super) fn state_dir() -> (tempfile::TempDir, camerata_test_env::EnvGuard) {
    let dir = tempfile::tempdir().unwrap();
    let guard = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", dir.path());
    (dir, guard)
}

pub(super) fn check(record: &RunRecord, dir: &Path) -> Result<(), RunStoreError> {
    check_repo_trees(record, &[("acme/api".to_string(), tree_state(dir))])
}

#[test]
#[serial_test::serial(process_env)]
fn a_digest_saved_before_the_change_is_recognised_and_re_read() {
    if skipped_without_git("a_digest_saved_before_the_change_is_recognised_and_re_read") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let tmp = tempfile::TempDir::new().unwrap();
    // Resolved, so the path has no link in it (a macOS temp folder is reached through /var).
    let dir = tmp.path().canonicalize().unwrap().join("acme-api");
    git_fixture(&dir);

    // Saved on a clean tree: the same clean tree resumes, a changed one is refused as changed.
    let (commit, _, clean_v1, _) = git_tree_state(&dir);
    let record = saved(&dir, commit.clone(), &clean_v1, None);
    assert_eq!(check(&record, &dir), Ok(()));
    write(&dir, "a.txt", "two\n");
    let changed = check(&record, &dir);
    assert!(
        matches!(&changed, Err(RunStoreError::Refused(m)) if m.contains("changes that were not there")),
        "{changed:?}"
    );

    // Saved on a tree with changes: git's output cannot be rebuilt, so it is refused in plain
    // words, never compared as if it were the new digest and never called a change.
    let (_, _, dirty_v1, _) = git_tree_state(&dir);
    let record = saved(&dir, commit.clone(), &dirty_v1, None);
    let refused = check(&record, &dir);
    let Err(RunStoreError::Refused(message)) = &refused else {
        panic!("a digest of the earlier form with changes resumed: {refused:?}");
    };
    assert!(
        message.contains("earlier version of Camerata") && message.contains("start a new run"),
        "{message}"
    );
    assert!(
        !message.contains("changes that were not there"),
        "{message}"
    );

    // A tree a run left behind may be of either form: a matching one is enough.
    write(&dir, "a.txt", "one\n");
    let record = saved(&dir, commit.clone(), &dirty_v1, Some(&clean_v1));
    assert_eq!(check(&record, &dir), Ok(()));
    let record = saved(&dir, commit, &dirty_v1, Some(&tree_state(&dir).digest));
    assert_eq!(check(&record, &dir), Ok(()));
}

/// A repository that is there but cannot be read is refused in plain words before any
/// comparison, never resumed as if it were clean: a garbage index and a `.git` file naming a
/// gitdir that does not exist. Before #735 a failed read hashed to the digest of a clean tree.
#[test]
#[serial_test::serial(process_env)]
fn a_repository_that_cannot_be_read_is_refused_not_resumed() {
    if skipped_without_git("a_repository_that_cannot_be_read_is_refused_not_resumed") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let (_state, _state_guard) = state_dir();
    let pin = crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default());
    type Break = (&'static str, fn(&Path));
    let breaks: [Break; 2] = [
        ("a garbage index", |d: &Path| {
            std::fs::write(d.join(".git").join("index"), b"not an index").unwrap();
        }),
        (
            "a .git file naming a gitdir that does not exist",
            |d: &Path| {
                std::fs::remove_dir_all(d.join(".git")).unwrap();
                std::fs::write(d.join(".git"), "gitdir: ../missing/.git\n").unwrap();
            },
        ),
    ];
    let mut problems = Vec::new();
    for (name, break_it) in breaks {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("acme-api");
        git_fixture(&dir);
        let store = RunStore::create(new_run(&dir)).unwrap();
        let id = store.run_id();
        drop(store);
        let sources = vec![("acme/api".to_string(), dir.clone())];

        break_it(&dir);
        let refused = open_for_resume(&id, &sources, &key(), &models(), &pin).err();
        if !matches!(&refused, Some(RunStoreError::Refused(m)) if m.contains("could not be read to check"))
        {
            problems.push(format!("{name}: the resume gave {refused:?}"));
        }
        let digest = tree_state(&dir).digest;
        if digest != "tree-v3:unread" {
            problems.push(format!("{name}: the digest is {digest}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_new_digest_names_its_version() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = tree_state(tmp.path());
    assert!(state.digest.starts_with("tree-v3:"), "{}", state.digest);
    assert!(
        state.digest_v2.starts_with("tree-v2:"),
        "{}",
        state.digest_v2
    );
    assert!(
        !state.clean,
        "a folder that is not a repository is not clean"
    );
    assert_eq!(state.commit, None);
}

pub(super) fn models() -> ModelsRecord {
    serde_json::from_value(serde_json::json!({
        "audit": "claude-a",
        "calibration": "claude-a",
        "fix": "claude-a",
        "backend": "api",
        "mode": "parallel",
        "resolved": true,
    }))
    .unwrap()
}

pub(super) fn key() -> crate::scan_cache::AiScanKey {
    crate::scan_cache::AiScanKey {
        audit_model: "claude-a".to_string(),
        prompt_schema_version: 2,
        directives_fingerprint: "fp1".to_string(),
        ..Default::default()
    }
}

/// A new run over the one repository `dir`.
pub(super) fn new_run(dir: &Path) -> NewRun<'static> {
    NewRun {
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: "proj-1".to_string(),
        repos: vec![("acme/api".to_string(), dir.to_path_buf())],
        models: models(),
        ai_scan_key: key(),
        args: serde_json::json!({"client": "x"}),
        estimate_usd: Some(10.0),
        include_alternatives: true,
        origin: RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
    }
}

#[test]
fn a_run_resumes_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "run_store::tree_state_tests::a_run_resumes_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let remote = tmp.path().join("remote.git");
    gix_remote_with_files(&remote, &[("a.txt", "one\n"), (".gitignore", "*.log\n")]);
    let url = serve_smart_http(remote, 200);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let clone = tmp.path().join("acme-api");
    rt.block_on(crate::client_source::remote::clone_full_from(
        &url, "acme/api", &clone, "",
    ))
    .unwrap();

    let before = tree_state(&clone);
    assert!(before.commit.is_some(), "the commit is read with no git");
    assert!(before.clean, "a fresh clone is clean: {:?}", before.changed);

    let pin = crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default());
    let store = RunStore::create(new_run(&clone)).unwrap();
    let id = store.run_id();
    drop(store);
    assert_eq!(read_record(&id).unwrap().repos[0].commit, before.commit);

    let sources = vec![("acme/api".to_string(), clone.clone())];
    // An ignored file is not a change.
    write(&clone, "debug.log", "noise\n");
    let (reopened, _) = open_for_resume(&id, &sources, &key(), &models(), &pin)
        .unwrap_or_else(|e| panic!("the resume was refused with no git: {e}"));
    drop(reopened);
    // An edit is.
    write(&clone, "a.txt", "two\n");
    let refused = open_for_resume(&id, &sources, &key(), &models(), &pin).err();
    assert!(
        matches!(&refused, Some(RunStoreError::Refused(m)) if m.contains("a.txt")),
        "{refused:?}"
    );
}

/// A commit must not leave a background `git gc` or maintenance process rewriting the fixture's
/// `.git` folder while a test copies it (a flaky "No such file or directory" in `copy_folder`).
#[test]
fn the_test_git_never_starts_background_work() {
    let tmp = tempfile::TempDir::new().unwrap();
    for (key, want) in [("gc.auto", "0"), ("maintenance.auto", "false")] {
        let got = system(tmp.path(), &["config", "--get", key]).unwrap_or_default();
        assert_eq!(String::from_utf8(got).unwrap().trim(), want, "{key}");
    }
}
