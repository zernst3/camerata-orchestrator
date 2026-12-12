//! The files that import a changed file (#791).
//!
//! A Govern re-inspection reads the code that changed since the last inspection, and only that
//! code (owner ruling A10). A file that did not change but imports a changed one is not read, and
//! the re-inspection says so. The Govern setting **Also read files that import a changed file**
//! widens the read set by one step: every file that did not change and imports a changed file
//! directly is read too, with the reason "imports a changed file". A file that imports one of
//! those importers is not read (one step only), and a Fix verification never widens its scope.
//!
//! The import graph is the one the checks already build
//! ([`camerata_checks::extract::resolver::build_import_graph`]), plus the edges whose imported
//! name is itself a module file
//! ([`camerata_checks::extract::resolver::module_name_edges`]). It covers the languages that
//! graph covers, each in the forms it resolves:
//!
//! - **Rust**: `use crate::…`, `use self::…` and `use super::…`, an item or the module itself;
//! - **TypeScript and JavaScript**: `import … from './x'`, `export … from './x'`, `import('./x')`,
//!   `require('./x')`, a side-effect `import './x'`, a type-only import and a `tsconfig.json`
//!   `paths` alias;
//! - **Python**: `from .x import …`, `from . import x`, `import a.b` and `from a import b`, each
//!   resolved only when exactly one file of the repository matches.
//!
//! A specifier that names a package outside the repository, or that more than one file could
//! match, adds no file: the search never guesses. A manifest that defines names imports use (a
//! `Cargo.toml`, a `package.json`, a `pnpm-workspace.yaml` or a `tsconfig.json` or a config one
//! extends) that the search cannot read is named in the note with the reason, since an import
//! through a name it defines was not followed (#1003). A changed file in another language (Go, Java
//! and the rest) has no importer search, and the re-inspection names how many such files there
//! are rather than implying their importers were looked for.
//!
//! How many extra files may be read is a limit with a default (the **Importer files** limit,
//! [`camerata_api_types::limits::LimitKey::ImporterFiles`]). Past it the re-inspection refuses
//! before anything is read: the operator ticked the box to read those files, so reading only some
//! of them would report a scope they did not choose.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use camerata_api_types::limits::{LimitKey, SETTINGS_PLACE};
use camerata_checks::extract::{self, resolver};

/// The reason an importer is in the scope, as the app, the notes and the report write it.
pub const IMPORTS_A_CHANGED_FILE: &str = "imports a changed file";

/// The setting's label, as the check box shows it and every sentence that names it.
pub const SETTING_LABEL: &str = "Also read files that import a changed file";

/// The languages whose imports the search follows, as a sentence names them.
pub const COVERED_LANGUAGES: &str = "Rust, TypeScript, JavaScript and Python";

/// What the search follows and what it does not, as every ticked note ends. The search drops
/// any import it cannot resolve to one file, so a file can import a changed file and still not
/// be found; the note says so instead of claiming no such file exists. Workspace crate names,
/// workspace package names and `extends` are #1003.
pub const NOT_FOLLOWED: &str = "The search follows imports inside one crate or package: Rust \
     crate::, self:: and super:: paths; TypeScript and JavaScript relative paths and \
     tsconfig.json aliases, extends included; Python imports that exactly one file matches. It \
     follows an import through another crate's or package's name when the name leads to one \
     file the inspection reads: a Rust crate that the importing crate's Cargo.toml lists with a \
     path, or an npm, pnpm or yarn workspace package. An import through a name that leads \
     outside the repository, to a built file or to more than one file is not followed, and \
     neither is a Python import more than one file could match. An import through a name \
     defined in a manifest the inspection does not read or cannot parse is not followed \
     either.";

/// One file that did not change and imports a changed file directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Importer {
    /// The file, written from the top of the repository.
    pub path: String,
    /// Its counted lines (non-blank), the inspection's own measure.
    pub lines: usize,
    /// The changed files it imports, sorted.
    pub imports: Vec<String>,
}

/// What the importer search found in one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImporterSearch {
    /// Every file that did not change and imports a changed file directly, sorted by path.
    pub importers: Vec<Importer>,
    /// Changed files in a language the search does not cover: their importers were not looked
    /// for.
    pub uncovered_changed: usize,
    /// The manifests that define names imports use and that the search could not read, sorted
    /// by path: an import through a name one of them defines was not followed (#1003).
    pub unread_manifests: Vec<resolver::UnreadManifest>,
}

impl ImporterSearch {
    /// Counted lines across every importer.
    pub fn lines(&self) -> usize {
        self.importers.iter().map(|i| i.lines).sum()
    }
}

/// The files of `current` that did not change and import a file of `changed` directly. A
/// changed path that is no longer in `current` (a removed file) is still a target: a file that
/// still imports it is read. Pure.
pub fn direct_importers(current: &[(String, String)], changed: &HashSet<String>) -> ImporterSearch {
    // A removed file is not on disk, but the resolver can only point at a path it knows: it is
    // given an empty body (no imports of its own) so a file that still imports it resolves.
    let present: HashSet<&str> = current.iter().map(|(p, _)| p.as_str()).collect();
    let mut files: Vec<(String, String)> = current.to_vec();
    let mut removed: Vec<&String> = changed
        .iter()
        .filter(|p| !present.contains(p.as_str()))
        .collect();
    removed.sort_unstable();
    files.extend(removed.into_iter().map(|p| (p.clone(), String::new())));

    let mut graph = resolver::build_import_graph(&files);
    graph.extend(resolver::module_name_edges(&files));
    let by_name = resolver::workspace_name_edges(&files);
    graph.extend(by_name.edges);
    let mut found: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for edge in &graph {
        if changed.contains(&edge.to_file)
            && !changed.contains(&edge.from_file)
            && present.contains(edge.from_file.as_str())
        {
            found
                .entry(edge.from_file.as_str())
                .or_default()
                .insert(edge.to_file.clone());
        }
    }
    let bodies: BTreeMap<&str, &str> = current
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let importers = found
        .into_iter()
        .map(|(path, imports)| Importer {
            path: path.to_string(),
            lines: bodies
                .get(path)
                .map_or(0, |body| crate::onboard::count::counted_lines(body)),
            imports: imports.into_iter().collect(),
        })
        .collect();
    let uncovered_changed = changed
        .iter()
        .filter(|p| {
            extract::lang_for_path(p).is_none()
                && crate::onboard::propose::lang_for_ext(p).is_some()
        })
        .count();
    ImporterSearch {
        importers,
        uncovered_changed,
        unread_manifests: by_name.unread,
    }
}

/// The importers of every repository, keyed by repository, checked against `limit`: the most
/// extra files one re-inspection may read. `Err` with the refusal sentence when there are more.
pub fn within_limit(found: &BTreeMap<String, ImporterSearch>, limit: u64) -> Result<(), String> {
    let total: usize = found.values().map(|s| s.importers.len()).sum();
    if (total as u64) <= limit {
        return Ok(());
    }
    let label = LimitKey::ImporterFiles.spec().label;
    let verb = if total == 1 { "imports" } else { "import" };
    Err(format!(
        "Not started: {} {verb} a changed file, more than the {label} limit of {limit} \
         ({SETTINGS_PLACE}). Raise the limit, or untick {SETTING_LABEL}.",
        files(total)
    ))
}

/// The note one repository's search adds to the re-inspection: what was also read (or that the
/// search found nothing more), how many changed files had no importer search when it applies,
/// and what the search does not follow ([`NOT_FOLLOWED`]).
pub fn repo_note(repo: &str, search: &ImporterSearch) -> String {
    let n = search.importers.len();
    let mut note = if n == 0 {
        format!(
            "{repo}: the search found no file that did not change and imports a changed file, so \
             nothing more was read."
        )
    } else {
        let (that, verb) = if n == 1 {
            ("file that", "imports")
        } else {
            ("files that", "import")
        };
        format!(
            "{repo}: also read {n} {that} {verb} a changed file ({}), because {SETTING_LABEL} \
             was ticked.",
            lines(search.lines())
        )
    };
    if search.uncovered_changed > 0 {
        note.push_str(&format!(
            " The importers of {} were not looked for: the search reads imports in \
             {COVERED_LANGUAGES} files only.",
            changed_files(search.uncovered_changed)
        ));
    }
    if !search.unread_manifests.is_empty() {
        note.push(' ');
        note.push_str(&unread_sentence(&search.unread_manifests));
    }
    note.push(' ');
    note.push_str(NOT_FOLLOWED);
    note
}

/// How many unread manifests a note names by path; the rest are counted.
const UNREAD_NAMED: usize = 5;

/// The sentence naming the manifests the search could not read (#1003): a few by path with the
/// reason, the rest counted.
fn unread_sentence(unread: &[resolver::UnreadManifest]) -> String {
    let n = unread.len();
    let (head, names) = if n == 1 {
        (
            "1 file that defines names imports use".to_string(),
            "its names",
        )
    } else {
        (
            format!("{n} files that define names imports use"),
            "those names",
        )
    };
    let mut named: Vec<String> = unread
        .iter()
        .take(UNREAD_NAMED)
        .map(|m| format!("{} ({})", m.path, m.reason))
        .collect();
    let list = if n > UNREAD_NAMED {
        format!("{} and {} more", named.join(", "), n - UNREAD_NAMED)
    } else {
        let last = named.pop().unwrap_or_default();
        if named.is_empty() {
            last
        } else {
            format!("{} and {last}", named.join(", "))
        }
    };
    format!("{head} could not be read, so imports through {names} were not followed: {list}.")
}

/// Every path a repository's re-inspection reads again: the changed files plus their importers.
pub fn widened(changed: &HashSet<String>, search: &ImporterSearch) -> HashSet<String> {
    let mut read = changed.clone();
    read.extend(search.importers.iter().map(|i| i.path.clone()));
    read
}

fn changed_files(n: usize) -> String {
    if n == 1 {
        "1 changed file".to_string()
    } else {
        format!("{n} changed files")
    }
}

/// `n` files, in words.
pub(crate) fn files(n: usize) -> String {
    if n == 1 {
        "1 file".to_string()
    } else {
        format!("{n} files")
    }
}

/// `n` lines, in words.
pub(crate) fn lines(n: usize) -> String {
    if n == 1 {
        "1 line".to_string()
    } else {
        format!("{n} lines")
    }
}

#[cfg(test)]
#[path = "importers_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "importers_workspace_tests.rs"]
mod workspace_tests;
