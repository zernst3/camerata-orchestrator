//! The coverage statement of the AI call map (#1132): the file kinds the map does not read.
//!
//! The call-site extractor reads the syntax tree of JavaScript, TypeScript and Python files.
//! Everything else is not read, and a model call there has no entry. Without a statement, a map
//! with no call sites reads as "this repository calls no model", which is false for an app whose
//! only call sits in a `.vue` file. The statement names each kind of file the map does not read,
//! with how many such files the inspection handed over, so "no calls found" is never taken to
//! mean those files were checked.
//!
//! It is built from the files the map was given and is the same for every repository, so it is
//! stable. The inspection adds one figure the map cannot see, the files its walk skipped
//! ([`MapCoverage::with_walk_skipped`]).

use serde::{Deserialize, Serialize};

use super::{skipped, source_language};
use crate::arch_checker::RepoView;

/// The single-file component and notebook kinds the map does not read, by file extension.
const UNREAD_EXTENSIONS: &[&str] = &[".vue", ".svelte", ".astro", ".ipynb"];

/// The label of the one kind that is a place, not an extension: JavaScript, TypeScript and Python
/// files under test, vendored or built paths.
pub const TEST_AND_BUILT_KIND: &str = "test, vendored and built code";

/// One kind of file the map's reader does not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotReadKind {
    /// The extension (`.vue`) or, for code under test, vendored or built paths, the label
    /// [`TEST_AND_BUILT_KIND`].
    pub kind: String,
    /// How many files of this kind the inspection handed to the map. Zero says the repository
    /// has none of them; it never says they were read.
    pub files: usize,
}

/// What the map does not read. Every kind is always listed, including those with no file in this
/// repository, so a reader never has to guess which kinds the map covers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapCoverage {
    /// The kinds, in a fixed order.
    pub not_read: Vec<NotReadKind>,
    /// Files the inspection's walk named but did not hand to the map (over the size limit, beyond
    /// the file cap, not text, nested too deeply, excluded by agreement, generated, or pruned as
    /// build output and dependencies). The walk's own tally, set by the inspection; zero when the
    /// map was built outside an inspection.
    #[serde(default)]
    pub walk_skipped_files: usize,
}

impl MapCoverage {
    /// The statement for the files the map was given.
    pub(crate) fn of(repo: &RepoView<'_>) -> Self {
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
        Self {
            not_read,
            walk_skipped_files: 0,
        }
    }

    /// The same statement with the inspection walk's count of files it did not hand over.
    #[must_use]
    pub fn with_walk_skipped(mut self, files: usize) -> Self {
        self.walk_skipped_files = files;
        self
    }

    /// The statement as one plain paragraph, for a reader of the map.
    pub fn statement(&self) -> String {
        let kinds: Vec<String> = self
            .not_read
            .iter()
            .map(|k| match k.files {
                0 => k.kind.clone(),
                1 => format!("{} (1 file)", k.kind),
                n => format!("{} ({n} files)", k.kind),
            })
            .collect();
        let mut said = format!(
            "This map does not read {}. A model call in those files has no entry here, so a map \
             with no call listed does not mean no call was made.",
            kinds.join(", ")
        );
        if self.walk_skipped_files > 0 {
            let n = self.walk_skipped_files;
            let files = if n == 1 {
                "1 file".to_string()
            } else {
                format!("{n} files")
            };
            said.push_str(&format!(
                " The inspection also skipped {files} while it walked the repository (too large, \
                 not text, past the file limit, excluded, generated or build output), and none of \
                 them was read for this map."
            ));
        }
        said
    }
}
