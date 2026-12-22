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

/// The single-file component and notebook kinds the map does not read, by file extension. Always
/// listed, with a count of zero when the repository has none.
const UNREAD_EXTENSIONS: &[&str] = &[".vue", ".svelte", ".astro", ".ipynb"];

/// File types that hold no program code, so a file of one is not listed as not read: documents,
/// styles, data, settings and a few well-known names. Every other type the map does not read is listed, known or not.
const NO_CODE: &[&str] = &[
    "CODEOWNERS",
    "LICENSE",
    "NOTICE",
    ".dockerignore",
    ".editorconfig",
    ".gitattributes",
    ".gitignore",
    ".cfg",
    ".conf",
    ".css",
    ".csv",
    ".env",
    ".ini",
    ".json",
    ".json5",
    ".jsonc",
    ".less",
    ".lock",
    ".md",
    ".mod",
    ".properties",
    ".rst",
    ".sass",
    ".scss",
    ".sum",
    ".toml",
    ".tsv",
    ".txt",
];

/// The kind a file is counted under when the map does not read it for its type: its extension in
/// lowercase (`.go`), or its name when it has none (`Dockerfile`). `None` for a language the map
/// reads and for a type that holds no code ([`NO_CODE`]).
fn unread_kind(path: &str) -> Option<String> {
    if source_language(path).is_some() {
        return None;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    // `.env.example`: a settings file whose name goes on after its type.
    if name == ".env" || name.starts_with(".env.") {
        return None;
    }
    let kind = match name.rfind('.') {
        Some(dot) => name[dot..].to_ascii_lowercase(),
        None => name.to_string(),
    };
    (!NO_CODE.contains(&kind.as_str())).then_some(kind)
}

/// The statement for the files the map was given: the component and notebook kinds first, then
/// every other type of file the map does not read (by name), then the code it leaves out by place.
pub(crate) fn coverage_of(repo: &RepoView<'_>) -> MapCoverage {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for kind in repo.files.iter().filter_map(|(path, _)| unread_kind(path)) {
        *counts.entry(kind).or_default() += 1;
    }
    let mut not_read: Vec<NotReadKind> = UNREAD_EXTENSIONS
        .iter()
        .map(|ext| NotReadKind {
            kind: (*ext).to_string(),
            files: counts.remove(*ext).unwrap_or_default(),
        })
        .collect();
    not_read.extend(
        counts
            .into_iter()
            .map(|(kind, files)| NotReadKind { kind, files }),
    );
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
