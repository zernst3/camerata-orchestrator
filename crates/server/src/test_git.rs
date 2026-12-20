//! Real-git fixtures shared by the unit tests and the integration tests of this crate.
//!
//! Source deletion, re-fetch, the delta rescan and the finding-context reader all drive the
//! system `git`, and their tests need real repositories: a working clone, a bare "remote" it
//! pushes to (reached by a `file://` URL, so nothing touches the network), commits, branches,
//! dirty trees. This module is the ONE place those are built.
//!
//! It is compiled into the library (hidden from the docs) rather than `#[cfg(test)]`, because
//! integration tests under `tests/` link the library built WITHOUT `cfg(test)`. Nothing in the
//! product calls it. Every helper takes a directory the CALLER owns (a `TempDir`); none of them
//! ever writes outside it, and none reads or changes the user's git configuration (commits are
//! made with explicit `-c user.*` identity, so a machine with no global identity works).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The `-c` settings every git call of a test fixture starts with (#1208). A commit may start an
/// auto `gc` or a maintenance run that detaches and outlives the call, and a file manager or
/// `fsmonitor` daemon may watch the folder: any of them can make or remove files under `.git`
/// while a test copies or reads the folder. With these settings git does its work inside the call
/// and nothing is left running when it returns. Pass them before the git subcommand.
pub const DETERMINISTIC_GIT: [&str; 12] = [
    "-c",
    "gc.auto=0",
    "-c",
    "gc.autoDetach=false",
    "-c",
    "maintenance.auto=false",
    "-c",
    "maintenance.autoDetach=false",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.untrackedCache=false",
];

/// Run `git <args>` in `dir`, panicking with git's stderr when it fails. Returns trimmed stdout.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(DETERMINISTIC_GIT)
        .args([
            "-c",
            "user.name=Camerata Test",
            "-c",
            "user.email=test@camerata.local",
        ])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git is installed");
    assert!(
        out.status.success(),
        "git {args:?} failed in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Write `contents` to `dir/rel`, creating parent directories.
pub fn write_file(dir: &Path, rel: &str, contents: &str) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent dir");
    }
    std::fs::write(path, contents).expect("write fixture file");
}

/// Stage everything and commit it; returns the new commit's full sha.
pub fn commit_all(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// `git init` on branch `main` in `dir` (created if missing) with one commit containing
/// `files` (`(relative path, contents)`). Returns the commit sha. No remote.
pub fn init_repo(dir: &Path, files: &[(&str, &str)]) -> String {
    std::fs::create_dir_all(dir).expect("create repo dir");
    git(dir, &["init", "-q", "-b", "main"]);
    for (rel, contents) in files {
        write_file(dir, rel, contents);
    }
    commit_all(dir, "initial")
}

/// Like [`init_repo`] but with `origin` pointing at `origin_url` (never contacted).
pub fn init_repo_with_origin(dir: &Path, origin_url: &str, files: &[(&str, &str)]) -> String {
    let sha = init_repo(dir, files);
    git(dir, &["remote", "add", "origin", origin_url]);
    sha
}

/// A bare repository at `base/remote.git` seeded with `files` on `main` (through a throwaway
/// working clone at `base/seed`). Returns `(bare_path, file_url, head_sha)`. The returned
/// `file://` URL is what a clone/fetch under test is pointed at.
pub fn bare_remote(base: &Path, files: &[(&str, &str)]) -> (PathBuf, String, String) {
    let bare = base.join("remote.git");
    std::fs::create_dir_all(&bare).expect("create bare dir");
    git(&bare, &["init", "-q", "--bare", "-b", "main"]);
    let seed = base.join("seed");
    let sha = init_repo(&seed, files);
    git(&seed, &["remote", "add", "origin", &bare.to_string_lossy()]);
    git(&seed, &["push", "-q", "origin", "main"]);
    let url = format!("file://{}", bare.display());
    (bare, url, sha)
}

/// Push another commit to the bare remote created by [`bare_remote`] (through `base/seed`).
/// Returns the new head sha.
pub fn push_commit(base: &Path, rel: &str, contents: &str, message: &str) -> String {
    let seed = base.join("seed");
    write_file(&seed, rel, contents);
    let sha = commit_all(&seed, message);
    git(&seed, &["push", "-q", "origin", "main"]);
    sha
}

/// Clone `url` into `dest` and rewrite `origin` to `origin_url` afterwards, so the working
/// copy LOOKS like a clone of a GitHub repository (`https://github.com/acme/app.git`) while its
/// objects came from the local bare remote. Returns the checked-out head sha.
pub fn clone_as(url: &str, dest: &Path, origin_url: &str) -> String {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).expect("create clone parent");
    }
    let parent = dest.parent().expect("dest has a parent");
    git(parent, &["clone", "-q", url, &dest.to_string_lossy()]);
    git(dest, &["remote", "set-url", "origin", origin_url]);
    git(dest, &["rev-parse", "HEAD"])
}

/// The control step of an fsmonitor security test (#1208 round 4): after the plain `git status`
/// the test ran in a repository whose `core.fsmonitor` is a command that creates `marker`, the
/// marker MUST be there. Without it the test's own assertion (the product never ran the command)
/// would hold for any git that never runs one, and could not fail.
///
/// The only skip: a git binary that does not run `core.fsmonitor` commands at all (found by
/// [`git_runs_fsmonitor_commands`]), never under CI (the `CI` variable is set), where it panics.
#[cfg(test)]
pub fn assert_fsmonitor_control_ran(marker: &Path, test: &str) {
    if marker.exists() {
        return;
    }
    assert!(
        std::env::var_os("CI").is_none() && !git_runs_fsmonitor_commands(),
        "{test}: a plain `git status` in the repository did not run its core.fsmonitor command \
         (no {}), so the assertion before it proves nothing",
        marker.display()
    );
    eprintln!(
        "\n*** SKIPPED the control of {test}: this git binary does not run core.fsmonitor commands ***\n"
    );
}

/// Whether the git on this machine runs a repository's `core.fsmonitor` command on a plain
/// `git status`, found on a repository of its own.
#[cfg(test)]
pub fn git_runs_fsmonitor_commands() -> bool {
    #[cfg(not(unix))]
    {
        false
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::TempDir::new().expect("a probe folder");
        git(dir.path(), &["init", "-q"]);
        let marker = dir.path().join("ran");
        let hook = dir.path().join("hook.sh");
        std::fs::write(
            &hook,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .expect("write the probe command");
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        git(
            dir.path(),
            &["config", "core.fsmonitor", &hook.display().to_string()],
        );
        // quiet-git-exempt(fsmonitor-control): plain git ON PURPOSE, as in the tests this probe
        // serves: `-c core.fsmonitor=false` would switch off the very thing it looks for.
        let _ = Command::new("git")
            .current_dir(dir.path())
            .args(["status", "--porcelain"])
            .output();
        marker.exists()
    }
}

/// Git configuration isolated for an agreement test (#587): gitoxide in this process and every
/// system git the test starts read no system or global configuration (no identity, no global
/// excludes file, no filter the machine set up), so the comparison gives the same answer on
/// every machine. Hold the returned guards for the test's length; the test must be
/// `#[serial_test::serial(process_env)]`.
///
/// Its global configuration holds one setting: `maintenance.auto = false`. Git 2.47 and later
/// start automatic maintenance in the background after a commit, and that process takes and drops
/// a lock file under `.git/objects` after the commit has returned. With it off, a fixture
/// repository is settled once the git command that made it returns.
#[cfg(test)]
pub fn isolated_git_config() -> (tempfile::TempDir, Vec<camerata_test_env::EnvGuard>) {
    use camerata_test_env::EnvGuard;
    let home = tempfile::TempDir::new().expect("an empty home");
    std::fs::write(
        home.path().join(".gitconfig"),
        "[maintenance]\n\tauto = false\n",
    )
    .expect("write the isolated global configuration");
    let mut guards = vec![
        EnvGuard::set("HOME", home.path()),
        EnvGuard::set("XDG_CONFIG_HOME", home.path().join(".config")),
        EnvGuard::set("GIT_CONFIG_NOSYSTEM", "1"),
        EnvGuard::set("GIT_CONFIG_GLOBAL", home.path().join(".gitconfig")),
    ];
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy().into_owned();
        if key.starts_with("GIT_CONFIG_COUNT")
            || key.starts_with("GIT_CONFIG_KEY_")
            || key.starts_with("GIT_CONFIG_VALUE_")
            || key.starts_with("GIT_AUTHOR_")
            || key.starts_with("GIT_COMMITTER_")
        {
            guards.push(EnvGuard::remove(&key));
        }
    }
    (home, guards)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// The probe behind the fsmonitor controls must not rot into an always-skip: on CI (the `CI`
    /// variable is set) the git of the runner does run a repository's `core.fsmonitor` command.
    #[test]
    #[serial_test::serial(process_env)]
    fn on_ci_the_probe_finds_a_git_that_runs_fsmonitor_commands() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        assert!(
            git_runs_fsmonitor_commands(),
            "the git on this CI runner did not run a repository's core.fsmonitor command, so the \
             three fsmonitor controls would all skip"
        );
    }

    #[test]
    fn fixtures_build_a_remote_a_clone_and_a_newer_commit() {
        let tmp = TempDir::new().unwrap();
        let (_bare, url, first) = bare_remote(tmp.path(), &[("a.txt", "one\n")]);
        let clone = tmp.path().join("clone");
        let head = clone_as(&url, &clone, "https://github.com/acme/app.git");
        assert_eq!(head, first);
        assert_eq!(
            git(&clone, &["config", "--get", "remote.origin.url"]),
            "https://github.com/acme/app.git"
        );
        let second = push_commit(tmp.path(), "b.txt", "two\n", "second");
        assert_ne!(first, second);
    }

    /// Git 2.47 and later start `git maintenance run --auto` in the background after a commit. It
    /// takes and drops a lock file under `.git/objects` while the test goes on, so a test that
    /// copies a fresh fixture repository could list that file and then not find it (seen in CI
    /// with git 2.56: `run_store::tree_moves_tests::a_repository_link_moved_to_another_folder_is_refused`).
    /// The isolated configuration turns automatic maintenance off, so nothing changes a fixture
    /// after the git command that made it returns.
    #[test]
    #[serial_test::serial(process_env)]
    fn the_isolated_configuration_turns_background_maintenance_off() {
        let (_home, _guards) = isolated_git_config();
        let tmp = TempDir::new().unwrap();
        let out = std::process::Command::new("git")
            .current_dir(tmp.path())
            .args(DETERMINISTIC_GIT)
            // `--global` reads only the isolated global file: the `-c maintenance.auto=false`
            // of DETERMINISTIC_GIT would otherwise answer "false" whatever the file says.
            .args(["config", "--global", "--get", "maintenance.auto"])
            .output()
            .expect("git runs");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "false",
            "automatic maintenance is off under the isolated configuration"
        );
    }
}
