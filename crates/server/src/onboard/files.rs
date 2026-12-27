//! Local repo file reading: walks a working tree, prunes noise, and returns auditable files —
//! both code (full treatment: stack detection, architectural checkers, AI review) and
//! non-code human-authored text/config where a committed secret is just as real a finding
//! (`.env*`, `.yaml`/`.json`/`.toml`, `.conf`/`.properties`, key material, dotfiles), and the
//! hand-written templates, HTML, build runners, Markdown and stylesheets ([`text_kind`]): every
//! hand-written file is inspected and every inspected file is billed. A file that declares itself
//! generated is the one exception ([`header_declares_generated`]). See
//! `is_admissible_text` for the admission policy and why broadening it doesn't create noise
//! elsewhere.

use super::scope::RepoScope;

#[path = "walk_name.rs"]
mod walk_name;
use walk_name::WalkName;

/// Safety net for pathological monorepos so one scan can't exhaust memory. This
/// is NOT a per-scan window that rotates: a single tarball download covers the
/// WHOLE repo, and only a repo with more than this many auditable files is
/// truncated (and the report says so). Normal repos are fully scanned.
pub(crate) const HARD_CAP_FILES: usize = 20_000;
/// The reason a file with a line longer than the room's read page is not read ("has a line longer
/// than 100 KB"), from the room's own page limit so the two never differ.
pub fn long_line_label() -> String {
    // In the base sizes are printed in (1 KB = 1,024 bytes), rounded down, so a file shown with
    // this reason really has a line longer than the number printed.
    format!(
        "has a line longer than {} KB",
        crate::ai_audit::agent_finder::room::MAX_READ_LINE_BYTES / 1024
    )
}

/// The reason a TOML file nested too deep to parse safely is not read (#990): "nested more than
/// 32 levels deep, too deep to read safely", from the guard's own limit so the two never differ.
pub fn too_deep_label() -> String {
    camerata_ai_detect::toml_guard::too_deep_label()
}

/// Whether the engine parses this file as TOML (`Cargo.toml`, `pyproject.toml`,
/// `supabase/config.toml`, `.camerata/*.toml`, any other `.toml`), so the walk measures its
/// nesting before admitting it.
pub(crate) fn is_toml_path(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("toml"))
}

/// The file types the inspection reads, as the method text and the workbook's About sheet state
/// them. Built from the lists that admit them ([`MARKUP_EXTS`], [`BUILD_BASENAMES`], [`DOCS_EXTS`],
/// [`DOCS_BASENAMES`], [`STYLES_EXTS`]), so the sentence names exactly what is admitted and no
/// more.
pub fn inspected_types() -> String {
    let exts = |list: &[&str]| {
        join_with_and(
            list.iter()
                .map(|e| format!(".{e}"))
                .collect::<Vec<_>>()
                .as_slice(),
        )
    };
    let mut runners: Vec<String> = Vec::new();
    for name in BUILD_BASENAMES {
        if !runners.iter().any(|r| r.eq_ignore_ascii_case(name)) {
            runners.push((*name).to_string());
        }
    }
    let docs_names: Vec<String> = DOCS_BASENAMES.iter().map(|n| n.to_string()).collect();
    format!(
        "code and configuration, HTML and server-side templates ({}), build-runner files ({}), \
         Markdown documentation ({}), documentation files with no extension ({}) and stylesheets \
         ({})",
        exts(MARKUP_EXTS),
        join_with_and(&runners),
        exts(DOCS_EXTS),
        join_with_and(&docs_names),
        exts(STYLES_EXTS),
    )
}

/// "a", "a and b", "a, b and c".
pub(crate) fn join_with_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The method text's sentence on what the inspection reads and the one exception to "everything
/// read is billed".
///
/// `searched` is what the secret checks did over build output, vendored code and lockfiles in this
/// run, from `SkippedTotals::secret_only`: `None` when they did not run (the security floor was
/// off, or a recheck could not run them), `Some(met_any)` when they ran. The sentence claims a
/// search only when one ran, points to Coverage only when the run met any such file, and says
/// plainly otherwise.
pub fn inspected_types_sentence(searched: Option<bool>) -> String {
    let pruned = match searched {
        Some(true) => {
            "Build output, vendored code and lockfiles are not read or counted; Coverage states how \
             many of them the pattern checks for secrets searched."
        }
        Some(false) => {
            "Build output, vendored code and lockfiles are not read or counted; the secret search \
             met none of them in this run."
        }
        None => {
            "Build output, vendored code and lockfiles are not read or counted, and were not \
             searched for secrets in this run."
        }
    };
    format!(
        "The inspection reads {}. A file that declares itself generated in a \
         comment near its top is listed under Coverage as {}. {pruned} A file of \
         a type not inspected yet is listed under Coverage as not read.",
        inspected_types(),
        generated_label()
    )
}

/// The reason a file that declares itself generated is not read, as Coverage, `camerata count` and
/// the pre-start check state it. One phrase, so no surface words it differently.
pub fn generated_label() -> String {
    camerata_api_types::audit::GENERATED_FILES_LABEL.to_string()
}

/// The reason for a generated file the secret checks did not search (the floor was off, the file
/// is over the secret search ceiling, or it is not text).
pub fn generated_unsearched_label() -> String {
    camerata_api_types::audit::GENERATED_UNSEARCHED_LABEL.to_string()
}

/// The reason a symbolic link is not read, as Coverage states it. What it points to (a file, a
/// folder, or nothing) is not read through it; a target inside the repository is read under its
/// own name.
pub fn symlink_label() -> String {
    "a symbolic link; what it points to is not read through it".to_string()
}

/// The reason a Git submodule is listed as not read, as Coverage states it: its folder holds no
/// file, so the inspection never saw the code.
pub fn submodule_label() -> String {
    "a Git submodule that was not fetched; none of its files were read".to_string()
}

/// The reason a tracked file with a name that is not UTF-8 text is not read, as Coverage states
/// it. Only the name is wrong; the file's contents were never looked at.
pub fn name_not_text_label() -> String {
    "a file name that is not UTF-8 text; the file is not read".to_string()
}

/// Files larger than this are not read for the inspection. An admitted text file over it (and not
/// excluded by agreement) is a pre-start warning, never a refusal, and is listed under Coverage;
/// the secret checks still search it up to [`MAX_SECRET_SCAN_BYTES`].
pub(crate) const MAX_FILE_BYTES: usize = 1024 * 1024;

/// The largest file whose contents the secret checks search when it is over [`MAX_FILE_BYTES`]
/// (20 MB). Such a file is still not read for the inspection, billed or counted; only the
/// secret-shaped floor rules look inside it. Over this, only its file name is checked.
pub(crate) const MAX_SECRET_SCAN_BYTES: usize = 20 * 1024 * 1024;

/// The secret search ceiling as a client reads it ("20 MB"), taken from [`MAX_SECRET_SCAN_BYTES`].
pub fn secret_scan_label() -> String {
    format!("{} MB", MAX_SECRET_SCAN_BYTES / (1024 * 1024))
}

/// The most bytes the secret search opens in over-limit files in ONE run, all repos together.
/// Each such file is at most [`MAX_SECRET_SCAN_BYTES`] (20 MB), but there is no cap on how many
/// there are, so a repo of data dumps could make the floor read gigabytes one file after another.
/// 200 MB is ten files of the ceiling size, or hundreds of ordinary 1 to 5 MB bundles and
/// fixtures: far above what real source repos hold, read one file at a time. Files are searched in path order (repos in the run's order); a file that does not fit
/// in what is left is NOT searched, only checked by name, and is reported as "not searched for
/// secrets" wherever over-limit files are reported.
pub(crate) const MAX_SECRET_SEARCH_TOTAL_BYTES: u64 = 200 * 1024 * 1024;

/// The secret search budget as a client reads it ("200 MB").
pub fn secret_search_budget_label() -> String {
    format!("{} MB", MAX_SECRET_SEARCH_TOTAL_BYTES / (1024 * 1024))
}

/// Split `candidates` (over-limit files the secret search could open) into those that fit in the
/// run's remaining budget and those that do not, in path order. `used` is the bytes the run has
/// already spent; it grows by each file that fits. A file that exactly fills what is left fits;
/// a file that does not fit is skipped and a later, smaller one may still fit. Pure.
pub(crate) fn plan_secret_search(
    candidates: &[String],
    sizes: &std::collections::HashMap<String, u64>,
    used: &mut u64,
    budget: u64,
) -> (Vec<String>, Vec<String>) {
    let mut ordered: Vec<&String> = candidates.iter().collect();
    ordered.sort();
    let (mut searched, mut over_budget) = (Vec::new(), Vec::new());
    for rel in ordered {
        let size = sizes.get(rel).copied().unwrap_or(0);
        if used.saturating_add(size) <= budget {
            *used += size;
            searched.push(rel.clone());
        } else {
            over_budget.push(rel.clone());
        }
    }
    (searched, over_budget)
}

/// What reading one file for the secret checks gave.
#[derive(Debug, PartialEq, Eq)]
pub enum SecretRead {
    /// The file's text.
    Text(String),
    /// More than [`MAX_SECRET_SCAN_BYTES`] bytes: the file grew after the walk measured it. Only
    /// its name is checked, like any file over the ceiling.
    OverCeiling,
    /// Unreadable, or not text this scan can decode (UTF-8, or UTF-16 with a byte order mark).
    NotText,
}

/// Whether `full` is a regular file reached with no symbolic link on the way: each component of
/// its path under `root`, the file included, is looked at with `symlink_metadata` (which does not
/// follow a link), and none may be a link. `root` is taken as given, so a repository that sits
/// under a linked folder is fine. No real path is compared, so a spelling that differs from the
/// disk only in case or in Unicode form (macOS) is still the same file. A missing file, or a path
/// not under `root`, is not one. Every reader that opens a repository file by path asks this first.
pub(crate) fn is_regular_file_inside(root: &std::path::Path, full: &std::path::Path) -> bool {
    let Ok(rel) = full.strip_prefix(root) else {
        return false;
    };
    let mut at = root.to_path_buf();
    let mut last = None;
    for part in rel.components() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return false,
            Ok(meta) => last = Some(meta),
            Err(_) => return false,
        }
    }
    last.is_some_and(|meta| meta.file_type().is_file())
}

/// Read `rel` under `root` for the secret checks only. At most [`MAX_SECRET_SCAN_BYTES`] + 1 bytes
/// are read, so a file that grew after the walk cannot be pulled whole into memory. The caller
/// holds one file at a time.
pub fn read_for_secret_search(root: &std::path::Path, rel: &str) -> SecretRead {
    use std::io::Read;
    let full = root.join(rel);
    // Never through a link: it may point outside the repository.
    if !is_regular_file_inside(root, &full) {
        return SecretRead::NotText;
    }
    let Ok(file) = std::fs::File::open(&full) else {
        return SecretRead::NotText;
    };
    let mut bytes = Vec::new();
    if file
        .take(MAX_SECRET_SCAN_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return SecretRead::NotText;
    }
    if bytes.len() > MAX_SECRET_SCAN_BYTES {
        return SecretRead::OverCeiling;
    }
    match decode_text(&bytes) {
        Some(text) => SecretRead::Text(text),
        None => SecretRead::NotText,
    }
}

/// Open the dependency files the walk named for AI detection only
/// ([`ExtractedRepo::ai_detection_only`]) and return their text, by path, for
/// `propose::detect_stack_with_ai_manifests` (#370). Called by stack detection and nothing else,
/// so `camerata count` and the pre-start check never open them. A file that is gone, is reached
/// through a link, has grown past [`MAX_FILE_BYTES`] or is not text is left out.
pub fn read_for_ai_detection(root: &std::path::Path, paths: &[String]) -> Vec<(String, String)> {
    use std::io::Read;
    paths
        .iter()
        .filter_map(|rel| {
            let full = root.join(rel);
            // Never through a link: it may point outside the repository.
            if !is_regular_file_inside(root, &full) {
                return None;
            }
            let mut bytes = Vec::new();
            std::fs::File::open(&full)
                .ok()?
                .take(MAX_FILE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() > MAX_FILE_BYTES {
                return None;
            }
            Some((rel.clone(), decode_text(&bytes)?))
        })
        .collect()
}

/// The read limit as a client reads it ("1 MB"), taken from [`MAX_FILE_BYTES`] so a message,
/// a label and a test never state a number the engine does not apply.
pub fn max_file_label() -> String {
    format!("{} MB", MAX_FILE_BYTES / (1024 * 1024))
}

/// Extensions worth auditing (source + config text). Keeps the scan off images,
/// lockfiles, and binaries.
const CODE_EXTS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts", "py", "go", "java", "rb", "php",
    "cs", "sql", "toml", "yaml", "yml", "json", "sh", "env", "cfg", "ini", "tf", "kt", "swift",
    "c", "cpp", "h",
    // IaC: Terragrunt/Packer HCL, Azure Bicep (Terraform `.tf` is already above).
    "hcl", "bicep",
    // Dart (Flutter): hand-written source, and `lib/firebase_options.dart` is where a Flutter
    // app's Firebase `apiKey` lives. Generated Dart is pruned by `NOISE_SUFFIXES`.
    "dart",
    // Firebase Security Rules (`firestore.rules`, `storage.rules`, and any `.rules` file
    // `firebase.json` names). Other tools also use `.rules` (udev, Prometheus alerting, Snort);
    // those are admitted as config text and ignored by the Firebase checker, which recognises a
    // Firebase rules file by its `service` header, never by its name. Admitted by extension, not
    // by the two default basenames, because `firebase.json` may point at any file.
    "rules",
    // H8: build and script source the walk used to drop unseen. Gradle build scripts (Groovy and
    // Kotlin) hold signing passwords and repository tokens; Scala, C++ headers and PowerShell and
    // batch scripts are hand-written source and a common home of inline credentials.
    "gradle", "kts", "scala", "cc", "hpp", "ps1", "bat",
    // H8: single-file components. Their `<script>` is source code the model never saw while they
    // were only reference text for the dead-code rule (which still reads them: the architectural
    // tier is handed the audited files and the reference list together).
    "vue", "svelte", "astro",
    // #1735: a Prisma schema is where such an app declares its tables, and the database rules read
    // it. Its connection address is a place for a committed password.
    "prisma",
];

/// Extensionless basenames that still carry stack/CI signal and must be extracted so
/// detection can see them (e.g. a Jenkins pipeline). Without this they'd be dropped as
/// "no code extension" and the CI/CD domain would never be detected from them.
const CODE_BASENAMES: &[&str] = &["Jenkinsfile", "Dockerfile"];

/// Extensions that are not "code" in the AST/style sense, but are human-authored config/text
/// files where a committed secret is exactly as real a finding as it is in a `.env`:
/// connection strings in `.properties`/`.conf` files, PEM/PKCS12/JKS key material, and plain
/// `.txt` notes (a `credentials.txt` committed by accident is precisely the mistake this list
/// exists to catch). Deliberately does NOT include anything already covered by `CODE_EXTS`.
///
/// This list feeds `is_admissible_text` — see that function's doc for why admitting these
/// extensions into the file list doesn't create noise on the architectural/style rules or the
/// scan-tool previews: those consumers already self-scope by their own file-type interest.
const CONFIG_TEXT_EXTS: &[&str] = &[
    "conf",
    "properties",
    "txt",
    "pem",
    "crt",
    "cert",
    "p12",
    "pfx",
    "jks",
    "keystore",
    "pgpass",
    // Apple property lists: `GoogleService-Info.plist` carries the iOS Firebase `API_KEY`, and
    // real committed credentials land in plists.
    "plist",
    // H8: secret-bearing files the walk used to drop unseen. A `.key` is a private key by
    // convention (the secret-file rule names the extension); `.tfvars` and `.tfstate` hold
    // Terraform variables and state, which carry credentials in clear; `.p8` is an Apple signing
    // key; `.xml` and `.config` hold connection strings and API keys (`web.config`, Maven
    // `settings.xml`, Android resources); a notebook's outputs keep whatever was printed.
    "key",
    "tfvars",
    "tfstate",
    "p8",
    "xml",
    "config",
    "ipynb",
];

/// Extensionless file names that hold credentials, admitted by name because they have no
/// extension to match (H8): the AWS shared credentials file, a kubeconfig, and the default SSH
/// private key names with any suffix (`id_rsa_deploy`). A public key (`id_rsa.pub`) has an
/// extension and is not one of these.
fn is_credential_basename(basename: &str) -> bool {
    const PRIVATE_KEY_PREFIXES: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
    basename == "credentials"
        || basename == "kubeconfig"
        || PRIVATE_KEY_PREFIXES.iter().any(|p| basename.starts_with(p))
}

/// Directory names that are build output, dependency trees, caches, or tool state — pure
/// noise for an architecture audit, and the bulk of a repo's bytes/tokens. A real consumer
/// found 14 of 25 MB of one monorepo was `.turbo/cache` manifests + lockfiles; scanning
/// that is paying to audit generated artifacts. Matched on ANY path segment, so
/// `apps/web/node_modules/...` and `node_modules/...` both prune. Extend per-project via
/// the `CAMERATA_SCAN_EXCLUDE_DIRS` env (comma-separated extra dir names).
///
/// `bin` is deliberately NOT here. It is pruned only as .NET build output (`bin/Debug`,
/// `bin/Release`, see [`DOTNET_BUILD_CONFIGS`]), because a bare `bin` is also where Rust keeps
/// its binary targets (`src/bin/*.rs`) and where Node and shell projects keep their executable
/// scripts, which are hand-written source and, in a shell script, a very common place for a
/// committed credential.
const NOISE_DIRS: &[&str] = &[
    "node_modules",
    "bower_components",
    "jspm_packages",
    ".yarn",
    ".pnpm-store",
    ".git",
    ".svn",
    ".hg",
    "target",
    "dist",
    "build",
    "out",
    "obj",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".angular",
    ".expo",
    ".docusaurus",
    "storybook-static",
    ".turbo",
    ".cache",
    ".parcel-cache",
    ".serverless",
    "coverage",
    ".nyc_output",
    "vendor",
    "Pods",
    "DerivedData",
    ".dart_tool",
    // `firebase deploy` writes `hosting.<hash>.cache` here: a generated manifest, never source.
    ".firebase",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".tox",
    ".gradle",
    ".terraform",
    ".terragrunt-cache",
    ".idea",
    ".vscode",
    // Generated-code + test-artifact dirs (codegen output, snapshot fixtures).
    "generated",
    "__generated__",
    "__snapshots__",
    "node_modules.bin",
];

/// The build-configuration folders .NET writes under `bin/`, directly (`bin/Debug`) or under a
/// platform folder (`bin/x64/Debug`, `bin/Any CPU/Release`). A path with one of these anywhere
/// below a `bin` segment is compiler output and is pruned like `obj/`; any other `bin/` is
/// source.
const DOTNET_BUILD_CONFIGS: &[&str] = &["Debug", "Release"];

/// Generated / lock / vendored FILE basenames that carry no architectural signal but are
/// large (lockfiles are often the single biggest text files in a repo).
const NOISE_FILES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "packages.lock.json",
    "Cargo.lock",
    "composer.lock",
    "Gemfile.lock",
    "poetry.lock",
    "Pipfile.lock",
    "go.sum",
    "bun.lock",
    "deno.lock",
    "flake.lock",
];

/// The TOML dependency files the walk does not read for the inspection but a later stage parses
/// from disk (#990): the dependency scope's `Cargo.lock` and `poetry.lock` (`dep_scope`), the runtime
/// audit's `poetry.lock` and `uv.lock` (`runtime_audit::detect`), and the `Pipfile` it opens beside a
/// Python lockfile. Two are lockfile noise, `uv.lock` is a type nothing recognizes and `Pipfile`
/// a type not inspected yet, so none is admitted, and a text nested past the depth limit would be
/// refused there without a name. The walk checks each such file outside noise folders and names
/// it ([`ExtractedRepo::too_deep_on_disk`]); the stages name the rest themselves
/// (`ScanLedger::record_too_deep_read`). The admitted `.toml` files (`Cargo.toml`,
/// `pyproject.toml`) are checked where they are admitted.
pub(crate) const DISK_READ_TOML_FILES: &[&str] =
    &["Cargo.lock", "poetry.lock", "uv.lock", "Pipfile"];

/// The largest [`DISK_READ_TOML_FILES`] file the walk checks: the largest the runtime audit reads
/// (`runtime_audit::detect::MAX_FILE_BYTES`). The dependency scope reads up to
/// `dep_upgrade_groups::MAX_LOCKFILE_BYTES`; it names a larger one itself.
const MAX_DISK_TOML_CHECK_BYTES: u64 = 24 * 1024 * 1024;

/// Whether `basename` is a lockfile (one of [`NOISE_FILES`]).
pub(crate) fn is_lockfile_name(basename: &str) -> bool {
    NOISE_FILES.contains(&basename)
}

/// Lockfiles the walk names under another reason than noise, because their type is one nothing
/// reads yet: together with [`NOISE_FILES`], the names a lockfile goes by.
const OTHER_LOCKFILES: &[&str] = &[
    "uv.lock",
    "pdm.lock",
    "pixi.lock",
    "bun.lockb",
    "Podfile.lock",
    "Package.resolved",
    "Cartfile.resolved",
    "pubspec.lock",
    "mix.lock",
    "rebar.lock",
    "gradle.lockfile",
    "buildscript-gradle.lockfile",
    "paket.lock",
    "Chart.lock",
    "shard.lock",
    "stack.yaml.lock",
    "cabal.project.freeze",
    "conan.lock",
    "renv.lock",
    "devbox.lock",
    "gems.locked",
];

/// Whether `path` is a lockfile by its name, whichever way the walk leaves it out.
fn is_a_lockfile(path: &str) -> bool {
    let basename = path.rsplit('/').next().unwrap_or(path);
    is_lockfile_name(basename) || OTHER_LOCKFILES.contains(&basename)
}

/// Every name a lockfile goes by here.
#[cfg(test)]
pub(crate) fn all_lockfile_names() -> Vec<&'static str> {
    [NOISE_FILES, OTHER_LOCKFILES].concat()
}

/// The outermost folder of `path` that the walk never reads (`web/node_modules/`), with its closing
/// `/`. `None` for a file that is noise by its own name.
pub(crate) fn noise_folder(path: &str) -> Option<&str> {
    path.match_indices('/')
        .map(|(at, _)| &path[..=at])
        .find(|folder| {
            let folder = folder.trim_end_matches('/');
            // A name inside it, so a folder that is only named like a lockfile is not one of them.
            is_noise_path(&format!("{folder}/x"), &[])
        })
}

/// Generated-file suffixes: minified bundles, source maps, and codegen output. The codegen
/// patterns (`.gen.ts`, `.pb.go`, protobuf/relay/graphql/openapi output, etc.) are machine-
/// written from a schema — auditing them is paying to review code no human owns.
const NOISE_SUFFIXES: &[&str] = &[
    ".min.js",
    ".min.css",
    ".bundle.js",
    ".map",
    ".gen.ts",
    ".gen.tsx",
    ".gen.js",
    ".gen.go",
    ".gen.dart",
    ".generated.ts",
    ".generated.tsx",
    ".generated.js",
    ".generated.go",
    ".generated.cs",
    ".pb.go",
    ".pb.ts",
    ".pb.cc",
    ".pb.h",
    "_pb2.py",
    "_pb2.pyi",
    ".g.dart",
    ".freezed.dart",
    // build_runner outputs with a fixed suffix and no hand-written content: mockito, auto_route,
    // protobuf. `.config.dart` is deliberately absent (injectable generates it, but a hand-written
    // `env.config.dart` is common; excluding it would blind the secrets floor).
    ".mocks.dart",
    ".gr.dart",
    ".pb.dart",
    ".pbenum.dart",
    ".pbjson.dart",
    ".pbserver.dart",
];

/// The subset of [`NOISE_SUFFIXES`] and [`NOISE_DIRS`] that marks machine-written code which is
/// pruned from the audited list but still handed to the architectural tier as reference text:
/// codegen is often the only importer of hand-written files (TanStack Router's
/// `routeTree.gen.ts` imports every route). Minified bundles, source maps and protobuf output
/// stay dropped.
const GENERATED_NOISE_SUFFIXES: &[&str] = &[
    ".gen.ts",
    ".gen.tsx",
    ".gen.js",
    ".generated.ts",
    ".generated.tsx",
    ".generated.js",
];
const GENERATED_NOISE_DIRS: &[&str] = &["generated", "__generated__"];

/// GitHub's workflow dependency lockfile. It fixes the steps it lists to a commit, so
/// CICD-PIN-THIRD-PARTY-ACTIONS-1 can only be judged with this file next to the workflows. It is
/// YAML in spite of its name.
const WORKFLOW_LOCKFILE: &str = ".github/workflows/actions.lock";

/// True if a path has a code extension (from `CODE_EXTS`), is a `CODE_BASENAMES` match or is the
/// [`WORKFLOW_LOCKFILE`] of the repository (or of a project folder in it).
pub(crate) fn has_code_ext(path: &str) -> bool {
    if path
        .strip_suffix(WORKFLOW_LOCKFILE)
        .is_some_and(|before| before.is_empty() || before.ends_with('/'))
    {
        return true;
    }
    let basename = path.rsplit('/').next().unwrap_or(path);
    if CODE_BASENAMES
        .iter()
        .any(|b| basename == *b || basename.starts_with(b))
    {
        return true;
    }
    match path.rsplit_once('.') {
        Some((_, ext)) => CODE_EXTS.contains(&ext.to_ascii_lowercase().as_str()),
        None => false,
    }
}

/// True for the settings file of the Supabase command line tool, in every format it reads:
/// `config.toml`, `config.json` or `config.jsonc` in a folder named `supabase` at any depth. The
/// tool writes `config.jsonc` for a new project since version 3.4.0 (#1638). Named on its own
/// because `.jsonc` is not an admitted extension.
pub(crate) fn is_supabase_settings(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    matches!(
        parts.next(),
        Some("config.toml" | "config.json" | "config.jsonc")
    ) && parts.next() == Some("supabase")
}

/// True when `path` should be admitted into the scanned file list AT ALL: it's `has_code_ext`
/// (full treatment), a [`text_kind`] (template, HTML, build runner, Markdown, stylesheet, V1 item
/// 32), a `CONFIG_TEXT_EXTS` match, or a dotfile (basename starts with `.`).
///
/// This is the general fix for a structural gap: `has_code_ext` extracts a path's extension
/// by splitting on the LAST `.`, which mishandles the entire class of Unix dotfiles that
/// encode a variant as a second dot-segment — `.env.production`'s "extension" by that scheme
/// is `production`, not `env`, so it (and `.env.local`, `.env.staging`, `.npmrc`, `.netrc`,
/// `.pgpass`, ...) was silently dropped before a single byte of its content was ever read.
/// Real-world committed-secret incidents concentrate in exactly this file class (dotenv
/// variants, npm/netrc/pgpass credential files), which is why ANY dotfile is admitted here —
/// gated only by the existing noise/size/UTF-8 checks the caller already applies, so a stray
/// `.DS_Store` or oversized dotfile is still dropped exactly like any other file.
///
/// A `CONFIG_TEXT_EXTS`/dotfile admission does NOT widen anything else's scope: the
/// architectural/AST checkers (`camerata_checks::arch_checker`) only look at files matching
/// their own `interest_globs`, and the scan-tool previews (`scan_tools::run_scan_tools`) only
/// run a tool against extensions that tool itself recognizes — so a `.conf` or `.env.staging`
/// file admitted here is simply invisible to those, while remaining fully visible to the
/// deterministic secrets floor (`onboard::audit::AUDIT_RULES`, run over every admitted file
/// with no extension filter of its own — see `onboard::audit::audit_files`).
pub(crate) fn is_admissible_text(path: &str) -> bool {
    if has_code_ext(path) || text_kind(path).is_some() || is_supabase_settings(path) {
        return true;
    }
    let basename = path.rsplit('/').next().unwrap_or(path);
    if basename.starts_with('.') && basename.len() > 1 {
        return true;
    }
    // The extension of the file NAME, not of the whole path: `home/.aws/credentials` has a dot in
    // a directory, and splitting the path on its last dot read `aws/credentials` as an extension.
    match basename.rsplit_once('.') {
        Some((_, ext)) => CONFIG_TEXT_EXTS.contains(&ext.to_ascii_lowercase().as_str()),
        // Extensionless, non-dotfile basename. Deliberately NOT broadened to "any extensionless
        // file" (that would sweep up compiled binaries and other noise): `CODE_BASENAMES`
        // (checked above via `has_code_ext`) and `is_credential_basename` are the explicit
        // opt-in lists for this narrower case.
        None => is_credential_basename(basename),
    }
}

/// The kinds of hand-written text that are inspected as well as code (V1 item 32): every
/// hand-written file is inspected and every inspected file is billed. Each kind names the rules
/// it receives in `scan_routing`, so a README is never judged against code rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextKind {
    /// Server-side templates and HTML pages.
    Markup,
    /// Build-runner files (Makefile family, Procfile, Justfile).
    Build,
    /// Markdown and MDX documentation.
    Docs,
    /// CSS, SCSS and Less stylesheets.
    Styles,
}

/// Extensions of server-side templates and HTML.
const MARKUP_EXTS: &[&str] = &[
    "html", "htm", "ejs", "erb", "hbs", "pug", "njk", "j2", "jinja", "jinja2",
];
/// Extensions of Markdown documentation.
const DOCS_EXTS: &[&str] = &["md", "mdx"];
/// Well-known text files with no extension that count as docs (#996 item 3, owner ruling): the
/// one fixed list, matched on the file name with case ignored, so `LICENSE`, `License` and
/// `license` are all docs. A name with an extension is judged by its extension, and any other
/// extensionless name keeps its treatment (a script named `run` stays a type not recognized).
const DOCS_BASENAMES: &[&str] = &[
    "LICENSE",
    "LICENCE",
    "COPYING",
    "NOTICE",
    "AUTHORS",
    "CONTRIBUTORS",
    "CHANGELOG",
    "README",
];
/// Extensions of stylesheets.
const STYLES_EXTS: &[&str] = &["css", "scss", "less"];

/// Extensionless build-runner files, which also name the scripts and sources they run.
const BUILD_BASENAMES: &[&str] = &[
    "Makefile",
    "GNUmakefile",
    "makefile",
    "Procfile",
    "Justfile",
    "justfile",
];

/// Hand-written file types the inspection does NOT read yet (GitHub #338, "list now, inspect
/// later"): the single source of truth for them. An entry starting with `.` is an extension
/// (matched without case); any other entry is an exact file name. A file of one of these types is
/// not read, billed or searched for secrets, and is listed under "not read" with
/// [`not_inspected_label`] in `camerata count`, the pre-start check and Coverage, so "every
/// hand-written file is inspected or listed" holds. Noise folders and files, the project's
/// exclusion list and every admission list above win: a type here is only consulted for a file
/// that none of them reads or prunes. Admitting a type means moving it from here into an
/// admission list.
///
/// One narrow opening: a dependency file here that AI detection parses (`Pipfile`, `Gemfile`,
/// `Directory.Packages.props`, the .NET project files) is also named in
/// [`ExtractedRepo::ai_detection_only`], and stack detection opens it for AI detection alone
/// (#370). It is still not inspected, billed or counted. It keeps its listing.
pub(crate) const NOT_INSPECTED_TYPES: &[&str] = &[
    // .NET: Razor views and components, project and solution files, MSBuild includes, VB and F#.
    ".cshtml",
    ".razor",
    ".csproj",
    ".vbproj",
    ".fsproj",
    ".sln",
    ".props",
    ".targets",
    ".vb",
    ".fs",
    ".fsx",
    ".fsi",
    // Schemas: GraphQL, Protobuf and Thrift.
    ".graphql",
    ".gql",
    ".proto",
    ".thrift",
    // Stylesheets and templates outside the admitted ones.
    ".sass",
    ".styl",
    ".twig",
    ".liquid",
    ".haml",
    ".slim",
    ".mustache",
    // Docs and source in languages the inspection does not read yet.
    ".rst",
    ".lua",
    ".pl",
    ".pm",
    ".ex",
    ".exs",
    ".erl",
    ".hs",
    ".clj",
    ".groovy",
    ".r",
    ".m",
    ".mm",
    ".zsh",
    ".bash",
    ".psm1",
    ".cmake",
    ".nix",
    // C++ sources and headers the admitted list (c, cpp, h, cc, hpp) does not carry.
    ".cxx",
    ".hh",
    ".hxx",
    // .NET web and desktop markup and resources.
    ".aspx",
    ".ascx",
    ".master",
    ".xaml",
    ".resx",
    // Other templates and scripts.
    ".jsp",
    ".handlebars",
    ".phtml",
    ".cmd",
    // The Go module file (#862): read for stack detection only (`propose::
    // READ_FOR_FRAMEWORK_DETECTION`) and by the runtime audit for its `go` directive, so it is
    // listed with the versions-only reason, never as a file type not recognized.
    "go.mod",
    // Ruby and iOS build files.
    ".rake",
    ".gemspec",
    "Gemfile",
    "Rakefile",
    "Podfile",
    "Vagrantfile",
    "Brewfile",
    "Pipfile",
    // An sbt build definition: stack detection reads it for Spring (#996 item 2), so it is a
    // known type, listed as not inspected yet, never as a file type not recognized.
    "build.sbt",
    // Smart contract source (#855, #856): Solidity, Vyper, Move and Cairo. Listed under their own
    // reason, "Smart contract code (outside this inspection)" ([`SMART_CONTRACT_TYPES`]), never
    // as a type not inspected yet: smart contract auditing is outside this inspection.
    ".sol",
    ".vy",
    ".move",
    ".cairo",
];

/// The entries of [`NOT_INSPECTED_TYPES`] that are smart contract source (#855): listed with
/// [`smart_contract_label`] instead of [`not_inspected_label`]. Every one is in
/// [`NOT_INSPECTED_TYPES`] (`every_smart_contract_type_is_a_type_not_inspected`), so it is never
/// read, billed or searched for secrets.
pub(crate) const SMART_CONTRACT_TYPES: &[&str] = &[".sol", ".vy", ".move", ".cairo"];

/// Whether `path` is smart contract source ([`SMART_CONTRACT_TYPES`]).
pub(crate) fn is_smart_contract_type(path: &str) -> bool {
    SMART_CONTRACT_TYPES.contains(&type_key(path).as_str())
}

/// The reason a smart contract file is not read, as Coverage, `camerata count` and the pre-start
/// check state it.
pub fn smart_contract_label() -> String {
    camerata_api_types::audit::SMART_CONTRACT_LABEL.to_string()
}

/// [`smart_contract_label`] worded for a count in a list ("1 of smart contract code ...").
pub fn smart_contract_in_a_list() -> String {
    camerata_api_types::audit::SMART_CONTRACT_IN_A_LIST.to_string()
}

/// The reason a file of a type nothing reads or lists is not read (#855), as Coverage, `camerata
/// count` and the pre-start check state it. Never only the operator tally.
pub fn unrecognized_type_label() -> String {
    camerata_api_types::audit::UNRECOGNIZED_TYPE_LABEL.to_string()
}

/// [`unrecognized_type_label`] worded for a count in a list.
pub fn unrecognized_type_in_a_list() -> String {
    camerata_api_types::audit::UNRECOGNIZED_TYPE_IN_A_LIST.to_string()
}

/// Images, fonts, media, archives, office documents and binary data (#861): file types that are
/// not code, named under their own Not read group ([`binary_label`]) so "File type not
/// recognized" is left for types nobody has listed. Compiled code and packaged builds are code,
/// so they are not here: they are their own group ([`COMPILED_TYPES`], #996). Extensions with a
/// dot, matched without case
/// on the file's [`type_key`]. Consulted only for a file nothing else claims: the exclusion list,
/// the noise filter, every admission list and [`NOT_INSPECTED_TYPES`] win, and none of them holds
/// one of these (`no_binary_type_is_admitted_listed_or_noise`), so a binary key store (`.p12`,
/// `.jks`) stays admitted for the secret search. A text format that only looks like an asset
/// (`.svg`, which can carry script) is deliberately not here: it stays a type not recognized.
pub(crate) const BINARY_TYPES: &[&str] = &[
    // Images.
    ".png", ".jpg", ".jpeg", ".gif", ".bmp", ".ico", ".icns", ".webp", ".tif", ".tiff", ".psd",
    ".heic", ".heif", ".avif", // Fonts.
    ".woff", ".woff2", ".ttf", ".otf", ".eot", // Audio and video.
    ".mp3", ".m4a", ".wav", ".ogg", ".flac", ".mp4", ".webm", ".mov", ".avi", ".mkv",
    // Archives.
    ".zip", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".7z", ".rar", // Office documents.
    ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".odt", ".ods", ".odp",
    // Binary data.
    ".sqlite", ".sqlite3",
];

/// Compiled code and packaged builds (#996 item 1): code, so never in the "(not code)" group of
/// [`BINARY_TYPES`], and named under their own Not read group ([`compiled_label`]) so "File type
/// not recognized" is left for types nobody has listed. Never opened: their source is not in the
/// repository as text, so they are not read, billed or searched for secrets. Extensions with a
/// dot, matched without case on the file's [`type_key`], consulted only for a file nothing else
/// claims (`no_compiled_type_is_admitted_listed_noise_or_binary`).
pub(crate) const COMPILED_TYPES: &[&str] = &[
    ".exe", ".dll", ".so", ".dylib", ".class", ".pyc", ".wasm", ".bin", ".jar", ".war", ".ear",
];

/// Whether a file of type `type_key` (as [`type_key`] gives it) is one of [`COMPILED_TYPES`].
pub(crate) fn is_compiled_type_key(type_key: &str) -> bool {
    COMPILED_TYPES.contains(&type_key)
}

/// Whether `path` is compiled code or a packaged build ([`COMPILED_TYPES`]).
#[cfg(test)]
pub(crate) fn is_compiled_type(path: &str) -> bool {
    is_compiled_type_key(&type_key(path))
}

/// The reason compiled code or a packaged build is not read (#996), as Coverage, `camerata count`
/// and the pre-start check state it.
pub fn compiled_label() -> String {
    camerata_api_types::audit::COMPILED_BUILD_LABEL.to_string()
}

/// [`compiled_label`] worded for a count in a list ("2 of compiled code and packaged builds (not
/// source code)").
pub fn compiled_in_a_list() -> String {
    camerata_api_types::audit::COMPILED_BUILD_IN_A_LIST.to_string()
}

/// The Not read group a type of file nothing reads or lists is named under, in the order the
/// groups are listed: images, fonts and other binary files (#861), compiled code and packaged
/// builds (#996), then the types nobody has listed (#855).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotReadTypeGroup {
    /// [`BINARY_TYPES`].
    Binary,
    /// [`COMPILED_TYPES`].
    Compiled,
    /// Every other type nothing reads or lists.
    Unrecognized,
}

impl NotReadTypeGroup {
    /// The group of a type, as [`type_key`] gives it.
    pub fn of_type_key(type_key: &str) -> Self {
        if is_binary_type_key(type_key) {
            NotReadTypeGroup::Binary
        } else if is_compiled_type_key(type_key) {
            NotReadTypeGroup::Compiled
        } else {
            NotReadTypeGroup::Unrecognized
        }
    }

    /// The group's label, as Coverage, `camerata count` and the pre-start check state it.
    pub fn label(self) -> String {
        match self {
            NotReadTypeGroup::Binary => binary_label(),
            NotReadTypeGroup::Compiled => compiled_label(),
            NotReadTypeGroup::Unrecognized => unrecognized_type_label(),
        }
    }
}

/// Whether a file of type `type_key` (as [`type_key`] gives it) is one of [`BINARY_TYPES`].
pub(crate) fn is_binary_type_key(type_key: &str) -> bool {
    BINARY_TYPES.contains(&type_key)
}

/// Whether `path` is an image, a font or another binary file ([`BINARY_TYPES`]).
#[cfg(test)]
pub(crate) fn is_binary_type(path: &str) -> bool {
    is_binary_type_key(&type_key(path))
}

/// The reason an image, a font or another binary file is not read (#861), as Coverage, `camerata
/// count` and the pre-start check state it.
pub fn binary_label() -> String {
    camerata_api_types::audit::BINARY_FILE_LABEL.to_string()
}

/// [`binary_label`] worded for a count in a list ("2 of images, fonts and other binary files (not
/// code)").
pub fn binary_in_a_list() -> String {
    camerata_api_types::audit::BINARY_FILE_IN_A_LIST.to_string()
}

/// The files nothing reads or admits (`ExtractedRepo::unrecognized`), split by the Not read group
/// each is listed under ([`NotReadTypeGroup`]). Each in the order given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UnrecognizedSplit {
    /// Images, fonts and other binary files ([`BINARY_TYPES`], #861).
    pub binary: Vec<String>,
    /// Compiled code and packaged builds ([`COMPILED_TYPES`], #996).
    pub compiled: Vec<String>,
    /// The types nobody has listed (#855).
    pub unrecognized: Vec<String>,
}

/// `paths` (all files nothing reads or admits, `ExtractedRepo::unrecognized`) split by the group
/// each is listed under ([`UnrecognizedSplit`]). The one split every surface uses, as
/// [`split_not_inspected`] is for the listed types.
pub(crate) fn split_unrecognized(paths: &[String]) -> UnrecognizedSplit {
    let mut split = UnrecognizedSplit::default();
    for path in paths {
        let group = match NotReadTypeGroup::of_type_key(&type_key(path)) {
            NotReadTypeGroup::Binary => &mut split.binary,
            NotReadTypeGroup::Compiled => &mut split.compiled,
            NotReadTypeGroup::Unrecognized => &mut split.unrecognized,
        };
        group.push(path.clone());
    }
    split
}

/// One type of file nothing reads, as Coverage and the pre-start check name it, under its group:
/// "Images, fonts and other binary files (not code) (.png, 2 files)" for a [`BINARY_TYPES`] entry
/// (#861), "Compiled code and packaged builds (not source code) (.dll, 1 file)" for a
/// [`COMPILED_TYPES`] entry (#996), else "File type not recognized (.zzz, 2 files)".
pub fn not_read_type_line(extension: &str, files: usize) -> String {
    type_line_in_group(NotReadTypeGroup::of_type_key(extension), extension, files)
}

/// [`not_read_type_line`] for a type whose group was recorded, as a saved ledger holds it
/// (`scan_ledger::UnrecognizedTypeCount::group`).
pub fn type_line_in_group(group: NotReadTypeGroup, extension: &str, files: usize) -> String {
    format!(
        "{} ({extension}, {files} {})",
        group.label(),
        if files == 1 { "file" } else { "files" }
    )
}

/// `types` (type and count, as the walk tallies them) in group order ([`NotReadTypeGroup`]):
/// binary types first, then compiled types, then the types nobody has listed, each group keeping
/// the order given (#861, #996): the lines of one group are never split by another's.
pub(crate) fn types_in_group_order<T>(types: &mut [T], type_of: impl Fn(&T) -> &str) {
    types.sort_by_key(|t| NotReadTypeGroup::of_type_key(type_of(t)));
}

/// Whether `path` is a hand-written file of a type the inspection does not read yet
/// ([`NOT_INSPECTED_TYPES`]). Pure: it says nothing about noise or exclusions, which the walk
/// checks first.
pub(crate) fn is_not_inspected_type(path: &str) -> bool {
    let basename = path.rsplit('/').next().unwrap_or(path);
    let ext = match basename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => Some(ext.to_ascii_lowercase()),
        _ => None,
    };
    NOT_INSPECTED_TYPES
        .iter()
        .any(|entry| match entry.strip_prefix('.') {
            Some(want) => ext.as_deref() == Some(want),
            None => basename == *entry,
        })
}

/// The reason a file of a type not inspected yet is not read, as Coverage, `camerata count` and
/// the pre-start check state it.
pub fn not_inspected_label() -> String {
    camerata_api_types::audit::NOT_INSPECTED_TYPE_LABEL.to_string()
}

/// [`not_inspected_label`] worded for a count in a list ("2 of a file type not inspected yet").
pub fn not_inspected_in_a_list() -> String {
    camerata_api_types::audit::NOT_INSPECTED_TYPE_IN_A_LIST.to_string()
}

/// The reason for a file of a type not inspected yet that the engine still opens to read its
/// declared runtime or package versions.
pub fn not_inspected_versions_label() -> String {
    camerata_api_types::audit::NOT_INSPECTED_VERSIONS_LABEL.to_string()
}

/// [`not_inspected_versions_label`] worded for a count in a list.
pub fn not_inspected_versions_in_a_list() -> String {
    camerata_api_types::audit::NOT_INSPECTED_VERSIONS_IN_A_LIST.to_string()
}

/// Whether the engine opens this file, though its type is not inspected yet, to read its declared
/// runtime or package versions. The one home of the answer, and derived from the readers' own
/// lists (the runtime audit's `reader_for` and the dependency audit's manifest rules), so it
/// cannot drift from them. Meaningful only for a path [`is_not_inspected_type`] accepts.
pub(crate) fn is_versions_only_type(path: &str) -> bool {
    let basename = path.rsplit('/').next().unwrap_or(path);
    crate::runtime_audit::reads_declared_runtime(basename)
        || crate::dep_audit::reads_package_manifest(basename)
}

/// `paths` (all of a type not inspected yet) split by the reason each is listed with: the plain
/// label, the engine still opens it for declared versions, or smart contract code (#855). Each in
/// the order given.
pub(crate) fn split_not_inspected(paths: &[String]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (smart, rest): (Vec<String>, Vec<String>) = paths
        .iter()
        .cloned()
        .partition(|p| is_smart_contract_type(p));
    let (plain, versions) = rest.into_iter().partition(|p| !is_versions_only_type(p));
    (plain, versions, smart)
}

/// The type of a file as an operator reads it: its extension with a dot, lowercased (".cshtml"),
/// or the whole name when it has none ("Gemfile").
pub(crate) fn type_key(path: &str) -> String {
    let basename = path.rsplit('/').next().unwrap_or(path);
    match basename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!(".{}", ext.to_ascii_lowercase()),
        _ => basename.to_string(),
    }
}

/// `paths` counted by [`type_key`], most files first and then by name.
pub(crate) fn type_tally<'a>(paths: impl IntoIterator<Item = &'a String>) -> Vec<(String, usize)> {
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for path in paths {
        *counts.entry(type_key(path)).or_insert(0) += 1;
    }
    let mut out: Vec<(String, usize)> = counts.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// The [`TextKind`] of `path`, or `None` when it is code or config (not one of the kinds admitted
/// by item 32). The one list every reader uses: admission ([`is_admissible_text`]) and rule
/// routing (`scan_routing`) both ask this function.
pub fn text_kind(path: &str) -> Option<TextKind> {
    let basename = path.rsplit('/').next().unwrap_or(path);
    if BUILD_BASENAMES.contains(&basename) {
        return Some(TextKind::Build);
    }
    if DOCS_BASENAMES
        .iter()
        .any(|name| basename.eq_ignore_ascii_case(name))
    {
        return Some(TextKind::Docs);
    }
    let (stem, ext) = basename.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let ext = ext.to_ascii_lowercase();
    let ext = ext.as_str();
    if MARKUP_EXTS.contains(&ext) {
        Some(TextKind::Markup)
    } else if DOCS_EXTS.contains(&ext) {
        Some(TextKind::Docs)
    } else if STYLES_EXTS.contains(&ext) {
        Some(TextKind::Styles)
    } else {
        None
    }
}

/// Safety net for the reference list, separate from [`HARD_CAP_FILES`]. Hitting it marks the list
/// incomplete ([`ExtractedRepo::reference_truncated`]), which disables every rule that reasons
/// from absence, exactly like [`ExtractedRepo::truncated`].
pub(crate) const HARD_CAP_REFERENCE_FILES: usize = 20_000;

/// Collects reference text: generated code the audit admission pruned as noise, kept for the
/// dead-code rule (the file that imports a hand-written file is often generated).
struct ReferenceSink {
    files: Vec<(String, String)>,
    truncated: bool,
    cap: usize,
}

impl ReferenceSink {
    fn new(cap: usize) -> Self {
        Self {
            files: Vec::new(),
            truncated: false,
            cap,
        }
    }

    /// Take `rel` (read from `full`) as reference text: generated code that audit admission
    /// pruned ([`is_generated_only_noise`]). A file over the size limit or not valid UTF-8 is
    /// dropped; a list that is already full is marked truncated instead of growing.
    fn accept(&mut self, rel: &str, full: &std::path::Path) {
        if self.files.len() >= self.cap {
            self.truncated = true;
            return;
        }
        let too_big = std::fs::metadata(full)
            .map(|m| m.len() as usize > MAX_FILE_BYTES)
            .unwrap_or(true);
        if too_big {
            return;
        }
        if let Ok(content) = std::fs::read_to_string(full) {
            self.files.push((rel.to_string(), content));
        }
    }
}

/// The reserved filename prefix for every artifact Camerata itself writes into, or beside, a
/// scanned repository: the incremental scan cache, the scan ledger, the shared cargo target,
/// the provisioned virtualenv and the agent worktrees.
///
/// Declared as a PREFIX rather than an enumerated basename list on purpose. See
/// [`is_engine_artifact`] for why the enumerated form is the shape of the bug it fixes.
pub(crate) const ENGINE_ARTIFACT_PREFIX: &str = ".camerata-";

/// True when `path` names something CAMERATA ITSELF wrote into the scanned tree, at any depth.
///
/// # The defect this exists to prevent
///
/// On 2026-10-16 a hearth scan's audit digest went from 103,307 to 277,543 characters between
/// two runs of the SAME engine over the SAME commit, at 88 files both times and with
/// `files_excluded = 0`. The entire +174,236 was `.camerata-scan-cache.json`, which
/// `camerata_cli::inspect_cmd::manifest_cache_path` writes to the scanned repo's own root. So
/// roughly 63% of what the model was asked to audit was the engine's own prior findings, and
/// the run emitted a CRITICAL located at `.camerata-scan-cache.json:1778` — the engine
/// re-detecting a snippet quoted inside its own cache and ranking it at queue position #1.
///
/// # Why this predicate, and not two more entries in [`NOISE_FILES`]
///
/// Nothing was wrong with either half of the collision that produced it:
///
/// - [`is_admissible_text`] admits ANY dotfile, deliberately, because `.env.production`,
///   `.npmrc`, `.netrc` and `.pgpass` are exactly where real committed-credential incidents
///   concentrate, and the extension-splitting scheme used to drop that whole class.
/// - The cache is reasonably a dotfile at the repo root.
///
/// The gap was that neither clause of [`is_noise_path`] could see it: not a lockfile basename,
/// not a generated suffix, no directory segment to match. Adding `.camerata-scan-cache.json`
/// and `.camerata-scan-ledger.json` to `NOISE_FILES` would close THIS instance and leave the
/// mechanism intact — the next engine-written artifact would be admitted exactly the same way,
/// and would again be found only by an external grader reading a shipped client report. A
/// prefix rule makes the namespace closed by construction, so a new artifact is excluded on
/// the day it is introduced rather than on the day someone remembers this function exists.
///
/// # Why segment-wise rather than basename-only
///
/// Three of the five are DIRECTORIES (`.camerata-shared-target`, `.camerata-venv`,
/// `.camerata-worktrees`). Matching only the basename would exclude the directory entry and
/// admit every file inside it, which for a shared cargo target or a provisioned virtualenv is
/// the larger problem by orders of magnitude.
pub(crate) fn is_engine_artifact(path: &str) -> bool {
    path.split('/')
        .any(|seg| seg.starts_with(ENGINE_ARTIFACT_PREFIX))
}

/// True when a path should be pruned BEFORE scanning: it is an artifact Camerata itself wrote
/// ([`is_engine_artifact`]), it lives under a build/dep/cache directory, or it is a lockfile /
/// minified bundle / source map. `extra_dirs` holds any project-specific dir names from
/// `CAMERATA_SCAN_EXCLUDE_DIRS`.
pub(crate) fn is_noise_path(path: &str, extra_dirs: &[String]) -> bool {
    noise_path(path, extra_dirs, false)
}

/// True when `path` is noise ONLY because it is generated code ([`GENERATED_NOISE_SUFFIXES`],
/// [`GENERATED_NOISE_DIRS`]): the same path under `node_modules/`, `dist/` or an excluded dir is
/// not, and neither is a minified bundle or a source map.
pub(crate) fn is_generated_only_noise(path: &str, extra_dirs: &[String]) -> bool {
    noise_path(path, extra_dirs, false) && !noise_path(path, extra_dirs, true)
}

fn noise_path(path: &str, extra_dirs: &[String], allow_generated: bool) -> bool {
    // Checked FIRST: the engine's own output is never audit input, regardless of what it is
    // named or where it sits. Cheapest check, and the one whose absence shipped a CRITICAL
    // finding about Camerata's own cache file to a client report.
    if is_engine_artifact(path) {
        return true;
    }
    let segments = path.split('/');
    let basename = path.rsplit('/').next().unwrap_or(path);
    if NOISE_FILES.contains(&basename) {
        return true;
    }
    let generated_suffix = |s: &&str| GENERATED_NOISE_SUFFIXES.contains(s);
    if NOISE_SUFFIXES
        .iter()
        .filter(|s| !(allow_generated && generated_suffix(s)))
        .any(|s| basename.ends_with(s))
    {
        return true;
    }
    let segs: Vec<&str> = segments.collect();
    segs.iter().enumerate().any(|(i, seg)| {
        extra_dirs.iter().any(|d| d == seg)
            || (NOISE_DIRS.contains(seg)
                && !(allow_generated && GENERATED_NOISE_DIRS.contains(seg)))
            || (*seg == "bin"
                && segs[i + 1..]
                    .iter()
                    .any(|next| DOTNET_BUILD_CONFIGS.contains(next)))
    })
}

/// Whether a folder name is one the walk never reads (build output, dependencies, caches, or a
/// folder named by `CAMERATA_SCAN_EXCLUDE_DIRS`).
pub(crate) fn is_noise_dir_name(name: &str) -> bool {
    NOISE_DIRS.contains(&name) || extra_exclude_dirs().iter().any(|d| d == name)
}

/// Parse the `CAMERATA_SCAN_EXCLUDE_DIRS` env (comma-separated) into extra dir names.
pub(crate) fn extra_exclude_dirs() -> Vec<String> {
    std::env::var("CAMERATA_SCAN_EXCLUDE_DIRS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// What `read_local_repo_files` pulled from a working tree: the auditable files, whether the file
/// cap was hit, and how many would-be-scannable files were pruned as noise (so the scan can
/// SHOW the filter doing its job — "1,583 scanned, 2,800 excluded as build/generated noise").
pub struct ExtractedRepo {
    /// The audited files: code and committed-secret-bearing config. This is what the AI digest,
    /// the secrets floor, stack detection and every other consumer read.
    pub files: Vec<(String, String)>,
    /// Reference text: generated code that audit admission pruned as noise
    /// ([`is_generated_only_noise`]). Hand-written HTML, templates, Markdown, stylesheets and
    /// build-runner files are inspected files now ([`text_kind`]) and are in `files`. This list
    /// is kept apart from `files` on purpose: nothing in it is read, billed or sent to a model.
    /// Only the architectural tier is handed `files` plus this list, and only when a rule that
    /// reasons from absence is armed (the file that imports a hand-written file is often
    /// generated).
    pub reference_files: Vec<(String, String)>,
    pub truncated: bool,
    /// The reference list hit [`HARD_CAP_REFERENCE_FILES`]: some reference text is missing.
    pub reference_truncated: bool,
    /// Admissible files NOT read because they exceed [`MAX_FILE_BYTES`], by path. Listed under
    /// Coverage in the report and `json/inspection.json`, so a skipped file is named, never silent.
    pub skipped_oversize: Vec<String>,
    /// The files in `skipped_oversize` that are not over [`MAX_SECRET_SCAN_BYTES`]: the floor
    /// opens each one, one at a time, for the secret checks only. Paths only, never contents.
    pub secret_searchable: Vec<String>,
    /// Admissible files NOT read because the walk had already admitted [`HARD_CAP_FILES`], by
    /// path. Non-empty exactly when `truncated` is true. Listed under Coverage like
    /// `skipped_oversize`.
    pub skipped_beyond_cap: Vec<String>,
    /// H9: admissible files NOT read because their bytes are not text this scan can decode
    /// (binary key stores, files in a legacy code page), by path. Named under Coverage, and the
    /// path-only floor rules still run over each, so a `.p12` is flagged by its name though it
    /// could not be read.
    pub skipped_unreadable: Vec<String>,
    /// Admissible files NOT read because a line is longer than the room's read page
    /// ([`long_line_label`]): the room could not show such a file in full. Treated like
    /// `skipped_oversize`: a pre-start warning, never a refusal.
    pub skipped_long_line: Vec<String>,
    /// The decoded text of each file in `skipped_long_line`, by path. Held for the deterministic
    /// floor's secret-shaped rules only (`audit::audit_long_line_secrets`): the file is not read,
    /// billed or counted, but a token or key inside it must still be found. Never persisted.
    pub long_line_contents: Vec<(String, String)>,
    /// Admissible TOML files NOT read because they nest deeper than the parsers can read on a
    /// runtime worker's stack ([`too_deep_label`], #990). Refused by name before any parser
    /// (stack detection, the dead code checker, the architecture config) sees the text, so a
    /// hostile manifest cannot abort the inspection; listed under Coverage.
    pub skipped_too_deep: Vec<String>,
    /// The text of each file in `skipped_too_deep`, by path, for the deterministic floor's
    /// secret-shaped rules only (pattern checks, no parser): never read for the inspection,
    /// billed, counted or persisted.
    pub too_deep_contents: Vec<(String, String)>,
    /// [`DISK_READ_TOML_FILES`] files outside noise folders nested past the TOML depth limit
    /// (#990): a later stage would refuse to parse them, so the walk names them as not read with
    /// the same reason as `skipped_too_deep` (and in the pre-start warning). Not admitted: a
    /// lockfile is still searched for secrets with the other lockfiles, a `Pipfile` or `uv.lock`
    /// no more than before. A `Pipfile` here is not also listed as a type not inspected yet.
    pub too_deep_on_disk: Vec<String>,
    /// The size in bytes of each file named in the three `skipped_*` lists, by path, so Coverage
    /// states how big the file was. Every skipped file the walk could measure is here.
    pub skipped_sizes: std::collections::HashMap<String, u64>,
    /// The file limit this walk applied: [`HARD_CAP_FILES`] in production.
    pub file_cap: usize,
    pub excluded_noise: usize,
    /// The paths behind `excluded_noise` (always the same length), so `camerata count` can size
    /// what the filter dropped without a second walk.
    pub excluded_noise_paths: Vec<String>,
    /// Every lockfile in the working tree, by path, whichever other list also names it: outside the
    /// folders that are never read, and never one excluded by agreement. Names only, for the
    /// reviewer, who is not shown one ([`super::left_out_names`]).
    pub lockfiles: Vec<String>,
    /// Files the project's exclusion list names ([`super::scope`]) that the run would otherwise
    /// have read: not read, not counted, listed by path under Coverage as "excluded by
    /// agreement". Their sizes are in `skipped_sizes`.
    pub excluded_by_agreement: Vec<String>,
    /// The entries of `excluded_by_agreement` that are submodules that were not fetched, not
    /// files. The key-value check leaves them out when it compares the list with a saved
    /// inspection's: an inspection saved before submodules were named (#1738) never listed one,
    /// and no file of theirs was there to read.
    pub excluded_submodules: Vec<String>,
    /// Admitted files that declare themselves generated ([`declares_generated`]): not read for
    /// the inspection, not billed, not counted, never sent to a model. The deterministic floor
    /// still searches each for secrets, and `camerata count` and the pre-start check list them
    /// with their lines. Their sizes are in `skipped_sizes`. The one exception to "every
    /// inspected file is billed": it does not reach dependencies, build output, lockfiles or
    /// files excluded by agreement.
    pub generated: Vec<String>,
    /// Hand-written files of a type the inspection does not read yet ([`NOT_INSPECTED_TYPES`]),
    /// by path: not read, billed or searched for secrets, and listed under "not read" with
    /// [`not_inspected_label`]. Never a noise path or a file excluded by agreement: those win.
    /// Their sizes are in `skipped_sizes`.
    pub not_inspected: Vec<String>,
    /// Dependency files of a type the inspection does not read that AI detection parses
    /// (`Pipfile`, `go.mod`, `Gemfile`, `build.sbt`, `deno.jsonc`, `.csproj`, `.fsproj`, `.vbproj`
    /// and `Directory.Packages.props`; `propose::is_ai_dependency_file`), by path (#370). Paths
    /// only: stack detection opens each with [`read_for_ai_detection`] and hands it to AI
    /// detection alone. Never inspected, billed, counted, searched for secrets or sent to a
    /// model. It stays listed where the walk lists it (`not_inspected` or the unclassified
    /// tally), so what an inspection reads and bills is unchanged, except a `Pipfile` nested past
    /// the TOML depth limit, which is listed in [`ExtractedRepo::too_deep_on_disk`] instead
    /// (#990). Never a noise path, a file excluded by agreement or one over [`MAX_FILE_BYTES`].
    pub ai_detection_only: Vec<String>,
    /// Symbolic links the walk met (a tracked one included), by path: never followed, so neither
    /// the file nor the folder a link points to is read, sized or counted through it. Listed under
    /// Coverage with [`symlink_label`], never dropped silently. A link the project's exclusion
    /// list names is in `excluded_by_agreement` instead, never here.
    pub symlinks: Vec<String>,
    /// Git submodules that were not fetched ([`super::submodules`]), by path: no file of theirs is
    /// there to read. Listed under Coverage with [`submodule_label`]. One the project's exclusion
    /// list names is in `excluded_by_agreement` instead.
    pub submodules: Vec<String>,
    /// Tracked paths whose name is not UTF-8 text, shown with each invalid byte as an uppercase
    /// hex escape (`caf\xE9.py`), so two different names never read the same: the file is not read. Listed under Coverage with [`name_not_text_label`].
    pub names_not_text: Vec<String>,
    /// Files neither admitted, listed, noise nor excluded, counted by type ([`type_key`]), most
    /// files first: the operator-only tally in `camerata count --json` that makes a new silent
    /// type visible on the first count. The tally itself is never shown to a client; the files
    /// are, by path in [`Self::unrecognized`] and by type in Coverage (#855).
    pub unclassified_types: Vec<(String, usize)>,
    /// The files behind [`Self::unclassified_types`], by path (#855): not read, billed or
    /// searched for secrets, and listed under "not read" with [`unrecognized_type_label`] in
    /// `camerata count`, the pre-start check and Coverage, so no type is only an operator tally.
    /// Their sizes are in `skipped_sizes`.
    pub unrecognized: Vec<String>,
    /// The indexes (into the project's list) of every pattern that matched at least one walked
    /// file, of any kind. A pattern in no repo's list of these matches nothing.
    pub matched_patterns: Vec<usize>,
    /// Files the inspection prunes as build output, dependencies or lockfiles
    /// ([`is_noise_path`]) that the secret checks still search ([`super::secret_only`]): generated
    /// by name or folder, vendored, lockfiles. Never read, billed or counted, never sent to a
    /// model, and never an agreed exclusion. Paths, classes and sizes only.
    pub secret_only: Vec<super::secret_only::SecretOnlyFile>,
    /// Files of those classes past [`super::secret_only::MAX_SECRET_ONLY_FILES`]: counted, not
    /// named, checked by name only.
    pub secret_only_unnamed: crate::scan_ledger::SecretOnlyTotals,
    /// Files of those classes the secret search would reach that the walk leaves out without
    /// naming them, because the project's exclusion list or `CAMERATA_SCAN_EXCLUDE_DIRS` names
    /// them (a file of these classes is never listed as excluded by agreement). The key-value
    /// check refuses on it when the saved inspection kept no class counts to compare
    /// (`key_values::backfill::WalkReach`). A count only.
    pub secret_only_left_out: usize,
    /// Why the repository's list of committed files could not be read, when the folder is a git
    /// repository whose index gitoxide could not read (#587). The walk still ran, but files a
    /// `.gitignore` hides were not added: the inspection says so in its coverage notes.
    pub git_read_failure: Option<String>,
}

/// A file the run cannot read because it is over [`MAX_FILE_BYTES`] and the project's exclusion
/// list does not name it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OverLimitFile {
    pub path: String,
    pub bytes: u64,
    /// Why it cannot be read: empty for the 1 MB file size limit, else [`long_line_label`] or
    /// [`too_deep_label`].
    #[serde(default)]
    pub reason: String,
    /// The path as an Excluded by agreement pattern writes it (`repo/path`, or `owner/repo/path`
    /// when another repo in the project has the same name). Filled by the preflight route.
    #[serde(default)]
    pub display: String,
}

impl ExtractedRepo {
    /// The admitted files over the read limit, with their sizes, in path order. A run with any
    /// still starts, with a warning (the operator may exclude each by agreement); `camerata count`
    /// and the desktop's pre-start check list them.
    pub fn over_limit_files(&self) -> Vec<OverLimitFile> {
        let mut out: Vec<OverLimitFile> = self
            .skipped_oversize
            .iter()
            .map(|path| OverLimitFile {
                path: path.clone(),
                bytes: self.skipped_sizes.get(path).copied().unwrap_or(0),
                display: String::new(),
                reason: String::new(),
            })
            .collect();
        out.extend(self.skipped_long_line.iter().map(|path| OverLimitFile {
            path: path.clone(),
            bytes: self.skipped_sizes.get(path).copied().unwrap_or(0),
            display: String::new(),
            reason: long_line_label(),
        }));
        out.extend(
            self.skipped_too_deep
                .iter()
                .chain(&self.too_deep_on_disk)
                .map(|path| OverLimitFile {
                    path: path.clone(),
                    bytes: self.skipped_sizes.get(path).copied().unwrap_or(0),
                    display: String::new(),
                    reason: too_deep_label(),
                }),
        );
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Put every list in path order. The directory walks list entries in whatever order the
    /// filesystem returns them (sorted on APFS, hash order on ext4), and everything downstream
    /// of this struct (the audit digest the model sees, finding order, which files survive a
    /// cap) would otherwise depend on that. Sorting here makes the same tree produce the same
    /// extraction on every filesystem.
    fn sorted(mut self) -> Self {
        self.files.sort_by(|a, b| a.0.cmp(&b.0));
        self.reference_files.sort_by(|a, b| a.0.cmp(&b.0));
        self.excluded_noise_paths.sort();
        self.lockfiles.sort();
        self.excluded_by_agreement.sort();
        self.excluded_submodules.sort();
        self.generated.sort();
        self.not_inspected.sort();
        self.unrecognized.sort();
        self.too_deep_on_disk.sort();
        self.ai_detection_only.sort();
        self.symlinks.sort();
        self.submodules.sort();
        self.names_not_text.sort();
        self.secret_only.sort_by(|a, b| a.path.cmp(&b.path));
        self
    }

    /// How many ADMITTED files are Camerata's own artifacts ([`is_engine_artifact`]).
    ///
    /// Must be zero. Non-zero means the engine is about to audit its own output, which is the
    /// 2026-10-16 defect (`.camerata-scan-cache.json` collected as source, 63% of the audit
    /// prompt). `is_noise_path` now excludes them, so this is the regression guard on that
    /// fix rather than a live counter — it is fed to the integrity gate's
    /// `engine_self_ingestion` family.
    ///
    /// Computed over the FINAL admitted list rather than counted at the collection sites, on
    /// purpose: there are two of those today and a third would silently miss a counter, while
    /// "what actually got through" is both the invariant we care about and impossible to
    /// bypass by adding a new collection path.
    pub fn engine_artifacts_admitted(&self) -> usize {
        self.files
            .iter()
            .filter(|(path, _)| is_engine_artifact(path))
            .count()
    }
}

/// Read a repo's auditable files from its LOCAL working tree — the local-first scan source.
///
/// When the directory is a git repo (`.git` exists) the walk is
/// [`ignore`](https://docs.rs/ignore)-powered: `.gitignore`, `.git/info/exclude`, and the
/// user's global gitignore are all honoured. A file that is gitignored is skipped; a file
/// that is committed but unignored (e.g. a tracked `.env`) is still scanned — which is
/// exactly correct. The noise denylist (`is_noise_path`) is applied on top as belt-and-
/// suspenders for any project that has not gitignored its build artefacts yet. The walk is
/// then UNIONED with the tracked file list, read from the index (see `git_tracked_files`), so
/// a file that is committed but
/// LATER added to `.gitignore` — a common real-world mistake, and the highest-value case of
/// all, since it's an already-leaked secret whose owner is actively (if unknowingly) hiding
/// the fix — is still scanned; the `ignore` crate has no concept of the git index, so on its
/// own it would treat "matches .gitignore" and "not tracked" as the same thing.
///
/// When the directory is NOT a git repo, the function falls back to the original iterative
/// DFS noise-denylist walk (same behaviour as before `ignore` was added) so that the
/// non-repo case is never broken.
///
/// Paths are relative to the repo root, forward-slashed. Synchronous (blocking IO) —
/// call via `tokio::task::spawn_blocking`.
pub fn read_local_repo_files(
    root: &std::path::Path,
    scope: &RepoScope,
) -> anyhow::Result<ExtractedRepo> {
    read_local_repo_files_capped(root, HARD_CAP_FILES, scope)
}

/// [`read_local_repo_files`] with the file limit as a parameter: [`HARD_CAP_FILES`] in
/// production, a small number in tests of what a repo past the limit reports.
pub(crate) fn read_local_repo_files_capped(
    root: &std::path::Path,
    cap: usize,
    scope: &RepoScope,
) -> anyhow::Result<ExtractedRepo> {
    // A folder that is gone, or a path that is not a folder, is a repo that could not be read.
    // Walking it would return no files and no error, which reads as an empty repo with nothing
    // wrong in it.
    if !root.is_dir() {
        anyhow::bail!(
            "the repository folder could not be read: it is not a folder on this machine"
        );
    }
    let extra_dirs = extra_exclude_dirs();
    if root.join(".git").exists() {
        read_local_repo_files_gitignore(root, &extra_dirs, cap, scope)
    } else {
        read_local_repo_files_noise_denylist(root, &extra_dirs, cap, scope)
    }
}

/// Where the walk puts each admissible (non-noise, auditable) file: read into `files`, or
/// named in `oversize` / `beyond_cap` when it is not read. Every admissible file lands in
/// exactly one of the three, so nothing the scan would have audited is dropped silently (H4).
struct AdmittedSink {
    cap: usize,
    files: Vec<(String, String)>,
    oversize: Vec<String>,
    secret_searchable: Vec<String>,
    beyond_cap: Vec<String>,
    unreadable: Vec<String>,
    long_line: Vec<String>,
    /// The decoded text of each `long_line` file, kept for the secrets floor only.
    long_line_contents: Vec<(String, String)>,
    /// TOML files nested past `camerata_ai_detect::toml_guard::MAX_TOML_NESTING` (#990).
    too_deep: Vec<String>,
    /// The decoded text of each `too_deep` file, kept for the secrets floor only.
    too_deep_contents: Vec<(String, String)>,
    /// Sizes of the files in `oversize`, `beyond_cap` and `unreadable`, by path.
    sizes: std::collections::HashMap<String, u64>,
}

impl AdmittedSink {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            files: Vec::new(),
            oversize: Vec::new(),
            secret_searchable: Vec::new(),
            beyond_cap: Vec::new(),
            unreadable: Vec::new(),
            long_line: Vec::new(),
            long_line_contents: Vec::new(),
            too_deep: Vec::new(),
            too_deep_contents: Vec::new(),
            sizes: std::collections::HashMap::new(),
        }
    }

    /// Admit `rel` (at `full`, `len` bytes on disk; `None` when the size could not be read,
    /// which skips it as before: an unreadable entry is not a file the walk can name honestly).
    /// Returns whether it was read into `files`.
    fn admit(&mut self, rel: String, full: &std::path::Path, len: Option<u64>) -> bool {
        let Some(len) = len else {
            return false;
        };
        if len as usize > MAX_FILE_BYTES {
            self.sizes.insert(rel.clone(), len);
            if len as usize <= MAX_SECRET_SCAN_BYTES {
                self.secret_searchable.push(rel.clone());
            }
            self.oversize.push(rel);
            return false;
        }
        if self.files.len() >= self.cap {
            self.sizes.insert(rel.clone(), len);
            self.beyond_cap.push(rel);
            return false;
        }
        // H9: a file that is not valid UTF-8 is decoded when it is UTF-16 with a byte order mark
        // (what Windows tools and SQL Server write), and otherwise named as unreadable. It is
        // never dropped without a trace.
        let Some(content) = std::fs::read(full).ok().and_then(|b| decode_text(&b)) else {
            self.sizes.insert(rel.clone(), len);
            self.unreadable.push(rel);
            return false;
        };
        // A line the room's Read page cannot carry means the file cannot be read in full: it is
        // named, not read for the inspection, and warned about like a file over the size limit.
        let longest = content.lines().map(str::len).max().unwrap_or(0);
        if longest > crate::ai_audit::agent_finder::room::MAX_READ_LINE_BYTES {
            self.sizes.insert(rel.clone(), len);
            self.long_line.push(rel.clone());
            self.long_line_contents.push((rel, content));
            return false;
        }
        // A TOML file nested deeper than its parsers can read on a runtime worker's stack is
        // refused by name before any of them sees it (#990): the parse would abort the process.
        // Named, not read for the inspection; the secret checks still search its text.
        if is_toml_path(&rel) && !camerata_ai_detect::toml_guard::within_limit(&content) {
            self.sizes.insert(rel.clone(), len);
            self.too_deep.push(rel.clone());
            self.too_deep_contents.push((rel, content));
            return false;
        }
        self.files.push((rel, content));
        true
    }

    fn truncated(&self) -> bool {
        !self.beyond_cap.is_empty()
    }
}

/// What a walked path is, for [`WalkSink::classify_inner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walked {
    /// A file on disk: read, listed or counted as its class says.
    File,
    /// A tracked path whose name is not UTF-8 text: never opened.
    NameNotText,
    /// A symbolic link: never opened, sized or followed.
    Link,
}

/// Everything a walk collects, and the ONE place a walked file is classified. The three walk
/// bodies (gitignore walk, tracked-file union, non-git DFS) each call [`WalkSink::classify`]
/// for every file they reach, so a rule about which files are read lives here and nowhere else.
struct WalkSink {
    extra_dirs: Vec<String>,
    scope: RepoScope,
    excluded_by_agreement: Vec<String>,
    excluded_submodules: Vec<String>,
    matched_patterns: std::collections::BTreeSet<usize>,
    admitted: AdmittedSink,
    excluded_noise_paths: Vec<String>,
    lockfiles: Vec<String>,
    reference: ReferenceSink,
    generated: Vec<String>,
    not_inspected: Vec<String>,
    ai_detection_only: Vec<String>,
    symlinks: Vec<String>,
    submodules: Vec<String>,
    names_not_text: Vec<String>,
    unclassified: std::collections::BTreeMap<String, usize>,
    unrecognized: Vec<String>,
    too_deep_on_disk: Vec<String>,
    secret_only: Vec<super::secret_only::SecretOnlyFile>,
    secret_only_unnamed: crate::scan_ledger::SecretOnlyTotals,
    secret_only_left_out: usize,
    git_read_failure: Option<String>,
}

impl WalkSink {
    fn new(extra_dirs: &[String], cap: usize, scope: &RepoScope) -> Self {
        Self {
            extra_dirs: extra_dirs.to_vec(),
            scope: scope.clone(),
            excluded_by_agreement: Vec::new(),
            excluded_submodules: Vec::new(),
            matched_patterns: std::collections::BTreeSet::new(),
            admitted: AdmittedSink::new(cap),
            excluded_noise_paths: Vec::new(),
            lockfiles: Vec::new(),
            reference: ReferenceSink::new(HARD_CAP_REFERENCE_FILES),
            generated: Vec::new(),
            not_inspected: Vec::new(),
            ai_detection_only: Vec::new(),
            symlinks: Vec::new(),
            submodules: Vec::new(),
            names_not_text: Vec::new(),
            unclassified: std::collections::BTreeMap::new(),
            unrecognized: Vec::new(),
            too_deep_on_disk: Vec::new(),
            secret_only: Vec::new(),
            secret_only_unnamed: crate::scan_ledger::SecretOnlyTotals::default(),
            secret_only_left_out: 0,
            git_read_failure: None,
        }
    }

    /// Whether `rel` lies in a folder the walk never reads.
    fn in_noise_folder(&self, rel: &str) -> bool {
        rel.rsplit_once('/')
            .is_some_and(|(folder, _)| is_noise_path(folder, &self.extra_dirs))
    }

    /// Name `rel` (at `full`) as too deep to read when it is a [`DISK_READ_TOML_FILES`] file
    /// nested past the TOML depth limit (#990), and say whether it was. Only a file outside noise
    /// folders: a stage that reads one inside names it itself. One that cannot be read as text,
    /// or is larger than any stage reads, is left as it was.
    fn too_deep_on_disk(&mut self, rel: &str, full: &std::path::Path) -> bool {
        let basename = rel.rsplit('/').next().unwrap_or(rel);
        if self.in_noise_folder(rel) || !DISK_READ_TOML_FILES.contains(&basename) {
            return false;
        }
        let Ok(meta) = std::fs::metadata(full) else {
            return false;
        };
        if !meta.is_file() || meta.len() > MAX_DISK_TOML_CHECK_BYTES {
            return false;
        }
        let Ok(text) = std::fs::read_to_string(full) else {
            return false;
        };
        if camerata_ai_detect::toml_guard::within_limit(&text) {
            return false;
        }
        self.admitted.sizes.insert(rel.to_string(), meta.len());
        self.too_deep_on_disk.push(rel.to_string());
        true
    }

    /// Name a noise file for the secret search ([`super::secret_only`]) when it is one the search
    /// reaches. Past the per-repository list limit the file is only counted. `len` is its size.
    fn secret_only(&mut self, rel: &str, len: impl FnOnce() -> Option<u64>) {
        // A folder the operator named in `CAMERATA_SCAN_EXCLUDE_DIRS` is never opened, only
        // counted when the search would have reached the file.
        if rel
            .split('/')
            .any(|seg| self.extra_dirs.iter().any(|d| d == seg))
        {
            if super::secret_only::class_of(rel, true).is_some() && len().is_some() {
                self.secret_only_left_out += 1;
            }
            return;
        }
        let Some(class) = super::secret_only::class_of(rel, true) else {
            return;
        };
        let Some(bytes) = len() else {
            return;
        };
        // Generated code the architectural check may be given as reference text.
        let reference = is_admissible_text(rel) && is_generated_only_noise(rel, &self.extra_dirs);
        let unnamed = bytes as usize > MAX_SECRET_SCAN_BYTES
            || self.secret_only.len() >= secret_only_list_limit();
        if unnamed {
            // Over the per-file ceiling or past the list limit: met, never opened, not named.
            let mut one = crate::scan_ledger::SecretOnlyTotals::default();
            match class {
                super::secret_only::SecretOnlyClass::Generated => one.generated.files = 1,
                super::secret_only::SecretOnlyClass::Vendored => one.vendored.files = 1,
                super::secret_only::SecretOnlyClass::Lockfile => one.lockfile.files = 1,
            }
            one.reference_files = usize::from(reference);
            self.secret_only_unnamed.add(one);
            return;
        }
        self.secret_only.push(super::secret_only::SecretOnlyFile {
            path: rel.to_string(),
            class,
            bytes,
            reference,
        });
    }

    /// Name a symbolic link as not read. It is never opened, sized or followed, so what it points
    /// to (a file in the repository, a folder, a file outside it, or nothing) is not read through
    /// it. The project's exclusion list decides first, as it does for every file (GitHub #357): a
    /// link it names, under an excluded folder or of an excluded file type, marks its pattern
    /// matched and is never listed as a link. It is listed as excluded by agreement (with no size)
    /// under the same file type rule as a file: only when its name is a type that is read or a
    /// type not inspected yet, so a `.png` link there is listed nowhere, as a `.png` file there
    /// is. Noise paths are left out, as for any file. It goes through [`Self::classify_inner`], the
    /// one place that decides, as [`Walked::Link`]. Every walk names a link through here, the
    /// three walk bodies and the `git ls-files` union alike.
    fn symlink(&mut self, rel: String) {
        self.classify_inner(rel, std::path::Path::new(""), || None, Walked::Link);
    }

    /// Name every submodule that was not fetched. `tracked` is what the index says, when there is
    /// one. The project's exclusion list decides first, as it does for a file.
    fn submodules(&mut self, root: &std::path::Path, tracked: Option<Vec<String>>) {
        for rel in super::submodules::not_fetched(root, tracked) {
            // A pattern for what is in the folder (`app/libs/shared/**`) excludes the folder.
            let mut hits = self.scope.matching(&rel);
            hits.extend(self.scope.matching(&format!("{rel}/any")));
            if hits.is_empty() {
                self.submodules.push(rel);
            } else {
                self.matched_patterns.extend(hits);
                self.excluded_submodules.push(rel.clone());
                self.excluded_by_agreement.push(rel);
            }
        }
    }

    /// Name a tracked path whose bytes are not UTF-8 (`rel` is its displayed form, invalid bytes
    /// as hex escapes) as not read, with its own reason ([`name_not_text_label`]): its contents
    /// were never looked at. It has no size. It gets the same checks as any file, on the displayed
    /// name: an agreed exclusion wins (and marks its pattern matched), noise and a type the
    /// inspection does not read are skipped like any other.
    fn not_utf8_name(&mut self, rel: String) {
        self.classify_inner(rel, std::path::Path::new(""), || None, Walked::NameNotText);
    }

    /// Classify `rel` (at `full`): counted as excluded noise, listed as generated, or admitted
    /// for reading. `len` is asked for only when the file is admissible; `None` (a
    /// size that cannot be read, or an entry that is gone) skips it.
    fn classify(&mut self, rel: String, full: &std::path::Path, len: impl FnOnce() -> Option<u64>) {
        self.classify_inner(rel, full, len, Walked::File);
    }

    /// [`Self::classify`], and the one body behind it. `walked` says what `rel` is: a file, a
    /// tracked path whose name is not UTF-8 ([`Walked::NameNotText`]: `rel` is its displayed form;
    /// it gets every check a good path gets, but nothing is opened, sized or read, and an
    /// admissible one is named as not read under [`name_not_text_label`] instead of being
    /// admitted), or a symbolic link ([`Walked::Link`]: never opened, sized or followed; the
    /// exclusion list and the file type rule decide as for a file, and otherwise it is listed as a
    /// link unless it is a noise path).
    fn classify_inner(
        &mut self,
        rel: String,
        full: &std::path::Path,
        len: impl FnOnce() -> Option<u64>,
        walked: Walked,
    ) {
        let name_only = walked == Walked::NameNotText;
        // Belt-and-suspenders: noise denylist on top of gitignore (catches projects whose
        // build artefacts are not yet gitignored, or repos where target/ was committed).
        let noise = is_noise_path(&rel, &self.extra_dirs);
        let admissible = is_admissible_text(&rel);
        // The project's exclusion list decides first and for every reader: a file named there is
        // not read, and one the run would otherwise have read
        // is named, with its size, so the report lists it as excluded by agreement.
        let hits = self.scope.matching(&rel);
        self.matched_patterns.extend(hits.iter().copied());
        if !hits.is_empty() {
            // An agreed exclusion wins over every other class: never read, never counted in any
            // figure (noise included), named only as excluded by agreement.
            if admissible || is_not_inspected_type(&rel) {
                if let Some(len) = len() {
                    self.admitted.sizes.insert(rel.clone(), len);
                }
                self.excluded_by_agreement.push(rel);
            } else if noise
                && walked == Walked::File
                && super::secret_only::class_of(&rel, noise).is_some()
                && len().is_some()
            {
                // A file the secret search would reach, left out unnamed: counted only.
                self.secret_only_left_out += 1;
            }
            return;
        }
        if walked == Walked::Link {
            if !noise {
                self.symlinks.push(rel);
            }
            return;
        }
        if name_only && noise {
            return;
        }
        // Named for the reviewer (`left_out_names`), when it is on disk: a tracked one that was
        // deleted is not there.
        if !name_only && is_a_lockfile(&rel) && !self.in_noise_folder(&rel) && full.is_file() {
            self.lockfiles.push(rel.clone());
        }
        if noise && admissible {
            self.excluded_noise_paths.push(rel.clone());
        }
        if noise && admissible && is_generated_only_noise(&rel, &self.extra_dirs) {
            self.reference.accept(&rel, full);
        }
        if noise {
            // A lockfile a later stage parses is named when it is too deep to parse (#990).
            if !name_only {
                self.too_deep_on_disk(&rel, full);
            }
            // Never read, billed or counted, but the secret checks still search it.
            self.secret_only(&rel, len);
            return;
        }
        if !admissible {
            // A hand-written type the inspection does not read yet is named, never opened, so
            // Coverage lists it instead of leaving it silent. Noise and exclusions returned above.
            // A tracked file missing from disk has no size and is not listed, as an admitted or
            // generated one is skipped.
            let size = len();
            // A dependency file AI detection parses is named for it (#370): stack detection opens
            // it for AI detection alone. It keeps its listing below (or the too-deep one just
            // after, for a `Pipfile` past the depth limit), so what the inspection reads, bills
            // and counts is unchanged.
            if !name_only
                && size.is_some_and(|n| n as usize <= MAX_FILE_BYTES)
                && super::propose::is_read_for_detection(&rel)
            {
                self.ai_detection_only.push(rel.clone());
            }
            // A dependency file a later stage parses (`Pipfile`, `uv.lock`) is named as too deep
            // to read instead of under its type when it is nested past the limit (#990).
            if !name_only && size.is_some() && self.too_deep_on_disk(&rel, full) {
                return;
            }
            if is_not_inspected_type(&rel) {
                if name_only {
                    // A name that is not UTF-8 has no file to size, so it would be skipped as a
                    // missing one: it is named as not read instead, never silent.
                    self.names_not_text.push(rel);
                } else if let Some(len) = size {
                    self.admitted.sizes.insert(rel.clone(), len);
                    self.not_inspected.push(rel);
                }
            } else if name_only {
                // A name that is not UTF-8 is never silent (#855 review round 2): named as not
                // read for its name, like a listed type above.
                self.names_not_text.push(rel);
            } else if let Some(len) = size {
                *self.unclassified.entry(type_key(&rel)).or_insert(0) += 1;
                // Named as well as tallied (#855): Coverage lists it as a type not recognized.
                self.admitted.sizes.insert(rel.clone(), len);
                self.unrecognized.push(rel);
            }
            return;
        }
        if name_only {
            self.names_not_text.push(rel);
            return;
        }
        // A file that declares itself generated in a comment near its top is not read for the
        // inspection, billed or counted: everything in it derives from hand-written sources that
        // are inspected. It is listed, and the secret checks still search it.
        if may_declare_generated(&rel) && declares_generated(full) {
            if let Some(len) = len() {
                self.admitted.sizes.insert(rel.clone(), len);
                self.generated.push(rel);
            }
            return;
        }
        // Past the cap the walk continues, naming each further admissible file instead of
        // reading it, so the report can list what the cap left out.
        self.admitted.admit(rel, full, len());
    }

    fn finish(self) -> ExtractedRepo {
        let truncated = self.admitted.truncated();
        ExtractedRepo {
            files: self.admitted.files,
            reference_files: self.reference.files,
            truncated,
            reference_truncated: self.reference.truncated,
            skipped_oversize: self.admitted.oversize,
            secret_searchable: self.admitted.secret_searchable,
            skipped_beyond_cap: self.admitted.beyond_cap,
            skipped_unreadable: self.admitted.unreadable,
            skipped_long_line: self.admitted.long_line,
            long_line_contents: self.admitted.long_line_contents,
            skipped_too_deep: self.admitted.too_deep,
            too_deep_contents: self.admitted.too_deep_contents,
            generated: self.generated,
            not_inspected: self.not_inspected,
            ai_detection_only: self.ai_detection_only,
            symlinks: self.symlinks,
            submodules: self.submodules,
            names_not_text: self.names_not_text,
            unclassified_types: {
                let mut tally: Vec<(String, usize)> = self.unclassified.into_iter().collect();
                tally.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                tally
            },
            unrecognized: self.unrecognized,
            too_deep_on_disk: self.too_deep_on_disk,
            skipped_sizes: self.admitted.sizes,
            file_cap: self.admitted.cap,
            excluded_noise: self.excluded_noise_paths.len(),
            excluded_noise_paths: self.excluded_noise_paths,
            lockfiles: self.lockfiles,
            excluded_by_agreement: self.excluded_by_agreement,
            excluded_submodules: self.excluded_submodules,
            matched_patterns: self.matched_patterns.into_iter().collect(),
            secret_only: self.secret_only,
            secret_only_unnamed: self.secret_only_unnamed,
            secret_only_left_out: self.secret_only_left_out,
            git_read_failure: self.git_read_failure,
        }
        .sorted()
    }
}

/// The most files of the pruned classes one repository names for the secret search:
/// [`super::secret_only::MAX_SECRET_ONLY_FILES`] (tests set a smaller one on their thread).
fn secret_only_list_limit() -> usize {
    #[cfg(test)]
    if let Some(n) = TEST_SECRET_ONLY_LIMIT.with(std::cell::Cell::get) {
        return n;
    }
    super::secret_only::MAX_SECRET_ONLY_FILES
}

/// How much of the start of a file is searched for a generated-file marker.
const GENERATED_HEADER_BYTES: usize = 1024;

/// Whether `path` is a file type that can carry a generated-file marker. Markdown and MDX are
/// prose where a `#` heading or a quoted tool name is not a declaration, so they never do.
fn may_declare_generated(path: &str) -> bool {
    text_kind(path) != Some(TextKind::Docs)
}

/// The start of the file at `full` (at most [`GENERATED_HEADER_BYTES`] bytes), decoded.
fn read_header(full: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::with_capacity(GENERATED_HEADER_BYTES);
    std::fs::File::open(full)
        .ok()?
        .take(GENERATED_HEADER_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if matches!(bytes.as_slice(), [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]) {
        bytes.truncate(bytes.len() & !1);
        return decode_text(&bytes);
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether the file at `full` declares itself generated: a comment in its first
/// [`GENERATED_HEADER_BYTES`] bytes carries a marker its tool writes ([`header_declares_generated`]).
pub(crate) fn declares_generated(full: &std::path::Path) -> bool {
    read_header(full).is_some_and(|head| header_declares_generated(&head))
}

/// Whether `head` (the start of a file) carries a standard generated-file marker in a comment:
/// .NET `<auto-generated` (EF Designer and ModelSnapshot, resx Designer), the Go convention
/// `// Code generated ... DO NOT EDIT.` (the whole line, exactly), or `@generated`. This is the
/// generating tool's own declaration, never a guess about content; a marker in code or in prose
/// does not count.
pub(crate) fn header_declares_generated(head: &str) -> bool {
    let head = head.strip_prefix('\u{feff}').unwrap_or(head);
    head.lines().any(|line| {
        let line = line.trim();
        let Some((lead, body)) = comment_body(line) else {
            return false;
        };
        // Go: the line is `// Code generated <anything> DO NOT EDIT.` and nothing else.
        if line.starts_with("// Code generated ") && line.ends_with(" DO NOT EDIT.") {
            return true;
        }
        // The marker STARTS the comment: prose that mentions it ("// Wraps the @generated
        // client") is not a declaration.
        if body.starts_with("<auto-generated") {
            return true;
        }
        // `'` is a Visual Basic comment lead, and also a string quote in JavaScript and Python
        // (`'@generated',` in a list), so it carries only the .NET marker.
        lead != "'"
            && body.strip_prefix("@generated").is_some_and(|rest| {
                !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            })
    })
}

/// The comment lead and the text of a comment line, or `None` when `line` (trimmed) does not
/// start one: `//`, `/*`, a continuation `*`, `#`, `--`, `'` (Visual Basic), `;`, `<!--` or `%`.
/// The text has leading spaces and block-comment asterisks removed.
fn comment_body(line: &str) -> Option<(&'static str, &str)> {
    const LEADS: &[&str] = &["//", "/*", "*", "<!--", "#", "--", "'", ";", "%"];
    LEADS.iter().find_map(|lead| {
        line.strip_prefix(lead).map(|body| {
            (
                *lead,
                body.trim_start_matches(|c: char| c == '*' || c.is_whitespace()),
            )
        })
    })
}

/// The text in `bytes`: UTF-8, or UTF-16 announced by a byte order mark. `None` for anything else
/// (binary, or a legacy code page), which the caller names as unreadable rather than guessing.
pub(crate) fn decode_text(bytes: &[u8]) -> Option<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Some(text.to_string());
    }
    let (body, little_endian) = match bytes {
        [0xFF, 0xFE, rest @ ..] => (rest, true),
        [0xFE, 0xFF, rest @ ..] => (rest, false),
        _ => return None,
    };
    if body.len() % 2 != 0 {
        return None;
    }
    let units = body.chunks_exact(2).map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .ok()
}

/// Gitignore-aware walk (used when `.git` exists). Delegates to the `ignore` crate so
/// `.gitignore`, `.git/info/exclude`, and the user's global gitignore are all respected.
/// The noise denylist is applied afterward as a belt-and-suspenders guard. `cap` is
/// [`HARD_CAP_FILES`] in production; tests pass a small one.
fn read_local_repo_files_gitignore(
    root: &std::path::Path,
    extra_dirs: &[String],
    cap: usize,
    scope: &RepoScope,
) -> anyhow::Result<ExtractedRepo> {
    let mut sink = WalkSink::new(extra_dirs, cap, scope);
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    // The shown names of walked paths that are not UTF-8 (GitHub #360). `git ls-files` names a
    // tracked one the same way, so the union below skips it: one file, one place. Apart from
    // `seen`, so a valid path that happens to read the same is never skipped.
    let mut seen_not_text: std::collections::HashSet<String> = std::collections::HashSet::new();

    // hidden(false): we want to scan dotfiles like .env and .camerata/ — the `ignore`
    // crate would otherwise skip them by default.
    let walker = ignore::WalkBuilder::new(root)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .hidden(false)
        // Walk in path order, so which files survive a cap is the same on every filesystem.
        .sort_by_file_path(|a, b| a.cmp(b))
        .build();

    for result in walker {
        let entry = match result {
            Ok(e) => e,
            Err(_) => continue,
        };
        let p = entry.path();
        // Skip the root dir itself and any non-file entries (dirs, symlinks, etc.).
        let ft = match entry.file_type() {
            Some(ft) => ft,
            None => continue,
        };
        if ft.is_symlink() {
            // Named as not read, never followed. Marked seen so the ls-files union below does
            // not meet it a second time.
            if let Ok(rel) = p.strip_prefix(root) {
                match WalkName::of(rel) {
                    WalkName::Text(rel) if !rel.is_empty() => {
                        seen.insert(rel.clone());
                        sink.symlink(rel);
                    }
                    WalkName::Text(_) => {}
                    // A link whose name is not UTF-8 is listed once, as a link, by its shown name.
                    WalkName::NotText(shown) => {
                        seen_not_text.insert(shown.clone());
                        sink.symlink(shown);
                    }
                }
            }
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        let Ok(rel) = p.strip_prefix(root) else {
            continue;
        };
        let rel = match WalkName::of(rel) {
            WalkName::Text(rel) => rel,
            // GitHub #360: a name that is not UTF-8 is named as not read and never read by a
            // lossy name. Marked so the ls-files union does not name it a second time.
            WalkName::NotText(shown) => {
                seen_not_text.insert(shown.clone());
                sink.not_utf8_name(shown);
                continue;
            }
        };
        if rel.is_empty() {
            continue;
        }
        // Every walked file is "seen", admitted or not, so the ls-files union below only
        // revisits files the walk skipped (gitignored); it must not classify a walked noise or
        // reference file a second time.
        seen.insert(rel.clone());
        sink.classify(rel, p, || entry.metadata().ok().map(|m| m.len()));
    }

    // Union in git-TRACKED files the ignore-aware walk above skipped because they match a
    // `.gitignore` pattern. A committed secret doesn't stop being committed (or stop being
    // reachable via `git show HEAD:<path>` / the full clone history) just because a later
    // `.gitignore` edit tries to hide it going forward — that's the single highest-value case
    // for this scan to catch, not a gap to leave open. The index is read through gitoxide
    // (#587). In no repository there is nothing to union; a repository whose index cannot be
    // read is recorded in `git_read_failure`, which the inspection reports, so the walk's
    // answer is never taken for the whole one in silence. It runs past the cap too, so a
    // tracked file beyond the cap is named like any other.
    {
        let tracked = match git_tracked_files(root) {
            Ok(tracked) => tracked,
            Err(why) => {
                sink.git_read_failure = Some(why);
                None
            }
        };
        let links = tracked.as_ref().map(|t| t.submodules.clone());
        sink.submodules(root, links);
        if let Some(TrackedPaths { text, not_utf8, .. }) = tracked {
            // A tracked path whose bytes are not UTF-8 cannot be opened by a text name. It is
            // named as not read (invalid bytes as hex escapes, so it is lossless) instead of
            // dropping the whole list. The displayed name never goes into `seen`: a valid path
            // that happens to read the same must not be skipped.
            for rel in not_utf8 {
                if seen_not_text.contains(&rel) {
                    continue;
                }
                sink.not_utf8_name(rel);
            }
            for rel in text {
                if seen.contains(&rel) {
                    continue;
                }
                let full = root.join(&rel);
                // A tracked symbolic link is named as not read and never followed: its target may
                // be a folder, a file outside the repository, or nothing. `symlink_metadata` does
                // not follow it.
                let meta = std::fs::symlink_metadata(&full).ok();
                // A link itself, or a file whose folder is now a link (a dirty tree): neither is
                // read, because the real path leaves the repository or lands on another file.
                let linked = meta.as_ref().is_some_and(|m| {
                    m.file_type().is_symlink()
                        || (m.file_type().is_file() && !is_regular_file_inside(root, &full))
                });
                if linked {
                    seen.insert(rel.clone());
                    sink.symlink(rel);
                    continue;
                }
                // Tracked in the index but not present on disk (rare edge case) has no size.
                let len = || {
                    meta.as_ref()
                        .filter(|m| m.file_type().is_file())
                        .map(std::fs::Metadata::len)
                };
                seen.insert(rel.clone());
                sink.classify(rel, &full, len);
            }
        }
    }

    Ok(sink.finish())
}

/// The full set of git-TRACKED file paths under `root` (relative to it, forward-slashed), as
/// `git ls-files -z` lists them, read from the repository's index in process through gitoxide
/// (no system git is needed: #587). `root` may be a folder inside the repository: only the paths
/// under it are listed. Each path is decoded on its own: one that is not UTF-8 is returned apart,
/// in its displayed form, and never costs the other paths.
///
/// `Ok(None)` when `root` is in no repository. `Err` when a repository is there (a `.git` at
/// `root` or above it) but could not be read: the caller says so, and never takes that for an
/// empty list.
pub(crate) fn git_tracked_files(root: &std::path::Path) -> Result<Option<TrackedPaths>, String> {
    if !crate::client_source::git::in_a_repository(root) {
        return Ok(None);
    }
    let repo = crate::client_source::git::open_trusted(root)?;
    let workdir = repo
        .workdir()
        .ok_or("the repository has no working tree")?
        .canonicalize()
        .map_err(|e| format!("the repository's folder could not be read: {e}"))?;
    let folder = root
        .canonicalize()
        .map_err(|e| format!("{} could not be read: {e}", root.display()))?;
    let prefix = folder.strip_prefix(&workdir).map_err(|_| {
        format!(
            "{} is not inside the repository's working tree",
            root.display()
        )
    })?;
    let mut prefix = prefix.to_string_lossy().replace('\\', "/").into_bytes();
    if !prefix.is_empty() {
        prefix.push(b'/');
    }
    let index = repo
        .index_or_empty()
        .map_err(|e| format!("the index could not be read: {e}"))?;
    let mut paths = TrackedPaths::default();
    let mut last: Option<&[u8]> = None;
    for entry in index.entries() {
        let raw: &[u8] = entry.path(&index);
        // An entry in conflict is listed once per stage; ls-files names the path once.
        if last == Some(raw) {
            continue;
        }
        last = Some(raw);
        let Some(raw) = raw.strip_prefix(prefix.as_slice()) else {
            continue;
        };
        if entry.mode.is_submodule() {
            paths.submodules.push(display_non_utf8_path(raw));
        }
        match std::str::from_utf8(raw) {
            Ok(s) => paths.text.push(s.replace('\\', "/")),
            Err(_) => paths.not_utf8.push(display_non_utf8_path(raw)),
        }
    }
    Ok(Some(paths))
}

/// The displayed form of a path that is not UTF-8: the valid parts as text (backslash to slash,
/// as for every path), each invalid byte as an uppercase hex escape (`caf\xE9.py`). Lossless, so
/// two names that differ in one byte read differently.
pub(super) fn display_non_utf8_path(raw: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for chunk in raw.utf8_chunks() {
        out.push_str(&chunk.valid().replace('\\', "/"));
        for byte in chunk.invalid() {
            let _ = write!(out, "\\x{byte:02X}");
        }
    }
    out
}

/// What `git ls-files -z` listed: the paths that decode, and the paths that do not (shown as
/// [`display_non_utf8_path`] gives them).
#[derive(Default)]
pub(crate) struct TrackedPaths {
    pub(crate) text: Vec<String>,
    pub(crate) not_utf8: Vec<String>,
    /// The paths that are Git submodules, in the displayed form. Each is in `text` or `not_utf8`
    /// too, as `git ls-files` lists it.
    pub(crate) submodules: Vec<String>,
}

/// Noise-denylist walk (fallback for non-git directories). Iterative DFS so a deep tree
/// can't blow the stack. Mirrors the original `read_local_repo_files` body exactly.
fn read_local_repo_files_noise_denylist(
    root: &std::path::Path,
    extra_dirs: &[String],
    cap: usize,
    scope: &RepoScope,
) -> anyhow::Result<ExtractedRepo> {
    let mut sink = WalkSink::new(extra_dirs, cap, scope);
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        // Sorted by name, so which files survive a cap is the same on every filesystem.
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let p = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            // Path relative to the repo root, forward-slashed (matches tarball paths).
            let Ok(rel) = p.strip_prefix(root) else {
                continue;
            };
            // GitHub #360: one conversion for every walk. A name that is not UTF-8 is its shown
            // (hex-escaped) form, which the noise and folder checks below match against; such a
            // file is named as not read, never read.
            let name = WalkName::of(rel);
            let rel = name.shown().to_string();
            if rel.is_empty() {
                continue;
            }
            if ft.is_dir() {
                // Prune noise dirs (don't descend) — is_noise_path matches any segment, so a
                // noise dir name prunes the whole subtree before we read a single file in it.
                // Generated folders are descended: their files are reference text. Build output
                // and dependency folders are not: a folder that is not a git checkout cannot say
                // which of them is committed and which is only installed, so the secret search
                // over them ([`super::secret_only`]) is for git checkouts, where the index
                // names exactly what is committed.
                if !is_noise_path(&rel, extra_dirs) || is_generated_only_noise(&rel, extra_dirs) {
                    stack.push(p);
                }
                continue;
            }
            if ft.is_symlink() {
                sink.symlink(rel);
                continue;
            }
            if !ft.is_file() {
                continue; // skip fifos / etc.
            }
            if let WalkName::NotText(shown) = name {
                sink.not_utf8_name(shown);
                continue;
            }
            sink.classify(rel, &p, || entry.metadata().ok().map(|m| m.len()));
        }
    }
    sink.submodules(root, None);
    Ok(sink.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &std::path::Path, rel: &str, content: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn scan(root: &std::path::Path) -> ExtractedRepo {
        read_local_repo_files(root, &crate::onboard::scope::RepoScope::none()).unwrap()
    }

    fn paths(extracted: &ExtractedRepo) -> Vec<String> {
        let mut v: Vec<String> = extracted.files.iter().map(|(p, _)| p.clone()).collect();
        v.sort();
        v
    }

    // ── bin/ pruning: only .NET build output is noise ──────────────────────────

    #[test]
    fn only_dotnet_build_output_under_bin_is_noise() {
        let none: &[String] = &[];
        for pruned in [
            "bin/Debug/net8.0/app.json",
            "bin/x64/Debug/net8.0/app.json",
            "src/Api/bin/Any CPU/Release/app.deps.json",
            "bin/x86/Release",
            "bin/Release/app.deps.json",
            "src/Api/bin/Debug/net8.0/appsettings.json",
            "bin/Debug",
            "bin/Release",
        ] {
            assert!(is_noise_path(pruned, none), "{pruned} is build output");
        }
        for kept in [
            "bin/cli.js",
            "bin",
            "bin/deploy.sh",
            "src/bin/tool.rs",
            "crates/x/src/bin/multi/main.rs",
            "bin/debug/lowercase.rs",
            "bin/Debugger/x.js",
            "bin/ReleaseNotes.md",
            "bin/x64/tool.js",
            "Debug/notes/a.js",
            "src/Debug/a.ts",
            "src/binary/x.rs",
        ] {
            assert!(!is_noise_path(kept, none), "{kept} is source");
        }
    }

    #[test]
    fn an_explicit_exclude_dir_named_bin_still_prunes_everything_under_it() {
        let extra = vec!["bin".to_string()];
        assert!(is_noise_path("bin/cli.js", &extra));
        assert!(is_noise_path("src/bin/tool.rs", &extra));
    }

    #[test]
    fn other_noise_dirs_are_unaffected_by_the_bin_change() {
        let none: &[String] = &[];
        for pruned in [
            "obj/x.json",
            "node_modules/x/y.js",
            "target/debug/x.rs",
            "dist/a.js",
        ] {
            assert!(is_noise_path(pruned, none), "{pruned}");
        }
    }

    fn bin_fixture(root: &std::path::Path) {
        write(root, "src/bin/tool.rs", "fn main() {}\n");
        write(root, "bin/cli.js", "#!/usr/bin/env node\nconsole.log(1);\n");
        write(root, "bin/Debug/net8.0/app.json", "{\"built\": true}\n");
        write(root, "bin/Release/app.json", "{\"built\": true}\n");
        write(root, "src/main.rs", "fn main() {}\n");
    }

    fn expect_bin_scan(extracted: &ExtractedRepo) {
        assert_eq!(
            paths(extracted),
            ["bin/cli.js", "src/bin/tool.rs", "src/main.rs"],
            "src/bin and a Node bin/ script are admitted; bin/Debug and bin/Release stay pruned"
        );
    }

    #[test]
    fn bin_scripts_are_admitted_and_dotnet_output_stays_pruned_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        bin_fixture(dir.path());
        let extracted = scan(dir.path());
        expect_bin_scan(&extracted);
        // The directory walk prunes the .NET folders without reading them.
        assert_eq!(extracted.excluded_noise, 0);
    }

    #[test]
    fn bin_scripts_are_admitted_and_dotnet_output_stays_pruned_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        bin_fixture(dir.path());
        let extracted = scan(dir.path());
        expect_bin_scan(&extracted);
        // The gitignore-aware walk sees each file and counts the .NET outputs as noise.
        assert_eq!(extracted.excluded_noise, 2);
    }

    /// A tracked noise file is seen by the walk AND listed by `git ls-files`; it must still be
    /// excluded (and counted as excluded) exactly once, so the noise figure is not inflated.
    #[test]
    fn a_tracked_noise_file_is_counted_as_excluded_once() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/main.rs", "fn main() {}\n");
        write(dir.path(), "vendor/dep/lib.js", "var a;\n");
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .args(args)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        let extracted = scan(dir.path());
        assert_eq!(extracted.excluded_noise, 1);
        assert_eq!(extracted.excluded_noise_paths, vec!["vendor/dep/lib.js"]);
    }

    /// Security-coverage fix: `bin/` used to be pruned wholesale, so a credential committed in
    /// a `bin/` deploy script was never read by the secrets floor.
    #[test]
    fn a_secret_planted_in_a_bin_script_is_now_caught_by_the_secrets_floor() {
        let dir = tempfile::tempdir().unwrap();
        // A made-up 30-character literal assigned to a secret-named variable.
        let script = concat!(
            "#!/bin/sh\nAPI_KEY=\"Zq9Xk3Pm7Rt2",
            "Vw5Yb8Nc4Jd6Hf1Ga0\"\ncurl -H \"x: $API_KEY\" https://example.test\n"
        );
        write(dir.path(), "bin/deploy.sh", script);
        write(dir.path(), "src/main.rs", "fn main() {}\n");
        let extracted = scan(dir.path());
        let findings = crate::onboard::audit::audit_files("o/r", &extracted.files);
        assert!(
            findings.iter().any(|f| f.path == "bin/deploy.sh"),
            "the floor must read bin/deploy.sh: {findings:#?}"
        );
    }

    // ── inspected text kinds (V1 item 32): templates, HTML, build runners, docs, styles ───────

    #[test]
    fn the_inspected_text_kinds_cover_markup_docs_styles_templates_and_runners() {
        for (yes, kind) in [
            ("index.html", TextKind::Markup),
            ("pages/x.htm", TextKind::Markup),
            ("INDEX.HTML", TextKind::Markup),
            ("views/layout.ejs", TextKind::Markup),
            ("app/views/home/index.html.erb", TextKind::Markup),
            ("views/p.hbs", TextKind::Markup),
            ("views/p.pug", TextKind::Markup),
            ("views/p.njk", TextKind::Markup),
            ("templates/p.j2", TextKind::Markup),
            ("templates/p.jinja", TextKind::Markup),
            ("templates/p.jinja2", TextKind::Markup),
            ("README.md", TextKind::Docs),
            ("docs/guide.mdx", TextKind::Docs),
            ("styles/a.css", TextKind::Styles),
            ("styles/a.scss", TextKind::Styles),
            ("styles/a.less", TextKind::Styles),
            ("Makefile", TextKind::Build),
            ("GNUmakefile", TextKind::Build),
            ("sub/Procfile", TextKind::Build),
            ("Justfile", TextKind::Build),
            ("justfile", TextKind::Build),
        ] {
            assert_eq!(text_kind(yes), Some(kind), "{yes}");
            assert!(is_admissible_text(yes), "{yes} must be inspected");
        }
        for no in [
            // Single-file components are audited source (H8), a language of their own.
            "src/App.vue",
            "src/Page.svelte",
            "src/pages/index.astro",
            "src/a.ts",
            "src/a.rs",
            "Makefile.bak",
            "notes",
            "a.md.bak",
            ".html",
            "src/htmlparser.ts",
            "Cargo.toml",
        ] {
            assert_eq!(text_kind(no), None, "{no}");
        }
    }

    fn reference_paths(extracted: &ExtractedRepo) -> Vec<String> {
        let mut v: Vec<String> = extracted
            .reference_files
            .iter()
            .map(|(p, _)| p.clone())
            .collect();
        v.sort();
        v
    }

    /// Planted problems in each new kind, a clean doc and a clean stylesheet, and the paths that
    /// must stay out (vendored, engine output, over the read limit).
    fn inspected_text_fixture(root: &std::path::Path) {
        write(root, "src/a.ts", "export const a = 1;\n");
        write(root, "index.html", "<script src=\"/src/a.ts\"></script>\n");
        write(root, "views/page.ejs", "<h1><%- comment.body %></h1>\n");
        let readme = concat!("Run it.\nAPI_KEY=\"Zq9Xk3Pm7Rt2", "Vw5Yb8Nc4Jd6Hf1Ga0\"\n");
        write(root, "README.md", readme);
        write(root, "Makefile", "run:\n\tnode src/a.ts\n");
        write(root, "styles/a.css", "body { color: red; }\n");
        write(root, "node_modules/x/README.md", "vendored\n");
        write(root, ".camerata-cache/notes.md", "engine output\n");
        write(root, "docs/huge.md", &"x".repeat(MAX_FILE_BYTES + 1));
    }

    fn expect_inspected_text(extracted: &ExtractedRepo) {
        // Every hand-written file is in the audited list, the one list every reader uses; noise
        // dirs, engine artifacts and the over-limit file are not.
        assert_eq!(
            paths(extracted),
            [
                "Makefile",
                "README.md",
                "index.html",
                "src/a.ts",
                "styles/a.css",
                "views/page.ejs"
            ]
        );
        assert_eq!(extracted.skipped_oversize, ["docs/huge.md"]);
        assert!(extracted.reference_files.is_empty());
        assert!(!extracted.truncated);

        // The digest the model sees carries them.
        let nonce = crate::prompt_frame::FrameNonce::generate();
        let digest = crate::ai_audit::build_digest(&extracted.files, &nonce);
        assert!(digest.contains("README.md") && digest.contains("views/page.ejs"));

        // The deterministic floor reads them: the key pasted into the README is a finding.
        let findings = crate::onboard::audit::audit_files("o/r", &extracted.files);
        assert!(
            findings.iter().any(|f| f.path == "README.md"),
            "{findings:#?}"
        );
    }

    #[test]
    fn inspected_text_is_admitted_with_the_audited_files_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        inspected_text_fixture(dir.path());
        expect_inspected_text(&scan(dir.path()));
    }

    #[test]
    fn inspected_text_is_admitted_with_the_audited_files_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        inspected_text_fixture(dir.path());
        let extracted = scan(dir.path());
        expect_inspected_text(&extracted);
        // The git walk names a vendored or engine-written doc as noise, as it does a vendored .js.
        assert_eq!(
            extracted.excluded_noise_paths,
            [".camerata-cache/notes.md", "node_modules/x/README.md"]
        );
    }

    #[test]
    fn a_git_tracked_but_gitignored_doc_is_still_inspected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .args(args)
                .current_dir(root)
                .status();
            matches!(status, Ok(s) if s.success())
        };
        if !git(&["init", "-q"]) {
            return; // no git on PATH: the union path is not exercisable here
        }
        write(root, "src/a.ts", "export const a = 1;\n");
        write(root, "docs/guide.md", "see a.ts\n");
        assert!(git(&["add", "-f", "src/a.ts", "docs/guide.md"]));
        write(root, ".gitignore", "docs/\n");
        let extracted = scan(root);
        assert!(paths(&extracted).contains(&"docs/guide.md".to_string()));
    }

    #[test]
    fn an_agreed_exclusion_leaves_a_huge_doc_out_of_the_inspection() {
        let dir = tempfile::tempdir().unwrap();
        inspected_text_fixture(dir.path());
        let extracted = scan_excluding(dir.path(), &["app/docs/huge.md"]);
        assert!(extracted.skipped_oversize.is_empty());
        assert_eq!(extracted.excluded_by_agreement, ["docs/huge.md"]);
        assert!(!paths(&extracted).contains(&"docs/huge.md".to_string()));
    }

    #[test]
    fn the_reference_list_marks_itself_truncated_instead_of_growing_past_its_cap() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.gen.ts", "b.gen.ts", "c.gen.ts"] {
            write(dir.path(), name, "text\n");
        }
        let mut sink = ReferenceSink::new(2);
        for name in ["a.gen.ts", "b.gen.ts", "c.gen.ts"] {
            sink.accept(name, &dir.path().join(name));
        }
        assert_eq!(sink.files.len(), 2);
        assert!(sink.truncated);

        let mut roomy = ReferenceSink::new(10);
        roomy.accept("a.gen.ts", &dir.path().join("a.gen.ts"));
        roomy.accept("missing.gen.ts", &dir.path().join("missing.gen.ts"));
        assert_eq!(roomy.files.len(), 1);
        assert!(!roomy.truncated);
    }

    // ── self-declared generated files (V1 item 32) ───────────────────────────────────────────

    const PLANTED_KEY: &str = "ghp_0123456789012345678901234567890123456";

    #[test]
    fn a_comment_near_the_top_with_a_tools_marker_declares_a_file_generated() {
        for head in [
            "// <auto-generated />\nusing System;\n",
            "\u{feff}// <auto-generated />\nusing System;\n",
            "//------------------------------------------------------------------------------\n// <auto-generated>\n//     This code was generated by a tool.\n// </auto-generated>\n",
            "' <auto-generated>\nImports System\n",
            "<!-- <auto-generated> -->\n<root/>\n",
            "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage pb\n",
            "// Code generated from schema.sql by sqlc. DO NOT EDIT.\r\npackage db\n",
            "// @generated SignedSource<<abc>>\nexport {};\n",
            "/* @generated */\nexport {};\n",
            "# @generated by thrift\nimport x\n",
            "/**\n * @generated\n */\n",
        ] {
            assert!(header_declares_generated(head), "{head:?}");
        }
    }

    #[test]
    fn a_marker_that_is_not_the_tools_declaration_does_not_count() {
        for head in [
            // Not a comment: the text is data or code.
            "const m = \"<auto-generated\";\n",
            "let s = \"@generated\";\n",
            // The Go convention is the whole line, ending in DO NOT EDIT.
            "// Code generated by hand, edit freely\npackage a\n",
            "// Code generated by x. do not edit\npackage a\n",
            "package a // Code generated by x. DO NOT EDIT.\n",
            // A word that merely starts with the marker.
            "// @generatedby me\n",
            "// regenerated\nfn main() {}\n",
            "fn main() {}\n",
            // Round 1: a quoted `@generated` in a JavaScript or Python list is not a Visual
            // Basic comment, and prose that mentions the marker is not the tool's declaration.
            "const tags = [\n  '@generated',\n  'other',\n];\n",
            "TAGS = [\n    '@generated',\n]\n",
            "// Wraps the @generated client\nexport function wrap() {}\n",
            "# Uses the <auto-generated marker only in prose\nimport x\n",
        ] {
            assert!(!header_declares_generated(head), "{head:?}");
        }
        // Past the first kilobyte the marker is not in the header.
        let late = format!("{}\n// <auto-generated />\n", "// pad\n".repeat(200));
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.cs", &late);
        assert!(!declares_generated(&dir.path().join("a.cs")));
        write(dir.path(), "b.cs", "// <auto-generated />\nclass B {}\n");
        assert!(declares_generated(&dir.path().join("b.cs")));
    }

    /// An EF Core project (migration with no marker, its Designer and the model snapshot with the
    /// marker EF writes), a Go generated file, an `@generated` file, near misses that must stay
    /// read, and a key baked into a generated file.
    fn declared_generated_fixture(root: &std::path::Path) {
        write(
            root,
            "Migrations/20240101_Init.cs",
            "public partial class Init : Migration\n{\n    protected override void Up(MigrationBuilder mb) { }\n}\n",
        );
        write(
            root,
            "Migrations/20240101_Init.Designer.cs",
            "// <auto-generated />\nnamespace A;\n\n[Migration(\"20240101_Init\")]\npartial class Init { }\n",
        );
        write(
            root,
            "Migrations/AppDbContextModelSnapshot.cs",
            &format!(
                "// <auto-generated />\nclass Snap\n{{\n    const string Token = \"{PLANTED_KEY}\";\n}}\n"
            ),
        );
        write(
            root,
            "internal/pb/api.go",
            "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage pb\n\nvar A = 1\n",
        );
        write(
            root,
            "web/schema.ts",
            "// @generated SignedSource<<abc>>\nexport const s = 1;\n",
        );
        // Near misses stay inspected and counted.
        write(
            root,
            "internal/hand.go",
            "// Code generated by hand\npackage hand\n",
        );
        write(root, "web/quoted.ts", "export const m = \"@generated\";\n");
        write(
            root,
            "docs/generated-notes.md",
            "# @generated\n\nThis page describes the generated files.\n",
        );
    }

    fn expect_declared_generated(extracted: &ExtractedRepo) {
        assert_eq!(
            paths(extracted),
            [
                "Migrations/20240101_Init.cs",
                "docs/generated-notes.md",
                "internal/hand.go",
                "web/quoted.ts"
            ],
            "only hand-written files are read, billed and counted"
        );
        assert_eq!(
            extracted.generated,
            [
                "Migrations/20240101_Init.Designer.cs",
                "Migrations/AppDbContextModelSnapshot.cs",
                "internal/pb/api.go",
                "web/schema.ts"
            ]
        );
        assert!(extracted.skipped_sizes.contains_key("web/schema.ts"));
        assert_eq!(extracted.excluded_noise, 0, "generated is not noise");
        assert!(extracted.skipped_oversize.is_empty());
        assert!(!extracted.truncated);
    }

    #[test]
    fn declared_generated_files_are_listed_and_not_read_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        declared_generated_fixture(dir.path());
        expect_declared_generated(&scan(dir.path()));
    }

    #[test]
    fn declared_generated_files_are_listed_and_not_read_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        declared_generated_fixture(dir.path());
        expect_declared_generated(&scan(dir.path()));
    }

    #[test]
    fn a_tracked_but_gitignored_generated_file_is_still_listed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            matches!(
                std::process::Command::new("git").args(crate::test_git::DETERMINISTIC_GIT).args(args).current_dir(root).status(),
                Ok(s) if s.success()
            )
        };
        if !git(&["init", "-q"]) {
            return; // no git on PATH: the union path is not exercisable here
        }
        declared_generated_fixture(root);
        assert!(git(&["add", "-f", "."]));
        write(root, ".gitignore", "Migrations/\n");
        let extracted = scan(root);
        assert!(
            extracted
                .generated
                .contains(&"Migrations/20240101_Init.Designer.cs".to_string()),
            "{:?}",
            extracted.generated
        );
        assert!(!paths(&extracted).contains(&"Migrations/20240101_Init.Designer.cs".to_string()));
    }

    #[test]
    fn a_generated_file_over_the_read_limit_is_generated_not_over_limit() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.rs", "fn a() {}\n");
        let big = format!("// <auto-generated />\n{}", "var x = 1;\n".repeat(120_000));
        assert!(big.len() > MAX_FILE_BYTES);
        write(dir.path(), "Migrations/Big.Designer.cs", &big);
        let extracted = scan(dir.path());
        assert_eq!(extracted.generated, ["Migrations/Big.Designer.cs"]);
        assert!(extracted.skipped_oversize.is_empty());
        assert!(extracted.over_limit_files().is_empty(), "no warning for it");
        assert_eq!(
            extracted
                .skipped_sizes
                .get("Migrations/Big.Designer.cs")
                .copied(),
            Some(big.len() as u64)
        );
    }

    #[test]
    fn an_agreed_exclusion_wins_over_a_generated_marker() {
        let dir = tempfile::tempdir().unwrap();
        declared_generated_fixture(dir.path());
        let extracted = scan_excluding(dir.path(), &["app/Migrations/**"]);
        assert_eq!(extracted.generated, ["internal/pb/api.go", "web/schema.ts"]);
        assert_eq!(
            extracted.excluded_by_agreement,
            [
                "Migrations/20240101_Init.Designer.cs",
                "Migrations/20240101_Init.cs",
                "Migrations/AppDbContextModelSnapshot.cs"
            ]
        );
    }

    #[test]
    fn a_key_in_a_generated_file_is_one_masked_finding_and_nothing_else_is() {
        let dir = tempfile::tempdir().unwrap();
        declared_generated_fixture(dir.path());
        let extracted = scan(dir.path());
        let mut findings = Vec::new();
        for rel in &extracted.generated {
            match read_for_secret_search(dir.path(), rel) {
                SecretRead::Text(text) => {
                    findings.extend(crate::onboard::audit::secret_findings_in("o/r", rel, &text))
                }
                other => panic!("{rel}: {other:?}"),
            }
        }
        // One place: the floor may name it under more than one secret rule, as it does anywhere.
        let places: std::collections::BTreeSet<(&str, usize)> =
            findings.iter().map(|f| (f.path.as_str(), f.line)).collect();
        assert_eq!(
            places.into_iter().collect::<Vec<_>>(),
            [("Migrations/AppDbContextModelSnapshot.cs", 4)],
            "{findings:#?}"
        );
        let shown = format!("{findings:?}");
        assert!(!shown.contains(PLANTED_KEY), "the key is masked: {shown}");
    }

    /// Round 1 fix 3: a generated file that is not text stays generated (not read, not billed) but
    /// the secret search cannot open it, so Coverage must not say it was searched.
    #[test]
    fn a_generated_file_that_is_not_text_cannot_be_searched_for_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Migrations/Latin.Designer.cs");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"// <auto-generated />\n// caf\xE9\nclass A {}\n").unwrap();
        let extracted = scan(dir.path());
        assert_eq!(extracted.generated, ["Migrations/Latin.Designer.cs"]);
        assert_eq!(
            read_for_secret_search(dir.path(), "Migrations/Latin.Designer.cs"),
            SecretRead::NotText
        );
        let searched = std::collections::HashSet::new();
        let (yes, no) = crate::onboard::split_generated_by_search(extracted.generated, &searched);
        assert!(yes.is_empty());
        assert_eq!(no, ["Migrations/Latin.Designer.cs"]);
    }

    /// Round 1 fix 3: with the floor off nothing is searched; one the pass opened is "searched".
    #[test]
    fn generated_files_split_by_whether_the_secret_pass_opened_them() {
        let generated = vec!["a.cs".to_string(), "b.cs".to_string(), "c.cs".to_string()];
        let none = std::collections::HashSet::new();
        let (yes, no) = crate::onboard::split_generated_by_search(generated.clone(), &none);
        assert!(yes.is_empty(), "floor off: none searched");
        assert_eq!(no, generated);
        let some: std::collections::HashSet<String> = ["b.cs".to_string()].into();
        let (yes, no) = crate::onboard::split_generated_by_search(generated, &some);
        assert_eq!(
            (yes, no),
            (
                vec!["b.cs".to_string()],
                vec!["a.cs".to_string(), "c.cs".to_string()]
            )
        );
    }

    // ── Supabase settings (#1638) ───────────────────────────────────────────────

    /// `supabase init` writes `supabase/config.jsonc` since command line version 3.4.0. It is
    /// read like the `config.toml` it replaces; any other `.jsonc` file keeps its treatment.
    #[test]
    fn supabase_settings_are_read_in_every_format() {
        for path in [
            "supabase/config.toml",
            "supabase/config.jsonc",
            "supabase/config.json",
            "apps/web/supabase/config.jsonc",
        ] {
            assert!(is_admissible_text(path), "{path}");
        }
        for path in [
            "tsconfig.base.jsonc",
            "config.jsonc",
            "supabase/functions/deno.jsonc",
            "my-supabase/config.jsonc",
        ] {
            assert!(!is_admissible_text(path), "{path}");
        }
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "supabase/config.jsonc", "{ \"api\": {} }\n");
        assert_eq!(paths(&scan(dir.path())), ["supabase/config.jsonc"]);
    }

    // ── module-variant extensions ───────────────────────────────────────────────

    #[test]
    fn module_variant_extensions_are_audited_code() {
        for path in [
            "src/a.mjs",
            "src/a.cjs",
            "src/a.mts",
            "src/a.cts",
            "src/A.MJS",
        ] {
            assert!(has_code_ext(path), "{path}");
            assert!(is_admissible_text(path), "{path}");
        }
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "src/db/index.mjs",
            "import { rows } from './seedRows.ts';\n",
        );
        write(
            dir.path(),
            "src/db/seedRows.ts",
            "export const rows = [];\n",
        );
        write(dir.path(), "src/legacy.cjs", "module.exports = {};\n");
        let extracted = scan(dir.path());
        assert_eq!(
            paths(&extracted),
            ["src/db/index.mjs", "src/db/seedRows.ts", "src/legacy.cjs"]
        );
    }

    // ── generated code: out of the audited list, kept as reference ──────────────

    #[test]
    fn generated_code_is_still_noise_but_is_recognised_as_generated_only_noise() {
        let none: &[String] = &[];
        for path in [
            "src/routeTree.gen.ts",
            "src/schema.generated.tsx",
            "src/__generated__/types.ts",
            "src/generated/client.ts",
            "api/ops.gen.js",
        ] {
            assert!(
                is_noise_path(path, none),
                "{path} stays out of the audited list"
            );
            assert!(is_generated_only_noise(path, none), "{path}");
        }
        for path in [
            "node_modules/x/a.gen.ts",
            "dist/a.gen.ts",
            "src/app.min.js",
            "src/a.js.map",
            "src/__snapshots__/a.test.tsx",
            "src/a.ts",
        ] {
            assert!(!is_generated_only_noise(path, none), "{path}");
        }
    }

    fn generated_fixture(root: &std::path::Path) {
        write(
            root,
            "src/main.tsx",
            "import { routeTree } from './routeTree.gen';\n",
        );
        write(
            root,
            "src/routeTree.gen.ts",
            "import { Route as About } from './routes/about'\n",
        );
        write(root, "src/routes/about.tsx", "export const Route = 1;\n");
        write(
            root,
            "src/__generated__/ops.ts",
            "import '../routes/about'\n",
        );
        write(root, "node_modules/x/vendored.gen.ts", "export {};\n");
        write(root, "dist/bundle.gen.js", "export {};\n");
        write(root, "src/vendor.min.js", "var a=1;\n");
    }

    fn expect_generated_tier(extracted: &ExtractedRepo) {
        // The audited list (digest, secrets floor) is unchanged: no generated file in it.
        assert_eq!(paths(extracted), ["src/main.tsx", "src/routes/about.tsx"]);
        assert_eq!(
            reference_paths(extracted),
            ["src/__generated__/ops.ts", "src/routeTree.gen.ts"],
            "generated code is kept as reference; vendored, built and minified code is not"
        );
        let nonce = crate::prompt_frame::FrameNonce::generate();
        let expected = crate::ai_audit::build_digest(
            &[
                (
                    "src/main.tsx".to_string(),
                    "import { routeTree } from './routeTree.gen';\n".to_string(),
                ),
                (
                    "src/routes/about.tsx".to_string(),
                    "export const Route = 1;\n".to_string(),
                ),
            ],
            &nonce,
        );
        assert_eq!(
            crate::ai_audit::build_digest(&extracted.files, &nonce),
            expected
        );
    }

    /// A tree with enough files and directories, created in reverse order, that a scanner
    /// returning filesystem order would differ from path order on at least one filesystem.
    fn many_files_fixture(root: &std::path::Path) {
        for dir in ["zeta", "alpha", "mid", "beta", "src/z", "src/a"] {
            for i in (0..12).rev() {
                write(root, &format!("{dir}/f{i:02}.ts"), "export {};\n");
            }
        }
        write(root, "z-last.ts", "export {};\n");
        write(root, "a-first.ts", "export {};\n");
    }

    fn expect_path_order(extracted: &ExtractedRepo) {
        let order: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(order.len(), 6 * 12 + 2, "every fixture file is admitted");
        assert_eq!(
            order, sorted,
            "the scanner must return files in path order, not filesystem order"
        );
    }

    #[test]
    fn scan_returns_files_in_stable_sorted_order_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        many_files_fixture(dir.path());
        expect_path_order(&scan(dir.path()));
    }

    #[test]
    fn scan_returns_files_in_stable_sorted_order_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        many_files_fixture(dir.path());
        expect_path_order(&scan(dir.path()));
    }

    #[test]
    fn generated_code_goes_to_the_reference_tier_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        generated_fixture(dir.path());
        expect_generated_tier(&scan(dir.path()));
    }

    #[test]
    fn generated_code_goes_to_the_reference_tier_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        generated_fixture(dir.path());
        expect_generated_tier(&scan(dir.path()));
    }

    #[test]
    fn a_secret_in_generated_code_is_still_not_secrets_floor_input() {
        let dir = tempfile::tempdir().unwrap();
        let body = concat!(
            "export const API_KEY = \"Zq9Xk3Pm7Rt2",
            "Vw5Yb8Nc4Jd6Hf1Ga0\";\n"
        );
        write(dir.path(), "src/client.gen.ts", body);
        write(dir.path(), "src/a.ts", "export {};\n");
        let extracted = scan(dir.path());
        let findings = crate::onboard::audit::audit_files("o/r", &extracted.files);
        assert!(
            findings.iter().all(|f| f.path != "src/client.gen.ts"),
            "{findings:#?}"
        );
    }

    // ── Firebase / Flutter admission (MASTER-SEQUENCE item 24a) ────────────────

    fn firebase_rules_fixture(root: &std::path::Path) {
        write(root, "firestore.rules", "rules_version = '2';\n");
        write(root, "storage.rules", "rules_version = '2';\n");
        write(root, "rules/firestore.prod.rules", "rules_version = '2';\n");
        write(root, "database.rules.json", "{\"rules\":{}}\n");
        write(root, "firebase.json", "{}\n");
        write(root, ".firebaserc", "{}\n");
        write(root, "src/main.ts", "export {};\n");
    }

    fn expect_firebase_rules_scan(extracted: &ExtractedRepo) {
        assert_eq!(
            paths(extracted),
            [
                ".firebaserc",
                "database.rules.json",
                "firebase.json",
                "firestore.rules",
                "rules/firestore.prod.rules",
                "src/main.ts",
                "storage.rules"
            ]
        );
        assert!(
            reference_paths(extracted).is_empty(),
            "rules files are audited code, not reference text"
        );
    }

    #[test]
    fn firebase_rules_files_are_admitted_as_audited_code_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        firebase_rules_fixture(dir.path());
        expect_firebase_rules_scan(&scan(dir.path()));
    }

    #[test]
    fn firebase_rules_files_are_admitted_as_audited_code_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        firebase_rules_fixture(dir.path());
        expect_firebase_rules_scan(&scan(dir.path()));
    }

    fn dart_fixture(root: &std::path::Path) {
        write(root, "lib/main.dart", "void main() {}\n");
        write(
            root,
            "lib/firebase_options.dart",
            "// File generated by FlutterFire CLI.\n",
        );
        write(root, "lib/models/user.g.dart", "part of 'user.dart';\n");
        write(
            root,
            "lib/models/user.freezed.dart",
            "part of 'user.dart';\n",
        );
        write(root, "lib/gen/assets.gen.dart", "class Assets {}\n");
        write(root, "test/mocks.mocks.dart", "class MockA {}\n");
        write(root, "lib/router.gr.dart", "class R {}\n");
        write(root, "lib/proto/a.pb.dart", "class A {}\n");
        write(root, "lib/proto/a.pbenum.dart", "class A {}\n");
        write(root, "lib/proto/a.pbjson.dart", "class A {}\n");
        write(root, "lib/proto/a.pbserver.dart", "class A {}\n");
        write(root, "lib/env.config.dart", "const k = 1;\n");
    }

    const DART_GENERATED: [&str; 9] = [
        "lib/gen/assets.gen.dart",
        "lib/models/user.freezed.dart",
        "lib/models/user.g.dart",
        "lib/proto/a.pb.dart",
        "lib/proto/a.pbenum.dart",
        "lib/proto/a.pbjson.dart",
        "lib/proto/a.pbserver.dart",
        "lib/router.gr.dart",
        "test/mocks.mocks.dart",
    ];

    #[test]
    fn dart_sources_are_admitted_and_generated_dart_stays_noise() {
        let none: &[String] = &[];
        for path in DART_GENERATED {
            assert!(is_noise_path(path, none), "{path}");
            assert!(
                !is_generated_only_noise(path, none),
                "{path} is dropped, not handed to the architectural tier"
            );
        }
        for path in [
            "lib/main.dart",
            "lib/firebase_options.dart",
            "lib/env.config.dart",
        ] {
            assert!(!is_noise_path(path, none), "{path}");
            assert!(has_code_ext(path), "{path}");
        }
    }

    fn expect_dart_scan(extracted: &ExtractedRepo) {
        assert_eq!(
            paths(extracted),
            [
                "lib/env.config.dart",
                "lib/firebase_options.dart",
                "lib/main.dart"
            ]
        );
        assert!(reference_paths(extracted).is_empty());
    }

    #[test]
    fn dart_sources_are_admitted_and_generated_dart_is_dropped_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        dart_fixture(dir.path());
        expect_dart_scan(&scan(dir.path()));
    }

    #[test]
    fn dart_sources_are_admitted_and_generated_dart_is_counted_as_noise_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        dart_fixture(dir.path());
        let extracted = scan(dir.path());
        let mut excluded = extracted.excluded_noise_paths.clone();
        excluded.sort();
        assert_eq!(excluded, DART_GENERATED);
        expect_dart_scan(&extracted);
    }

    #[test]
    fn the_firebase_hosting_cache_folder_is_noise() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ".firebase/hosting.abc.cache", "a,b\n");
        write(dir.path(), ".firebase/hosting.abc.json", "{}\n");
        write(dir.path(), ".firebaserc", "{}\n");
        let none: &[String] = &[];
        assert!(is_noise_path(".firebase/hosting.abc.cache", none));
        assert!(!is_noise_path(".firebaserc", none));
        assert_eq!(paths(&scan(dir.path())), [".firebaserc"]);
    }

    #[test]
    fn plist_config_is_admitted_as_config_text() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "ios/Runner/GoogleService-Info.plist",
            "<plist></plist>\n",
        );
        assert!(is_admissible_text("ios/Runner/GoogleService-Info.plist"));
        assert_eq!(
            paths(&scan(dir.path())),
            ["ios/Runner/GoogleService-Info.plist"]
        );
    }

    #[test]
    fn a_rules_file_from_another_tool_is_admitted_as_config_text() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "etc/udev/70-usb.rules", "ACTION==\"add\"\n");
        write(dir.path(), "monitoring/alerts.rules", "groups: []\n");
        assert_eq!(
            paths(&scan(dir.path())),
            ["etc/udev/70-usb.rules", "monitoring/alerts.rules"]
        );
    }

    /// 24a changed something for Flutter: a credential in a Dart source file is now read by the
    /// secrets floor. The key is assembled at runtime so no literal sits in this source.
    #[test]
    fn a_secret_planted_in_a_dart_file_is_now_caught_by_the_secrets_floor() {
        let dir = tempfile::tempdir().unwrap();
        let key = format!("sk_live_{}", "Zq9Xk3Pm7Rt2Vw5Yb8Nc4Jd6");
        write(
            dir.path(),
            "lib/config.dart",
            &format!("const stripeKey = '{key}';\n"),
        );
        write(dir.path(), "lib/main.dart", "void main() {}\n");
        let extracted = scan(dir.path());
        let findings = crate::onboard::audit::audit_files("o/r", &extracted.files);
        assert!(
            findings
                .iter()
                .any(|f| f.path == "lib/config.dart" && f.rule_id == "SEC-NO-VENDOR-TOKEN-1"),
            "the floor must read lib/config.dart: {findings:#?}"
        );
    }

    // ── H4: no silent loss — skipped files are named, by path ──────────────────

    fn sorted(mut v: Vec<String>) -> Vec<String> {
        v.sort();
        v
    }

    fn oversize_fixture(root: &std::path::Path) {
        write(root, "src/a.rs", "fn a() {}\n");
        write(root, "src/huge.rs", &"x".repeat(MAX_FILE_BYTES + 1));
        // Not admissible at all (no code extension), so not "skipped for size" either.
        write(root, "assets/huge.bin", &"x".repeat(MAX_FILE_BYTES + 1));
    }

    #[test]
    fn a_file_over_the_size_cap_is_listed_by_path_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        oversize_fixture(dir.path());
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/a.rs"]);
        assert_eq!(extracted.skipped_oversize, ["src/huge.rs"]);
        assert!(extracted.skipped_beyond_cap.is_empty());
    }

    #[test]
    fn a_file_over_the_size_cap_is_listed_by_path_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        oversize_fixture(dir.path());
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/a.rs"]);
        assert_eq!(extracted.skipped_oversize, ["src/huge.rs"]);
    }

    #[test]
    fn a_tracked_but_gitignored_oversize_file_is_listed_by_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .args(args)
                .current_dir(root)
                .status();
            matches!(status, Ok(s) if s.success())
        };
        if !git(&["init", "-q"]) {
            return; // no git on PATH: the union path is not exercisable here
        }
        write(root, "src/a.rs", "fn a() {}\n");
        write(root, "gen/big.rs", &"x".repeat(MAX_FILE_BYTES + 1));
        assert!(git(&["add", "-f", "src/a.rs", "gen/big.rs"]));
        write(root, ".gitignore", "gen/\n");
        let extracted = scan(root);
        assert_eq!(extracted.skipped_oversize, ["gen/big.rs"]);
    }

    fn cap_fixture(root: &std::path::Path) {
        for i in 0..5 {
            write(root, &format!("src/f{i}.rs"), "fn f() {}\n");
        }
        write(
            root,
            "assets/logo.png",
            "not admissible, never counted against the cap\n",
        );
    }

    #[test]
    fn files_beyond_the_file_cap_are_listed_by_path_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        cap_fixture(dir.path());
        let extracted = read_local_repo_files_noise_denylist(
            dir.path(),
            &[],
            3,
            &crate::onboard::scope::RepoScope::none(),
        )
        .expect("walk succeeds");
        assert!(extracted.truncated);
        assert_eq!(extracted.files.len(), 3);
        assert_eq!(extracted.skipped_beyond_cap.len(), 2);
        let mut all: Vec<String> = extracted.files.iter().map(|(p, _)| p.clone()).collect();
        all.extend(extracted.skipped_beyond_cap);
        assert_eq!(
            sorted(all),
            [
                "src/f0.rs",
                "src/f1.rs",
                "src/f2.rs",
                "src/f3.rs",
                "src/f4.rs"
            ],
            "every admissible file is either read or named as beyond the cap"
        );
    }

    #[test]
    fn files_beyond_the_file_cap_are_listed_by_path_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        cap_fixture(dir.path());
        let extracted = read_local_repo_files_gitignore(
            dir.path(),
            &[],
            3,
            &crate::onboard::scope::RepoScope::none(),
        )
        .expect("walk succeeds");
        assert!(extracted.truncated);
        assert_eq!(extracted.files.len(), 3);
        let mut all: Vec<String> = extracted.files.iter().map(|(p, _)| p.clone()).collect();
        all.extend(extracted.skipped_beyond_cap);
        assert_eq!(
            sorted(all),
            [
                "src/f0.rs",
                "src/f1.rs",
                "src/f2.rs",
                "src/f3.rs",
                "src/f4.rs"
            ]
        );
    }

    #[test]
    fn a_tree_under_the_cap_lists_nothing_as_skipped() {
        let dir = tempfile::tempdir().unwrap();
        cap_fixture(dir.path());
        let extracted = scan(dir.path());
        assert!(!extracted.truncated);
        assert!(extracted.skipped_beyond_cap.is_empty());
        assert!(extracted.skipped_oversize.is_empty());
    }

    // ── H8 / H9: secret-bearing and source files the walk used to drop unseen ───────────────

    #[test]
    fn h8_files_that_carry_secrets_or_source_are_admitted() {
        for yes in [
            "deploy/server.key",
            "infra/prod.tfvars",
            "infra/terraform.tfstate",
            "keys/AuthKey_ABC123.p8",
            "android/app/build.gradle",
            "android/app/build.gradle.kts",
            "settings.kts",
            "config/web.config",
            "pom.xml",
            "src/Main.scala",
            "src/util.cc",
            "include/util.hpp",
            "scripts/deploy.ps1",
            "scripts/deploy.bat",
            "notebooks/analysis.ipynb",
            "src/App.vue",
            "src/Page.svelte",
            "src/pages/index.astro",
            "home/.aws/credentials",
            "credentials",
            "kubeconfig",
            "ops/kubeconfig",
            "keys/id_rsa",
            "keys/id_ed25519",
            "keys/id_rsa_deploy",
        ] {
            assert!(is_admissible_text(yes), "{yes} must be audited");
        }
        // `README` counts as docs since #996 item 3 (owner ruling); `notes` and `run` are
        // extensionless names not on the list.
        for no in [
            "run",
            "notes",
            "keys/id_rsa.pub",
            "logo.png",
            "Makefile.bak",
        ] {
            assert!(!is_admissible_text(no), "{no} must stay out");
        }
    }

    #[test]
    fn h9_a_pem_private_key_file_is_read_and_reaches_the_floor() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "deploy/server.key",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIBOgIBAAJBAKj34GkxFhD90vcNLYLInFEX6Ppy1tPf9Cnzj4p4WGeKLs1Pt8Qu\n-----END RSA PRIVATE KEY-----\n",
        );
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["deploy/server.key"]);
        let findings = crate::onboard::audit::audit_files("o/r", &extracted.files);
        assert!(
            findings
                .iter()
                .any(|f| f.path == "deploy/server.key" && f.rule_id == "SEC-NO-SECRET-FILE-1"),
            "{findings:#?}"
        );
    }

    #[test]
    fn h9_a_utf16_file_with_a_byte_order_mark_is_decoded_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let text = "CREATE TABLE users (id int);\r\n";
        let mut bytes: Vec<u8> = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let full = dir.path().join("db/schema.sql");
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, &bytes).unwrap();
        let big_endian: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        fs::write(dir.path().join("db/other.sql"), &big_endian).unwrap();
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["db/other.sql", "db/schema.sql"]);
        assert!(extracted
            .files
            .iter()
            .all(|(_, content)| content.contains("CREATE TABLE users")));
        assert!(extracted.skipped_unreadable.is_empty());
    }

    #[test]
    fn h9_a_file_that_is_not_text_is_named_as_skipped_not_dropped() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("deploy")).unwrap();
        fs::write(
            dir.path().join("deploy/store.p12"),
            [0x30, 0x82, 0x00, 0xFF, 0xFE],
        )
        .unwrap();
        write(dir.path(), "src/main.rs", "fn main() {}\n");
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/main.rs"]);
        assert_eq!(extracted.skipped_unreadable, ["deploy/store.p12"]);
    }

    #[test]
    fn h9_the_path_rule_runs_over_a_file_the_walk_could_not_read() {
        let findings = crate::onboard::audit::audit_unread_paths(
            "o/r",
            &[
                "deploy/store.p12".to_string(),
                "src/huge.rs".to_string(),
                "keys/big.pem".to_string(),
            ],
            &[],
        );
        let hits: Vec<&str> = findings.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(hits, ["deploy/store.p12", "keys/big.pem"], "{findings:#?}");
        assert!(findings
            .iter()
            .all(|f| f.rule_id == "SEC-NO-SECRET-FILE-1" && f.line == 0));
    }

    #[test]
    fn h8_a_tfstate_with_a_single_line_json_escaped_pem_is_flagged_and_never_quoted() {
        let dir = tempfile::tempdir().unwrap();
        let body = "MIIBOgIBAAJBAKj34GkxFhD90vcNLYLInFEX6Ppy1tPf9Cnzj4p4WGeKLs1Pt8QuKUpRKfFLfRYC9AIKjbJTWit";
        // Terraform state writes a PEM on one line, newlines as JSON escapes.
        let state = format!(
            "{{\"resources\":[{{\"instances\":[{{\"attributes\":{{\"private_key_pem\":\
             \"-----BEGIN RSA PRIVATE KEY-----\\n{body}\\n-----END RSA PRIVATE KEY-----\\n\"}}}}]}}]}}\n"
        );
        write(dir.path(), "infra/terraform.tfstate", &state);
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["infra/terraform.tfstate"]);
        let findings = crate::onboard::audit::audit_files("o/r", &extracted.files);
        assert!(
            findings.iter().any(|f| f.path == "infra/terraform.tfstate"),
            "the state file is flagged: {findings:#?}"
        );
        for f in &findings {
            let shown = format!("{} {} {:?}", f.snippet, f.detail, f.captures);
            assert!(
                !shown.contains(&body[..24]),
                "the key material must not be quoted: {shown}"
            );
        }
    }

    fn sizes_of(pairs: &[(&str, u64)]) -> std::collections::HashMap<String, u64> {
        pairs.iter().map(|(p, n)| ((*p).to_string(), *n)).collect()
    }

    /// The total budget has a hard edge: a file that exactly fills what is left is searched, one
    /// byte more is not, and the order is by path whatever order the walk listed the files in.
    #[test]
    fn the_secret_search_budget_has_a_hard_edge_and_a_stable_order() {
        let sizes = sizes_of(&[("b.js", 60), ("a.js", 40), ("c.js", 1)]);
        let listed = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
        // Just under: 40 + 60 = 100 fits a budget of 100 exactly (the edge itself is inside).
        let mut used = 0;
        let (searched, over) =
            plan_secret_search(&listed(&["b.js", "a.js"]), &sizes, &mut used, 100);
        assert_eq!(
            (searched, over, used),
            (listed(&["a.js", "b.js"]), vec![], 100)
        );
        // Just over: one more byte and the last file in path order is not searched.
        let mut used = 0;
        let (searched, over) =
            plan_secret_search(&listed(&["b.js", "a.js", "c.js"]), &sizes, &mut used, 100);
        assert_eq!(searched, listed(&["a.js", "b.js"]));
        assert_eq!(over, listed(&["c.js"]));
        assert_eq!(used, 100, "an unsearched file spends nothing");
        // The budget is the run's: bytes spent by an earlier repo leave less for the next.
        let mut used = 50;
        let (searched, over) =
            plan_secret_search(&listed(&["a.js", "b.js"]), &sizes, &mut used, 100);
        assert_eq!((searched, over), (listed(&["a.js"]), listed(&["b.js"])));
        assert_eq!(used, 90);
    }

    #[test]
    fn the_secret_search_budget_is_whole_files_of_the_ceiling_size() {
        assert_eq!(
            MAX_SECRET_SEARCH_TOTAL_BYTES % MAX_SECRET_SCAN_BYTES as u64,
            0
        );
        assert!(MAX_SECRET_SEARCH_TOTAL_BYTES >= MAX_SECRET_SCAN_BYTES as u64);
        assert_eq!(secret_search_budget_label(), "200 MB");
    }

    /// The secret search reads at most the ceiling plus one byte: a file that grew after the walk
    /// is over the ceiling, never read whole.
    #[test]
    fn the_secret_search_read_is_capped_at_the_ceiling() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "small.js", "var a = 1;\n");
        assert_eq!(
            read_for_secret_search(dir.path(), "small.js"),
            SecretRead::Text("var a = 1;\n".to_string())
        );
        let at = dir.path().join("at.js");
        std::fs::write(&at, vec![b'x'; MAX_SECRET_SCAN_BYTES]).unwrap();
        assert!(matches!(
            read_for_secret_search(dir.path(), "at.js"),
            SecretRead::Text(_)
        ));
        let grown = dir.path().join("grown.js");
        let f = std::fs::File::create(&grown).unwrap();
        f.set_len(MAX_SECRET_SCAN_BYTES as u64 + 1).unwrap();
        assert_eq!(
            read_for_secret_search(dir.path(), "grown.js"),
            SecretRead::OverCeiling
        );
        std::fs::write(dir.path().join("bin.p12"), [0xFFu8; 64]).unwrap();
        assert_eq!(
            read_for_secret_search(dir.path(), "bin.p12"),
            SecretRead::NotText
        );
        assert_eq!(
            read_for_secret_search(dir.path(), "gone.js"),
            SecretRead::NotText
        );
    }

    // ── Item 31: the exclusion list (excluded by agreement) and the 1 MiB read limit ────────

    fn scan_excluding(root: &std::path::Path, patterns: &[&str]) -> ExtractedRepo {
        let patterns: Vec<String> = patterns.iter().map(|p| p.to_string()).collect();
        let scope = crate::onboard::scope::ScanScope::from_patterns(&patterns)
            .unwrap()
            .for_repo("acme/app");
        read_local_repo_files(root, &scope).unwrap()
    }

    fn exclusion_fixture(root: &std::path::Path) {
        write(root, "src/a.rs", "fn a() {}\n");
        write(
            root,
            "seeds/data.js",
            "const rows = [1, 2, 3];\n\nexport default rows;\n",
        );
        write(root, "seeds/notes.md", "# seed notes, reference text\n");
        write(root, "seeds/package-lock.json", "{}\n");
    }

    fn excluded_expectations(extracted: &ExtractedRepo) {
        let read: Vec<String> = paths(extracted)
            .into_iter()
            .filter(|p| p != ".gitignore")
            .collect();
        assert_eq!(read, ["src/a.rs"]);
        // The noise file in the folder is named too: an agreed exclusion wins over noise.
        assert_eq!(
            extracted.excluded_by_agreement,
            ["seeds/data.js", "seeds/notes.md", "seeds/package-lock.json"]
        );
        assert_eq!(
            extracted.skipped_sizes.get("seeds/data.js").copied(),
            Some(46),
            "the size of an excluded file is recorded for Coverage"
        );
        assert!(
            extracted
                .reference_files
                .iter()
                .all(|(p, _)| !p.starts_with("seeds/")),
            "an excluded folder gives no reference text: {:?}",
            extracted.reference_files
        );
        assert!(
            extracted
                .excluded_noise_paths
                .iter()
                .all(|p| p != "seeds/data.js"),
            "an excluded file is not also counted as noise"
        );
    }

    #[test]
    fn an_excluded_file_is_not_read_and_is_named_in_a_non_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        exclusion_fixture(dir.path());
        excluded_expectations(&scan_excluding(dir.path(), &["app/seeds/**"]));
    }

    #[test]
    fn an_excluded_file_is_not_read_and_is_named_in_a_git_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        exclusion_fixture(dir.path());
        excluded_expectations(&scan_excluding(dir.path(), &["app/seeds/**"]));
    }

    #[test]
    fn an_excluded_file_is_not_read_when_it_is_tracked_but_gitignored() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| {
            matches!(
                std::process::Command::new("git").args(crate::test_git::DETERMINISTIC_GIT).args(args).current_dir(root).status(),
                Ok(s) if s.success()
            )
        };
        if !git(&["init", "-q"]) {
            return; // no git on PATH: the union path is not exercisable here
        }
        exclusion_fixture(root);
        assert!(git(&[
            "add",
            "-f",
            "src/a.rs",
            "seeds/data.js",
            "seeds/notes.md",
            "seeds/package-lock.json"
        ]));
        write(root, ".gitignore", "seeds/\n");
        excluded_expectations(&scan_excluding(root, &["app/seeds/**"]));
    }

    #[test]
    fn without_an_exclusion_the_same_files_are_read() {
        let dir = tempfile::tempdir().unwrap();
        exclusion_fixture(dir.path());
        let extracted = scan(dir.path());
        assert_eq!(
            paths(&extracted),
            ["seeds/data.js", "seeds/notes.md", "src/a.rs"],
            "a doc is read like any other hand-written file"
        );
        assert!(extracted.excluded_by_agreement.is_empty());
        assert_eq!(extracted.excluded_noise_paths, ["seeds/package-lock.json"]);
    }

    /// RULING (coordinator, round 1 item 5): an agreed exclusion wins over every other class.
    /// A noise file the list names is never read, never counted in any figure (not as noise
    /// either), and named only as excluded by agreement.
    #[test]
    fn an_exclusion_by_agreement_wins_over_noise() {
        let dir = tempfile::tempdir().unwrap();
        exclusion_fixture(dir.path());
        let extracted = scan_excluding(dir.path(), &["app/seeds/package-lock.json"]);
        assert_eq!(extracted.excluded_by_agreement, ["seeds/package-lock.json"]);
        assert!(
            extracted.excluded_noise_paths.is_empty(),
            "{:?}",
            extracted.excluded_noise_paths
        );
        assert_eq!(extracted.excluded_noise, 0);
    }

    #[test]
    fn an_over_limit_file_that_is_excluded_by_agreement_blocks_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.rs", "fn a() {}\n");
        write(dir.path(), "seeds/big.js", &"x".repeat(MAX_FILE_BYTES + 1));
        let plain = scan(dir.path());
        assert_eq!(plain.skipped_oversize, ["seeds/big.js"]);
        assert_eq!(
            plain.over_limit_files(),
            [OverLimitFile {
                path: "seeds/big.js".to_string(),
                bytes: MAX_FILE_BYTES as u64 + 1,
                display: String::new(),
                reason: String::new(),
            }]
        );
        let agreed = scan_excluding(dir.path(), &["app/seeds/big.js"]);
        assert!(agreed.skipped_oversize.is_empty());
        assert!(agreed.over_limit_files().is_empty());
        assert_eq!(agreed.excluded_by_agreement, ["seeds/big.js"]);
    }

    /// Item 31 step 4: the read limit is 1 MiB, the number every label takes from the constant.
    #[test]
    fn the_read_limit_is_one_mebibyte_and_a_file_at_the_limit_is_read() {
        assert_eq!(MAX_FILE_BYTES, 1024 * 1024);
        assert_eq!(max_file_label(), "1 MB");
        let dir = tempfile::tempdir().unwrap();
        // Short lines: a single 1 MiB line would also have a line longer than the read page.
        write(
            dir.path(),
            "src/at_limit.rs",
            &"x\n".repeat(MAX_FILE_BYTES / 2),
        );
        write(dir.path(), "src/over.rs", &"x".repeat(MAX_FILE_BYTES + 1));
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/at_limit.rs"]);
        assert_eq!(extracted.skipped_oversize, ["src/over.rs"]);
    }

    /// Item 31 step 1: the walks classify through one function, so a rule added there reaches all
    /// three. A second `is_admissible_text(&rel)` call in a walk body would be a copy of it.
    #[test]
    fn the_three_walks_classify_through_one_function() {
        let source = include_str!("files.rs");
        let production = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        assert_eq!(
            production.matches("is_admissible_text(&rel)").count(),
            1,
            "only WalkSink::classify decides whether a walked file is admissible"
        );
        assert_eq!(
            production.matches("sink.classify(").count(),
            3,
            "the gitignore walk, the git ls-files union and the plain walk each classify through it"
        );
    }

    /// Gap 5 (coordinator ruling): an admitted file with a line longer than the room's read page
    /// cannot be read in full, so it is treated like an over-limit file: not read for the
    /// inspection, listed with the reason, and warned about at the start (never a refusal).
    #[test]
    fn a_file_with_a_line_longer_than_the_read_page_is_not_read_and_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.rs", "fn a() {}\n");
        write(
            dir.path(),
            "data/ok.js",
            &format!("{}\n", "x".repeat(90_000)),
        );
        write(
            dir.path(),
            "data/wide.js",
            &format!("var a;\n{}\n", "y".repeat(100_001)),
        );
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["data/ok.js", "src/a.rs"]);
        assert_eq!(extracted.skipped_long_line, ["data/wide.js"]);
        let listed = extracted.over_limit_files();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, "data/wide.js");
        assert_eq!(listed[0].reason, long_line_label());
        assert_eq!(long_line_label(), "has a line longer than 97 KB");
        // Excluded by agreement, it no longer blocks.
        let agreed = scan_excluding(dir.path(), &["app/data/wide.js"]);
        assert!(agreed.over_limit_files().is_empty());
    }

    /// #990: a TOML file nested deeper than its parsers can read on a runtime worker's stack is
    /// refused by name before any parser sees it: not read for the inspection, listed with the
    /// reason, warned about at the start, its text kept for the secret checks only. A real
    /// manifest and a deep file of another type are read as before.
    #[test]
    fn a_toml_file_nested_past_the_depth_limit_is_not_read_and_is_listed() {
        let limit = camerata_ai_detect::toml_guard::MAX_TOML_NESTING;
        let arrays = |n: usize| format!("x = {}1{}\n", "[".repeat(n), "]".repeat(n));
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"acme\"\n\n[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
        );
        write(dir.path(), "config/at_limit.toml", &arrays(limit));
        write(dir.path(), "config/Deep.TOML", &arrays(limit + 1));
        write(dir.path(), "data/deep.json", &arrays(limit + 1));
        // A byte order mark first (the parser drops it) must not hide the header after it.
        let parts: Vec<String> = (0..=limit).map(|i| format!("k{i}")).collect();
        let bom_header = format!("\u{FEFF}[{}]\nz = 1\n", parts.join("."));
        write(dir.path(), "config/marked.toml", &bom_header);
        let extracted = scan(dir.path());
        assert_eq!(
            paths(&extracted),
            ["Cargo.toml", "config/at_limit.toml", "data/deep.json"]
        );
        assert_eq!(
            extracted.skipped_too_deep,
            ["config/Deep.TOML", "config/marked.toml"]
        );
        assert_eq!(
            extracted.too_deep_contents,
            [
                ("config/Deep.TOML".to_string(), arrays(limit + 1)),
                ("config/marked.toml".to_string(), bom_header.clone()),
            ]
        );
        let listed = extracted.over_limit_files();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].path, "config/Deep.TOML");
        assert_eq!(listed[0].reason, too_deep_label());
        assert_eq!(listed[1].path, "config/marked.toml");
        assert_eq!(listed[1].reason, too_deep_label());
        assert_eq!(
            too_deep_label(),
            "nested more than 32 levels deep, too deep to read safely"
        );
    }

    /// #990 review: the TOML dependency files the walk does not read itself but later stages parse
    /// from disk (`Cargo.lock` and `poetry.lock` are lockfile noise, `uv.lock` a type nothing
    /// recognizes, `Pipfile` a type not inspected yet) are named by the walk when nested past the
    /// depth limit, in the pre-start warning as well as the not-read list; one at the limit keeps
    /// its old place. A lockfile inside a noise folder is left to the stage that reads it.
    #[test]
    fn a_dependency_file_read_from_disk_and_nested_past_the_limit_is_named_by_the_walk() {
        let limit = camerata_ai_detect::toml_guard::MAX_TOML_NESTING;
        let arrays = |n: usize| format!("deep = {}1{}\n", "[".repeat(n), "]".repeat(n));
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.rs", "fn a() {}\n");
        for name in ["Pipfile", "poetry.lock", "uv.lock", "Cargo.lock"] {
            write(dir.path(), name, &arrays(limit + 1));
            write(dir.path(), &format!("ok/{name}"), &arrays(limit));
        }
        write(dir.path(), "vendor/acme-dep/Cargo.lock", &arrays(limit + 1));
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/a.rs"]);
        let warned: Vec<(String, String)> = extracted
            .over_limit_files()
            .into_iter()
            .map(|f| (f.path, f.reason))
            .collect();
        let too_deep = |p: &str| (p.to_string(), too_deep_label());
        assert_eq!(
            warned,
            [
                too_deep("Cargo.lock"),
                too_deep("Pipfile"),
                too_deep("poetry.lock"),
                too_deep("uv.lock"),
            ]
        );
        assert_eq!(extracted.not_inspected, ["ok/Pipfile"]);
        assert_eq!(extracted.unrecognized, ["ok/uv.lock"]);
    }

    /// GitHub #338: every entry of the not-inspected list is a type no admission list reads, so a
    /// file is never both read and listed as not read; and the walk lists such a file only when
    /// nothing prunes or excludes it first.
    #[test]
    fn a_type_not_inspected_yet_is_listed_only_when_nothing_else_claims_it() {
        for entry in NOT_INSPECTED_TYPES {
            let path = match entry.strip_prefix('.') {
                Some(ext) => format!("src/sample.{ext}"),
                None => format!("src/{entry}"),
            };
            assert!(is_not_inspected_type(&path), "{path}");
            assert!(!is_admissible_text(&path), "{path} is admitted and listed");
        }
        assert!(is_not_inspected_type("Views/Index.CSHTML"));
        assert!(!is_not_inspected_type("src/main.rs"));
        assert!(!is_not_inspected_type("src/gemfile"));

        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.rs", "fn a() {}\n");
        write(dir.path(), "schema.graphql", "type Query { a: Int }\n");
        write(dir.path(), "Views/Index.cshtml", "<h1>Hi</h1>\n");
        write(dir.path(), "Gemfile", "source 'https://rubygems.org'\n");
        write(
            dir.path(),
            "node_modules/dep/schema.graphql",
            "type Dep { a: Int }\n",
        );
        write(dir.path(), "vendor/lib/view.twig", "{{ a }}\n");
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/a.rs"]);
        assert_eq!(
            extracted.not_inspected,
            ["Gemfile", "Views/Index.cshtml", "schema.graphql"]
        );
        // Noise stays noise, and is not counted as excluded noise either (as before).
        assert_eq!(extracted.excluded_noise, 0);
        assert!(extracted.skipped_sizes.contains_key("schema.graphql"));
        // An agreed exclusion wins: the excluded view is named as excluded by agreement, like an
        // admissible file, and is not listed as not inspected.
        let agreed = scan_excluding(dir.path(), &["app/Views/**"]);
        assert_eq!(agreed.not_inspected, ["Gemfile", "schema.graphql"]);
        assert_eq!(agreed.excluded_by_agreement, ["Views/Index.cshtml"]);
    }

    /// #855: a Solidity contract is smart contract code and a `.zzz` file is a type nothing
    /// recognizes. Neither is read; each is named under its own reason, and the operator tally of
    /// unclassified types is kept as it was.
    #[test]
    fn a_contract_and_an_unknown_type_are_each_named_never_read() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.ts", "export const a = 1;\n");
        write(
            dir.path(),
            "contracts/Token.sol",
            "pragma solidity ^0.8.0;\ncontract Token {}\n",
        );
        write(dir.path(), "a.zzz", "made up\n");
        let extracted = scan(dir.path());
        assert_eq!(paths(&extracted), ["src/a.ts"]);
        assert_eq!(extracted.not_inspected, ["contracts/Token.sol"]);
        assert_eq!(extracted.unrecognized, ["a.zzz"]);
        assert_eq!(extracted.unclassified_types, [(".zzz".to_string(), 1)]);
        let (plain, versions, smart) = split_not_inspected(&extracted.not_inspected);
        assert!(plain.is_empty() && versions.is_empty());
        assert_eq!(smart, ["contracts/Token.sol"]);

        let mut list = crate::scan_ledger::SkippedFileList::default();
        list.record_repo(
            "acme/app",
            crate::scan_ledger::RepoSkips {
                too_deeply_nested: Vec::new(),
                oversize: Vec::new(),
                beyond_cap: Vec::new(),
                not_text: Vec::new(),
                excluded_by_agreement: Vec::new(),
                long_line: Vec::new(),
                generated: Vec::new(),
                generated_unsearched: Vec::new(),
                not_inspected_type: extracted.not_inspected.clone(),
                excluded_never_read: Vec::new(),
                symlink: Vec::new(),
                submodule: Vec::new(),
                name_not_text: Vec::new(),
                sizes: &extracted.skipped_sizes,
                file_cap: extracted.file_cap,
                unrecognized: extracted.unrecognized.clone(),
                unrecognized_types: extracted.unclassified_types.clone(),
            },
        );
        let totals = list.totals();
        let tally = list.unrecognized_types();
        assert_eq!(tally.len(), 1);
        assert_eq!(
            (
                tally[0].repo.as_str(),
                tally[0].extension.as_str(),
                tally[0].files
            ),
            ("acme/app", ".zzz", 1)
        );
        let rows: Vec<(String, crate::scan_ledger::SkipReason)> = list
            .finish()
            .0
            .into_iter()
            .map(|f| (f.path, f.reason))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "contracts/Token.sol".to_string(),
                    crate::scan_ledger::SkipReason::SmartContract
                ),
                (
                    "a.zzz".to_string(),
                    crate::scan_ledger::SkipReason::UnrecognizedType
                ),
            ]
        );
        assert_eq!(
            crate::scan_ledger::SkipReason::SmartContract.label(),
            "Smart contract code (outside this inspection)"
        );
        assert_eq!(
            crate::scan_ledger::SkipReason::UnrecognizedType.label(),
            "File type not recognized"
        );
        assert_eq!(totals.smart_contract, 1);
        assert_eq!(totals.unrecognized_type, 1);
        assert_eq!(
            not_read_type_line(".zzz", 1),
            "File type not recognized (.zzz, 1 file)"
        );
    }

    /// Round 1: which listed names carry the second label is derived from the readers' own
    /// lists, so a name a reader opens cannot be called plainly not read, and none is missed.
    #[test]
    fn the_names_the_readers_open_carry_the_versions_label() {
        for opened in [
            "src/App.csproj",
            "a/b.fsproj",
            "a/b.VBPROJ",
            "Directory.Build.props",
            "Gemfile",
            "Pipfile",
            "svc/go.mod",
            "mix.exs",
        ] {
            assert!(is_not_inspected_type(opened), "{opened} is listed");
            assert!(
                is_versions_only_type(opened),
                "{opened} is read for versions"
            );
        }
        for plain in [
            "Views/Index.cshtml",
            "Directory.Packages.props",
            "Rakefile",
            "a.sln",
        ] {
            assert!(is_not_inspected_type(plain), "{plain} is listed");
            assert!(
                !is_versions_only_type(plain),
                "{plain} is read by no reader"
            );
        }
        // Every listed entry with a reader is one of the names above: nothing the readers open
        // is left plain.
        let opened: Vec<&str> = NOT_INSPECTED_TYPES
            .iter()
            .copied()
            .filter(|e| {
                let sample = match e.strip_prefix('.') {
                    Some(ext) => format!("sample.{ext}"),
                    None => (*e).to_string(),
                };
                is_versions_only_type(&sample)
            })
            .collect();
        assert_eq!(
            opened,
            [".csproj", ".vbproj", ".fsproj", "go.mod", "Gemfile", "Pipfile"]
        );
        let (plain, versions, smart) = split_not_inspected(&[
            "a/Index.cshtml".to_string(),
            "a/App.csproj".to_string(),
            "contracts/Token.sol".to_string(),
        ]);
        assert_eq!(
            (plain, versions, smart),
            (
                vec!["a/Index.cshtml".to_string()],
                vec!["a/App.csproj".to_string()],
                vec!["contracts/Token.sol".to_string()]
            )
        );
    }

    /// Round 1: the method text says a file of a type not inspected yet is listed as not read.
    #[test]
    fn the_method_sentence_states_the_not_read_listing() {
        assert!(
            inspected_types_sentence(Some(true)).contains(
                "A file of a type not inspected yet is listed under Coverage as not read."
            ),
            "{}",
            inspected_types_sentence(Some(true))
        );
    }

    /// #619: the method text claims the secret search over build output, vendored code and
    /// lockfiles only when it ran, and says it did not when it did not.
    #[test]
    fn the_method_sentence_claims_the_search_over_pruned_files_only_when_it_ran() {
        let ran = inspected_types_sentence(Some(true));
        assert!(ran.contains(
            "Build output, vendored code and lockfiles are not read or counted; Coverage states how many of them the pattern checks for secrets searched."
        ), "{ran}");
        let not_ran = inspected_types_sentence(None);
        assert!(not_ran.contains(
            "Build output, vendored code and lockfiles are not read or counted, and were not searched for secrets in this run."
        ), "{not_ran}");
        assert!(!not_ran.contains("searched for secrets by"), "{not_ran}");
    }

    #[test]
    fn a_tracked_path_that_is_not_utf8_is_named_and_does_not_hide_the_other_tracked_files() {
        use std::os::unix::ffi::OsStrExt;
        let run = |root: &std::path::Path, args: &[&std::ffi::OsStr]| {
            let out = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            out
        };
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        let os = std::ffi::OsStr::new;
        run(root, &[os("init"), os("-q")]);
        write(root, ".gitignore", "hidden/\n");
        write(root, "hidden/kept.py", "def kept():\n    return 1\n");
        write(root, "main.py", "def main():\n    return 2\n");
        run(root, &[os("add"), os("-f"), os("hidden/kept.py")]);
        run(root, &[os("add"), os("main.py")]);
        // An index entry whose path bytes are not UTF-8; the file system cannot hold the name.
        let blob = {
            use std::io::Write;
            let mut child = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(root)
                .args(["hash-object", "-w", "--stdin"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(b"x = 1\n").unwrap();
            let out = child.wait_with_output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        let mut arg: Vec<u8> = format!("100644,{blob},").into_bytes();
        arg.extend_from_slice(b"legacy_\xff.py");
        run(
            root,
            &[
                os("update-index"),
                os("--add"),
                os("--cacheinfo"),
                std::ffi::OsStr::from_bytes(&arg),
            ],
        );

        let extracted = scan(root);
        let read = paths(&extracted);
        assert!(read.contains(&"main.py".to_string()), "{read:?}");
        assert!(
            read.contains(&"hidden/kept.py".to_string()),
            "the tracked file under a .gitignore pattern is read: {read:?}"
        );
        assert_eq!(
            extracted.names_not_text,
            ["legacy_\\xFF.py"],
            "the bad path is named as not read, invalid bytes shown as hex"
        );
        assert!(extracted.skipped_unreadable.is_empty());

        // The Coverage count: the left-out counts add up to the total.
        let mut list = crate::scan_ledger::SkippedFileList::default();
        list.record_repo(
            "acme/app",
            crate::scan_ledger::RepoSkips {
                too_deeply_nested: Vec::new(),
                oversize: extracted.skipped_oversize.clone(),
                beyond_cap: extracted.skipped_beyond_cap.clone(),
                not_text: extracted.skipped_unreadable.clone(),
                excluded_by_agreement: extracted.excluded_by_agreement.clone(),
                long_line: extracted.skipped_long_line.clone(),
                generated: extracted.generated.clone(),
                generated_unsearched: Vec::new(),
                not_inspected_type: extracted.not_inspected.clone(),
                excluded_never_read: Vec::new(),
                symlink: extracted.symlinks.clone(),
                submodule: extracted.submodules.clone(),
                name_not_text: extracted.names_not_text.clone(),
                sizes: &extracted.skipped_sizes,
                file_cap: extracted.file_cap,
                unrecognized: Vec::new(),
                unrecognized_types: Vec::new(),
            },
        );
        let totals = list.totals();
        assert_eq!(totals.name_not_text, 1);
        assert_eq!(totals.not_text, 0);
        assert_eq!(totals.total(), 1);
        assert_eq!(
            crate::scan_ledger::SkipReason::NameNotText.label(),
            "a file name that is not UTF-8 text; the file is not read"
        );
    }

    /// A repo whose index also holds each of `bad` (raw path bytes, not UTF-8). The file system
    /// cannot hold such a name, so the entries are put into the index only.
    fn repo_with_index_only_paths(root: &std::path::Path, bad: &[&[u8]]) {
        use std::os::unix::ffi::OsStrExt;
        let git = |args: &[&std::ffi::OsStr]| {
            let out = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            out
        };
        let os = std::ffi::OsStr::new;
        git(&[os("init"), os("-q")]);
        write(root, "main.py", "def main():\n    return 2\n");
        git(&[os("add"), os("main.py")]);
        let blob = {
            use std::io::Write;
            let mut child = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .current_dir(root)
                .args(["hash-object", "-w", "--stdin"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(b"x = 1\n").unwrap();
            let out = child.wait_with_output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        for name in bad {
            let mut arg: Vec<u8> = format!("100644,{blob},").into_bytes();
            arg.extend_from_slice(name);
            git(&[
                os("update-index"),
                os("--add"),
                os("--cacheinfo"),
                std::ffi::OsStr::from_bytes(&arg),
            ]);
        }
    }

    /// #855 review round 2: a tracked file whose name is not UTF-8 and whose type nothing
    /// recognizes is named as not read for its name, never silent.
    #[test]
    fn a_bad_name_of_an_unrecognized_type_is_named_not_silent() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        repo_with_index_only_paths(root, &[b"notes_\xff.zzz"]);
        let extracted = scan(root);
        assert_eq!(extracted.names_not_text, ["notes_\\xFF.zzz"]);
        assert!(
            extracted.unrecognized.is_empty(),
            "{:?}",
            extracted.unrecognized
        );
    }

    #[test]
    fn two_bad_names_that_differ_in_one_byte_are_both_named_and_counted() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        repo_with_index_only_paths(root, &[b"caf\xe9.py", b"caf\xe8.py"]);
        let extracted = scan(root);
        assert_eq!(
            extracted.names_not_text,
            ["caf\\xE8.py", "caf\\xE9.py"],
            "each invalid byte is shown as an uppercase hex escape, so no two names collapse"
        );
        let mut list = crate::scan_ledger::SkippedFileList::default();
        for name in &extracted.names_not_text {
            list.push(
                "acme/app",
                name.clone(),
                crate::scan_ledger::SkipReason::NameNotText,
            );
        }
        assert_eq!(list.totals().name_not_text, 2);
        assert_eq!(list.totals().total(), 2);
    }

    #[test]
    fn a_bad_name_gets_the_same_exclusion_type_and_noise_checks_as_a_good_one() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        repo_with_index_only_paths(
            root,
            &[
                b"seeds/data_\xff.py",
                b"logo_\xff.png",
                b"node_modules/dep_\xff.js",
                b"src/legacy_\xff.py",
                b"Views/Index_\xff.cshtml",
            ],
        );
        let scope = crate::onboard::scope::ScanScope::from_patterns(&["app/seeds/**".to_string()])
            .unwrap()
            .for_repo("acme/app");
        let extracted = read_local_repo_files(root, &scope).unwrap();
        assert_eq!(
            extracted.names_not_text,
            [
                "Views/Index_\\xFF.cshtml",
                "logo_\\xFF.png",
                "src/legacy_\\xFF.py"
            ],
            "a bad name of a type not inspected yet is named too, as a good one is; so is one of \
             a type nothing recognizes (#855), as a good one is"
        );
        assert_eq!(
            extracted.excluded_by_agreement,
            ["seeds/data_\\xFF.py"],
            "a bad name under an excluded folder is excluded by agreement"
        );
        assert_eq!(
            extracted.matched_patterns,
            [0],
            "and the pattern is marked matched"
        );
    }

    // ── GitHub #357: a link gets the agreement exclusion like any file ─────────────────────

    /// `git init` and `git add .` in `root`.
    fn git_init_and_add(root: &std::path::Path) {
        for args in [&["init", "-q"][..], &["add", "."][..]] {
            let ok = std::process::Command::new("git")
                .args(crate::test_git::DETERMINISTIC_GIT)
                .args(args)
                .current_dir(root)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        }
    }

    /// A link under an excluded folder, a link of an excluded file type and a link the list does
    /// not name, plus the real files they point to.
    #[cfg(unix)]
    fn linked_exclusion_fixture(root: &std::path::Path) {
        use std::os::unix::fs::symlink;
        write(root, "src/main.rs", "fn main() {}\n");
        write(root, "db/schema.sql", "select 1;\n");
        fs::create_dir_all(root.join("seeds")).unwrap();
        symlink("../src/main.rs", root.join("seeds/alias.rs")).unwrap();
        symlink("schema.sql", root.join("db/alias.sql")).unwrap();
        symlink("main.rs", root.join("src/alias.rs")).unwrap();
    }

    #[cfg(unix)]
    fn expect_linked_exclusion(extracted: &ExtractedRepo) {
        assert_eq!(
            extracted.excluded_by_agreement,
            ["db/alias.sql", "db/schema.sql", "seeds/alias.rs"],
            "a link the exclusion list names is excluded by agreement, not listed as a link"
        );
        assert_eq!(
            extracted.symlinks,
            ["src/alias.rs"],
            "a link the list does not name is still listed as a link"
        );
        assert_eq!(
            extracted.matched_patterns,
            [0, 1],
            "a pattern that matches only a link is matched"
        );
        assert_eq!(paths(extracted), ["src/main.rs"]);
        // The Coverage counts: the agreement reason for the named links, the link note for the
        // true one only.
        let mut list = crate::scan_ledger::SkippedFileList::default();
        list.record_repo(
            "acme/app",
            crate::scan_ledger::RepoSkips {
                too_deeply_nested: Vec::new(),
                oversize: extracted.skipped_oversize.clone(),
                beyond_cap: extracted.skipped_beyond_cap.clone(),
                not_text: extracted.skipped_unreadable.clone(),
                excluded_by_agreement: extracted.excluded_by_agreement.clone(),
                long_line: extracted.skipped_long_line.clone(),
                generated: extracted.generated.clone(),
                generated_unsearched: Vec::new(),
                not_inspected_type: extracted.not_inspected.clone(),
                excluded_never_read: Vec::new(),
                symlink: extracted.symlinks.clone(),
                submodule: extracted.submodules.clone(),
                name_not_text: extracted.names_not_text.clone(),
                sizes: &extracted.skipped_sizes,
                file_cap: extracted.file_cap,
                unrecognized: Vec::new(),
                unrecognized_types: Vec::new(),
            },
        );
        let totals = list.totals();
        assert_eq!(totals.symlink, 1);
        assert_eq!(totals.excluded_by_agreement, 3);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_the_exclusion_list_names_is_excluded_by_agreement_in_a_non_git_tree() {
        let dir = tempfile::TempDir::new().unwrap();
        linked_exclusion_fixture(dir.path());
        expect_linked_exclusion(&scan_excluding(
            dir.path(),
            &["app/seeds/**", "app/**/*.sql"],
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_the_exclusion_list_names_is_excluded_by_agreement_in_a_git_tree() {
        let dir = tempfile::TempDir::new().unwrap();
        linked_exclusion_fixture(dir.path());
        git_init_and_add(dir.path());
        expect_linked_exclusion(&scan_excluding(
            dir.path(),
            &["app/seeds/**", "app/**/*.sql"],
        ));
    }

    /// A link the exclusion list names gets the file type rule a file gets: it is listed as
    /// excluded by agreement only when a file of its name would be (a type that is read, or a
    /// type not inspected yet), so a `.png` link under an excluded folder is listed nowhere, as a
    /// `.png` file there is.
    #[cfg(unix)]
    #[test]
    fn a_link_the_exclusion_list_names_is_listed_only_when_a_file_of_its_type_would_be() {
        use std::os::unix::fs::symlink;
        for git in [false, true] {
            let dir = tempfile::TempDir::new().unwrap();
            let root = dir.path();
            write(root, "src/main.rs", "fn main() {}\n");
            fs::create_dir_all(root.join("seeds")).unwrap();
            fs::write(root.join("seeds/logo.png"), [0x89, b'P', b'N', b'G']).unwrap();
            symlink("logo.png", root.join("seeds/alias.png")).unwrap();
            symlink("../src/main.rs", root.join("seeds/alias.rs")).unwrap();
            symlink("../src/main.rs", root.join("seeds/schema.graphql")).unwrap();
            if git {
                git_init_and_add(root);
            }
            let extracted = scan_excluding(root, &["app/seeds/**"]);
            assert_eq!(
                extracted.excluded_by_agreement,
                ["seeds/alias.rs", "seeds/schema.graphql"],
                "git: {git}"
            );
            assert!(extracted.symlinks.is_empty(), "git: {git}");
            assert_eq!(extracted.matched_patterns, [0], "git: {git}");
        }
    }

    /// A tracked link the walk does not meet (it is gitignored) reaches the `git ls-files` union,
    /// which gets the same check.
    #[cfg(unix)]
    #[test]
    fn a_tracked_but_gitignored_link_under_an_excluded_folder_is_excluded_by_agreement() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        linked_exclusion_fixture(root);
        write(root, ".gitignore", "seeds/\n");
        git_init_and_add(root);
        let out = std::process::Command::new("git")
            .args(crate::test_git::DETERMINISTIC_GIT)
            .current_dir(root)
            .args(["add", "-f", "seeds/alias.rs"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let extracted = scan_excluding(root, &["app/seeds/**"]);
        assert_eq!(extracted.excluded_by_agreement, ["seeds/alias.rs"]);
        assert_eq!(extracted.symlinks, ["db/alias.sql", "src/alias.rs"]);
    }

    // ── GitHub #360: a name that is not UTF-8 is in exactly one place ──────────────────────

    /// Write `content` at `rel` (raw bytes, not UTF-8) under `root`. Linux holds such a name.
    #[cfg(target_os = "linux")]
    fn write_raw_name(root: &std::path::Path, rel: &[u8], content: &str) {
        use std::os::unix::ffi::OsStrExt;
        let path = root.join(std::ffi::OsStr::from_bytes(rel));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Every place a walk can put a path, with the paths in each.
    #[cfg(target_os = "linux")]
    fn every_place(extracted: &ExtractedRepo) -> Vec<(&'static str, Vec<String>)> {
        vec![
            ("read", paths(extracted)),
            ("names_not_text", extracted.names_not_text.clone()),
            ("symlinks", extracted.symlinks.clone()),
            ("unreadable", extracted.skipped_unreadable.clone()),
            ("oversize", extracted.skipped_oversize.clone()),
            (
                "excluded_by_agreement",
                extracted.excluded_by_agreement.clone(),
            ),
            ("not_inspected", extracted.not_inspected.clone()),
            ("generated", extracted.generated.clone()),
        ]
    }

    /// The places a name starting with `stem` is in.
    #[cfg(target_os = "linux")]
    fn places_of(extracted: &ExtractedRepo, stem: &str) -> Vec<(&'static str, String)> {
        every_place(extracted)
            .into_iter()
            .flat_map(|(place, list)| {
                list.into_iter()
                    .filter(|p| p.starts_with(stem))
                    .map(move |p| (place, p))
            })
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn expect_named_once_and_not_read(extracted: &ExtractedRepo) {
        assert_eq!(
            places_of(extracted, "caf"),
            [("names_not_text", "caf\\xE9.py".to_string())],
            "a name that is not UTF-8 is named as not read, once, and never read"
        );
        assert!(
            extracted.files.iter().all(|(p, _)| !p.contains('\u{FFFD}')),
            "no lossy name is read: {:?}",
            paths(extracted)
        );
        assert!(paths(extracted).contains(&"main.py".to_string()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_tracked_name_that_is_not_utf8_on_disk_is_named_once_and_not_read() {
        let dir = tempfile::TempDir::new().unwrap();
        write(dir.path(), "main.py", "def main():\n    return 2\n");
        write_raw_name(dir.path(), b"caf\xe9.py", "x = 1\n");
        git_init_and_add(dir.path());
        expect_named_once_and_not_read(&scan(dir.path()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_untracked_name_that_is_not_utf8_in_a_git_tree_is_named_once_and_not_read() {
        let dir = tempfile::TempDir::new().unwrap();
        write(dir.path(), "main.py", "def main():\n    return 2\n");
        git_init_and_add(dir.path());
        write_raw_name(dir.path(), b"caf\xe9.py", "x = 1\n");
        expect_named_once_and_not_read(&scan(dir.path()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_utf8_in_a_non_git_tree_is_named_once_and_not_read() {
        let dir = tempfile::TempDir::new().unwrap();
        write(dir.path(), "main.py", "def main():\n    return 2\n");
        write_raw_name(dir.path(), b"caf\xe9.py", "x = 1\n");
        expect_named_once_and_not_read(&scan(dir.path()));
    }

    /// A link whose name is not UTF-8 is listed once, as a link, in either walk.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_whose_name_is_not_utf8_is_listed_once_as_a_link() {
        use std::os::unix::ffi::OsStrExt;
        for git in [false, true] {
            let dir = tempfile::TempDir::new().unwrap();
            write(dir.path(), "main.py", "def main():\n    return 2\n");
            std::os::unix::fs::symlink(
                "main.py",
                dir.path().join(std::ffi::OsStr::from_bytes(b"caf\xe9.py")),
            )
            .unwrap();
            if git {
                git_init_and_add(dir.path());
            }
            let extracted = scan(dir.path());
            assert_eq!(
                places_of(&extracted, "caf"),
                [("symlinks", "caf\\xE9.py".to_string())],
                "git: {git}"
            );
        }
    }

    /// A folder whose name is not UTF-8: the files under it are named, never read, and a noise
    /// folder of such a name is still pruned.
    #[cfg(target_os = "linux")]
    #[test]
    fn files_under_a_folder_whose_name_is_not_utf8_are_named_once_and_not_read() {
        for git in [false, true] {
            let dir = tempfile::TempDir::new().unwrap();
            write(dir.path(), "main.py", "def main():\n    return 2\n");
            write_raw_name(dir.path(), b"caf\xe9/a.py", "x = 1\n");
            write_raw_name(dir.path(), b"node_modules/caf\xe9.js", "var a;\n");
            if git {
                git_init_and_add(dir.path());
            }
            let extracted = scan(dir.path());
            assert_eq!(
                places_of(&extracted, "caf"),
                [("names_not_text", "caf\\xE9/a.py".to_string())],
                "git: {git}"
            );
            assert_eq!(paths(&extracted), ["main.py"], "git: {git}");
        }
    }
}

#[cfg(test)]
thread_local! {
    /// A per-thread override of the list limit (tests only).
    static TEST_SECRET_ONLY_LIMIT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with the per-repository list limit set to `limit` on this thread. The limit is put back
/// when `f` returns or panics.
#[cfg(test)]
pub(crate) fn with_secret_only_limit<T>(limit: usize, f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_SECRET_ONLY_LIMIT.with(|c| c.set(None));
        }
    }
    TEST_SECRET_ONLY_LIMIT.with(|c| c.set(Some(limit)));
    let _reset = Reset;
    f()
}
