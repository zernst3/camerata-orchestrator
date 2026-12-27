//! The names of the files a repository holds and the reviewer is not shown.
//!
//! The walk keeps lockfiles, build output, generated code, files over a limit and types nobody
//! reads out of the inspection. A reviewer that sees a file list without them, and no word about
//! them, takes them for missing ("the repository has no lockfile"). So it is given their names.
//! Names only: no file is opened for this and nothing of its content is said. A name is cleaned
//! like text for a model (secret values, invisible characters) and stays on one line.
//!
//! A file the client and the operator excluded by agreement is not in here, and neither is a folder
//! the operator named in `CAMERATA_SCAN_EXCLUDE_DIRS`: [`super::scope`] says such a file appears
//! nowhere.

use std::collections::{BTreeSet, HashSet};

use super::files::{self, ExtractedRepo};

/// The most lockfiles that are named. A repository of many packages has one for each.
const MAX_LOCKFILES: usize = 200;
/// The most files a rescan names because they did not change.
const MAX_UNCHANGED: usize = 300;
/// The most names of every other kind.
const MAX_OF_A_KIND: usize = 40;
/// A longer name is counted and not named, so every line stays one a reviewer can read whole.
const MAX_NAME_CHARS: usize = 500;

/// What the text starts with.
pub const LEAD: &str = "These files and folders are in the repository. This review does not show what is in them, so the list of files leaves them out. Never report one of them as missing, and never state anything about what is in it.";

const LOCKFILES: &str = "Lockfiles";
const UNCHANGED: &str = "Files that did not change since the last inspection";

/// The files of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kind {
    name: &'static str,
    paths: Vec<String>,
    /// How many more there are.
    more: usize,
}

impl Kind {
    fn of<'a>(name: &'static str, paths: impl IntoIterator<Item = &'a str>, most: usize) -> Self {
        let mut all: BTreeSet<&str> = paths.into_iter().collect();
        // Neither Camerata's own files nor a name the review room keeps for its own.
        all.retain(|p| {
            !p.is_empty()
                && !files::is_engine_artifact(p)
                && !crate::ai_audit::agent_finder::is_room_path(p)
        });
        let total = all.len();
        let paths: Vec<String> = all
            .into_iter()
            .map(on_one_line)
            .filter(|p| p.chars().count() <= MAX_NAME_CHARS)
            .take(most)
            .collect();
        Self {
            name,
            more: total - paths.len(),
            paths,
        }
    }

    fn total(&self) -> usize {
        self.paths.len() + self.more
    }
}

/// `path` as a model may see it: no secret value, and no character that starts a new line or
/// hides.
fn on_one_line(path: &str) -> String {
    super::redact::redact_visible(path)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The files the reviewer is not shown, by kind. Empty when nothing was left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftOutNames {
    kinds: Vec<Kind>,
}

impl LeftOutNames {
    /// What the walk left out of `extracted`.
    pub fn of(extracted: &ExtractedRepo) -> Self {
        Self::with_dirs(extracted, &files::extra_exclude_dirs())
    }

    fn with_dirs(extracted: &ExtractedRepo, operator_dirs: &[String]) -> Self {
        let mut folders: BTreeSet<&str> = BTreeSet::new();
        let mut written_by_tools: Vec<&str> = Vec::new();
        for path in &extracted.excluded_noise_paths {
            if path
                .split('/')
                .any(|seg| operator_dirs.iter().any(|d| d == seg))
            {
                continue;
            }
            match files::noise_folder(path) {
                Some(folder) => {
                    folders.insert(folder);
                }
                None => written_by_tools.push(path),
            }
        }
        fn strs(paths: &[String]) -> impl Iterator<Item = &str> {
            paths.iter().map(String::as_str)
        }
        let types = files::split_unrecognized(&extracted.unrecognized);
        let kinds: [(&'static str, Vec<&str>); 11] = [
            (
                "Folders with installed packages, build output or files of a tool",
                folders.into_iter().collect(),
            ),
            (
                "Files that a tool wrote",
                strs(&extracted.generated).chain(written_by_tools).collect(),
            ),
            (
                "Files that are too large to read",
                strs(&extracted.skipped_oversize).collect(),
            ),
            (
                "Files with a line that is too long, or nested too deeply to read",
                strs(&extracted.skipped_long_line)
                    .chain(strs(&extracted.skipped_too_deep))
                    .chain(strs(&extracted.too_deep_on_disk))
                    .collect(),
            ),
            (
                "Files over the limit on the number of files",
                strs(&extracted.skipped_beyond_cap).collect(),
            ),
            (
                "Files whose content or name is not readable text",
                strs(&extracted.skipped_unreadable)
                    .chain(strs(&extracted.names_not_text))
                    .collect(),
            ),
            (
                "Links, which are not followed",
                strs(&extracted.symlinks).collect(),
            ),
            (
                "Submodules, whose files were not fetched",
                strs(&extracted.submodules).collect(),
            ),
            (
                "Files of a type this review does not read",
                strs(&extracted.not_inspected)
                    .chain(strs(&types.unrecognized))
                    .collect(),
            ),
            (
                "Compiled code and packaged builds",
                strs(&types.compiled).collect(),
            ),
            (
                "Images, fonts and other binary files",
                strs(&types.binary).collect(),
            ),
        ];
        let locks: HashSet<&str> = strs(&extracted.lockfiles).collect();
        let mut out = Self::default();
        out.add(Kind::of(LOCKFILES, locks.iter().copied(), MAX_LOCKFILES));
        for (name, paths) in kinds {
            let paths = paths.into_iter().filter(|p| !locks.contains(p));
            out.add(Kind::of(name, paths, MAX_OF_A_KIND));
        }
        out
    }

    /// Also name the files of `all` that a rescan does not show because they did not change.
    #[must_use]
    pub fn and_unchanged(mut self, all: &[(String, String)], shown: &[(String, String)]) -> Self {
        if all.len() > shown.len() {
            let shown: HashSet<&str> = shown.iter().map(|(p, _)| p.as_str()).collect();
            let rest = all.iter().map(|(p, _)| p.as_str());
            self.add(Kind::of(
                UNCHANGED,
                rest.filter(|p| !shown.contains(p)),
                MAX_UNCHANGED,
            ));
        }
        self
    }

    fn add(&mut self, kind: Kind) {
        if kind.total() > 0 {
            self.kinds.push(kind);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// The text the reviewer reads: [`LEAD`], then each kind with its names, one a line.
    pub fn text(&self) -> String {
        let mut out = format!("{LEAD}\n");
        for kind in &self.kinds {
            out.push_str(&format!("\n{} ({}):\n", kind.name, kind.total()));
            for path in &kind.paths {
                out.push_str(&format!("  {path}\n"));
            }
            if kind.more > 0 {
                out.push_str(&format!("  and {} more, not named here\n", kind.more));
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "left_out_names_tests.rs"]
mod tests;
