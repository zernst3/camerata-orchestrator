//! The copy of the worktree a container runs on.
//!
//! The container never mounts the worktree itself: a client's install or test step could write
//! anywhere it is given, and the worktree is what the run commits. It gets a copy in a temporary
//! folder that is removed when the copy is dropped.
//!
//! What stays out: version control data and what the host built or installed
//! ([`SKIPPED_DIRS`]): the container installs and builds for itself, and host-built packages
//! (native modules, virtual environments) are for the wrong machine. Files that are secret by
//! convention stay out as well ([`exclusion_rule`]): the install step has network, and a client's
//! install script could send them out. The rule is the product owner's (#671, rounds 2 and 3):
//! the `.env` family, key and certificate files, private SSH keys, `.git-credentials` (always),
//! `.netrc` and `.pypirc`; the package registry configs (`.npmrc`, `.yarnrc.yml`); and any file
//! with "secret" or "credentials" in its name UNLESS it has a known source code extension
//! ([`SOURCE_EXTENSIONS`], one list for both words, with no shell or script-runner extension on
//! it): `config/secrets.yml`, `secrets.tfvars`, a bare `secrets`, `credentials.json`,
//! `credentials.sh` and `secrets.sh` stay out, while `src/secrets_manager.rs`, `credentials.rs`
//! and `credentials.spec.ts` are copied (leaving them out would break the build or skip the test
//! without a word). A name with a dotted `secret` or `secrets` part stays out whatever the
//! extension (`prod.secret.exs`, `config.secrets.js`; #909), a dotted `credentials` part is a
//! credentials file whatever the extension (`aws.credentials.js`), and a name the rules cannot
//! settle stays out as unsure: a dotted part that merely holds one of the words
//! (`prod.secret_key.exs`), or a first part that is exactly one of the words followed by a middle
//! part that is not a code role (`secrets.prod.js`; `secrets.service.ts` and `secrets.spec.ts`
//! are copied). The rule
//! leaves out what it does not know: a name with one of those words and an extension nobody
//! listed is out, and the run record shows it. A job can opt any file it names back in ([`CopyOptions::opt_in`]), for a fixture that
//! really needs it; the record lists every opt-in. Every file left out is named, with the rule that
//! matched ([`WorktreeCopy::left_out`]), so it never happens silently.
//!
//! Links are copied as links and never followed. A link that points outside the worktree (to a
//! key in the home folder, say) would otherwise copy that file into the container. Inside the
//! container a link resolves against the container's own filesystem, so it reaches nothing on
//! the host. Other special files (sockets, pipes) are left out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The file the copy carries so the container can tell it is looking at the copy and not at an
/// empty folder an engine mounted in its place (see [`super::command::shell_script`]).
pub const COPY_MARKER: &str = ".camerata-copy-check";

/// Folders never copied, at any depth: version control data, and what the host built or
/// installed. A FILE with one of these names is copied.
pub const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".venv",
    "__pycache__",
    ".camerata-shared-target",
    ".camerata-worktrees",
];

/// Why a file was left out of the copy. Every file left out is named in the run record with the
/// rule that matched ([`LeftOutFile`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExclusionRule {
    /// `.env` or `.env.*`.
    EnvFile,
    /// A key or certificate file (`.pem`, `.key`, `.p12`, `.pfx`).
    KeyOrCertificate,
    /// A private SSH key (`id_rsa`, `id_ed25519`).
    SshKey,
    /// A credentials file: `.git-credentials` always, any name with "credentials" in it and no
    /// known source code extension (`credentials`, `credentials.json`, `credentials.sh`), and any
    /// name with a dotted part that is exactly `credentials`, whatever the extension
    /// (`aws.credentials.js`; EM ruling on PR 928).
    CredentialsFile,
    /// A login file for a package host (`.netrc`, `.pypirc`).
    PackageLogin,
    /// A file with "secret" in its name and no known source code extension (`config/secrets.yml`,
    /// `secrets.tfvars`, `secrets`, `secrets.sh`).
    SecretNamedFile,
    /// A package registry config (`.npmrc`, `.yarnrc.yml`), which often holds a registry token.
    RegistryConfig,
    /// A name that is not valid text cannot be checked against the rules above.
    NameNotText,
    /// A name with a dotted part (see [`dotted_parts`]) that is exactly `secret` or `secrets`,
    /// whatever the extension (`prod.secret.exs`, `config.secrets.js`; #909). Kept apart from
    /// [`ExclusionRule::SecretNamedFile`] so the run record never says such a file has no source
    /// code extension when it has one.
    DottedSecretPart,
    /// A name the rules cannot tell from source code, so it stays out and the run record says the
    /// rule was unsure (#909, fail closed): a dotted part that holds "secret" or "credentials"
    /// without being exactly one of the words (`prod.secret_key.exs`, `aws.credentials_v2.js`),
    /// or a first part that is exactly `secret`, `secrets` or `credentials` followed by a middle
    /// part that is not a code role (`secrets.prod.js`, `secret.local.exs`; see
    /// [`CODE_ROLE_PARTS`]).
    UnsureSecretName,
}

impl ExclusionRule {
    /// The rule as the run record names it.
    pub fn describe(self) -> &'static str {
        match self {
            ExclusionRule::EnvFile => "an .env file",
            ExclusionRule::KeyOrCertificate => "a key or certificate file",
            ExclusionRule::SshKey => "a private SSH key",
            ExclusionRule::CredentialsFile => "a credentials file",
            ExclusionRule::PackageLogin => "a package host login file",
            ExclusionRule::SecretNamedFile => {
                "a file with \"secret\" in its name and no source code extension"
            }
            ExclusionRule::RegistryConfig => {
                "a package registry config (.npmrc or .yarnrc.yml), which often holds a token"
            }
            ExclusionRule::NameNotText => "a name that is not valid text and cannot be checked",
            ExclusionRule::DottedSecretPart => {
                "a name with \"secret\" or \"secrets\" as a dotted part, left out whatever its \
                 extension"
            }
            ExclusionRule::UnsureSecretName => {
                "a name that may name a secret or credentials file (unsure, so left out to be \
                 safe; a job can opt it in if it is source code)"
            }
        }
    }
}

/// One file left out of the copy: its path from the worktree root (`/` between parts) and the
/// rule that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOutFile {
    pub path: String,
    pub rule: ExclusionRule,
}

/// What a job may ask the copy to take in beyond the defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyOptions {
    /// Files the job opts back in although a rule leaves them out (a private registry's `.npmrc`,
    /// a fixture a test reads). An entry is a path from the worktree root with `/` between parts
    /// (`web/.npmrc`), or a bare file name (`.npmrc`) that matches that name at any depth. Off by
    /// default: such files often hold a token, and the install step has network. A name that is
    /// not valid text cannot be named, so it is never opted in.
    pub opt_in: Vec<String>,
}

impl CopyOptions {
    /// Whether the job opted in the file at `path` whose name is `name`.
    fn opts_in(&self, path: &str, name: &str) -> Vec<usize> {
        self.opt_in
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let entry = entry.trim();
                if entry.contains('/') {
                    entry == path
                } else {
                    entry.eq_ignore_ascii_case(name)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// The temporary copy of a worktree. The folder is removed when this is dropped.
#[derive(Debug)]
pub struct WorktreeCopy {
    dir: tempfile::TempDir,
    files: usize,
    left_out: Vec<LeftOutFile>,
    opted_in: Vec<LeftOutFile>,
    opt_in_unmatched: Vec<String>,
}

impl WorktreeCopy {
    /// The copy's folder (absolute).
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Every file left out, with the rule that matched, in the order the copy met them.
    pub fn left_out(&self) -> &[LeftOutFile] {
        &self.left_out
    }

    /// The files copied only because the job opted them in, each with the rule that would have
    /// left it out.
    pub fn opted_in(&self) -> &[LeftOutFile] {
        &self.opted_in
    }

    /// The job's opt-in entries that opted nothing in (a typo, a wrong folder, a file no rule
    /// leaves out), as the job wrote them.
    pub fn opt_in_unmatched(&self) -> &[String] {
        &self.opt_in_unmatched
    }

    /// Delete the copy and say whether that worked (dropping it deletes it too, but silently).
    pub fn close(self) -> io::Result<()> {
        self.dir.close()
    }

    /// [`WorktreeCopy::close`] on the blocking thread pool: deleting an installed dependency tree
    /// can take seconds, which must not stall the runtime's worker threads.
    pub async fn close_async(self) -> io::Result<()> {
        tokio::task::spawn_blocking(move || self.close())
            .await
            .map_err(io::Error::other)?
    }

    /// How many regular files were copied (the marker not counted).
    pub fn files(&self) -> usize {
        self.files
    }
}

/// Copy `worktree` into a new temporary folder with the default [`CopyOptions`]. Blocking: call
/// [`copy_worktree_async`] from async code.
pub fn copy_worktree(worktree: &Path) -> io::Result<WorktreeCopy> {
    copy_worktree_with(worktree, CopyOptions::default())
}

/// Copy `worktree` into a new temporary folder with `options`. Blocking.
pub fn copy_worktree_with(worktree: &Path, options: CopyOptions) -> io::Result<WorktreeCopy> {
    let meta = fs::metadata(worktree)?;
    if !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a folder", worktree.display()),
        ));
    }
    let dir = tempfile::Builder::new()
        .prefix("camerata-container-check-")
        .tempdir()?;
    let mut counts = Counts {
        matched: vec![false; options.opt_in.len()],
        ..Counts::default()
    };
    copy_dir(worktree, dir.path(), "", &options, &mut counts)?;
    // The order a folder is read in differs by platform; the record lists paths in order.
    counts.left_out.sort_by(|a, b| a.path.cmp(&b.path));
    counts.opted_in.sort_by(|a, b| a.path.cmp(&b.path));
    fs::write(
        dir.path().join(COPY_MARKER),
        "camerata container check copy\n",
    )?;
    Ok(WorktreeCopy {
        dir,
        files: counts.files,
        left_out: counts.left_out,
        opted_in: counts.opted_in,
        opt_in_unmatched: options
            .opt_in
            .iter()
            .zip(&counts.matched)
            .filter(|(_, matched)| !**matched)
            .map(|(entry, _)| entry.clone())
            .collect(),
    })
}

/// [`copy_worktree`] on the blocking thread pool, so a large worktree does not stall the
/// runtime's worker threads.
pub async fn copy_worktree_async(
    worktree: PathBuf,
    options: CopyOptions,
) -> io::Result<WorktreeCopy> {
    tokio::task::spawn_blocking(move || copy_worktree_with(&worktree, options))
        .await
        .map_err(io::Error::other)?
}

/// What a copy copied and what it left out.
#[derive(Default)]
struct Counts {
    files: usize,
    left_out: Vec<LeftOutFile>,
    opted_in: Vec<LeftOutFile>,
    /// Which of the job's opt-in entries opted a file in.
    matched: Vec<bool>,
}

/// The source code extensions: a file with "secret" in its name and one of these is copied (a
/// secret manager module, a test of secret rotation). Any other extension, none at all included,
/// leaves the file out. A file the list does not know is out and named in the run record, which
/// is the safe side: leaving too much out is visible, copying too much is not.
///
/// No shell or script-runner extension is on it (`sh`, `bash`, `zsh`, `fish`, `ksh`, `ps1`,
/// `psm1`, `bat`, `cmd`; the product owner's ruling on #909): a `credentials.sh` or `secrets.sh`
/// very often holds `export ACME_API_KEY=...` lines, and the install step has network.
pub const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "py", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "java", "kt", "kts",
    "scala", "groovy", "rb", "php", "cs", "fs", "vb", "c", "h", "cc", "cpp", "cxx", "hpp", "hh",
    "m", "mm", "swift", "dart", "lua", "pl", "pm", "ex", "exs", "erl", "hs", "ml", "clj", "cljs",
    "r", "jl", "vue", "svelte",
];

/// The dotted parts of a lower-case name: every part between two dots, or after a leading dot,
/// but never the first part of a name that does not start with a dot and never the extension.
/// `prod.secret.exs` gives `secret`; `.secrets.ts` gives `secrets`; `secret.go` gives nothing.
fn dotted_parts(base: &str) -> impl Iterator<Item = &str> {
    let parts: Vec<&str> = base.split('.').collect();
    let last = parts.len().saturating_sub(1);
    parts.into_iter().take(last).skip(1)
}

/// The middle parts that mark a file as code in a role, not as config: `secrets.service.ts`,
/// `secrets.spec.ts`, `credentials.test.ts` and the type file `secrets.d.ts` are copied (the
/// product owner's round 3 ruling on #671 for code-role names; EM ruling on PR 928).
pub const CODE_ROLE_PARTS: &[&str] = &["spec", "test", "service", "d"];

/// Whether the first part of `base` is exactly `secret`, `secrets` or `credentials` and is
/// followed by at least one middle part that is not in [`CODE_ROLE_PARTS`] (`secrets.prod.js`,
/// `secret.local.exs`, `credentials.prod.js`). Such a name may be per-environment config written
/// in a source language, so it fails closed. `secret.go` (no middle part) is not matched.
fn secret_first_part_with_config_role(base: &str) -> bool {
    let parts: Vec<&str> = base.split('.').collect();
    let [first, middle @ .., _extension] = parts.as_slice() else {
        return false;
    };
    matches!(*first, "secret" | "secrets" | "credentials")
        && !middle.is_empty()
        && !middle.iter().all(|part| CODE_ROLE_PARTS.contains(part))
}

/// The rule that keeps the file named `name` out of the copy, or `None` when it is copied. Letter
/// case is ignored. The install step has network, so a secret in the copy could leave the
/// machine. The list is the product owner's (#671, rounds 2 and 3); grounding keeps its own,
/// wider list for model prompts (`is_secret_file` in `crates/server/src/grounding.rs`), where a
/// source file does not need to build. A job's opt-in is applied by the copy, not here.
pub fn exclusion_rule(name: &str) -> Option<ExclusionRule> {
    let base = name.to_ascii_lowercase();
    let extension = base.rsplit_once('.').map(|(_, ext)| ext);
    let has_source_extension = extension.is_some_and(|ext| SOURCE_EXTENSIONS.contains(&ext));
    if base == ".env" || base.starts_with(".env.") {
        Some(ExclusionRule::EnvFile)
    } else if matches!(extension, Some("pem" | "key" | "p12" | "pfx")) {
        Some(ExclusionRule::KeyOrCertificate)
    } else if base == "id_rsa" || base == "id_ed25519" {
        Some(ExclusionRule::SshKey)
    } else if base == ".git-credentials"
        || dotted_parts(&base).any(|part| part == "credentials")
        || (base.contains("credentials") && !has_source_extension)
    {
        // A dotted `credentials` part is the hard rule, as for `secret` (EM ruling on PR 928).
        Some(ExclusionRule::CredentialsFile)
    } else if base == ".netrc" || base == ".pypirc" {
        Some(ExclusionRule::PackageLogin)
    } else if base == ".npmrc" || base == ".yarnrc.yml" {
        Some(ExclusionRule::RegistryConfig)
    } else if dotted_parts(&base).any(|part| part == "secret" || part == "secrets") {
        // A dotted `secret` or `secrets` part leaves the name out whatever the extension (#909).
        Some(ExclusionRule::DottedSecretPart)
    } else if base.contains("secret") && !has_source_extension {
        Some(ExclusionRule::SecretNamedFile)
    } else if dotted_parts(&base)
        .any(|part| part.contains("secret") || part.contains("credentials"))
        || secret_first_part_with_config_role(&base)
    {
        // Fail closed: the name may name a secret file and the rules cannot settle it.
        Some(ExclusionRule::UnsureSecretName)
    } else {
        None
    }
}

/// `parent/name` as the run record writes a path: from the worktree root, `/` between parts.
fn rel_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

/// Copy the entries of `from` into the existing folder `to`. `rel` is `from`'s path from the
/// worktree root ("" at the root).
fn copy_dir(
    from: &Path,
    to: &Path,
    rel: &str,
    options: &CopyOptions,
    counts: &mut Counts,
) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_str();
        // In a linked worktree `.git` is a FILE naming the main checkout's path: it stays out too.
        if name == Some(".git") {
            continue;
        }
        let path = rel_path(rel, &file_name.to_string_lossy());
        let target = to.join(&file_name);
        // `file_type` does not follow links.
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&source, &target)?;
        } else if kind.is_dir() {
            let skipped = name.is_some_and(|name| SKIPPED_DIRS.contains(&name));
            if !skipped {
                fs::create_dir(&target)?;
                copy_dir(&source, &target, &path, options, counts)?;
            }
        } else if kind.is_file() {
            // A name that is not valid text cannot be checked, so it stays out as well.
            let rule = match name {
                Some(name) => exclusion_rule(name),
                None => Some(ExclusionRule::NameNotText),
            };
            if let Some(rule) = rule {
                // The job named this file: it is copied, and the record says so.
                let hits = name.map_or_else(Vec::new, |name| options.opts_in(&path, name));
                for hit in &hits {
                    counts.matched[*hit] = true;
                }
                if !hits.is_empty() {
                    counts.opted_in.push(LeftOutFile { path, rule });
                } else {
                    counts.left_out.push(LeftOutFile { path, rule });
                    continue;
                }
            }
            fs::copy(&source, &target)?;
            counts.files += 1;
        }
    }
    Ok(())
}

/// The bytes the files under `dir` hold, links not followed (a link counts as nothing). An entry
/// that vanishes while it is read (a step deleting what it wrote) is skipped; any other error is
/// returned, so a size that cannot be read is never taken as small.
pub fn dir_size(dir: &Path) -> io::Result<u64> {
    let mut total: u64 = 0;
    let mut pending = vec![dir.to_path_buf()];
    let mut root = true;
    while let Some(folder) = pending.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if !root && e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        root = false;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            // `symlink_metadata` does not follow links.
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if meta.is_dir() {
                pending.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    Ok(total)
}

/// Recreate the link at `source` as a link at `target`, pointing where it points. Never read
/// through.
#[cfg(unix)]
fn copy_link(source: &Path, target: &Path) -> io::Result<()> {
    let points_to = fs::read_link(source)?;
    std::os::unix::fs::symlink(points_to, target)
}

/// On a platform with no portable link call, a link is left out (never followed).
#[cfg(not(unix))]
fn copy_link(_source: &Path, _target: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "copy_script_tests.rs"]
mod script_tests;
