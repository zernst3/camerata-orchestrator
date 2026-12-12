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
/// prefixes and every name it replaced.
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
        if let ReadBy::Code(files) = key.spec().read_by {
            assert!(!files.is_empty(), "{key:?} names no reader");
            for file in files {
                let text = std::fs::read_to_string(root.join(file))
                    .unwrap_or_else(|e| panic!("{key:?} names {file}, which cannot be read: {e}"));
                let by_key = format!("LimitKey::{key:?}");
                let by_accessor = format!(".{}()", key.id());
                // The accessor of a limit with a unit in its id may drop the unit: `.cli_time()`.
                let short = ["_minutes", "_dollars", "_percent", "_seconds"]
                    .iter()
                    .find_map(|unit| key.id().strip_suffix(unit))
                    .map(|id| format!(".{id}()"));
                assert!(
                    text.contains(&by_key)
                        || text.contains(&by_accessor)
                        || short.as_ref().is_some_and(|s| text.contains(s.as_str())),
                    "the registry says {file} reads {}, but it names neither {by_key} nor \
                     {by_accessor}",
                    key.spec().label
                );
            }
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

// ── The inventory (round 2 must-fix 1) ─────────────────────────────────────────────────────

use super::inventory::{Class, INVENTORY, SCOPE};

/// The words a limit's constant name is made of. A name holding one of them is limit-like and
/// must be classified (recall first: a name that is not a limit costs one line in the list).
const LIMIT_WORDS: &[&str] = &[
    "MAX",
    "LIMIT",
    "CAP",
    "TIMEOUT",
    "TURNS",
    "ROUNDS",
    "DEPTH",
    "BUDGET",
    "SLOTS",
    "PARALLEL",
    "CONCURREN",
];

/// The name a source line declares as a `const` or `static`, whatever its visibility.
fn declared_name(line: &str) -> Option<&str> {
    let mut rest = line.trim_start();
    if let Some(after) = rest.strip_prefix("pub") {
        rest = after.trim_start();
        if rest.starts_with('(') {
            rest = &rest[rest.find(')')? + 1..];
        }
        rest = rest.trim_start();
    }
    let rest = rest
        .strip_prefix("const ")
        .or_else(|| rest.strip_prefix("static "))?;
    let rest = rest.strip_prefix("mut ").unwrap_or(rest);
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    (!name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
    .then_some(name)
}

fn limit_like(name: &str) -> bool {
    LIMIT_WORDS.iter().any(|w| name.contains(w))
}

/// Every (file, name) of a limit-like constant declared in the inventory's scope.
fn limit_like_constants() -> Vec<(String, String)> {
    let root = workspace_root();
    let mut files = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        if dir.is_file() {
            out.push(dir.to_path_buf());
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            walk(&entry.path(), out);
        }
    }
    for place in SCOPE {
        let path = root.join(place);
        assert!(
            path.exists(),
            "the inventory's scope names {place}, which is not there"
        );
        walk(&path, &mut files);
    }
    let mut found = Vec::new();
    for file in files {
        if file.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let rel = file.strip_prefix(&root).unwrap().display().to_string();
        // Test files hold fixtures, not limits; the forbidden-name scan above still reads them.
        if rel.ends_with("_tests.rs") || rel.contains("/tests/") || rel.ends_with("/tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for line in text.lines() {
            if let Some(name) = declared_name(line) {
                if limit_like(name) {
                    found.push((rel.clone(), name.to_string()));
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn every_limit_like_constant_in_the_console_is_registered_or_classified() {
    let found = limit_like_constants();
    assert!(
        found.len() >= 5,
        "the scan found only {} constants: it is not reading the console",
        found.len()
    );
    let unclassified: Vec<String> = found
        .iter()
        .filter(|(file, name)| {
            !INVENTORY
                .iter()
                .any(|e| e.file == file.as_str() && e.name == name.as_str())
        })
        .map(|(file, name)| {
            format!(
                "{file} declares `{name}`, a limit-like constant the inventory does not \
                 classify. Register it as a setting, or add it to limits/inventory.rs as known \
                 debt (with its story) or as not a console limit (with the reason)."
            )
        })
        .collect();
    assert!(unclassified.is_empty(), "{}", unclassified.join("\n"));
}

#[test]
fn every_inventory_entry_is_still_in_its_file_and_says_why() {
    let root = workspace_root();
    for e in INVENTORY {
        let text = std::fs::read_to_string(root.join(e.file)).unwrap_or_else(|err| {
            panic!(
                "the inventory names {}, which cannot be read: {err}",
                e.file
            )
        });
        assert!(
            text.contains(e.name),
            "the inventory names `{}` in {}, which is no longer there: remove or move the entry",
            e.name,
            e.file
        );
        match e.class {
            // The registry's own tests hold the setting's default and help.
            Class::Registered(_) => {}
            Class::KnownDebt { story, what } => {
                assert!(
                    story.starts_with('#') && story[1..].chars().all(|c| c.is_ascii_digit()),
                    "{}: {story}",
                    e.name
                );
                assert!(what.ends_with('.'), "{}: {what}", e.name);
            }
            Class::NotConsoleLimit(why) => {
                assert!(why.ends_with('.') && why.len() > 20, "{}: {why}", e.name)
            }
        }
    }
}

#[test]
fn the_inventory_scan_reads_every_declaration_form() {
    assert_eq!(declared_name("pub const MAX_X: u8 = 1;"), Some("MAX_X"));
    assert_eq!(
        declared_name("    pub(crate) const MAX_Y: u8 = 1;"),
        Some("MAX_Y")
    );
    assert_eq!(
        declared_name("pub(in crate::a) static TIMEOUT: u8 = 1;"),
        Some("TIMEOUT")
    );
    assert_eq!(
        declared_name("static mut DEPTH_CAP: u8 = 1;"),
        Some("DEPTH_CAP")
    );
    assert_eq!(declared_name("const fn max_x() {}"), None);
    assert_eq!(declared_name("let max = MAX_X;"), None);
    assert!(limit_like("DEFAULT_AGENT_TOTAL_TIMEOUT_SECS"));
    assert!(!limit_like("RUN_ID_PREFIX"));
}
