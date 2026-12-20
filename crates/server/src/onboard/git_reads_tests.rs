//! The inspection's own reads of a repository that is a git checkout (#587, the PO's ruling of
//! 2026-12-01): the commit stamp, the branch, the dirty flag, the tracked file list and the
//! history counts.
//!
//! Two kinds of test:
//! - with an EMPTY `PATH` (a child process, as in `client_source::remote::no_git_tests`), every
//!   read still answers, so a report never silently loses its commit stamp;
//! - beside the system git, on a fixture repository built inside the test, every read gives the
//!   answer git gives. That test needs a system git to compare against: where none is
//!   installed it says so and returns (it is never marked ignored).

use std::path::Path;
use std::process::Command;

use super::files::git_tracked_files;
use super::{capture_audited_ref, commits_touching_path, HistoryCount};
use crate::client_source::remote::no_git_tests::{
    assert_no_git_on_path, delegated_to_empty_path_child, gix_remote, serve_smart_http,
};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// The tracked paths, sorted, as one list to compare.
fn tracked(root: &Path) -> Option<Vec<String>> {
    let mut paths = git_tracked_files(root)
        .expect("the index is readable")?
        .text;
    paths.sort();
    Some(paths)
}

#[test]
fn the_inspection_reads_its_repository_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "onboard::git_reads_tests::the_inspection_reads_its_repository_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    let ids = gix_remote(&tmp.path().join("remote.git"), 4);
    let url = serve_smart_http(tmp.path().join("remote.git"), 200);
    let rt = runtime();
    let clone = tmp.path().join("acme-app");
    rt.block_on(crate::client_source::remote::clone_full_from(
        &url, "acme/app", &clone, "",
    ))
    .unwrap();

    let (stamp, problems) = rt.block_on(capture_audited_ref("acme/app", &clone));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(stamp.repo, "acme/app");
    assert_eq!(stamp.sha, Some(ids[3].to_string()), "the commit stamp");
    assert_eq!(stamp.branch.as_deref(), Some("main"));
    assert!(!stamp.dirty, "a fresh clone is clean");
    assert_eq!(
        stamp.origin_url.as_deref(),
        Some("https://github.com/acme/app.git")
    );
    assert_eq!(stamp.default_branch.as_deref(), Some("main"));

    assert_eq!(tracked(&clone), Some(vec!["a.txt".to_string()]));
    // Every one of the four commits changed `a.txt`.
    let counted = |commits| {
        Ok(Some(HistoryCount {
            commits,
            partial: false,
        }))
    };
    assert_eq!(
        rt.block_on(commits_touching_path(&clone, "a.txt")),
        counted(4)
    );
    assert_eq!(
        rt.block_on(commits_touching_path(&clone, "absent.txt")),
        counted(0)
    );

    // A file that is not committed makes the tree dirty.
    std::fs::write(clone.join("acme-notes.txt"), "not committed\n").unwrap();
    assert!(rt.block_on(capture_audited_ref("acme/app", &clone)).0.dirty);
}

/// The dependency files the scanner is given come from the index, with no git on PATH: a
/// committed lockfile under `vendor/` is in, an untracked one is out.
#[test]
fn the_dependency_files_come_from_the_index_with_no_git_on_path() {
    if delegated_to_empty_path_child(
        "onboard::git_reads_tests::the_dependency_files_come_from_the_index_with_no_git_on_path",
    ) {
        return;
    }
    assert_no_git_on_path();
    let tmp = tempfile::TempDir::new().unwrap();
    crate::client_source::remote::no_git_tests::gix_remote_with_files(
        &tmp.path().join("remote.git"),
        &[
            ("Cargo.lock", "# acme\n"),
            ("vendor/acme-lib/Cargo.lock", "# acme vendored\n"),
            ("src/main.rs", "fn main() {}\n"),
        ],
    );
    let url = serve_smart_http(tmp.path().join("remote.git"), 200);
    let rt = runtime();
    let clone = tmp.path().join("acme-app");
    rt.block_on(crate::client_source::remote::clone_full_from(
        &url, "acme/app", &clone, "",
    ))
    .unwrap();
    std::fs::create_dir_all(clone.join("vendor/acme-untracked")).unwrap();
    std::fs::write(clone.join("vendor/acme-untracked/Cargo.lock"), "# no\n").unwrap();

    let files =
        crate::scan_mirror::dependency_files(&clone, &crate::onboard::scope::RepoScope::none());
    assert_eq!(
        files.as_deref(),
        Ok(vec![
            "Cargo.lock".to_string(),
            "vendor/acme-lib/Cargo.lock".to_string()
        ]
        .as_slice())
    );
}

/// System git in `dir` with the test identity and no configuration of the machine's: stdout,
/// trimmed, when it succeeds.
fn system(dir: &Path, args: &[&str]) -> Option<String> {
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
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn run(dir: &Path, args: &[&str]) {
    assert!(system(dir, args).is_some(), "git {args:?} failed");
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// What system git says the stamp is, field by field, as the inspection used to read it.
fn git_stamp(dir: &Path) -> (Option<String>, Option<String>, bool) {
    let sha = system(dir, &["rev-parse", "HEAD"]).filter(|s| !s.is_empty());
    let branch = system(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|s| !s.is_empty());
    let dirty = system(dir, &["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    (sha, branch, dirty)
}

fn assert_stamp_matches_git(rt: &tokio::runtime::Runtime, dir: &Path, state: &str) {
    let (stamp, problems) = rt.block_on(capture_audited_ref("acme/app", dir));
    assert_eq!(problems, Vec::<String>::new(), "when {state}");
    assert_eq!(
        (stamp.sha, stamp.branch, stamp.dirty),
        git_stamp(dir),
        "the stamp differs from git's when {state}"
    );
}

#[test]
#[serial_test::serial(process_env)]
fn gitoxide_reads_the_repository_as_the_system_git_does() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED gitoxide_reads_the_repository_as_the_system_git_does: it needs a system git \
             to compare against, and none is installed"
        );
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let rt = runtime();

    // A repository with no commit yet: no stamp, as git has none.
    let unborn = tmp.path().join("acme-unborn");
    std::fs::create_dir_all(&unborn).unwrap();
    run(&unborn, &["init", "-q"]);
    assert_stamp_matches_git(&rt, &unborn, "nothing is committed yet");

    // A history with a branch merged back, a file changed on both sides, one changed only in
    // the mode, and one removed and added again.
    let dir = tmp.path().join("acme-app");
    std::fs::create_dir_all(&dir).unwrap();
    run(&dir, &["init", "-q"]);
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "config/acme.pem", "acme key 1\n");
    write(&dir, "README.md", "# acme\n");
    write(&dir, "run.sh", "echo acme\n");
    write(&dir, ".gitignore", "target/\n");
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "-m", "one"]);
    write(&dir, "config/acme.pem", "acme key 2\n");
    run(&dir, &["commit", "-q", "-am", "two"]);
    run(&dir, &["switch", "-q", "-c", "acme-feature"]);
    write(&dir, "config/acme.pem", "acme key 3\n");
    write(&dir, "docs/guide.md", "acme guide\n");
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "-m", "three"]);
    run(&dir, &["switch", "-q", "main"]);
    write(&dir, "README.md", "# acme app\n");
    run(&dir, &["commit", "-q", "-am", "four"]);
    run(
        &dir,
        &["merge", "-q", "--no-ff", "-m", "merge", "acme-feature"],
    );
    // A side branch whose change the merge drops (`-s ours`), then deleted: git's history
    // simplification does not count its commit, since it is reachable only through a merge that
    // kept main's version.
    run(&dir, &["switch", "-q", "-c", "acme-dropped"]);
    write(&dir, "README.md", "# acme dropped\n");
    run(&dir, &["commit", "-q", "-am", "dropped"]);
    run(&dir, &["switch", "-q", "main"]);
    run(
        &dir,
        &[
            "merge",
            "-q",
            "-s",
            "ours",
            "-m",
            "keep main",
            "acme-dropped",
        ],
    );
    run(&dir, &["branch", "-q", "-D", "acme-dropped"]);
    run(&dir, &["update-index", "--chmod=+x", "run.sh"]);
    run(&dir, &["commit", "-q", "-m", "five"]);
    run(&dir, &["rm", "-q", "src/main.rs"]);
    run(&dir, &["commit", "-q", "-m", "six"]);
    write(&dir, "src/main.rs", "fn main() {}\n");
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "-m", "seven"]);
    // A rename, a file under an LFS filter holding a pointer (no LFS is set up, as on a machine
    // with no git), and a name that is not UTF-8.
    run(&dir, &["mv", "docs/guide.md", "docs/handbook.md"]);
    run(&dir, &["commit", "-q", "-m", "eight"]);
    write(
        &dir,
        ".gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    );
    write(
        &dir,
        "assets/acme.bin",
        "version https://git-lfs.github.com/spec/v1\noid sha256:\
         4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n",
    );
    // Linux only: macOS (APFS) refuses a file name that is not valid UTF-8 with "Illegal byte
    // sequence", so the Mac cannot make this file at all. Every other case here still runs on
    // the Mac, and Linux CI keeps the non-UTF-8 name covered.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        std::fs::write(
            dir.join(std::ffi::OsStr::from_bytes(b"caf\xe9-acme.txt")),
            "latin-1 name\n",
        )
        .unwrap();
    }
    run(&dir, &["add", "-A"]);
    run(&dir, &["commit", "-q", "-m", "nine"]);
    run(
        &dir,
        &[
            "remote",
            "add",
            "origin",
            "https://x-access-token:acme-token@github.com/acme/app.git",
        ],
    );
    run(&dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    run(
        &dir,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    run(&dir, &["tag", "-a", "-m", "acme release", "v1", "HEAD~2"]);

    // The stamp, in every state the dirty flag can take.
    assert_stamp_matches_git(&rt, &dir, "the tree is clean");
    let (stamp, problems) = rt.block_on(capture_audited_ref("acme/app", &dir));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        stamp.origin_url,
        system(&dir, &["config", "--get", "remote.origin.url"])
            .map(|url| crate::workspace::scrub_remote_url(&url))
    );
    assert_eq!(
        stamp.default_branch,
        system(
            &dir,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]
        )
        .and_then(|s| s.strip_prefix("origin/").map(str::to_string))
    );
    assert!(!stamp.origin_url.unwrap().contains("acme-token"));
    // Touched, not changed: a newer modification time and the same content.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
    std::fs::File::options()
        .write(true)
        .open(dir.join("README.md"))
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_stamp_matches_git(&rt, &dir, "a file is touched but not changed");
    write(&dir, "target/acme.o", "ignored\n");
    assert_stamp_matches_git(&rt, &dir, "only an ignored file is new");
    write(&dir, "notes.txt", "untracked\n");
    assert_stamp_matches_git(&rt, &dir, "an untracked file is there");
    std::fs::remove_file(dir.join("notes.txt")).unwrap();
    write(&dir, "README.md", "# acme edited\n");
    assert_stamp_matches_git(&rt, &dir, "a tracked file is changed");
    run(&dir, &["add", "README.md"]);
    assert_stamp_matches_git(&rt, &dir, "a change is staged");
    run(&dir, &["reset", "-q", "--hard"]);
    run(&dir, &["switch", "-q", "--detach", "HEAD~1"]);
    assert_stamp_matches_git(&rt, &dir, "HEAD is detached");
    run(&dir, &["switch", "-q", "main"]);

    // The tracked file list, from the root and from a folder inside the repository, names that
    // are not UTF-8 included (on Linux, where the fixture can make one).
    assert_tracked_matches_git(&dir);
    assert_tracked_matches_git(&dir.join("config"));
    assert_eq!(tracked(&unborn), Some(Vec::new()));

    // The history counts, path by path.
    for path in [
        "config/acme.pem",
        "README.md",
        "src/main.rs",
        "run.sh",
        "docs/guide.md",
        "docs/handbook.md",
        "assets/acme.bin",
        ".gitignore",
        "absent.txt",
    ] {
        let expected: usize = system(&dir, &["rev-list", "--all", "--count", "--", path])
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            rt.block_on(commits_touching_path(&dir, path)),
            Ok(Some(HistoryCount {
                commits: expected,
                partial: false
            })),
            "commits touching {path}"
        );
    }
    // A count asked from a folder inside the repository: the path is relative to that folder.
    let expected: usize = system(
        &dir.join("src"),
        &["rev-list", "--all", "--count", "--", "main.rs"],
    )
    .unwrap()
    .parse()
    .unwrap();
    assert_eq!(
        rt.block_on(commits_touching_path(&dir.join("src"), "main.rs")),
        Ok(Some(HistoryCount {
            commits: expected,
            partial: false
        })),
        "commits touching main.rs, asked from src/"
    );
}

/// The system git's raw `ls-files -z`, split into the names that are UTF-8 and the displayed
/// form of those that are not, both sorted.
fn git_listed(root: &Path) -> (Vec<String>, Vec<String>) {
    let out = Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["ls-files", "-z"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let (mut text, mut not_utf8) = (Vec::new(), Vec::new());
    for raw in out.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        match std::str::from_utf8(raw) {
            Ok(name) => text.push(name.to_string()),
            Err(_) => not_utf8.push(super::files::display_non_utf8_path(raw)),
        }
    }
    text.sort();
    not_utf8.sort();
    (text, not_utf8)
}

fn assert_tracked_matches_git(root: &Path) {
    let ours = git_tracked_files(root)
        .expect("the index is readable")
        .expect("a repository");
    let (mut text, mut not_utf8) = (ours.text, ours.not_utf8);
    text.sort();
    not_utf8.sort();
    assert_eq!(
        (text, not_utf8),
        git_listed(root),
        "the tracked files of {}",
        root.display()
    );
}

/// Every inspection read of `dir` beside the system git's: the stamp, the tracked list and the
/// history count of each of `paths`, which must say partial exactly when `partial`.
fn assert_all_reads_agree(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    state: &str,
    paths: &[&str],
    partial: bool,
) {
    assert_stamp_matches_git(rt, dir, state);
    assert_tracked_matches_git(dir);
    for path in paths {
        let expected: usize = system(dir, &["rev-list", "--all", "--count", "--", path])
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            rt.block_on(commits_touching_path(dir, path)),
            Ok(Some(HistoryCount {
                commits: expected,
                partial
            })),
            "commits touching {path} when {state}"
        );
    }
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

/// A history of three commits each touching `.env` and `README.md`, made with the system git.
fn three_commits(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    run(dir, &["init", "-q"]);
    for i in 1..=3 {
        write(dir, ".env", &format!("ACME_TOKEN=acme{i}\n"));
        write(dir, "README.md", &format!("# acme {i}\n"));
        write(dir, &format!("src/step{i}.rs"), "fn acme() {}\n");
        run(dir, &["add", "-A"]);
        run(dir, &["commit", "-q", "-m", &format!("acme {i}")]);
    }
}

#[test]
#[serial_test::serial(process_env)]
fn a_shallow_copy_is_read_as_the_system_git_reads_it() {
    if skipped_without_git("a_shallow_copy_is_read_as_the_system_git_reads_it") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let rt = runtime();
    let full = tmp.path().join("acme-full");
    three_commits(&full);
    let shallow = tmp.path().join("acme-shallow");
    let url = format!("file://{}", full.display());
    run(
        tmp.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "2",
            &url,
            &shallow.to_string_lossy(),
        ],
    );
    assert_all_reads_agree(
        &rt,
        &shallow,
        "the copy is shallow",
        &[".env", "README.md", "src/step3.rs"],
        true,
    );
    // The full history is not partial.
    assert_all_reads_agree(&rt, &full, "the history is whole", &[".env"], false);
}

#[test]
#[serial_test::serial(process_env)]
fn submodules_are_read_as_the_system_git_reads_them() {
    if skipped_without_git("submodules_are_read_as_the_system_git_reads_them") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let rt = runtime();
    let lib = tmp.path().join("acme-lib");
    three_commits(&lib);
    let app = tmp.path().join("acme-app");
    std::fs::create_dir_all(&app).unwrap();
    run(&app, &["init", "-q"]);
    write(&app, "src/main.rs", "fn main() {}\n");
    run(
        &app,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            &lib.to_string_lossy(),
            "libs/acme-lib",
        ],
    );
    run(&app, &["add", "-A"]);
    run(&app, &["commit", "-q", "-m", "with a submodule"]);
    assert_all_reads_agree(
        &rt,
        &app,
        "the submodule is initialised and clean",
        &["libs/acme-lib", ".gitmodules", "src/main.rs"],
        false,
    );
    write(&app, "libs/acme-lib/README.md", "# changed inside\n");
    assert_stamp_matches_git(&rt, &app, "a file inside the submodule is changed");
    run(
        &app.join("libs/acme-lib"),
        &["checkout", "-q", "--", "README.md"],
    );

    // A copy whose submodule was never initialised: an empty folder where it goes.
    let bare = tmp.path().join("acme-app-copy");
    let url = format!("file://{}", app.display());
    run(tmp.path(), &["clone", "-q", &url, &bare.to_string_lossy()]);
    assert_all_reads_agree(
        &rt,
        &bare,
        "the submodule is not initialised",
        &["libs/acme-lib", "src/main.rs"],
        false,
    );
}

#[test]
#[serial_test::serial(process_env)]
fn a_linked_worktree_is_read_as_the_system_git_reads_it() {
    if skipped_without_git("a_linked_worktree_is_read_as_the_system_git_reads_it") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let rt = runtime();
    let main = tmp.path().join("acme-main");
    three_commits(&main);
    let linked = tmp.path().join("acme-linked");
    run(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "acme-feature",
            &linked.to_string_lossy(),
            "HEAD~1",
        ],
    );
    write(&linked, "src/feature.rs", "fn feature() {}\n");
    run(&linked, &["add", "-A"]);
    run(&linked, &["commit", "-q", "-m", "on the linked worktree"]);
    assert_all_reads_agree(
        &rt,
        &linked,
        "the folder is a linked worktree",
        &[".env", "src/feature.rs", "src/step3.rs"],
        false,
    );
    write(&linked, "notes.txt", "untracked\n");
    assert_stamp_matches_git(&rt, &linked, "the linked worktree has an untracked file");
}

/// A copy cloned with a depth limit holds only part of its history. The history count stops at
/// the boundary as git's does, and the finding says the history it counted is partial, never
/// that the secret was committed once.
#[tokio::test]
async fn a_shallow_copy_counts_to_its_boundary_and_says_the_history_is_partial() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED a_shallow_copy_counts_to_its_boundary_and_says_the_history_is_partial: it \
             needs a system git to make a shallow clone, and none is installed"
        );
        return;
    }
    let tmp = tempfile::TempDir::new().unwrap();
    let full = tmp.path().join("acme-full");
    std::fs::create_dir_all(&full).unwrap();
    run(&full, &["init", "-q"]);
    for i in 1..=3 {
        write(&full, ".env", &format!("ACME_TOKEN=acme{i}\n"));
        write(&full, "README.md", &format!("# acme {i}\n"));
        run(&full, &["add", "-A"]);
        run(&full, &["commit", "-q", "-m", &format!("acme {i}")]);
    }
    let shallow = tmp.path().join("acme-shallow");
    let url = format!("file://{}", full.display());
    run(
        tmp.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "2",
            &url,
            &shallow.to_string_lossy(),
        ],
    );
    let mut findings = vec![crate::onboard::Finding {
        repo: "acme/app".to_string(),
        path: ".env".to_string(),
        rule_id: "SEC-NO-SECRET-FILE-1".to_string(),
        ..crate::onboard::Finding::default()
    }];
    let _ = crate::onboard::attach_secret_history_capture(&mut findings, &shallow).await;
    let status = findings[0]
        .captures
        .get("history-status")
        .cloned()
        .unwrap_or_default();
    assert!(
        status.contains("1 earlier commit") && status.contains("shallow"),
        "the count stops at the boundary and says the history is partial: {status:?}"
    );
    assert!(!status.contains('\u{2014}'), "no em dash: {status}");
}

/// On demand only (it needs a large repository on disk): how long the inspection's history count
/// and stamp take beside the system git's. Run with `CAMERATA_PERF_REPO=<folder>` and
/// `CAMERATA_PERF_PATHS=<path>,<path>` and `--ignored --nocapture`.
#[test]
#[ignore = "perf harness: needs a large repository named by CAMERATA_PERF_REPO"]
fn perf_history_and_stamp_beside_the_system_git() {
    let repo = std::path::PathBuf::from(std::env::var("CAMERATA_PERF_REPO").unwrap());
    let paths: Vec<String> = std::env::var("CAMERATA_PERF_PATHS")
        .unwrap()
        .split(',')
        .map(str::to_string)
        .collect();
    let rt = runtime();
    let started = std::time::Instant::now();
    let ours = rt
        .block_on(super::commits_touching_paths(&repo, paths.clone()))
        .unwrap()
        .unwrap();
    let ours_time = started.elapsed();
    let started = std::time::Instant::now();
    for path in &paths {
        let git: usize = system(&repo, &["rev-list", "--all", "--count", "--", path])
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(ours[path].commits, git, "{path}");
    }
    let git_time = started.elapsed();
    let started = std::time::Instant::now();
    let (stamp, problems) = rt.block_on(capture_audited_ref("acme/perf", &repo));
    let stamp_time = started.elapsed();
    let started = std::time::Instant::now();
    let (_, _, dirty) = git_stamp(&repo);
    let git_stamp_time = started.elapsed();
    assert_eq!(stamp.dirty, dirty);
    assert!(problems.is_empty(), "{problems:?}");
    eprintln!(
        "PERF {} paths: gitoxide history {ours_time:?} (one walk), system git {git_time:?} (one \
         rev-list per path); stamp with dirty flag {stamp_time:?}, system git {git_stamp_time:?}",
        paths.len()
    );
}

/// A repository whose index is damaged is never read as an empty or walked answer: the tracked
/// list and the dependency files are errors, the stamp names its failure and marks the tree as
/// having changes. Made with gitoxide alone.
#[test]
fn a_damaged_index_is_an_error_never_an_empty_answer() {
    let tmp = tempfile::TempDir::new().unwrap();
    crate::client_source::remote::no_git_tests::gix_remote_with_files(
        &tmp.path().join("remote.git"),
        &[
            ("Cargo.lock", "# acme\n"),
            ("vendor/acme-lib/Cargo.lock", "# acme vendored\n"),
        ],
    );
    let url = serve_smart_http(tmp.path().join("remote.git"), 200);
    let rt = runtime();
    let clone = tmp.path().join("acme-app");
    rt.block_on(crate::client_source::remote::clone_full_from(
        &url, "acme/app", &clone, "",
    ))
    .unwrap();
    std::fs::write(clone.join(".git").join("index"), b"DIRC acme damaged").unwrap();

    assert!(git_tracked_files(&clone).is_err());
    let files =
        crate::scan_mirror::dependency_files(&clone, &crate::onboard::scope::RepoScope::none());
    assert!(
        files
            .as_ref()
            .is_err_and(|why| why.contains("list of committed files could not be read")),
        "{files:?}"
    );
    let (stamp, problems) = rt.block_on(capture_audited_ref("acme/app", &clone));
    assert!(stamp.dirty, "unknown is never clean");
    assert!(
        problems
            .iter()
            .any(|p| p.contains("uncommitted changes could not be read")),
        "{problems:?}"
    );
}

/// Every way the dirty flag can come out: no change is clean, a change is dirty, and a status that
/// fails to start or fails on its first change is dirty with its reason, never clean.
#[test]
fn an_unreadable_dirty_flag_is_never_clean() {
    use super::dirty_from_first_change as dirty;
    let mut problems = Vec::new();
    assert!(!dirty(Ok(None), &mut problems));
    assert!(dirty(Ok(Some(Ok(()))), &mut problems));
    assert!(problems.is_empty());
    assert!(dirty(
        Ok(Some(Err("acme entry".to_string()))),
        &mut problems
    ));
    assert!(dirty(Err("acme start".to_string()), &mut problems));
    assert_eq!(problems.len(), 2);
    assert!(problems[0].contains("acme entry") && problems[1].contains("acme start"));
}
