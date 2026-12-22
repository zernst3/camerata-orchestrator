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
//! the `.env` family (with direnv's `.envrc` and the `env` extension since #1004, a dotted `env`
//! part followed only by environment or copy-marker words since #1026, an `env` first with an
//! environment or copy word after it and a dotted `env` part with a common non-source suffix
//! since the PR 1033 review), key and
//! certificate files, private SSH keys, `.git-credentials` (always),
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
//! are copied). #935 adds the other forms a secret takes: every file below a folder named for
//! secrets ([`folder_rule`]: `secrets/`, `.secrets/`, `.ssh/`, `.gnupg/`, `.aws/`) and every
//! file with no source code extension below another folder holding "secret" or "credential"
//! (`secrets.d/`), a file with `key` or `token` as a word of its name and no source code
//! extension (`api_key.sh`), a source file with a dotted key or token part (`prod.token.js`) or a
//! secret word after a separator (`prod-secrets.js`, `prod secrets (1).js`), `.env` and the SSH
//! key names with any suffix after a separator (`.env-production`, `id_rsa.bak`), any name
//! spelled with look-alike letters (read as the letters they imitate, see `copy_names.rs`) or
//! holding a character the rules cannot read where it could hide one of these names, and any
//! file with a second name (a hard link). A name is read both as it is and split at its camelCase
//! word boundaries (`prodSecrets.js` as `prod-secrets.js`; #1004), a digit joined to a secret,
//! key or token word or to an exact name does not hide it (`api_key2.txt`, `token2.txt`,
//! `.env2`, `id_rsa2`; #1026 and the product owner's ruling on the PR 1033 review) and a plural
//! qualifier counts (`sessions_token.py`). The rule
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

#[path = "copy_names.rs"]
mod names;

use names::{
    is_one_of, COPY_MARKER_WORDS, ENVIRONMENT_WORDS, KEY_OR_TOKEN_WORDS, QUALIFIED_WORDS,
    SECRET_WORDS,
};
pub use names::{KEY_QUALIFIERS, WATCHED_WORDS};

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
    /// `.env`, or `.env` followed by any character that is not a letter or digit (`.env.local`,
    /// `.env-production`, `.env~`, `.env copy`; EM ruling round 1 on PR 949), with a joined digit
    /// read as the same name (`.env2`); direnv's `.envrc` the same way, a file with the `env`
    /// extension (`prod.env`, `app.env`; #1004), a name with a dotted `env` part followed only
    /// by environment or copy-marker words (`prod.env.bak`, `prod.env~`, `app.env.local`; #1026)
    /// or by a common non-source suffix (`app.env.test`, `app.env.ci`, `app.env.save`,
    /// `app.env.txt`) and a name that starts with `env` followed by an environment or copy word
    /// (`env.local`, `env.prod`, `env.backup`).
    EnvFile,
    /// A key or certificate file (`.pem`, `.key`, `.p12`, `.pfx`).
    KeyOrCertificate,
    /// A private SSH key (`id_rsa`, `id_dsa`, `id_ecdsa`, `id_ed25519` and the `_sk` security
    /// key forms; see [`SSH_KEY_NAMES`]), also followed by any character that is not a letter or
    /// digit (`id_rsa.bak`, `id_ed25519_work`) or by digits (`id_rsa2`), unless the name ends in
    /// `.pub`.
    SshKey,
    /// A credentials file: `.git-credentials` always, any name with "credential" or
    /// "credentials" in it and no known source code extension (`credentials`, `credentials.json`,
    /// `credentials.sh`, `gcp-credential.json`), and any name with a dotted part that is exactly
    /// `credential` or `credentials`, whatever the extension (`aws.credentials.js`; EM rulings on
    /// PR 928 and, for the singular, round 1 on PR 949).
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
    /// A file inside a folder named for secrets, credentials, keys or tokens, or a folder that
    /// holds keys or logins by convention (`secrets/`, `.secrets/`, `.ssh/`; see
    /// [`folder_rule`]), whatever the file's own name and extension (#935).
    SecretFolder,
    /// A file inside a folder whose name is not valid text, so the folder rule cannot be checked
    /// (#935, fail closed).
    FolderNameNotText,
    /// A file with `key` or `token` as a word of its name and no source code extension
    /// (`api_key.sh`, `deploy-token.sh`, a bare `token`; #935), or a qualifier joined to one
    /// (`privatekey.txt`; #1004).
    KeyOrTokenNamedFile,
    /// A source file with `key` or `token` as a dotted part (`prod.token.js`) or beside an
    /// environment name (`prod-token.js`): it may hold a key or token, so it fails closed as
    /// unsure (#935).
    UnsureKeyOrTokenName,
    /// A source file named for a kind of key or token: a qualifier word ([`KEY_QUALIFIERS`]:
    /// `api`, `access`, `auth`, `private`, `encryption`, `id` and the rest or a plural of one)
    /// right before `key`, `keys`, `token` or `tokens` in one part of its name, or joined to it
    /// (`api_key.py`, `access_token.js`, `private-key.ts`, `authtoken.js`, `sessions_token.py`,
    /// `encryption_key.py`, `id_token.py`; #1004; `session_token.py`, `client_token.js` since the
    /// product owner's ruling on #1026). It may hold that key or token, so it fails closed as
    /// unsure; `cache_key.rs` and `token.service.ts` are copied.
    QualifiedKeyOrTokenName,
    /// A source file whose first part ends in `secret`, `secrets`, `credential` or `credentials`
    /// after a separator (`prod-secrets.js`, `prod secrets (1).js`; copy markers and numbers at
    /// the end are not counted), or pairs one of those words with an environment name
    /// (`secrets-prod.js`): it may be per-environment config, so it fails closed as unsure
    /// (#935).
    SeparatedSecretName,
    /// A name with a character the rules cannot read (not ASCII and not a known look-alike) that
    /// could hide a name the rules leave out: as a swapped letter of a watched word (`secret`,
    /// `token`, `env` and the rest of `WATCHED_WORDS`), as an added mark (`se\u{0483}crets.yml`)
    /// or as a separator (`prod\u{2219}secret.exs`), so it fails closed as unsure (#935; EM ruling
    /// round 1 on PR 949).
    UnsureLookAlike,
    /// A file with more than one name (a hard link). Its other name may be a secret file, in the
    /// worktree or outside it, and the copy cannot see that name, so it fails closed (#935).
    HardLink,
    /// A file with no source code extension inside a folder whose name holds "secret" or
    /// "credential" but is not a [`ExclusionRule::SecretFolder`] (`secrets.d/`, `secret_files/`,
    /// `secret-store/`; EM ruling round 1 on PR 949). Source files there are copied, as for a
    /// file named with one of the words.
    FileInSecretNamedFolder,
    /// A file with no source code extension inside a folder named for keys that is not a dot
    /// folder (`keys/`, `api-keys/`, `signing_keys/`; the product owner's ruling on #1004). Source
    /// files there are copied, as below [`ExclusionRule::FileInSecretNamedFolder`]. `tokens/` is
    /// not such a folder: design token JSON is a build input.
    FileInKeysFolder,
}

impl ExclusionRule {
    /// Whether this is a folder rule that leaves out only the files below it with no source code
    /// extension ([`ExclusionRule::FileInSecretNamedFolder`], [`ExclusionRule::FileInKeysFolder`]),
    /// so a folder about secrets or keys keeps its code.
    pub fn is_weak_folder_rule(self) -> bool {
        matches!(
            self,
            ExclusionRule::FileInSecretNamedFolder | ExclusionRule::FileInKeysFolder
        )
    }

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
            ExclusionRule::SecretFolder => {
                "a file inside a folder named for secrets, credentials, keys or tokens, or a \
                 folder that holds keys or logins by convention (.ssh, .gnupg, .aws), left out \
                 whatever its extension"
            }
            ExclusionRule::FolderNameNotText => {
                "a file inside a folder whose name is not valid text and cannot be checked"
            }
            ExclusionRule::KeyOrTokenNamedFile => {
                "a file with \"key\" or \"token\" as a word of its name and no source code \
                 extension"
            }
            ExclusionRule::UnsureKeyOrTokenName => {
                "a name with \"key\" or \"token\" as a dotted part or beside an environment \
                 name, which may hold a key or token (unsure, so left out to be safe; a job can \
                 opt it in if it is source code)"
            }
            ExclusionRule::QualifiedKeyOrTokenName => {
                "a source file named for a kind of key or token (such as an API key or an access \
                 token), which may hold one (unsure, so left out to be safe; a job can opt it in \
                 if it is source code)"
            }
            ExclusionRule::SeparatedSecretName => {
                "a name that ends in \"secret\", \"secrets\", \"credential\" or \"credentials\" \
                 after a separator, or pairs one of those words with an environment name, which may name \
                 a secret file (unsure, so left out to be safe; a job can opt it in if it is \
                 source code)"
            }
            ExclusionRule::UnsureLookAlike => {
                "a name (of the file or a folder above it) with a character that is not plain \
                 text and may hide \"secret\", \"token\" or another name the rules leave out, as \
                 a swapped letter, an added mark or a separator (unsure, so left out to be safe; \
                 a job can opt it in)"
            }
            ExclusionRule::FileInSecretNamedFolder => {
                "a file with no source code extension inside a folder with \"secret\" or \
                 \"credential\" in its name (unsure, so left out to be safe; a job can opt it in)"
            }
            ExclusionRule::FileInKeysFolder => {
                "a file with no source code extension inside a folder named for keys (unsure, \
                 so left out to be safe; a job can opt it in)"
            }
            ExclusionRule::HardLink => {
                "a file with more than one name (a hard link): its other name may be a secret \
                 file, so it is left out to be safe; a job can opt it in"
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
    copy_dir(worktree, dir.path(), "", None, &options, &mut counts)?;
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

/// The last word of a folder name that makes it a plain folder named for keys
/// ([`ExclusionRule::FileInKeysFolder`]: `keys/`, `api-keys/`; #1004). `tokens` is not one.
pub const KEY_FOLDER_WORDS: &[&str] = &["key", "keys", "apikey", "apikeys"];

/// The file names of package manifests and workspace files (#1004): when the weaker folder rule
/// leaves one out, the build likely breaks, and the run says so and names the opt-in
/// ([`super::record::ContainerRunRecord::manifest_break_note`]). Read without letter case.
pub const PACKAGE_MANIFESTS: &[&str] = &[
    "cargo.toml",
    "package.json",
    "pnpm-workspace.yaml",
    "go.mod",
    "go.work",
    "pyproject.toml",
    "setup.cfg",
    "requirements.txt",
    "pipfile",
    "gemfile",
    "pom.xml",
    "build.gradle",
    "settings.gradle",
    "composer.json",
    "pubspec.yaml",
    "deno.json",
    "build.sbt",
];

/// The extensions of package manifests named for their project (`acme.csproj`, `acme.gemspec`).
pub const PACKAGE_MANIFEST_EXTENSIONS: &[&str] =
    &["csproj", "fsproj", "vbproj", "gemspec", "cabal"];

/// The file names of lockfiles (#1064, from the PR 1015 follow-up list): a build run with
/// `--locked` (or `npm ci`, `go mod verify` and the like) breaks when one is missing, so when the
/// weaker folder rule leaves one out the run names it beside the manifests
/// ([`super::record::ContainerRunRecord::manifest_break_note`]). Read without letter case.
pub const PACKAGE_LOCKFILES: &[&str] = &[
    "cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
    "go.sum",
    "go.work.sum",
    "poetry.lock",
    "pipfile.lock",
    "uv.lock",
    "pdm.lock",
    "gemfile.lock",
    "composer.lock",
    "pubspec.lock",
    "gradle.lockfile",
    "packages.lock.json",
];

/// Whether the file at `path` (from the worktree root, `/` between parts) is a lockfile
/// ([`PACKAGE_LOCKFILES`]).
pub fn is_lockfile(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    PACKAGE_LOCKFILES.contains(&name.as_str())
}

/// Whether the file at `path` (from the worktree root, `/` between parts) is a package manifest
/// ([`PACKAGE_MANIFESTS`], [`PACKAGE_MANIFEST_EXTENSIONS`]).
pub fn is_package_manifest(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    PACKAGE_MANIFESTS.contains(&name.as_str())
        || name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| PACKAGE_MANIFEST_EXTENSIONS.contains(&ext))
}

/// Whether the file at `path` (from the worktree root, `/` between parts) has a source code
/// extension ([`SOURCE_EXTENSIONS`]).
pub fn is_source_file(path: &str) -> bool {
    has_source_extension(path.rsplit('/').next().unwrap_or(path))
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
/// `secrets.spec.ts` and `credentials.test.ts` are copied (the product owner's round 3 ruling on
/// #671 for code-role names; EM ruling on PR 928).
pub const CODE_ROLE_PARTS: &[&str] = &["spec", "test", "service"];

/// The middle part of a type declaration file (`secrets.d.ts`). It marks code only with one of
/// [`TYPE_DECLARATION_EXTENSIONS`]: `secrets.d.js` is not a type file, so it fails closed
/// (#935, from the PR 928 round 2 review).
pub const TYPE_DECLARATION_PART: &str = "d";

/// The extensions of a type declaration file (`.d.ts`, `.d.mts`, `.d.cts`).
pub const TYPE_DECLARATION_EXTENSIONS: &[&str] = &["ts", "mts", "cts"];

/// The private SSH key names, as `ssh-keygen` writes them.
pub const SSH_KEY_NAMES: &[&str] = &[
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_ecdsa_sk",
    "id_ed25519_sk",
];

/// Whether the middle part `part` marks a file with extension `extension` as code in a role.
fn is_code_role(part: &str, extension: &str) -> bool {
    CODE_ROLE_PARTS.contains(&part)
        || (part == TYPE_DECLARATION_PART && TYPE_DECLARATION_EXTENSIONS.contains(&extension))
}

/// Whether the first part of `base` is exactly `secret`, `secrets` or `credentials` and is
/// followed by at least one middle part that is not a code role (see [`is_code_role`]:
/// `secrets.prod.js`, `secret.local.exs`, `credentials.prod.js`, `secrets.d.js`). Such a name may
/// be per-environment config, so it fails closed. `secret.go` (no middle part) is not matched.
fn secret_first_part_with_config_role(base: &str) -> bool {
    let parts: Vec<&str> = base.split('.').collect();
    let [first, middle @ .., extension] = parts.as_slice() else {
        return false;
    };
    is_one_of(SECRET_WORDS, first)
        && !middle.is_empty()
        && !middle.iter().all(|part| is_code_role(part, extension))
}

/// The words of the name `base` without its extension: its parts between `.`, `-` and `_`.
fn stem_words(base: &str) -> Vec<&str> {
    let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem);
    names::words(stem)
}

/// Whether the first part of `base` (before any dot) ends in a secret word after a `-` or `_`
/// separator (`prod-secrets.js`, `aws_credentials.py`), or any word of the name without its
/// extension pairs a secret word with an environment name (`secrets-prod.js`). A name that only
/// starts with a secret word or holds one in the middle is about secrets and is not matched
/// (`secret-store.ts`, `secrets_manager.rs`, `test_secret_rotation.py`; the product owner's
/// #671 list), and neither is a name whose first part holds a code role word
/// (`test_credentials.py`).
fn separated_secret_name(base: &str) -> bool {
    let first = base.split('.').next().unwrap_or("");
    // A copy marker or a number at the end does not hide the word (`prod-secrets (1).js`).
    let first_words = names::meaningful_words(&names::words(first));
    // A code role word beside it marks a test or a service (`test_credentials.py`).
    let ends_in_secret_word = first_words.len() >= 2
        && first_words
            .last()
            .is_some_and(|word| is_one_of(SECRET_WORDS, word))
        && !first_words
            .iter()
            .any(|word| CODE_ROLE_PARTS.contains(word));
    let words = stem_words(base);
    let with_environment = words.iter().any(|w| is_one_of(SECRET_WORDS, w))
        && words.iter().any(|w| is_one_of(ENVIRONMENT_WORDS, w));
    ends_in_secret_word || with_environment
}

/// Whether a key or token word is a dotted part of `base`, or a word of a dotted part
/// (`prod.token.js`, `app.api-key.ts`), or pairs with an environment name anywhere in the name
/// without its extension (`prod-token.js`, `staging-api-key.rb`).
fn unsure_key_or_token_name(base: &str) -> bool {
    let dotted = dotted_parts(base).any(|part| {
        names::words(part)
            .iter()
            .any(|w| is_one_of(KEY_OR_TOKEN_WORDS, w))
    });
    let words = stem_words(base);
    let with_environment = words.iter().any(|w| is_one_of(KEY_OR_TOKEN_WORDS, w))
        && words.iter().any(|w| is_one_of(ENVIRONMENT_WORDS, w));
    dotted || with_environment
}

/// Whether a part of `base` between dots, its extension not counted, names a kind of key or
/// token: a word of [`KEY_QUALIFIERS`] right before a word of [`QUALIFIED_WORDS`]
/// (`api_key.py`, `service-account-key.ts`), or a word that is a qualifier joined to one
/// (`privatekey.ts`, `authtoken.js`) (#1004). Words are read within one dotted part, so a role
/// part after the name (`token.service.ts`) is not read as a qualifier; a qualifier after the
/// word is not one either (`token_auth.py`).
fn qualified_key_or_token_name(base: &str) -> bool {
    let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem);
    stem.split('.').any(|part| {
        let words = names::words(part);
        let adjacent = words
            .windows(2)
            .any(|pair| is_qualifier_word(pair[0]) && is_one_of(QUALIFIED_WORDS, pair[1]));
        adjacent || words.iter().any(|word| is_joined_qualified_word(word))
    })
}

/// Whether `word` is one of [`KEY_QUALIFIERS`], or its plural (`sessions_token.py`; the PR 1033
/// review), read without the digits joined to its end ([`names::base_word`]).
fn is_qualifier_word(word: &str) -> bool {
    let word = names::base_word(word);
    KEY_QUALIFIERS.contains(&word)
        || word
            .strip_suffix('s')
            .is_some_and(|singular| KEY_QUALIFIERS.contains(&singular))
}

/// Whether `word` is a qualifier joined to a key or token word (`privatekey`, `authtoken`), a
/// digit joined to either read as the word (`apikey2`, `oauth2token`; #1026) or a plural
/// qualifier joined to it (`sessionstoken.py`).
fn is_joined_qualified_word(word: &str) -> bool {
    let word = names::base_word(word);
    KEY_QUALIFIERS.iter().any(|qualifier| {
        let plural = format!("{qualifier}s");
        [*qualifier, plural.as_str()].iter().any(|prefix| {
            word.strip_prefix(prefix).is_some_and(|rest| {
                QUALIFIED_WORDS.contains(&rest.trim_start_matches(|c: char| c.is_ascii_digit()))
            })
        })
    })
}

/// The rule a folder named `name` passes down to every entry below it, at any depth, or `None`
/// (#935). The name is read as a file name is (letter case ignored, look-alike letters folded,
/// every ASCII character that is not a letter or digit separating its words).
///
/// [`ExclusionRule::SecretFolder`] leaves out every file below, whatever it is called: `.ssh`,
/// `.gnupg` and `.aws` (with a joined digit read as the same name), which hold keys and logins
/// by convention; a folder named for a secret
/// word (`secret`, `secrets`, `credential`, `credentials`) when it is that word alone
/// (`secrets/`), a dot folder (`.secrets/`), ends in it (`k8s-secrets/`, `config.secrets/`,
/// with copy markers and numbers at the end not counted: `secrets_backup/`, `credentials_2024/`)
/// or pairs it with an environment name (`secrets-prod/`); and a dot folder named for a key or
/// token (`.keys/`, `.api-keys/`).
///
/// [`ExclusionRule::FileInSecretNamedFolder`] leaves out only the files with no source code
/// extension: any other folder whose name holds "secret" or "credential" (`secrets.d/`,
/// `secret_files/`, `secret-store/`; EM ruling round 1 on PR 949), so a folder about secrets
/// keeps its code; and a plain folder whose last meaningful word is `key` or `keys`
/// ([`KEY_FOLDER_WORDS`]: `keys/`, `api-keys/`) gives [`ExclusionRule::FileInKeysFolder`], the
/// same weaker rule (the product owner's ruling on #1004; `tokens/` is copied). A folder name
/// with a character the rules cannot read that could hide one of
/// these names is [`ExclusionRule::UnsureLookAlike`], which leaves out every file below.
pub fn folder_rule(name: &str) -> Option<ExclusionRule> {
    folder_rule_in(name, LookAlikePath::PRUNED)
}

/// Where the look-alike check gets the readings of a folded name (see [`names::readings`]), or
/// `None` when the name cannot be read every way.
type ReadingsOf = fn(&str) -> Option<Box<dyn Iterator<Item = String>>>;

/// How the look-alike check reads a name (#1064). The copy uses [`LookAlikePath::PRUNED`]; the
/// tests also run the path as it was before #1064 (every reading built first, every shortened
/// length read, the rules asked about every reading) and prove both give the same answers.
#[derive(Clone, Copy)]
struct LookAlikePath {
    /// The readings of a folded name.
    readings: ReadingsOf,
    /// Whether a reading that holds no watched word skips the rules
    /// ([`names::holds_watched_word`]): it can meet none of them.
    skip_without_watched_word: bool,
}

impl LookAlikePath {
    /// Readings made one at a time, so the check stops at the first a rule meets, shortened runs
    /// read only up to [`names::MAX_SHORTENED_RUN`] and the rules skipped for a reading that
    /// holds no watched word (#1064).
    const PRUNED: LookAlikePath = LookAlikePath {
        readings: pruned_readings,
        skip_without_watched_word: true,
    };

    /// `meets_rule`, skipped for a reading that can meet no rule when this path skips those.
    fn meets(self, reading: &str, meets_rule: &impl Fn(&str) -> bool) -> bool {
        (!self.skip_without_watched_word || names::holds_watched_word(reading))
            && meets_rule(reading)
    }
}

/// [`names::readings`], boxed for [`ReadingsOf`].
fn pruned_readings(folded: &str) -> Option<Box<dyn Iterator<Item = String>>> {
    names::readings(folded).map(|readings| Box::new(readings) as Box<dyn Iterator<Item = String>>)
}

/// [`folder_rule`] with the readings from `readings_of`.
fn folder_rule_in(name: &str, path: LookAlikePath) -> Option<ExclusionRule> {
    let readings = folded_readings(name);
    // The stronger rule wins when the readings differ: `prodSecrets` holds "secret" as it is,
    // but split it ends in the word and is a secret folder.
    let rules: Vec<ExclusionRule> = readings
        .iter()
        .filter_map(|r| folder_rule_for_folded(r))
        .collect();
    if let Some(rule) = rules.iter().find(|rule| !rule.is_weak_folder_rule()) {
        return Some(*rule);
    }
    // A weaker rule, or none, holds only when no unreadable character could make the folder a
    // secret folder (`secrets-pr?d` may be `secrets-prod`; review round 2 on PR 1015).
    if readings
        .iter()
        .any(|folded| hides_a_strong_folder_rule(folded, path))
    {
        return Some(ExclusionRule::UnsureLookAlike);
    }
    if let Some(rule) = rules.first() {
        return Some(*rule);
    }
    let hidden = readings
        .iter()
        .any(|folded| hides_a_rule(folded, |r| folder_rule_for_folded(r).is_some(), path));
    hidden.then_some(ExclusionRule::UnsureLookAlike)
}

/// The folded readings of `name` the rules check: the name itself and, when it has camelCase
/// word boundaries, the name split at them (`prodSecrets.js` reads `prod-secrets.js`; #1004).
/// A name is left out when either reading meets a rule.
fn folded_readings(name: &str) -> Vec<String> {
    let mut readings = vec![names::fold(name)];
    if let Some(split) = names::split_camel(name) {
        readings.push(names::fold(&split));
    }
    readings
}

/// Whether the folded folder name has a character the fold could not read that may make it a
/// folder with a strong rule (not [`ExclusionRule::is_weak_folder_rule`]): some reading of
/// [`names::readings`] meets one as it is, or once a placeholder completes a word the rules
/// read ([`names::completes_a_word`]). A name with more runs than are read every way fails
/// closed.
fn hides_a_strong_folder_rule(folded: &str, path: LookAlikePath) -> bool {
    if !names::has_placeholder(folded) {
        return false;
    }
    let strong = |r: &str| {
        path.meets(r, &|r: &str| {
            folder_rule_for_folded(r).is_some_and(|rule| !rule.is_weak_folder_rule())
        })
    };
    let words = completing_words();
    match (path.readings)(folded) {
        None => true,
        Some(mut readings) => {
            readings.any(|r| strong(&r) || names::completes_a_word(&r, &words, strong))
        }
    }
}

/// The words a placeholder may complete for [`names::completes_a_word`]: the watched words, the
/// key or token qualifiers and the environment names (review round 2 on PR 1015;
/// [`names::COMPLETING_LISTS`]).
fn completing_words() -> Vec<&'static str> {
    names::COMPLETING_LISTS
        .iter()
        .flat_map(|list| list.iter().copied())
        .collect()
}

/// [`folder_rule`] on a name already folded, without the look-alike check.
fn folder_rule_for_folded(folded: &str) -> Option<ExclusionRule> {
    if [".ssh", ".gnupg", ".aws"]
        .iter()
        .any(|name| is_exact_name(folded, name))
    {
        return Some(ExclusionRule::SecretFolder);
    }
    let dot = folded.starts_with('.');
    let words = names::meaningful_words(&names::words(folded));
    let named_for_secret = words.iter().any(|w| is_one_of(SECRET_WORDS, w))
        && (dot
            || words.len() == 1
            || words.last().is_some_and(|w| is_one_of(SECRET_WORDS, w))
            || words.iter().any(|w| is_one_of(ENVIRONMENT_WORDS, w)));
    let dot_key_or_token = dot && words.iter().any(|w| is_one_of(KEY_OR_TOKEN_WORDS, w));
    if named_for_secret || dot_key_or_token {
        Some(ExclusionRule::SecretFolder)
    } else if folded.contains("secret") || folded.contains("credential") {
        Some(ExclusionRule::FileInSecretNamedFolder)
    } else if words.last().is_some_and(|w| is_one_of(KEY_FOLDER_WORDS, w)) {
        // A plain folder named for keys (the product owner's ruling on #1004).
        Some(ExclusionRule::FileInKeysFolder)
    } else {
        None
    }
}

/// Whether the folder rule `rule` leaves out the entry named `name` below it: every entry,
/// except under [`ExclusionRule::FileInSecretNamedFolder`], which leaves out only an entry with
/// no source code extension.
fn folder_rule_leaves_out(rule: ExclusionRule, name: Option<&str>) -> bool {
    !rule.is_weak_folder_rule() || !name.is_some_and(has_source_extension)
}

/// Whether the file named `name` has one of [`SOURCE_EXTENSIONS`], read on the folded name.
fn has_source_extension(name: &str) -> bool {
    let folded = names::fold(name);
    folded
        .rsplit_once('.')
        .is_some_and(|(_, ext)| SOURCE_EXTENSIONS.contains(&ext))
}

/// Whether `base` is `prefix` followed by the end of the name or by a character that is not an
/// ASCII letter or digit (`.env`, `.env-production`, `.env copy`; not `.envoy.yml`). A digit
/// joined to the prefix is read as part of the name (`.env2`, `id_rsa2`; the product owner's
/// ruling on the PR 1033 review).
fn is_name_with_suffix(base: &str, prefix: &str) -> bool {
    base.strip_prefix(prefix).is_some_and(|rest| {
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        rest.chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

/// Whether `base` is `exact` or `exact` followed by digits only (`.netrc2`, `.npmrc2`; the
/// product owner's ruling on the PR 1033 review).
fn is_exact_name(base: &str, exact: &str) -> bool {
    base == exact
        || base
            .strip_prefix(exact)
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

/// The words that mark a file about env files rather than one holding values: documentation and
/// template suffixes (`README.env.md`, `app.env.example`, `app.env.sample`). A source code
/// extension counts the same way (`config.env.ts`, `prod.env.js`).
const ENV_TEMPLATE_WORDS: &[&str] = &[
    "md", "example", "sample", "template", "dist", "defaults", "tpl",
];

/// Whether a part of `base` at or after a dot is `env`, with an optional joined digit (`prod.env2`),
/// and is followed only by environment names, copy markers and numbers (#1026): the `env`
/// extension (`prod.env`, #1004) and its copies (`prod.env.bak`, `prod.env~`, `prod.env copy`,
/// `app.env.local`, `app.env.production`). A suffix that is not a source code extension or a
/// template or documentation word is an env file too (`app.env.test`, `app.env.ci`,
/// `app.env.save`, `app.env.txt`). When `env` comes first it counts only with an environment or
/// copy word after it (`env.local`, `env.prod`, `env.backup`; the product owner's ruling on the
/// PR 1033 review), so a bare `env` and `environment.ts` are copied. Any other safe suffix keeps
/// the file copied (`README.env.md`, `app.env.example`, `config.env.ts`).
fn is_dotted_env_name(base: &str) -> bool {
    let parts: Vec<&str> = base.split('.').collect();
    (0..parts.len()).any(|i| {
        let rest = parts[i..].join(".");
        let Some(after) = rest.strip_prefix("env") else {
            return false;
        };
        let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
        if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            return false;
        }
        let words = names::words(after);
        let has_env_or_copy = words
            .iter()
            .any(|w| is_one_of(ENVIRONMENT_WORDS, w) || is_one_of(COPY_MARKER_WORDS, w));
        let all_known = words.iter().all(|w| {
            is_one_of(ENVIRONMENT_WORDS, w)
                || is_one_of(COPY_MARKER_WORDS, w)
                || w.chars().all(|c| c.is_ascii_digit())
        });
        let safe_tail = words
            .last()
            .is_some_and(|w| ENV_TEMPLATE_WORDS.contains(w) || SOURCE_EXTENSIONS.contains(w));
        if i == 0 {
            has_env_or_copy && (all_known || !safe_tail)
        } else {
            words.is_empty() || all_known || !safe_tail
        }
    })
}

/// The rule that keeps the file named `name` out of the copy, or `None` when it is copied. The
/// name is folded first (letter case ignored, look-alike letters read as the letters they
/// imitate, invisible characters dropped; see `copy_names.rs`, #935). The install step has
/// network, so a secret in the copy could leave the machine. The list is the product owner's (#671, rounds 2 and 3); grounding keeps its own,
/// wider list for model prompts (`is_secret_file` in `crates/server/src/grounding.rs`), where a
/// source file does not need to build. A job's opt-in is applied by the copy, not here.
pub fn exclusion_rule(name: &str) -> Option<ExclusionRule> {
    exclusion_rule_in(name, LookAlikePath::PRUNED)
}

/// [`exclusion_rule`] with the readings from `readings_of`.
fn exclusion_rule_in(name: &str, path: LookAlikePath) -> Option<ExclusionRule> {
    // The name as it is, then split at its camelCase word boundaries (#1004).
    let readings = folded_readings(name);
    if let Some(rule) = readings.iter().find_map(|r| rule_for_folded(r)) {
        return Some(rule);
    }
    // A character the fold cannot read fails closed when it may be a swapped letter of a watched
    // word, an inserted mark, or a separator: the rules read the name again with each run of such
    // characters in each of those roles, the runs mixed (#935; EM ruling round 1 on PR 949;
    // #1004).
    let hidden = readings
        .iter()
        .any(|base| hides_a_rule(base, |r| rule_for_folded(r).is_some(), path));
    hidden.then_some(ExclusionRule::UnsureLookAlike)
}

/// Whether the folded name has a character the fold could not read that may hide a name the
/// rules leave out: in some reading of [`names::readings`] (each run of such characters
/// kept, removed, or read as `.` or `-`) the rules meet it (`meets_rule`), a kept run could
/// complete a watched word, or a kept run completes a qualifier or environment word and the
/// rules then meet it (`names::completes_a_word`: `token-pr?d.js`; review round 2 on PR 1015).
/// A name with more runs than are read every way fails closed (#1004). The readings come from
/// `path` one at a time, and the first that hides a rule ends the check (#1064).
fn hides_a_rule(folded: &str, meets_rule: impl Fn(&str) -> bool, path: LookAlikePath) -> bool {
    if !names::has_placeholder(folded) {
        return false;
    }
    let meets = |r: &str| path.meets(r, &meets_rule);
    let words = completing_words();
    match (path.readings)(folded) {
        None => true,
        Some(mut readings) => readings.any(|r| {
            meets(&r)
                || names::could_hide_watched_word(&r)
                || names::completes_a_word(&r, &words, meets)
        }),
    }
}

/// [`exclusion_rule`] on a name already folded, without the look-alike check.
fn rule_for_folded(base: &str) -> Option<ExclusionRule> {
    let extension = base.rsplit_once('.').map(|(_, ext)| ext);
    let has_source_extension = extension.is_some_and(|ext| SOURCE_EXTENSIONS.contains(&ext));
    if is_name_with_suffix(base, ".env") || is_name_with_suffix(base, ".envrc") {
        // `.env` and `.env` with any suffix after a separator (`.env.local`, `.env-production`,
        // `.env~`, `.env copy`; EM ruling round 1 on PR 949), a joined digit read as the same
        // name (`.env2`) and direnv's `.envrc` the same way (#1004).
        Some(ExclusionRule::EnvFile)
    } else if extension.is_some_and(|ext| {
        ["pem", "key", "p12", "pfx"]
            .iter()
            .any(|name| is_exact_name(ext, name))
    }) {
        Some(ExclusionRule::KeyOrCertificate)
    } else if !base.ends_with(".pub")
        && SSH_KEY_NAMES
            .iter()
            .any(|key| is_name_with_suffix(base, key))
    {
        // A key name with any suffix after a separator (`id_rsa.bak`, `id_ed25519_work`,
        // `id_rsa~`) or a joined digit (`id_rsa2`), but not the public key (`id_rsa.pub`).
        Some(ExclusionRule::SshKey)
    } else if is_exact_name(base, ".git-credentials")
        || dotted_parts(base).any(|part| part == "credential" || part == "credentials")
        || (base.contains("credential") && !has_source_extension)
    {
        // A dotted `credentials` part is the hard rule, as for `secret` (EM ruling on PR 928).
        Some(ExclusionRule::CredentialsFile)
    } else if is_exact_name(base, ".netrc") || is_exact_name(base, ".pypirc") {
        Some(ExclusionRule::PackageLogin)
    } else if is_exact_name(base, ".npmrc") || is_exact_name(base, ".yarnrc.yml") {
        Some(ExclusionRule::RegistryConfig)
    } else if dotted_parts(base).any(|part| part == "secret" || part == "secrets") {
        // A dotted `secret` or `secrets` part leaves the name out whatever the extension (#909).
        Some(ExclusionRule::DottedSecretPart)
    } else if base.contains("secret") && !has_source_extension {
        Some(ExclusionRule::SecretNamedFile)
    } else if dotted_parts(base).any(|part| part.contains("secret") || part.contains("credential"))
        || secret_first_part_with_config_role(base)
    {
        // Fail closed: the name may name a secret file and the rules cannot settle it.
        Some(ExclusionRule::UnsureSecretName)
    } else if separated_secret_name(base) {
        // `-` and `_` separate a name's words as a dot does (#935).
        Some(ExclusionRule::SeparatedSecretName)
    } else if !has_source_extension
        && names::words(base)
            .iter()
            .any(|w| is_one_of(KEY_OR_TOKEN_WORDS, w) || is_joined_qualified_word(w))
    {
        Some(ExclusionRule::KeyOrTokenNamedFile)
    } else if unsure_key_or_token_name(base) {
        Some(ExclusionRule::UnsureKeyOrTokenName)
    } else if has_source_extension && qualified_key_or_token_name(base) {
        // A qualifier before the word names a kind of key or token on a source file (#1004).
        Some(ExclusionRule::QualifiedKeyOrTokenName)
    } else if is_dotted_env_name(base) {
        // The `env` extension (`prod.env`, `app.env`; #1004) and its copies (`prod.env.bak`,
        // `app.env.local`; #1026), last so a name another rule knows keeps that rule's reason
        // (`secret.env` is a secret named file).
        Some(ExclusionRule::EnvFile)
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

/// Copy the entries of `from` into the folder `to`. `rel` is `from`'s path from the worktree
/// root ("" at the root). `folder` is the rule of a folder `from` is in or is, if any: every
/// entry below it is left out with that rule unless the job opts it in, and `to` is then created
/// only when something is copied into it, so nothing of a left-out folder reaches the copy
/// otherwise.
fn copy_dir(
    from: &Path,
    to: &Path,
    rel: &str,
    folder: Option<ExclusionRule>,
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
            // A link inside a left-out folder is left out with it (#935), by the same test as a
            // file below a folder that only holds a secret word.
            if let Some(rule) = folder.filter(|rule| folder_rule_leaves_out(*rule, name)) {
                if !keep_opted_in(&path, name, rule, options, counts) {
                    continue;
                }
            }
            if folder.is_some() {
                fs::create_dir_all(to)?;
            }
            copy_link(&source, &target)?;
        } else if kind.is_dir() {
            let skipped = name.is_some_and(|name| SKIPPED_DIRS.contains(&name));
            if skipped {
                continue;
            }
            // A folder inside a folder that leaves out everything keeps the outer rule; below a
            // folder that only holds a secret word, the inner folder's own rule wins when it has
            // one. A folder name that is not valid text cannot be checked, so its files stay out
            // (#935, fail closed).
            let rule = match folder {
                Some(outer) if !outer.is_weak_folder_rule() => Some(outer),
                _ => match name {
                    Some(name) => folder_rule(name),
                    None => Some(ExclusionRule::FolderNameNotText),
                }
                .or(folder),
            };
            if rule.is_none() {
                fs::create_dir(&target)?;
            }
            copy_dir(&source, &target, &path, rule, options, counts)?;
        } else if kind.is_file() {
            // A name that is not valid text cannot be checked, so it stays out as well. The
            // file's own rule comes first, then its folder's, then the hard link check.
            let rule = match name {
                Some(name) => exclusion_rule(name),
                None => Some(ExclusionRule::NameNotText),
            }
            .or(folder.filter(|rule| folder_rule_leaves_out(*rule, name)));
            let rule = match rule {
                Some(rule) => Some(rule),
                None if has_other_names(&entry.metadata()?)? => Some(ExclusionRule::HardLink),
                None => None,
            };
            if let Some(rule) = rule {
                if !keep_opted_in(&path, name, rule, options, counts) {
                    continue;
                }
            }
            if folder.is_some() {
                fs::create_dir_all(to)?;
            }
            fs::copy(&source, &target)?;
            counts.files += 1;
        }
    }
    Ok(())
}

/// For an entry a rule leaves out: whether the job opted it in (it is copied, and the record
/// says so) or not (it is named as left out).
fn keep_opted_in(
    path: &str,
    name: Option<&str>,
    rule: ExclusionRule,
    options: &CopyOptions,
    counts: &mut Counts,
) -> bool {
    let hits = name.map_or_else(Vec::new, |name| options.opts_in(path, name));
    for hit in &hits {
        counts.matched[*hit] = true;
    }
    let file = LeftOutFile {
        path: path.to_string(),
        rule,
    };
    if hits.is_empty() {
        counts.left_out.push(file);
        false
    } else {
        counts.opted_in.push(file);
        true
    }
}

/// Whether the regular file `meta` describes has more than one name (a hard link, #935). Its
/// other name may be a secret file, in the worktree or outside it, and the copy cannot see it.
#[cfg(unix)]
fn has_other_names(meta: &fs::Metadata) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(meta.nlink() > 1)
}

/// Without a portable way to count a file's names the copy cannot tell a hard link to a secret
/// from a plain file, so it refuses (#935, fail closed).
#[cfg(not(unix))]
fn has_other_names(_meta: &fs::Metadata) -> io::Result<bool> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "The container copy cannot count a file's names on this platform, so it cannot tell a \
         hard link to a secret file from a plain file and copies nothing.",
    ))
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

#[cfg(test)]
#[path = "copy_form_tests.rs"]
mod form_tests;

#[cfg(test)]
#[path = "copy_bypass_tests.rs"]
mod bypass_tests;

#[cfg(test)]
#[path = "copy_neighbour_tests.rs"]
mod neighbour_tests;

#[cfg(test)]
#[path = "copy_reading_cost_tests.rs"]
mod reading_cost_tests;

#[cfg(test)]
#[path = "copy_followup_tests.rs"]
mod followup_tests;

#[cfg(test)]
#[path = "copy_name_gap_tests.rs"]
mod name_gap_tests;

#[cfg(test)]
#[path = "copy_review_tests.rs"]
mod review_tests;
