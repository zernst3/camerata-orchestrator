//! Builds the coverage statement of the AI call map (#1132) from the files the map was given. The
//! types are the map's own ([`crate::ai_app::inventory::coverage`]).

use super::{skipped, source_language};
use crate::ai_app::inventory::coverage::{MapCoverage, NotReadKind, TEST_AND_BUILT_KIND};
use crate::arch_checker::RepoView;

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
