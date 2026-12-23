//! Each app folder becomes a git repository of its own, which is what `camerata inspect` reads:
//! it refuses a folder inside another repository. The pair of #1663 is two repositories this
//! way, and a key, which sits beside the apps and never in one, is never copied.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camerata_process_tree::TreeCommand;
use camerata_server::workspace::{git_command, GitEnv};

use super::ProofError;

/// The one author and time of every commit, so two builds of the same files hold the same commit.
const AUTHOR: [(&str, &str); 6] = [
    ("GIT_AUTHOR_NAME", "Acme Developer"),
    ("GIT_AUTHOR_EMAIL", "dev@acme.example"),
    ("GIT_AUTHOR_DATE", "2026-01-05T09:00:00+00:00"),
    ("GIT_COMMITTER_NAME", "Acme Developer"),
    ("GIT_COMMITTER_EMAIL", "dev@acme.example"),
    ("GIT_COMMITTER_DATE", "2026-01-05T09:00:00+00:00"),
];

/// Settings that keep a build the same on every machine and leave nothing running after it: no
/// signing the operator's setup asks for, no line ending rewrite, no background upkeep.
const SETTINGS: [&str; 10] = [
    "-c",
    "commit.gpgsign=false",
    "-c",
    "core.autocrlf=false",
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
    "-c",
    "core.hooksPath=/dev/null",
];

fn fail(app: &str, problem: impl ToString) -> ProofError {
    ProofError::Build {
        app: app.to_string(),
        problem: problem.to_string(),
    }
}

/// Copy the files of `from` into `to`, folders included. A link is refused: an app is plain files.
fn copy_tree(app: &str, from: &Path, to: &Path) -> Result<(), ProofError> {
    std::fs::create_dir_all(to).map_err(|e| fail(app, e))?;
    let mut entries: Vec<_> = std::fs::read_dir(from)
        .map_err(|e| fail(app, e))?
        .collect::<Result<_, _>>()
        .map_err(|e| fail(app, e))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let kind = entry.file_type().map_err(|e| fail(app, e))?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            return Err(fail(app, format!("{} is a link", entry.path().display())));
        } else if kind.is_dir() {
            copy_tree(app, &entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).map_err(|e| fail(app, e))?;
        }
    }
    Ok(())
}

async fn git(app: &str, dir: &Path, args: &[&str]) -> Result<(), ProofError> {
    let out = git_command(Some(dir), GitEnv::Isolated)
        .args(SETTINGS)
        .args(args)
        .envs(AUTHOR)
        .output_tree()
        .await
        .map_err(|e| fail(app, format!("git {}: {e}", args[0])))?;
    if !out.status.success() {
        return Err(fail(
            app,
            format!(
                "git {} failed: {}",
                args[0],
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(())
}

/// Copy every app under `apps` into `into/<app>` and commit it there with a fixed author and
/// time, so two builds hold the same commits. Returns each app's name and folder, in name order.
/// Refuses an `into` that already holds a folder of the same name, before it writes anything.
pub async fn build_apps(apps: &Path, into: &Path) -> Result<Vec<(String, PathBuf)>, ProofError> {
    let source = apps.display().to_string();
    let mut names: Vec<String> = std::fs::read_dir(apps)
        .map_err(|e| fail(&source, e))?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(fail(&source, "holds no app folder"));
    }
    if let Some(taken) = names.iter().find(|n| into.join(n).exists()) {
        return Err(fail(
            taken,
            format!("{} is already there", into.join(taken).display()),
        ));
    }
    let mut built = Vec::new();
    for name in names {
        let target = into.join(&name);
        copy_tree(&name, &apps.join(&name), &target)?;
        git(
            &name,
            &target,
            &["init", "--quiet", "--initial-branch=main"],
        )
        .await?;
        git(&name, &target, &["add", "--all"]).await?;
        git(
            &name,
            &target,
            &["commit", "--quiet", "--message", "First version"],
        )
        .await?;
        built.push((name, target));
    }
    Ok(built)
}

/// The commit each app under `apps` builds to (the build is fixed, so a run that read the app as
/// this checkout has it read this commit), from a build in a new folder that is then removed.
pub async fn built_commits(apps: &Path) -> Result<BTreeMap<String, String>, ProofError> {
    let into = Scratch::new().map_err(|e| fail(&apps.display().to_string(), e))?;
    let mut commits = BTreeMap::new();
    for (name, folder) in build_apps(apps, &into.0).await? {
        let out = git_command(Some(&folder), GitEnv::Isolated)
            .args(SETTINGS)
            .args(["rev-parse", "HEAD"])
            .output_tree()
            .await
            .map_err(|e| fail(&name, format!("git rev-parse: {e}")))?;
        if !out.status.success() {
            return Err(fail(&name, "git rev-parse failed"));
        }
        let commit = String::from_utf8_lossy(&out.stdout).trim().to_string();
        commits.insert(name, commit);
    }
    Ok(commits)
}

/// A new folder under the system's temporary folder, removed when it is dropped, on every path.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        Self::named("camerata-arch-proof")
    }

    /// The same with another first word in the folder's name.
    pub(crate) fn named(first: &str) -> std::io::Result<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let dir = std::env::temp_dir().join(format!("{first}-{}-{nanos}", std::process::id()));
        // create_dir, not create_dir_all: a folder already there is refused, never reused.
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
