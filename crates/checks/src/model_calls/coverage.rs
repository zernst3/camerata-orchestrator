//! What the map does not read or follow.
//!
//! [`NOT_FOLLOWED`] says it in plain words: the AI coverage statement (#725) prints this list
//! under "Not covered" for every repository whose map was built. The module docs of [`super`]
//! describe the same limits; this is the one list a reader of the package sees, and
//! `tests/not_followed.rs` proves each line against the extractor.
//!
//! [`coverage_of`] builds the map's own statement (#1132) from the files the map was given: the
//! kinds it does not read, each with its count. Its types are the map's own
//! ([`crate::ai_app::inventory::coverage`]).

use std::collections::BTreeMap;

use super::{skipped, source_language};
use crate::ai_app::inventory::coverage::{MapCoverage, NotReadKind, TEST_AND_BUILT_KIND};
use crate::arch_checker::RepoView;
use crate::container_runner::copy::SOURCE_EXTENSIONS;

/// Each kind of code or call the extractor does not read or follow, so a model call there has no
/// entry in the map.
pub const NOT_FOLLOWED: &[&str] = &[
    "code in languages other than JavaScript, TypeScript and Python",
    "calls to a model API made with plain HTTP to a host the provider table does not list, such as \
     a proxy",
    "the script blocks of .vue, .svelte and .astro files",
    "Jupyter notebook cells",
    "calls on a client imported from another file that name no model, because imports are not \
     followed",
    "test code and vendored or built code",
];

/// The single-file component and notebook kinds the map does not read, by file extension.
const UNREAD_EXTENSIONS: &[&str] = &[".vue", ".svelte", ".astro", ".ipynb"];

/// Source extensions beside [`SOURCE_EXTENSIONS`] that can also hold a model call: shell and
/// PowerShell scripts and SQL.
const UNREAD_SCRIPT_EXTENSIONS: &[&str] = &["sh", "bash", "zsh", "ps1", "sql"];

/// The source files in a language the map does not read, counted by extension in name order.
/// Only the languages the repository has are listed: the statement says which three are read, so
/// an absent one needs no zero.
fn other_languages(repo: &RepoView<'_>) -> Vec<NotReadKind> {
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for (path, _) in repo.files {
        let Some((_, ext)) = path.rsplit_once('.') else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        let source = SOURCE_EXTENSIONS.contains(&ext.as_str())
            || UNREAD_SCRIPT_EXTENSIONS.contains(&ext.as_str());
        let kind = format!(".{ext}");
        if source && source_language(path).is_none() && !UNREAD_EXTENSIONS.contains(&kind.as_str())
        {
            *found.entry(kind).or_insert(0) += 1;
        }
    }
    found
        .into_iter()
        .map(|(kind, files)| NotReadKind { kind, files })
        .collect()
}

/// The statement for the files the map was given. The component and notebook kinds and the test
/// and built code are listed for every repository, in the same order, whatever their counts; the
/// other languages are listed between them when the repository has files in them.
pub(crate) fn coverage_of(repo: &RepoView<'_>) -> MapCoverage {
    let mut not_read: Vec<NotReadKind> = UNREAD_EXTENSIONS
        .iter()
        .map(|ext| NotReadKind {
            kind: (*ext).to_string(),
            files: repo
                .files
                .iter()
                .filter(|(path, _)| path.to_ascii_lowercase().ends_with(ext))
                .count(),
        })
        .collect();
    not_read.extend(other_languages(repo));
    not_read.push(NotReadKind {
        kind: TEST_AND_BUILT_KIND.to_string(),
        files: repo
            .files
            .iter()
            .filter(|(path, _)| source_language(path).is_some() && skipped(path))
            .count(),
    });
    MapCoverage {
        not_read,
        walk_skipped_files: 0,
    }
}
