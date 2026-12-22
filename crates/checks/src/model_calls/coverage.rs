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

use super::{skipped, source_language};
use crate::ai_app::inventory::coverage::{MapCoverage, NotReadKind, TEST_AND_BUILT_KIND};
use crate::arch_checker::RepoView;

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

/// The statement for the files the map was given. The same kinds, in the same order, for every
/// repository; only the counts differ.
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
