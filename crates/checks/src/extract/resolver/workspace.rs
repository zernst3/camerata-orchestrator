//! The edges an import makes through a NAME the repository itself defines (#1003): a Rust crate
//! of the repository named in `use other_crate::…`, an npm, pnpm or yarn workspace package named
//! in `import … from '@acme/money'`, and a `tsconfig.json` `paths` alias the importer's config
//! inherits through `extends`.
//!
//! Like [`super::module_name_edges`], these edges are read by the re-inspection's importer
//! search only. [`super::build_import_graph`] is left as it is, so the checkers built on it see
//! no new edge.
//!
//! The resolver's one policy holds here too: an edge is added only when the name resolves to
//! exactly one file of the repository. A crate or package outside the repository, a manifest the
//! inspection does not read, an entry that is a built file, a name two packages claim and an
//! entry two files could be all add nothing.

use std::collections::HashSet;

use super::cargo_crates::Crates;
use super::npm_packages::Workspaces;
use super::ts_extends::ExtendedTsConfigs;
use super::{resolve_ecma, ResolvedImport, TsConfigs};
use crate::extract::{self, SourceLang};

/// Why a manifest that defines names imports use could not be read, as the note writes it.
pub const DOES_NOT_PARSE: &str = "does not parse";
/// A `package.json` or `tsconfig.json` that would parse without its comments or trailing commas.
pub const COMMENTS_NOT_READ: &str = "comments or trailing commas are not read";
/// A `pnpm-workspace.yaml` whose `packages:` list is in a form the search does not read.
pub const PACKAGES_LIST_NOT_READ: &str = "packages list not read";
/// A `Cargo.toml` nested past the TOML depth limit (#990): never handed to the parser, which
/// could overflow a 2 MiB runtime worker on it. The walk's own words for such a file
/// (`toml_guard::too_deep_label`), held equal to them by a test.
pub const TOO_DEEP_TO_READ: &str = "nested more than 32 levels deep, too deep to read safely";

/// A manifest that defines names imports use (a `Cargo.toml`, a `package.json`, a
/// `pnpm-workspace.yaml` or a `tsconfig.json` or a config one extends) that the search could not
/// read. An import through a name it defines is not followed, so the note names it rather than
/// implying no importer exists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnreadManifest {
    /// The file, written from the top of the repository.
    pub path: String,
    /// Why it could not be read: [`DOES_NOT_PARSE`], [`COMMENTS_NOT_READ`],
    /// [`PACKAGES_LIST_NOT_READ`] or [`TOO_DEEP_TO_READ`].
    pub reason: &'static str,
}

/// What [`workspace_name_edges`] found: the edges, and the manifests it could not read.
#[derive(Debug, Default)]
pub struct WorkspaceEdges {
    pub edges: Vec<ResolvedImport>,
    /// Sorted by path, one entry per file.
    pub unread: Vec<UnreadManifest>,
}

/// Every edge an import makes through a crate name, a workspace package name or an alias
/// inherited through `extends`, as [`super::module_name_edges`] does for an imported module
/// name. An ECMA specifier the graph already resolves (a relative path, the nearest
/// `tsconfig.json`'s own alias) is the graph's edge and is not resolved again, so a nearer alias
/// always wins over a package of the same name, as TypeScript resolves it. Python adds nothing.
pub fn workspace_name_edges(files: &[(String, String)]) -> WorkspaceEdges {
    let path_set: HashSet<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    let crates = Crates::load(files, &path_set);
    let workspaces = Workspaces::load(files);
    let tsconfigs = TsConfigs::load(files);
    let extended = ExtendedTsConfigs::new(files);
    // Each file is parsed again here, so a language with nothing to resolve through is skipped:
    // no crate, or no workspace and no `extends`.
    let any_extends = tsconfigs.entries.iter().any(|(_, c)| c.extends.is_some());
    let follow_rust = !crates.is_empty();
    let follow_ecma = !workspaces.is_empty() || any_extends;
    let mut out = Vec::new();
    for (path, content) in files {
        let Some(lang) = extract::lang_for_path(path) else {
            continue;
        };
        let mut push = |to_file: String, imp: &extract::Import| {
            if to_file != *path {
                out.push(ResolvedImport {
                    from_file: path.clone(),
                    to_file,
                    specifier: imp.specifier.clone(),
                    kind: imp.kind,
                    line: imp.line,
                });
            }
        };
        match lang {
            SourceLang::Rust if follow_rust => {
                let Some(names) = crates.names_for(path, &path_set) else {
                    continue;
                };
                for imp in extract::imports(lang, content) {
                    for to_file in names.resolve(&imp) {
                        push(to_file, &imp);
                    }
                }
            }
            SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript if follow_ecma => {
                for imp in extract::imports(lang, content) {
                    let spec = imp.specifier.as_str();
                    if resolve_ecma(path, spec, &path_set, &tsconfigs).is_some() {
                        continue;
                    }
                    let to_file = extended
                        .resolve(path, spec, &tsconfigs, &path_set)
                        .or_else(|| workspaces.resolve(path, spec, &path_set));
                    if let Some(to_file) = to_file {
                        push(to_file, &imp);
                    }
                }
            }
            _ => {}
        }
    }
    let mut unread: Vec<UnreadManifest> = crates
        .unread
        .into_iter()
        .chain(workspaces.unread)
        .chain(extended.unread(&tsconfigs))
        .collect();
    unread.sort();
    unread.dedup_by(|a, b| a.path == b.path);
    WorkspaceEdges { edges: out, unread }
}

/// Why a `package.json` or `tsconfig.json` that `serde_json` rejects could not be read:
/// [`COMMENTS_NOT_READ`] when the file would parse without its comments and trailing commas
/// (JSONC, which `tsc --init` writes), else [`DOES_NOT_PARSE`]. Only names the reason: the file
/// is still not read (reading JSONC is a follow-up, as the checks' graph shares the loader).
pub(super) fn json_unread_reason(text: &str) -> &'static str {
    let plain_json = serde_json::from_str::<serde_json::Value>(text).is_ok();
    if !plain_json && serde_json::from_str::<serde_json::Value>(&without_jsonc(text)).is_ok() {
        COMMENTS_NOT_READ
    } else {
        DOES_NOT_PARSE
    }
}

/// `text` read as JSON, or as JSON with comments and trailing commas (what `tsc` reads a
/// `tsconfig.json` as). `None` when it is neither.
pub fn parse_json_with_comments(text: &str) -> Option<serde_json::Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(&without_jsonc(text)))
        .ok()
}

/// `text` without its `//` and `/* */` comments and the commas that close a list or an object,
/// strings left as written.
fn without_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(s) = chars.next() {
                    out.push(s);
                    match s {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for s in chars.by_ref() {
                    if s == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for s in chars.by_ref() {
                    if prev == '*' && s == '/' {
                        break;
                    }
                    prev = s;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    // A comma whose next non-blank character closes a list or an object is dropped. The
    // comments are gone, so the only text left to skip is strings.
    let mut cleaned = String::with_capacity(out.len());
    let mut in_string = false;
    let mut escaped = false;
    let chars: Vec<char> = out.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            cleaned.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        let closes = c == ','
            && chars[i + 1..]
                .iter()
                .find(|n| !n.is_whitespace())
                .is_some_and(|n| *n == '}' || *n == ']');
        if !closes {
            cleaned.push(c);
        }
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_file_is_told_apart_as_jsonc_or_broken() {
        assert_eq!(
            json_unread_reason("{\n  // a note\n  \"a\": [1, 2,],\n  /* b */ \"b\": \"//x\",\n}"),
            COMMENTS_NOT_READ
        );
        assert_eq!(json_unread_reason("{\"a\": \"x,]\" ,}"), COMMENTS_NOT_READ);
        assert_eq!(json_unread_reason("{\"a\": "), DOES_NOT_PARSE);
        assert_eq!(json_unread_reason("{\"a\": 1 // open"), DOES_NOT_PARSE);
        assert_eq!(
            json_unread_reason("{\"a\": \"\\\"//\", \"b\": 1,}"),
            COMMENTS_NOT_READ
        );
    }

    #[test]
    fn the_too_deep_reason_is_the_walks_own_words() {
        assert_eq!(
            TOO_DEEP_TO_READ,
            crate::extract::nesting::toml_guard::too_deep_label()
        );
    }

    /// A `Cargo.toml` the name search reads is behind the TOML depth check (#990): one nested past
    /// `MAX_TOML_NESTING` is never handed to the parser, which recurses once per level and can
    /// overflow a 2 MiB runtime worker. It is named as not read with the walk's own reason; one at
    /// the limit is read.
    #[test]
    fn a_cargo_manifest_too_deep_to_read_is_named_not_parsed() {
        let limit = crate::extract::nesting::MAX_TOML_NESTING;
        let manifest = |name: &str, depth: usize| {
            format!(
                "deep = {}1{}\n[package]\nname = \"{name}\"\n",
                "[".repeat(depth),
                "]".repeat(depth)
            )
        };
        let files = vec![
            (
                "deep/Cargo.toml".to_string(),
                manifest("deep-crate", limit + 1),
            ),
            ("deep/src/lib.rs".to_string(), "pub fn a() {}\n".to_string()),
            ("ok/Cargo.toml".to_string(), manifest("ok-crate", limit)),
            ("ok/src/lib.rs".to_string(), "pub fn b() {}\n".to_string()),
        ];
        let unread: Vec<(String, String)> = workspace_name_edges(&files)
            .unread
            .into_iter()
            .map(|m| (m.path, m.reason.to_string()))
            .collect();
        assert_eq!(
            unread,
            [(
                "deep/Cargo.toml".to_string(),
                crate::extract::nesting::toml_guard::too_deep_label()
            )]
        );
    }
}
