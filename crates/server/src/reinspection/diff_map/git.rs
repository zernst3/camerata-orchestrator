//! The one function that runs git for the diff map: [`diff_map_between`].

use std::path::Path;

use camerata_api_types::limits::Limits;

use super::{DiffMap, DiffMapError, GitTexts};

/// Arguments that make `git diff` print what [`DiffMap::from_git_text`] reads, whatever the
/// repository's own settings say: no colour, no external diff or text conversion, `a/` and `b/`
/// prefixes, names quoted with octal escapes, paths from the top of the repository, renames
/// found, a submodule shown as its one pointer line and no context fused between hunks. The rename
/// limit is pinned beside them from the Rename limit setting ([`diff_args`]).
const DIFF_ARGS: &[&str] = &[
    "-c",
    "core.quotePath=true",
    "-c",
    "diff.noprefix=false",
    "-c",
    "diff.mnemonicPrefix=false",
    "-c",
    "color.ui=never",
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--no-relative",
    "--ignore-submodules=none",
    "--submodule=short",
    "--inter-hunk-context=0",
    "-M",
];

/// What git writes when it gave up looking for renames (too many files): the diff would show a
/// moved file as removed and added, and every problem in it as fixed.
const RENAMES_SKIPPED: &str = "rename detection was skipped";

/// THE thin git caller: map the commit `from` to the commit `to` in the repository at `dir`.
/// Both must be full shas. Runs the system git four times (through [`crate::workspace::git_command`],
/// killed if the future is dropped) and hands the texts to [`DiffMap::from_git_text`].
pub async fn diff_map_between(
    dir: &Path,
    from: &str,
    to: &str,
    limits: &Limits,
) -> Result<DiffMap, DiffMapError> {
    for given in [from, to] {
        if !crate::client_source::git::is_full_sha(given) {
            return Err(DiffMapError::NotACommit {
                given: given.to_string(),
            });
        }
    }
    let patch = run_git_diff(dir, limits, &["--unified=0", from, to]).await?;
    let names = run_git_diff(dir, limits, &["--name-status", "-z", from, to]).await?;
    let counts = run_git_diff(dir, limits, &["--numstat", "-z", from, to]).await?;
    let raw = run_git_diff(dir, limits, &["--raw", "-z", "--no-abbrev", from, to]).await?;
    DiffMap::from_git_text(&GitTexts {
        patch: &patch,
        name_status: &names,
        numstat: &counts,
        raw: &raw,
    })
}

/// [`DIFF_ARGS`] with the rename limit pinned from the Rename limit setting, so the repository's
/// own `diff.renameLimit` (in its config or the user's) cannot raise or lower it.
fn diff_args(limits: &Limits) -> Vec<String> {
    let mut args = vec![
        "-c".to_string(),
        format!("diff.renameLimit={}", limits.rename_limit()),
    ];
    args.extend(DIFF_ARGS.iter().map(|a| a.to_string()));
    args
}

async fn run_git_diff(dir: &Path, limits: &Limits, args: &[&str]) -> Result<Vec<u8>, DiffMapError> {
    let mut cmd = crate::workspace::git_command(Some(dir), crate::workspace::GitEnv::Isolated);
    cmd.args(diff_args(limits))
        .args(args)
        .arg("--")
        .env_remove("GIT_DIFF_OPTS")
        .env_remove("GIT_EXTERNAL_DIFF")
        // git translates its warnings; the rename check reads the English one.
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .stdin(std::process::Stdio::null());
    let out = cmd.output().await.map_err(|e| DiffMapError::Git {
        why: if e.kind() == std::io::ErrorKind::NotFound {
            "git is not installed on this computer".to_string()
        } else {
            format!("git could not be started ({e})")
        },
    })?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let first = stderr.lines().next().unwrap_or("no reason given").trim();
        return Err(DiffMapError::Git {
            why: first.to_string(),
        });
    }
    if stderr.contains(RENAMES_SKIPPED) {
        return Err(DiffMapError::RenamesSkipped {
            limit: limits.rename_limit(),
        });
    }
    Ok(out.stdout)
}
