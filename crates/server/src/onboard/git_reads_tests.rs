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
fn gitoxide_reads_the_repository_as_the_system_git_does() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!(
            "SKIPPED gitoxide_reads_the_repository_as_the_system_git_does: it needs a system git \
             to compare against, and none is installed"
        );
        return;
    }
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

    // The tracked file list, from the root and from a folder inside the repository.
    let listed = |root: &Path| {
        let out = Command::new("git")
            .current_dir(root)
            .args(["ls-files", "-z"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let mut paths: Vec<String> = out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8(p.to_vec()).unwrap())
            .collect();
        paths.sort();
        paths
    };
    assert_eq!(tracked(&dir), Some(listed(&dir)));
    assert_eq!(
        tracked(&dir.join("config")),
        Some(listed(&dir.join("config")))
    );
    assert_eq!(tracked(&unborn), Some(Vec::new()));

    // The history counts, path by path.
    for path in [
        "config/acme.pem",
        "README.md",
        "src/main.rs",
        "run.sh",
        "docs/guide.md",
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
