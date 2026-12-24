//! What the engine asks about the name of a rule stands in `camerata_rules::rule_names` and in no
//! other place.
//!
//! Before, each place compared a prefix of its own. When fourteen rules whose ids start with `AI-`
//! joined the library, some places still took them for names a model had made up. This test reads
//! the source of every crate and fails when a rule prefix is written outside that module.
//!
//! The prefixes are taken from the library itself, the first word of each rule id, so a new family
//! is watched from its first rule on. It reads text and no syntax tree: a comparison that spells a
//! prefix as a word without its dash (`"ARCH" =>`) isn't seen.

use camerata_rules::merged_ids::MERGED;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The one place, and the files that can't ask it yet, each with the reason.
const ALLOWED: &[(&str, &str)] = &[
    ("crates/rules/src/rule_names.rs", "the module itself"),
    (
        "crates/ui/src/cockpit/rules/apply_api.rs",
        "the cockpit doesn't depend on camerata-rules",
    ),
    (
        "crates/ui/src/cockpit/rules/ruleset_json.rs",
        "the cockpit doesn't depend on camerata-rules",
    ),
    (
        "crates/ui/src/cockpit/project_views.rs",
        "the cockpit doesn't depend on camerata-rules",
    ),
    (
        "crates/ui/src/cockpit/scan/findings_table.rs",
        "names of made-up rows in the picture gallery, nothing is compared",
    ),
];

/// First words of ids that are no first word of a library rule: rules of a user, and families
/// whose rules were merged away or never had a file.
const OTHER_FAMILIES: &[&str] = &["CUSTOM", "PROCESS", "SUPABASE"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn families() -> BTreeSet<String> {
    let ids = camerata_rules::bundled_rule_ids().expect("the built-in lock parses");
    ids.iter()
        .map(String::as_str)
        .chain(MERGED.iter().map(|(old, _)| *old))
        .filter_map(|id| id.split('-').next())
        .chain(OTHER_FAMILIES.iter().copied())
        .map(str::to_string)
        .collect()
}

/// The rule prefix that a text literal holds: `AI-`, `ARCH-OBSERVABILITY-`. A whole id ends in its
/// number and is none, and neither is a mark of something else, such as `CVE-`.
fn prefix_in<'a>(literal: &'a str, families: &BTreeSet<String>) -> Option<&'a str> {
    let end = literal
        .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'))
        .unwrap_or(literal.len());
    let (prefix, rest) = literal.split_at(end);
    // `"AI-"` and the start of a format text, `"AI-{name}"`.
    let whole = rest.is_empty() || rest.starts_with('{');
    let family = prefix.split('-').next()?;
    (whole && prefix.ends_with('-') && families.contains(family)).then_some(prefix)
}

/// `(line, prefix)` of each rule prefix in the code of `text`, comments and inline test modules
/// left out.
fn prefixes_in(text: &str, families: &BTreeSet<String>) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut lines = text.lines().enumerate().peekable();
    while let Some((n, line)) = lines.next() {
        if line.trim_start().starts_with("#[cfg(test)]") {
            let opens_a_module = lines
                .peek()
                .is_some_and(|(_, next)| next.contains("mod ") && next.trim_end().ends_with('{'));
            if opens_a_module {
                let indent = line.len() - line.trim_start().len();
                let close = format!("{}}}", " ".repeat(indent));
                for (_, inner) in lines.by_ref() {
                    if inner == close {
                        break;
                    }
                }
            }
            continue;
        }
        if line.trim_start().starts_with("//") {
            continue;
        }
        found.extend(
            line.split('"')
                .skip(1)
                .step_by(2)
                .filter_map(|literal| prefix_in(literal, families))
                .map(|prefix| (n + 1, prefix.to_string())),
        );
    }
    found
}

fn is_test_file(path: &str) -> bool {
    path.split('/').any(|part| {
        let name = part.strip_suffix(".rs").unwrap_or(part);
        name == "tests"
            || name.starts_with("tests_")
            || name.starts_with("test_")
            || name.ends_with("_tests")
            || name.ends_with("_test")
    })
}

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("a folder entry").path();
        if path.is_dir() {
            source_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every source file that is no test, by its path from the root, with its text.
fn engine_sources() -> Vec<(String, String)> {
    let mut files = Vec::new();
    for krate in std::fs::read_dir(root().join("crates")).expect("the crates folder") {
        let src = krate.expect("a folder entry").path().join("src");
        if src.is_dir() {
            source_files(&src, &mut files);
        }
    }
    let root = root();
    let mut out: Vec<(String, String)> = files
        .into_iter()
        .map(|p| {
            let rel = p.strip_prefix(&root).expect("under the root");
            (rel.to_string_lossy().replace('\\', "/"), p)
        })
        .filter(|(rel, _)| !is_test_file(rel))
        .map(|(rel, p)| (rel, std::fs::read_to_string(&p).expect("a source file")))
        .collect();
    out.sort();
    out
}

#[test]
fn no_code_outside_rule_names_holds_a_rule_prefix() {
    let families = families();
    let sources = engine_sources();
    assert!(sources.len() > 300, "only {} files read", sources.len());
    let found: Vec<String> = sources
        .iter()
        .filter(|(file, _)| !ALLOWED.iter().any(|(allowed, _)| allowed == file))
        .flat_map(|(file, text)| {
            prefixes_in(text, &families)
                .into_iter()
                .map(move |(line, prefix)| format!("{file}:{line}: \"{prefix}\""))
        })
        .collect();
    assert!(
        found.is_empty(),
        "a rule prefix is written outside crates/rules/src/rule_names.rs. Ask a function of \
         camerata_rules::rule_names, or add one there with a test:\n{}",
        found.join("\n")
    );
}

/// A file that no longer holds a prefix comes off the list, so the list can't hide the next one.
#[test]
fn every_allowed_file_still_holds_a_rule_prefix() {
    let families = families();
    let sources = engine_sources();
    for (file, reason) in ALLOWED {
        let (_, text) = sources
            .iter()
            .find(|(f, _)| f == file)
            .unwrap_or_else(|| panic!("{file} ({reason}) is gone"));
        assert!(!prefixes_in(text, &families).is_empty(), "{file}: {reason}");
    }
}

/// The proof that the guard fails: each way a prefix was compared before, and what isn't one.
#[test]
fn the_guard_sees_each_way_a_prefix_is_written_and_nothing_else() {
    let sample = r#"
fn judged(id: &str) -> bool {
    id.starts_with("AI-") && !id.starts_with("SEC-")
}
const LOGS: &str = "ARCH-OBSERVABILITY-";
fn mark(name: &str) -> String {
    format!("CUSTOM-{name}")
}
// A comment on "ORCH-" is no code.
fn others(id: &str) -> bool {
    id == "ARCH-SERVER-AUTHZ-1" || id.starts_with("CVE-") || id.starts_with("claude-")
}
#[cfg(test)]
mod tests {
    fn sample() -> &'static str {
        "SPIRIT-"
    }
}
fn after(id: &str) -> Option<&str> {
    id.strip_prefix("PROC-")
}
"#;
    let found = prefixes_in(sample, &families());
    let expected: Vec<(usize, String)> = [
        (3, "AI-"),
        (3, "SEC-"),
        (5, "ARCH-OBSERVABILITY-"),
        (7, "CUSTOM-"),
        (20, "PROC-"),
    ]
    .map(|(line, prefix)| (line, prefix.to_string()))
    .to_vec();
    assert_eq!(found, expected);
}
