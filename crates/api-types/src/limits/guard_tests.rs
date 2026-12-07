#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The guard of #673: a limit is never read from a constant with no setting behind it.
//!
//! The first line of the guard is the type: a run reads a limit from a [`Limits`], which only the
//! saved settings or the registry's defaults can build. These tests are the second line, over the
//! source: no crate declares a constant for a registered limit (by the limit's own name, or by a
//! name a limit replaced), and every limit the registry says is read is read where it says.

use std::path::{Path, PathBuf};

use super::*;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Every `.rs` file under each crate's `src/` and `tests/`, except this registry's own files.
fn workspace_sources() -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = workspace_root();
    let mut files = Vec::new();
    for krate in std::fs::read_dir(root.join("crates"))
        .expect("crates")
        .flatten()
    {
        walk(&krate.path().join("src"), &mut files);
        walk(&krate.path().join("tests"), &mut files);
    }
    let own = root.join("crates/api-types/src/limits");
    let own_file = root.join("crates/api-types/src/limits.rs");
    files
        .into_iter()
        .filter(|p| !p.starts_with(&own) && *p != own_file)
        .filter_map(|p| std::fs::read_to_string(&p).ok().map(|text| (p, text)))
        .collect()
}

/// The constant names a limit may not be declared under: its own name in capitals with the usual
/// prefixes, and every name it replaced.
fn forbidden_names(key: LimitKey) -> Vec<String> {
    let own = key.id().to_ascii_uppercase();
    let mut names = vec![
        own.clone(),
        format!("DEFAULT_{own}"),
        format!("MAX_{own}"),
        format!("{own}_LIMIT"),
        format!("{own}_CAP"),
    ];
    names.extend(key.spec().retired_consts.iter().map(|s| s.to_string()));
    names
}

/// Whether `text` declares a constant or static called `name`.
fn declares(text: &str, name: &str) -> bool {
    ["const ", "static "].iter().any(|kw| {
        text.match_indices(&format!("{kw}{name}")).any(|(at, m)| {
            let after = &text[at + m.len()..];
            after.starts_with(':') || after.starts_with(' ')
        })
    })
}

#[test]
fn no_crate_declares_a_constant_for_a_registered_limit() {
    let sources = workspace_sources();
    assert!(
        sources.len() > 100,
        "the scan found only {} source files: it is not reading the workspace",
        sources.len()
    );
    let mut found = Vec::new();
    for key in LimitKey::ALL {
        for name in forbidden_names(key) {
            for (path, text) in &sources {
                if declares(text, &name) {
                    found.push(format!(
                        "{} declares `{name}`, a constant for the {} limit. Read it from the \
                         project's Limits (camerata_api_types::limits) instead.",
                        path.display(),
                        key.spec().label
                    ));
                }
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_scan_sees_a_constant_declared_for_a_limit() {
    // The guard's own check, on text it must catch and text it must not.
    assert!(declares(
        "pub const MAX_ITERATIONS: usize = 40;",
        "MAX_ITERATIONS"
    ));
    assert!(declares("static AGENTS_AT_ONCE: u8 = 3;", "AGENTS_AT_ONCE"));
    assert!(!declares(
        "pub const MAX_ITERATIONS_SEEN: usize = 1;",
        "MAX_ITERATIONS"
    ));
    assert!(!declares("let n = MAX_ITERATIONS;", "MAX_ITERATIONS"));
}

#[test]
fn every_limit_the_registry_says_is_read_is_read_there() {
    let root = workspace_root();
    for key in LimitKey::ALL {
        if let ReadBy::Code(file) = key.spec().read_by {
            let text = std::fs::read_to_string(root.join(file))
                .unwrap_or_else(|e| panic!("{key:?} names {file}, which cannot be read: {e}"));
            let by_key = format!("LimitKey::{key:?}");
            let by_accessor = format!(".{}()", key.id());
            assert!(
                text.contains(&by_key) || text.contains(&by_accessor),
                "the registry says {file} reads {}, but it names neither {by_key} nor {by_accessor}",
                key.spec().label
            );
        }
    }
}

#[test]
fn a_limit_no_code_reads_yet_names_the_story_that_will() {
    for key in LimitKey::ALL {
        if let ReadBy::NotYet(story) = key.spec().read_by {
            assert!(
                story.starts_with('#') && story[1..].chars().all(|c| c.is_ascii_digit()),
                "{key:?}: {story}"
            );
        }
    }
}
