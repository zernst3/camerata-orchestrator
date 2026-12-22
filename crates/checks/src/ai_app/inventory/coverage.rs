//! The coverage statement of the AI call map (#1132): the file kinds the map does not read.
//!
//! The call-site extractor reads the syntax tree of JavaScript, TypeScript and Python files.
//! Everything else is not read, and a model call there has no entry. Without a statement, a map
//! with no call sites reads as "this repository calls no model", which is false for an app whose
//! only call sits in a `.vue` file. The statement names each kind of file the map does not read,
//! with how many such files the inspection handed over, so "no calls found" is never taken to
//! mean those files were checked.
//!
//! It is part of the map ([`super::AiInventory::coverage`]), so a map read on its own, exported
//! or compared carries it. The key is `#[serde(default)]` and its default is
//! [`Coverage::NotStated`], never an empty list: a map written before the statement existed says
//! nothing about what it did not read, and that must not read as "everything was read". Adding
//! the key bumped the schema to 7 (owner ruling on #1132), so a reader that does not know it
//! refuses the map instead of dropping it.
//!
//! ```text
//! "coverage": { "status": "stated", "not_read": [ { "kind": ".vue", "files": 1 } ],
//!               "walk_skipped_files": 3 }
//! ```

use serde::{Deserialize, Serialize};

/// What the map says about the files it did not read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Coverage {
    /// The map does not say which files it did not read: one written before the statement
    /// existed, or built outside an extractor run. A reader treats a map with no call listed as
    /// unchecked, never as complete.
    #[default]
    NotStated,
    /// The statement.
    Stated(MapCoverage),
}

/// One kind of file the map's reader does not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotReadKind {
    /// The extension (`.vue`, `.go`), the name of a file with none (`Dockerfile`) or, for code under test, vendored or built paths, the label
    /// [`TEST_AND_BUILT_KIND`].
    pub kind: String,
    /// How many files of this kind the inspection handed to the map. Zero says the repository
    /// has none of them; it never says they were read.
    pub files: usize,
}

impl NotReadKind {
    /// The kind with its count, `.vue (1 file)`; the kind alone when there is none.
    fn counted(&self) -> String {
        match self.files {
            0 => self.kind.clone(),
            1 => format!("{} (1 file)", self.kind),
            n => format!("{} ({n} files)", self.kind),
        }
    }
}

/// The languages the map reads, in one sentence.
const LANGUAGES_READ: &str = "This map reads JavaScript, TypeScript and Python only.";

/// The label of the one kind that is a place, not an extension: JavaScript, TypeScript and Python
/// files under test, vendored or built paths.
pub const TEST_AND_BUILT_KIND: &str = "test, vendored and built code";

/// What the map does not read. The component and notebook kinds and the code left out by place are
/// always listed, including those with no file in this repository. Every other type of file that
/// can hold code is listed when the repository has one, so an app in a language the map does not
/// read never gets an empty map that names nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapCoverage {
    /// The kinds, in a fixed order.
    pub not_read: Vec<NotReadKind>,
    /// Files the inspection's walk named but did not hand to the map (over the size limit, beyond
    /// the file cap, not text, nested too deeply, excluded by agreement, generated, of a type the
    /// inspection does not read, a link, or pruned as build output and dependencies). The walk's own tally, set by the inspection; zero when the
    /// map was built outside an inspection.
    #[serde(default)]
    pub walk_skipped_files: usize,
}

impl MapCoverage {
    /// The same statement with the inspection walk's count of files it did not hand over.
    #[must_use]
    pub fn with_walk_skipped(mut self, files: usize) -> Self {
        self.walk_skipped_files = files;
        self
    }

    /// The types of file this repository has that the map does not read, each with its count
    /// (`.go (2 files)`). Code left out by place ([`TEST_AND_BUILT_KIND`]) is not one.
    pub fn types_not_read(&self) -> Vec<String> {
        self.not_read
            .iter()
            .filter(|k| k.files > 0 && k.kind != TEST_AND_BUILT_KIND)
            .map(NotReadKind::counted)
            .collect()
    }

    /// The statement as one plain paragraph, for a reader of the map.
    pub fn statement(&self) -> String {
        let kinds: Vec<String> = self.not_read.iter().map(NotReadKind::counted).collect();
        let mut said = format!(
            "{LANGUAGES_READ} It does not read {}. A model call in those files has no entry here, so a map \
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
                " The inspection also skipped {files} while it walked the repo (too large, \
                 not text, past the file limit, excluded, generated, build output, a link or a type \
                 it does not read), and none of them was read for this map."
            ));
        }
        said
    }
}

impl Coverage {
    /// The statement, or for a map that states nothing, the sentence saying so.
    pub fn statement(&self) -> String {
        match self {
            Self::Stated(coverage) => coverage.statement(),
            Self::NotStated => "This map does not say which files it did not read, so a map with \
                                no call listed does not mean no call was made."
                .to_string(),
        }
    }

    /// The stated coverage, when there is one.
    pub fn stated(&self) -> Option<&MapCoverage> {
        match self {
            Self::Stated(coverage) => Some(coverage),
            Self::NotStated => None,
        }
    }
}
