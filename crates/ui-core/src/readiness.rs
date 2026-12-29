//! Project readiness gate: pure logic for mapping the BFF's `/readiness` response into
//! view state. No rendering-framework dependency (RUST-HEADLESS-CORE-1); unit-tested here.
//!
//! A project is modeled as three facts (see `docs/decisions/2026-07-01_project-readiness-gate.md`):
//! identity (portable), local materialization (machine-local), and **readiness** — derived from
//! whether each repo resolves to a local clone. Repo-dependent actions gate on readiness so an
//! `Unlinked` / `Partial` project loads PAUSED behind a single "link repo" affordance rather than
//! each action failing independently (the dead-end-affordance principle).

/// The derived operational state of a project, mirroring the server's `readiness` string.
/// Anything the client doesn't recognise collapses to `Unlinked` (fail-safe: gate rather than
/// let actions fire into a guaranteed failure).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectReadiness {
    /// Every repo resolves to a local clone. Actions are live.
    Ready,
    /// No repo resolves. The project is paused; the resolve modal shows on entry.
    Unlinked,
    /// Some repos resolve, others don't. Paused until the rest are linked.
    Partial,
}

impl ProjectReadiness {
    /// Parse the server's `readiness` string. Unknown values fail safe to `Unlinked` so the
    /// gate errs toward pausing rather than releasing actions on an unrecognised state.
    pub fn parse(s: &str) -> Self {
        match s {
            "ready" => ProjectReadiness::Ready,
            "partial" => ProjectReadiness::Partial,
            // "unlinked" and anything unrecognised.
            _ => ProjectReadiness::Unlinked,
        }
    }

    /// Whether the project is operationally ready (all repos resolved).
    pub fn is_ready(self) -> bool {
        matches!(self, ProjectReadiness::Ready)
    }

    /// Whether the project is paused — i.e. NOT ready, so repo-dependent actions must be gated
    /// and the resolve modal / paused banner shown.
    pub fn is_paused(self) -> bool {
        !self.is_ready()
    }
}

/// One repo's local-resolution status, mirroring an entry of the server's `repos` array. Only the
/// fields the gate needs are modeled; extra fields on the wire are ignored by the adapter's parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoResolution {
    /// The repo identity, `owner/repo`.
    pub repo: String,
    /// Whether this repo resolves to a valid local clone.
    pub resolved: bool,
    /// The resolved (or expected) local path, when known. Empty when unresolved.
    pub path: String,
    /// A human-readable reason for the current state (e.g. "no local match", "origin mismatch").
    pub reason: String,
    /// The source was deleted from this machine on purpose (client source deletion) and has not
    /// been fetched back. Such a repo has nothing to link, so it is not "unresolved".
    pub source_deleted: bool,
    /// RFC3339 time of the deletion, when `source_deleted`.
    pub deleted_at: Option<String>,
    /// The repository's own folder, when the saved local folder `path` is inside it and not its
    /// root (a folder saved before #788 refused such folders, #834). The repo is unresolved then.
    pub root: Option<String>,
}

/// The line for a saved local folder that is inside its repository, not its root (#834), naming
/// both and the step that fixes it on the surface showing it (`action`, which ends where the root
/// is named, e.g. "Click Resolve\u{2026} and pick"). Pure.
pub fn not_root_text(path: &str, root: &str, action: &str) -> String {
    format!(
        "The saved folder {path} is inside the repository at {root}, not its root. {action} {root}."
    )
}

/// Why a saved folder that is not its repository's root needs attention, for the repo health
/// panel's heading (#834).
pub const NOT_ROOT_HINT: &str = "A folder saved before Camerata checked for this is inside its \
     repository, not at its root. An inspection refuses it until it is resolved.";

/// The repos that still need resolving (not resolved AND not deliberately deleted) — the ones the
/// modal offers to clone-or-link. A repo whose source was deleted is excluded: the project keeps
/// working without it, and the way back is "Re-fetch source", not "Link repo". Order is
/// preserved from the input.
pub fn unresolved_repos(repos: &[RepoResolution]) -> Vec<&RepoResolution> {
    repos
        .iter()
        .filter(|r| !r.resolved && !r.source_deleted)
        .collect()
}

/// The scan-and-write operations that cannot run while a repo's folder is not on this machine, and
/// why. `None` when every repo's folder is there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanBlock {
    /// `(repo, deleted_at)` for each repo whose source is deleted, in input order.
    pub repos: Vec<(String, String)>,
    /// Each repo that is not linked to a folder on this machine, in input order. The project is
    /// read and exported all the same: only what needs the folder waits for the link.
    pub unlinked: Vec<String>,
}

impl ScanBlock {
    fn if_any(self) -> Option<Self> {
        (!self.repos.is_empty() || !self.unlinked.is_empty()).then_some(self)
    }
}

/// Which repos block scanning, if any. Pure.
pub fn scan_block(repos: &[RepoResolution]) -> Option<ScanBlock> {
    let deleted: Vec<(String, String)> = repos
        .iter()
        .filter(|r| r.source_deleted)
        .map(|r| (r.repo.clone(), r.deleted_at.clone().unwrap_or_default()))
        .collect();
    let unlinked = unresolved_repos(repos).into_iter();
    ScanBlock {
        repos: deleted,
        unlinked: unlinked.map(|r| r.repo.clone()).collect(),
    }
    .if_any()
}

/// The part of `block` that touches `scope` (the repos an action would act on), compared the way
/// GitHub names compare (case-insensitively). `None` when the action does not involve a repo
/// whose folder is missing, so scanning an unaffected repo stays possible in a mixed project.
pub fn scan_block_for(block: &ScanBlock, scope: &[String]) -> Option<ScanBlock> {
    let touched = |repo: &str| scope.iter().any(|s| s.trim().eq_ignore_ascii_case(repo));
    let mut block = block.clone();
    block.repos.retain(|(repo, _)| touched(repo));
    block.unlinked.retain(|repo| touched(repo));
    block.if_any()
}

/// The explanation shown beside every control a missing folder disables, for example
/// "Source for acme/app was deleted on 24 Oct 2026. Re-fetch source in Repository Workspace to
/// rescan." Several repos are listed in one sentence. A repo that is not linked has a sentence of
/// its own.
pub fn scan_block_text(block: &ScanBlock) -> String {
    let unlinked = match block.unlinked.as_slice() {
        [] => return deleted_text(block),
        [repo] => format!(
            "{repo} is not linked to a folder on this computer. Link it in Repository Workspace first."
        ),
        several => format!(
            "These repositories are not linked to a folder on this computer: {}. Link them in \
             Repository Workspace first.",
            several.join(", ")
        ),
    };
    if block.repos.is_empty() {
        unlinked
    } else {
        format!("{} {unlinked}", deleted_text(block))
    }
}

fn deleted_text(block: &ScanBlock) -> String {
    let named: Vec<String> = block
        .repos
        .iter()
        .map(|(repo, at)| {
            if at.is_empty() {
                repo.clone()
            } else {
                format!("{repo} ({})", crate::source::format_date(at))
            }
        })
        .collect();
    match block.repos.as_slice() {
        [(repo, at)] if !at.is_empty() => format!(
            "Source for {repo} was deleted on {}. Re-fetch source in Repository Workspace to rescan.",
            crate::source::format_date(at)
        ),
        [(repo, _)] => format!(
            "Source for {repo} was deleted. Re-fetch source in Repository Workspace to rescan."
        ),
        _ => format!(
            "Source was deleted for {}. Re-fetch source in Repository Workspace to rescan.",
            named.join(", ")
        ),
    }
}

/// The banner headline for a paused project, given its readiness. `Ready` has no banner (returns
/// `None`); the caller renders nothing in that case.
pub fn paused_banner_text(readiness: ProjectReadiness, unresolved_count: usize) -> Option<String> {
    match readiness {
        ProjectReadiness::Ready => None,
        ProjectReadiness::Unlinked => {
            Some("Paused — link this project's repo before you can run it.".to_string())
        }
        ProjectReadiness::Partial => {
            let plural = if unresolved_count == 1 {
                "repo"
            } else {
                "repos"
            };
            Some(format!(
                "Paused — {unresolved_count} {plural} still need a local clone before this project can run."
            ))
        }
    }
}

/// The modal's per-repo prompt line (the ADR wording), for one unresolved repo.
pub fn resolve_prompt_text(repo: &str) -> String {
    format!(
        "This project is coupled with `{repo}`, but no local match exists. Clone it now, or select a local clone you already have?"
    )
}

/// Whether a repo-dependent primary action (start run / scan / apply / design-publish) should be
/// GATED (disabled) given the project's readiness. Actions are gated whenever the project is not
/// fully ready, so no action fires into a guaranteed 404 / no-op.
pub fn action_gated(readiness: ProjectReadiness) -> bool {
    readiness.is_paused()
}

/// Whether the resolve modal should auto-open on project entry: only when the project is paused.
pub fn should_open_resolve_modal(readiness: ProjectReadiness) -> bool {
    readiness.is_paused()
}

/// A file the inspection could not read because it is over the 1 MB file size limit and Excluded
/// by agreement does not name it, as the pre-start check lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverLimitFile {
    /// The repo (`owner/repo`).
    pub repo: String,
    /// The path within the repo.
    pub path: String,
    /// The path as a pattern writes it (`repo/path`, or `owner/repo/path` when two repos share a
    /// name), as the server states it. Empty when it did not.
    pub display: String,
    /// Why it cannot be read when that is not the file size limit ("has a line longer than
    /// 100 KB"), as the server states it. Empty for the size limit.
    pub reason: String,
    pub bytes: u64,
}

/// What the pre-start check shows besides a deleted source: files over the 1 MB file size limit
/// (a warning, never a hold), and patterns of Excluded by agreement that match no file (a hold: a
/// pattern that names nothing is fixed or removed, so an intended exclusion is never silently
/// void). A second source for the same Start button as [`ScanBlock`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OverLimitBlock {
    /// The limit as a person reads it ("1 MB"), as the server states it.
    pub limit: String,
    pub files: Vec<OverLimitFile>,
    /// Patterns that match no file, as written.
    pub unmatched: Vec<String>,
    /// One entry per unmatched pattern: why it never can, or empty.
    pub unmatched_notes: Vec<String>,
    /// Patterns naming a repo that was not read, each as `pattern (cannot be checked: ...)`.
    /// They block Start and are never offered for removal.
    pub unchecked: Vec<String>,
    /// Patterns that match only files Camerata never reads anyway, with the reason: a warning
    /// that never holds a start, with Remove pattern still offered.
    pub warned: Vec<(String, String)>,
    /// The largest over-limit file the secret checks still search, as a person reads it ("20 MB"),
    /// as the server states it. Empty when the server did not say.
    pub secret_limit: String,
    /// Files that declare themselves generated, over every repo, and the non-blank lines in them:
    /// not read, not billed, searched for secrets only. A statement, never a hold.
    pub generated_files: usize,
    pub generated_lines: usize,
    /// The generated files' paths (repo-qualified when several repos are read), for the list.
    pub generated_paths: Vec<String>,
    /// Hand-written files of a type the inspection does not read yet (repo-qualified when several
    /// repos are read): not read, billed or searched for secrets. A statement, never a hold.
    pub not_inspected_paths: Vec<String>,
    /// Files of a type not inspected yet that the engine still opens for their declared runtime
    /// and package versions: not billed or searched for secrets. Never called plainly not read.
    pub not_inspected_versions_only_paths: Vec<String>,
    /// The not-read groups of #855, one row each, every row expanding to its files: smart
    /// contract code, then each type nothing reads or lists. A statement, never a hold.
    pub not_read_rows: Vec<NotReadRow>,
    /// One line per detected language or framework with no rule group of its own (#855),
    /// repo-qualified when several repos are read. A statement, never a hold.
    pub general_rules_only: Vec<String>,
}

/// One row of the pre-start check's not-read groups (#855): its line ("File type not recognized
/// (.zzz, 2 files)") and the files it expands to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotReadRow {
    pub line: String,
    pub paths: Vec<String>,
}

/// How many paths an expanded not-read row names before it says how many more there are.
pub const NOT_READ_ROW_PATHS_SHOWN: usize = 100;

/// The heading over the rows for stacks with no rule group of their own.
pub const GENERAL_RULES_ONLY_HEADING: &str = "Read under the general rules only";

/// The sentence over the not-read rows: what happens to the files, and that Start stays on.
pub const NOT_READ_ROWS_NOTE: &str = "These files will not be read for the inspection, billed or \
     searched for secrets, and Coverage lists them. Open a row to see its files. This does not \
     hold the start.";

/// The row for smart contract files, or `None` when there are none: "Smart contract code
/// (outside this inspection): 2 files".
pub fn smart_contract_row(paths: Vec<String>) -> Option<NotReadRow> {
    if paths.is_empty() {
        return None;
    }
    let n = paths.len();
    Some(NotReadRow {
        line: format!(
            "{}: {n} {}",
            camerata_api_types::audit::SMART_CONTRACT_LABEL,
            if n == 1 { "file" } else { "files" }
        ),
        paths,
    })
}

/// The files an expanded row lists: up to [`NOT_READ_ROW_PATHS_SHOWN`], then "and N more".
pub fn not_read_row_paths(row: &NotReadRow) -> Vec<String> {
    let mut shown: Vec<String> = row
        .paths
        .iter()
        .take(NOT_READ_ROW_PATHS_SHOWN)
        .cloned()
        .collect();
    let more = row.paths.len().saturating_sub(NOT_READ_ROW_PATHS_SHOWN);
    if more > 0 {
        shown.push(format!("and {more} more"));
    }
    shown
}

/// How many files the not-read rows hold together: the count beside "Files not read". A row can
/// hold many files, so the number of rows says nothing a reader asks for.
pub fn not_read_file_count(rows: &[NotReadRow]) -> usize {
    rows.iter().map(|row| row.paths.len()).sum()
}

/// A not-read row as the command line's start warning states it: the line, then the files capped
/// as every pre-start path list is.
pub fn not_read_row_warning(row: &NotReadRow) -> String {
    format!(
        "{}. Not read for the inspection, billed or searched for secrets: {}.",
        row.line,
        capped_paths(&row.paths)
    )
}

/// How many generated paths the pre-start check names before it says how many more there are.
pub const GENERATED_PATHS_SHOWN: usize = 10;

impl OverLimitBlock {
    /// This block with the files of a type not inspected yet the server named.
    pub fn with_not_inspected_paths(mut self, paths: Vec<String>) -> Self {
        self.not_inspected_paths = paths;
        self
    }

    /// This block with the files of a type not inspected yet that are opened for declared
    /// versions, as the server named them.
    pub fn with_not_inspected_versions_only_paths(mut self, paths: Vec<String>) -> Self {
        self.not_inspected_versions_only_paths = paths;
        self
    }

    /// This block with the not-read rows of #855 (smart contract code, types not recognized).
    pub fn with_not_read_rows(mut self, rows: Vec<NotReadRow>) -> Self {
        self.not_read_rows = rows;
        self
    }

    /// This block with the lines for stacks with no rule group of their own.
    pub fn with_general_rules_only(mut self, lines: Vec<String>) -> Self {
        self.general_rules_only = lines;
        self
    }

    /// This block with the generated files' paths the server named.
    pub fn with_generated_paths(mut self, paths: Vec<String>) -> Self {
        self.generated_paths = paths;
        self
    }

    /// This block with the generated files and lines the server counted.
    pub fn with_generated(mut self, files: usize, lines: usize) -> Self {
        self.generated_files = files;
        self.generated_lines = lines;
        self
    }

    /// This block with the secret search ceiling the server stated.
    pub fn with_secret_limit(mut self, limit: &str) -> Self {
        self.secret_limit = limit.trim().to_string();
        self
    }

    /// Whether the block holds Start: patterns matching nothing and patterns that cannot be
    /// checked do. Files over the limit and never-read patterns are warnings and do not.
    pub fn blocks(&self) -> bool {
        !self.unmatched.is_empty() || !self.unchecked.is_empty()
    }
}

/// The block for `files` and `unmatched` patterns, or `None` when neither is left. Pure.
pub fn over_limit_block(
    limit: &str,
    files: Vec<OverLimitFile>,
    unmatched: Vec<String>,
    unmatched_notes: Vec<String>,
    unchecked: Vec<String>,
    warned: Vec<(String, String)>,
) -> Option<OverLimitBlock> {
    (!files.is_empty() || !unmatched.is_empty() || !unchecked.is_empty() || !warned.is_empty())
        .then(|| OverLimitBlock {
            limit: limit.trim().to_string(),
            files,
            unmatched,
            unmatched_notes,
            unchecked,
            warned,
            secret_limit: String::new(),
            generated_files: 0,
            generated_lines: 0,
            generated_paths: Vec::new(),
            not_inspected_paths: Vec::new(),
            not_inspected_versions_only_paths: Vec::new(),
            not_read_rows: Vec::new(),
            general_rules_only: Vec::new(),
        })
}

/// The sentence for the generated files of the block: how many and how many lines are not read or
/// billed, in the one phrase every surface uses ([`GENERATED_FILES_LABEL`]). With the security
/// floor off (AI review only) nothing searches them, and the sentence says so. Empty when there
/// are none.
pub fn generated_text(block: &OverLimitBlock, floor_on: bool) -> String {
    let n = block.generated_files;
    if n == 0 {
        return String::new();
    }
    let what = format!(
        "{n} {} ({} {}) will not be read for the inspection",
        if n == 1 { "file" } else { "files" },
        group_thousands(block.generated_lines),
        if block.generated_lines == 1 {
            "line"
        } else {
            "lines"
        },
    );
    if floor_on {
        format!(
            "{what}, {}.",
            camerata_api_types::audit::GENERATED_FILES_LABEL
        )
    } else {
        format!("{what} or billed, and are not searched for secrets in this run: the security floor is off.")
    }
}

/// `paths` joined with "; ", up to [`GENERATED_PATHS_SHOWN`] and then how many more ("a; b; and
/// 3 more"). The one cap every pre-start and count path list uses. Empty when there are none.
pub fn capped_paths(paths: &[String]) -> String {
    let shown = paths
        .iter()
        .take(GENERATED_PATHS_SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    match paths.len().saturating_sub(GENERATED_PATHS_SHOWN) {
        0 => shown,
        more => format!("{shown}; and {more} more"),
    }
}

/// The sentence for `n` hand-written files of a type the inspection does not read yet, as the
/// command line's warning and the app's pre-start check state it. Empty when there are none.
pub fn not_inspected_note(n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    format!(
        "{n} {} will not be read for the inspection, billed or searched for secrets: {}.",
        if n == 1 { "file" } else { "files" },
        camerata_api_types::audit::NOT_INSPECTED_TYPE_LABEL
    )
}

/// The sentence for `n` files of a type not inspected yet that the engine still opens for their
/// declared runtime and package versions. Empty when there are none.
pub fn not_inspected_versions_note(n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    format!(
        "{n} {} not billed or searched for secrets: {}.",
        if n == 1 { "file is" } else { "files are" },
        camerata_api_types::audit::NOT_INSPECTED_VERSIONS_LABEL
    )
}

/// The files of a type not inspected yet by path, capped by [`capped_paths`]. Empty when none.
pub fn not_inspected_paths_line(paths: &[String]) -> String {
    if paths.is_empty() {
        return String::new();
    }
    format!("Not inspected yet: {}.", capped_paths(paths))
}

/// The generated files by path, as `camerata count` and the command line's warning name them, up
/// to [`GENERATED_PATHS_SHOWN`] and then how many more. Empty when there are none.
pub fn generated_paths_text(block: &OverLimitBlock) -> String {
    if block.generated_paths.is_empty() {
        return String::new();
    }
    let shown = block
        .generated_paths
        .iter()
        .take(GENERATED_PATHS_SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    match block
        .generated_paths
        .len()
        .saturating_sub(GENERATED_PATHS_SHOWN)
    {
        0 => format!("Generated: {shown}."),
        more => format!("Generated: {shown}; and {more} more."),
    }
}

/// `n` with a comma between thousands (1,234).
fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A size as the pre-start check prints it, in the base the limit is written in (1 MB is
/// 1,048,576 bytes): whole kilobytes under a megabyte, then megabytes to one decimal rounded UP,
/// so a file over the limit never prints as 1.0 MB.
pub fn format_file_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format!("{} KB", (bytes + KB / 2) / KB)
    } else {
        let tenths = (bytes * 10).div_ceil(MB);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

/// The sentence above the file list: what will happen to the files, never a hold. Empty when no
/// file is over.
pub fn over_limit_text(block: &OverLimitBlock, floor_on: bool) -> String {
    let n = block.files.len();
    if n == 0 {
        return String::new();
    }
    let (file, it) = if n == 1 {
        ("file", "It is")
    } else {
        ("files", "Each one is")
    };
    let limit = if block.limit.is_empty() {
        "the file size limit".to_string()
    } else {
        format!("the {} file size limit", block.limit)
    };
    let cause = match block
        .files
        .iter()
        .map(|f| f.reason.as_str())
        .find(|r| !r.is_empty())
    {
        Some(reason) => format!("over {limit} or {reason}"),
        None => format!("over {limit}"),
    };
    let fate = if floor_on {
        let ceiling = if block.secret_limit.is_empty() {
            "that is too large".to_string()
        } else {
            format!("over {}", block.secret_limit)
        };
        format!(
            "{it} still searched for secrets by pattern checks, never by the model; one {ceiling} or not text is checked by name only, and so is one that does not fit in what is left of the run's secret search budget."
        )
    } else {
        format!(
            "{} not searched for secrets in this run: the security floor is off.",
            if n == 1 { "It is" } else { "Each one is" }
        )
    };
    format!("{n} {file} will not be read for the inspection ({cause}). {fate} A start is not held.")
}

/// The sentence above the unmatched patterns. Empty when there are none.
pub fn unmatched_text(block: &OverLimitBlock) -> String {
    match block.unmatched.len() {
        0 => String::new(),
        1 => "Excluded by agreement holds a pattern that matches no file. Remove it, or fix it in the inspection settings, before you start.".to_string(),
        _ => "Excluded by agreement holds patterns that match no file. Remove them, or fix them in the inspection settings, before you start.".to_string(),
    }
}

/// The sentence above the warned patterns. Empty when there are none.
pub fn warned_text(block: &OverLimitBlock) -> String {
    match block.warned.len() {
        0 => String::new(),
        1 => "Excluded by agreement holds a pattern that matches only files Camerata never reads, so it changes nothing. A start is not held; you can remove it.".to_string(),
        _ => "Excluded by agreement holds patterns that match only files Camerata never reads, so they change nothing. A start is not held; you can remove them.".to_string(),
    }
}

/// The sentence above the patterns that cannot be checked. Empty when there are none.
pub fn unchecked_text(block: &OverLimitBlock) -> String {
    match block.unchecked.len() {
        0 => String::new(),
        1 => "Excluded by agreement holds a pattern that cannot be checked. A start is refused until the repo it names can be read; it is not removed for you.".to_string(),
        _ => "Excluded by agreement holds patterns that cannot be checked. A start is refused until the repos they name can be read; they are not removed for you.".to_string(),
    }
}

/// One listed file: its pattern form and size, `repo/path (size)`.
pub fn over_limit_file_line(file: &OverLimitFile) -> String {
    let name = if file.display.is_empty() {
        format!("{}/{}", file.repo, file.path)
    } else {
        file.display.clone()
    };
    if file.reason.is_empty() {
        format!("{name} ({})", format_file_size(file.bytes))
    } else {
        format!("{name} ({}, {})", format_file_size(file.bytes), file.reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(repo: &str, resolved: bool) -> RepoResolution {
        RepoResolution {
            repo: repo.to_string(),
            resolved,
            path: if resolved {
                format!("/ws/{repo}")
            } else {
                String::new()
            },
            reason: if resolved {
                "ok".to_string()
            } else {
                "no local match".to_string()
            },
            source_deleted: false,
            deleted_at: None,
            root: None,
        }
    }

    #[test]
    fn not_root_text_names_the_saved_folder_the_root_and_the_fix() {
        assert_eq!(
            not_root_text("/w/acme/src", "/w/acme", "Click Resolve\u{2026} and pick"),
            "The saved folder /w/acme/src is inside the repository at /w/acme, not its root. \
             Click Resolve\u{2026} and pick /w/acme."
        );
    }

    fn deleted(repo: &str, at: &str) -> RepoResolution {
        RepoResolution {
            source_deleted: true,
            deleted_at: Some(at.to_string()),
            reason: "source deleted".to_string(),
            ..res(repo, false)
        }
    }

    #[test]
    fn unresolved_repos_excludes_deleted() {
        let repos = vec![
            res("a/one", false),
            deleted("a/two", "2026-10-24T17:40:19Z"),
            res("a/three", true),
        ];
        let un = unresolved_repos(&repos);
        assert_eq!(un.len(), 1);
        assert_eq!(un[0].repo, "a/one");
        // A project whose only unresolved repo was deleted has nothing for the modal to offer.
        assert!(unresolved_repos(&[deleted("a/two", "2026-10-24T17:40:19Z")]).is_empty());
    }

    #[test]
    fn scan_block_lists_deleted_repos_with_dates() {
        let repos = vec![
            res("a/one", true),
            deleted("a/two", "2026-10-24T17:40:19Z"),
            deleted("a/four", "2026-11-03T09:00:00Z"),
        ];
        let block = scan_block(&repos).expect("blocked");
        assert_eq!(
            block.repos,
            vec![
                ("a/two".to_string(), "2026-10-24T17:40:19Z".to_string()),
                ("a/four".to_string(), "2026-11-03T09:00:00Z".to_string()),
            ]
        );
        assert_eq!(
            scan_block_text(&ScanBlock {
                repos: vec![("acme/app".to_string(), "2026-10-24T17:40:19Z".to_string())],
                ..ScanBlock::default()
            }),
            "Source for acme/app was deleted on 24 Oct 2026. Re-fetch source in Repository Workspace to rescan."
        );
        assert_eq!(
            scan_block_text(&block),
            "Source was deleted for a/two (24 Oct 2026), a/four (3 Nov 2026). Re-fetch source in Repository Workspace to rescan."
        );
    }

    #[test]
    fn scan_block_for_keeps_only_the_repos_an_action_touches() {
        let block = scan_block(&[
            deleted("a/two", "2026-10-24T17:40:19Z"),
            deleted("a/four", "2026-11-03T09:00:00Z"),
        ])
        .expect("blocked");
        let scope = vec!["A/Two".to_string(), " a/one ".to_string()];
        let touched = scan_block_for(&block, &scope).expect("a/two is in scope");
        assert_eq!(touched.repos.len(), 1);
        assert_eq!(touched.repos[0].0, "a/two");
        assert_eq!(scan_block_for(&block, &["a/one".to_string()]), None);
        assert_eq!(scan_block_for(&block, &[]), None);
    }

    /// A repo that is not linked holds what needs its folder, and nothing else.
    #[test]
    fn a_repo_that_is_not_linked_holds_what_needs_its_folder() {
        let block = scan_block(&[
            res("a/one", true),
            res("a/two", false),
            deleted("a/four", "2026-11-03T09:00:00Z"),
        ])
        .expect("held");
        assert_eq!(block.unlinked, ["a/two"]);
        assert_eq!(scan_block_for(&block, &["a/one".to_string()]), None);
        let two = scan_block_for(&block, &["A/TWO".to_string()]).expect("held");
        assert!(two.repos.is_empty());
        assert_eq!(
            scan_block_text(&two),
            "a/two is not linked to a folder on this computer. Link it in Repository Workspace first."
        );
        assert_eq!(
            scan_block_text(&block),
            "Source for a/four was deleted on 3 Nov 2026. Re-fetch source in Repository Workspace to \
             rescan. a/two is not linked to a folder on this computer. Link it in Repository \
             Workspace first."
        );
    }

    #[test]
    fn scan_block_none_when_all_present() {
        assert_eq!(scan_block(&[res("a/one", true), res("a/two", true)]), None);
        assert_eq!(scan_block(&[]), None);
        // A missing date still reads as a sentence.
        let undated = ScanBlock {
            repos: vec![("a/b".to_string(), String::new())],
            ..ScanBlock::default()
        };
        assert_eq!(
            scan_block_text(&undated),
            "Source for a/b was deleted. Re-fetch source in Repository Workspace to rescan."
        );
    }

    #[test]
    fn parse_maps_known_strings() {
        assert_eq!(ProjectReadiness::parse("ready"), ProjectReadiness::Ready);
        assert_eq!(
            ProjectReadiness::parse("partial"),
            ProjectReadiness::Partial
        );
        assert_eq!(
            ProjectReadiness::parse("unlinked"),
            ProjectReadiness::Unlinked
        );
    }

    #[test]
    fn parse_unknown_fails_safe_to_unlinked() {
        assert_eq!(ProjectReadiness::parse("wat"), ProjectReadiness::Unlinked);
        assert_eq!(ProjectReadiness::parse(""), ProjectReadiness::Unlinked);
    }

    #[test]
    fn is_ready_and_is_paused_are_complementary() {
        assert!(ProjectReadiness::Ready.is_ready());
        assert!(!ProjectReadiness::Ready.is_paused());
        assert!(ProjectReadiness::Unlinked.is_paused());
        assert!(!ProjectReadiness::Unlinked.is_ready());
        assert!(ProjectReadiness::Partial.is_paused());
    }

    #[test]
    fn unresolved_repos_filters_and_preserves_order() {
        let repos = vec![
            res("a/one", false),
            res("a/two", true),
            res("a/three", false),
        ];
        let un = unresolved_repos(&repos);
        assert_eq!(un.len(), 2);
        assert_eq!(un[0].repo, "a/one");
        assert_eq!(un[1].repo, "a/three");
    }

    #[test]
    fn ready_has_no_banner() {
        assert_eq!(paused_banner_text(ProjectReadiness::Ready, 0), None);
    }

    #[test]
    fn unlinked_banner_text() {
        let t = paused_banner_text(ProjectReadiness::Unlinked, 1).expect("banner");
        assert!(t.contains("Paused"));
        assert!(t.to_lowercase().contains("link"));
    }

    #[test]
    fn partial_banner_pluralizes() {
        let one = paused_banner_text(ProjectReadiness::Partial, 1).expect("banner");
        assert!(one.contains("1 repo "), "singular: {one}");
        let many = paused_banner_text(ProjectReadiness::Partial, 3).expect("banner");
        assert!(many.contains("3 repos "), "plural: {many}");
    }

    #[test]
    fn resolve_prompt_names_the_repo_and_offers_both_paths() {
        let t = resolve_prompt_text("owner/repo");
        assert!(t.contains("owner/repo"));
        assert!(t.contains("Clone it now"));
        assert!(t.contains("select a local clone"));
    }

    #[test]
    fn action_gated_when_paused_only() {
        assert!(!action_gated(ProjectReadiness::Ready));
        assert!(action_gated(ProjectReadiness::Unlinked));
        assert!(action_gated(ProjectReadiness::Partial));
    }

    #[test]
    fn modal_opens_when_paused_only() {
        assert!(!should_open_resolve_modal(ProjectReadiness::Ready));
        assert!(should_open_resolve_modal(ProjectReadiness::Unlinked));
        assert!(should_open_resolve_modal(ProjectReadiness::Partial));
    }

    // ── Bug regression: ResolveModal early-return guard (Bug 2) ─────────────────────────────────
    //
    // `ResolveModal` early-returns `rsx! {}` when `unresolved().is_empty()` so a Ready project
    // never shows the empty modal even if `modal_open` is still true after the last resolve.
    // This test confirms the load-bearing condition: a fully-resolved repo list yields an empty
    // unresolved set, which triggers the early-return.
    #[test]
    fn ready_project_has_empty_unresolved_repos() {
        // All repos resolved — this is the post-link state that triggers the empty-modal bug.
        let repos = vec![res("a/one", true), res("a/two", true)];
        let unresolved = unresolved_repos(&repos);
        assert!(
            unresolved.is_empty(),
            "a fully-resolved repo list must produce an empty unresolved set (ResolveModal early-return guard)"
        );
    }

    #[test]
    fn nothing_over_the_limit_and_no_void_pattern_is_no_block() {
        assert_eq!(
            over_limit_block(
                "1 MB",
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new()
            ),
            None
        );
    }

    fn file(repo: &str, path: &str, display: &str, bytes: u64) -> OverLimitFile {
        OverLimitFile {
            repo: repo.into(),
            path: path.into(),
            display: display.into(),
            reason: String::new(),
            bytes,
        }
    }

    #[test]
    fn the_block_names_each_file_in_pattern_form_with_its_size() {
        let files = vec![
            file("acme/api", "seeds/data.js", "api/seeds/data.js", 1_258_291),
            file("acme/api", "dump.sql", "api/dump.sql", 6_100_000),
        ];
        let block = over_limit_block(
            "1 MB",
            files.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            over_limit_text(&block, true),
            "2 files will not be read for the inspection (over the 1 MB file size limit). Each one is still searched for secrets by pattern checks, never by the model; one that is too large or not text is checked by name only, and so is one that does not fit in what is left of the run's secret search budget. A start is not held."
        );
        assert_eq!(
            over_limit_file_line(&files[0]),
            "api/seeds/data.js (1.2 MB)"
        );
        let one = over_limit_block(
            "1 MB",
            files[..1].to_vec(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert!(over_limit_text(&one, true).starts_with(
            "1 file will not be read for the inspection (over the 1 MB file size limit)."
        ));
        assert!(over_limit_text(&one, true).contains("It is still searched for secrets"));
        assert!(over_limit_text(
            &over_limit_block("", files, Vec::new(), Vec::new(), Vec::new(), Vec::new()).unwrap(),
            true
        )
        .starts_with("2 files will not be read for the inspection (over the file size limit)."));
    }

    #[test]
    fn a_file_over_the_limit_never_prints_as_one_point_zero() {
        assert_eq!(format_file_size(1_048_576), "1.0 MB", "exactly the limit");
        assert_eq!(format_file_size(1_048_577), "1.1 MB");
        assert_eq!(format_file_size(1_258_291), "1.2 MB");
    }

    #[test]
    fn a_pattern_that_matches_nothing_blocks_with_its_own_words() {
        let block = over_limit_block(
            "1 MB",
            Vec::new(),
            vec!["app/sedes/**".into()],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert!(over_limit_text(&block, true).is_empty());
        assert!(unmatched_text(&block)
            .starts_with("Excluded by agreement holds a pattern that matches no file."));
        assert_eq!(
            over_limit_file_line(&file("acme/api", "a.js", "", 5)),
            "acme/api/a.js (5 B)",
            "no display from the server: the repo and path"
        );
    }

    #[test]
    fn a_file_with_a_long_line_is_listed_with_its_reason_and_the_text_says_both_causes() {
        let mut wide = file("acme/api", "d/wide.js", "api/d/wide.js", 150_000);
        wide.reason = "has a line longer than 97 KB".to_string();
        assert_eq!(
            over_limit_file_line(&wide),
            "api/d/wide.js (146 KB, has a line longer than 97 KB)"
        );
        let block = over_limit_block(
            "1 MB",
            vec![wide],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            over_limit_text(&block, true),
            "1 file will not be read for the inspection (over the 1 MB file size limit or has a line longer than 97 KB). It is still searched for secrets by pattern checks, never by the model; one that is too large or not text is checked by name only, and so is one that does not fit in what is left of the run's secret search budget. A start is not held."
        );
    }

    /// A pattern in a never-read folder is a warning: it makes a block (so it is listed) but never
    /// holds the start; a pattern that matches nothing, a file over the limit, or a pattern that
    /// cannot be checked still does.
    #[test]
    fn a_warned_pattern_is_listed_but_never_holds_the_start() {
        let warned = vec![(
            "api/node_modules/**".to_string(),
            "node_modules is never read, so this pattern is not needed".to_string(),
        )];
        let only_warned = over_limit_block(
            "1 MB",
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            warned.clone(),
        )
        .unwrap();
        assert!(!only_warned.blocks());
        // A file over the limit is a warning too: listed, never a hold.
        let only_files = over_limit_block(
            "1 MB",
            vec![file("acme/api", "d/big.js", "api/d/big.js", 2_000_000)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        assert!(!only_files.blocks());
        assert_eq!(
            warned_text(&only_warned),
            "Excluded by agreement holds a pattern that matches only files Camerata never reads, so it changes nothing. A start is not held; you can remove it."
        );
        let with_unmatched = over_limit_block(
            "1 MB",
            Vec::new(),
            vec!["api/typo/**".to_string()],
            vec![String::new()],
            Vec::new(),
            warned,
        )
        .unwrap();
        assert!(with_unmatched.blocks());
    }

    /// Round 1: the generated files are named by path, capped, with how many more.
    #[test]
    fn the_generated_paths_are_listed_up_to_the_cap_and_then_counted() {
        assert!(generated_paths_text(&OverLimitBlock::default()).is_empty());
        let few = OverLimitBlock::default()
            .with_generated(2, 5)
            .with_generated_paths(vec!["a/One.Designer.cs".into(), "b/two.go".into()]);
        assert_eq!(
            generated_paths_text(&few),
            "Generated: a/One.Designer.cs; b/two.go."
        );
        let many: Vec<String> = (0..13).map(|i| format!("g/f{i}.cs")).collect();
        let text = generated_paths_text(&OverLimitBlock::default().with_generated_paths(many));
        assert!(text.contains("g/f9.cs"), "{text}");
        assert!(!text.contains("g/f10.cs"), "{text}");
        assert!(text.ends_with("; and 3 more."), "{text}");
    }

    #[test]
    fn files_opened_for_versions_are_never_called_not_read() {
        assert!(not_inspected_versions_note(0).is_empty());
        let note = not_inspected_versions_note(2);
        assert_eq!(
            note,
            "2 files are not billed or searched for secrets: this file type is not inspected yet; \
             only its declared runtime and package versions are checked."
        );
        assert!(!note.contains("not read"), "{note}");
    }

    /// GitHub #338: files of a type not inspected yet are stated with the reason and listed with
    /// the same cap as the generated files.
    #[test]
    fn files_of_a_type_not_inspected_yet_are_stated_and_capped() {
        assert!(not_inspected_note(0).is_empty());
        assert!(not_inspected_paths_line(&[]).is_empty());
        assert_eq!(
            not_inspected_note(1),
            "1 file will not be read for the inspection, billed or searched for secrets: this \
             file type is not inspected yet."
        );
        let many: Vec<String> = (0..12).map(|i| format!("app/v{i}.cshtml")).collect();
        let line = not_inspected_paths_line(&many);
        assert!(
            line.starts_with("Not inspected yet: app/v0.cshtml; "),
            "{line}"
        );
        assert!(line.contains("app/v9.cshtml"), "{line}");
        assert!(!line.contains("app/v10.cshtml"), "{line}");
        assert!(line.ends_with("; and 2 more."), "{line}");
    }

    /// With the security floor off the warning must not say the file is searched; and the ceiling
    /// is the one the server sends, printed as "over 20 MB".
    #[test]
    fn the_warning_follows_the_floor_and_names_the_secret_search_ceiling() {
        let block = over_limit_block(
            "1 MB",
            vec![file("acme/api", "d/big.js", "api/d/big.js", 2_000_000)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap()
        .with_secret_limit("20 MB");
        let on = over_limit_text(&block, true);
        assert!(
            on.contains("one over 20 MB or not text is checked by name only"),
            "{on}"
        );
        assert!(!on.contains("too large"), "{on}");
        let off = over_limit_text(&block, false);
        assert!(
            off.contains("not searched for secrets in this run: the security floor is off"),
            "{off}"
        );
        assert!(!off.contains("still searched"), "{off}");
    }
    #[test]
    fn the_generated_sentence_counts_files_and_lines_in_the_one_coverage_phrase() {
        let block = OverLimitBlock::default().with_generated(1, 1);
        assert_eq!(
            generated_text(&block, true),
            "1 file (1 line) will not be read for the inspection, generated: searched for secrets and by the linters, not billed."
        );
        let block = OverLimitBlock::default().with_generated(4, 1_234_567);
        assert!(generated_text(&block, true).starts_with("4 files (1,234,567 lines)"));
        assert!(generated_text(&block, false).contains("not searched for secrets in this run"));
        assert!(generated_text(&OverLimitBlock::default(), true).is_empty());
    }

    /// #855: the smart contract row counts its files, an expanded row lists at most 100 paths
    /// then "and N more", and the start warning states the row with its capped paths.
    #[test]
    fn a_not_read_row_counts_lists_and_warns() {
        assert!(smart_contract_row(Vec::new()).is_none());
        let one = smart_contract_row(vec!["contracts/Token.sol".to_string()]).unwrap();
        assert_eq!(
            one.line,
            "Smart contract code (outside this inspection): 1 file"
        );
        assert_eq!(not_read_row_paths(&one), ["contracts/Token.sol"]);
        let many = NotReadRow {
            line: "File type not recognized (.zzz, 103 files)".to_string(),
            paths: (0..103).map(|i| format!("n{i}.zzz")).collect(),
        };
        let shown = not_read_row_paths(&many);
        assert_eq!(shown.len(), NOT_READ_ROW_PATHS_SHOWN + 1);
        assert_eq!(shown.last().map(String::as_str), Some("and 3 more"));
        assert!(not_read_row_warning(&one).starts_with(
            "Smart contract code (outside this inspection): 1 file. Not read for the inspection, \
             billed or searched for secrets: contracts/Token.sol"
        ));
        assert_eq!(not_read_file_count(&[one.clone(), many]), 104);
        assert_eq!(not_read_file_count(&[]), 0);
        let block = OverLimitBlock::default()
            .with_not_read_rows(vec![one])
            .with_general_rules_only(vec![
                "Kotlin: read under the general rules only; no rules written for Kotlin yet."
                    .to_string(),
            ]);
        assert_eq!(block.not_read_rows.len(), 1);
        assert_eq!(block.general_rules_only.len(), 1);
    }
}
