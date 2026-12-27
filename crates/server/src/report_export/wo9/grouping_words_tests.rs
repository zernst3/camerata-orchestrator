//! #614, one word per concept, in every file a client receives: the id of a source row is a Row
//! id (never Place id), the rows of one rule that share one cause are a Rule group (never a
//! sub-group) and a repository is a repo. The guard reads the whole client package (the PDF's
//! data, every workbook cell, the tickets and every other text file) and the PDF template, not
//! only the sheet names, headers and static sheets the workbook guard reads. Synthetic data.

use super::possible_fp_tests::client_package_text;
use super::support::*;
use crate::ai_audit::group_review::{UNPLACED_CAUSE, UNPLACED_LABEL};
use crate::report_export::{AUDIT_REPORT_DISCLAIMER, AUDIT_REPORT_DISCLAIMER_MULTI};
use crate::review_tree::NodeLevel;

/// The PDF template: its own words reach the PDF beside the data.
const PDF_TEMPLATE: &str = include_str!("../../../templates/audit_report.typ");

/// The retired words, in lower case, each with the word that replaced it.
const RETIRED: [(&str, &str); 5] = [
    ("place id", "Row id"),
    ("sub-group", "Rule group"),
    ("subgroup", "Rule group"),
    ("sub group", "Rule group"),
    ("repositor", "repo"),
];

/// The mixed fixture with one of its rule groups made the group reviewer's own group for the
/// sites it did not place, label and cause as a real run writes them, so the words the engine
/// writes into a group reach the package too.
fn a_report_with_an_unplaced_group() -> crate::onboard::ScanReport {
    let mut report = mixed_sealed().into_inner();
    let mut tree = report.tree.take().expect("a sealed report has its tree");
    let group = tree
        .nodes
        .iter_mut()
        .find(|n| n.level == NodeLevel::Subgroup)
        .expect("the fixture has a rule group");
    group.label = UNPLACED_LABEL.to_string();
    group.cause = Some(UNPLACED_CAUSE.to_string());
    tree.sync_rows(&mut report.findings);
    report.tree = Some(tree);
    report
}

/// Each place `text` says a retired word, with the words around it.
fn retired_words_in(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    for (word, instead) in RETIRED {
        let mut from = 0;
        while let Some(j) = lower[from..].find(word) {
            let at = from + j;
            from = at + word.len();
            let start = lower[..at]
                .char_indices()
                .rev()
                .nth(40)
                .map_or(0, |(i, _)| i);
            let end = lower[at..]
                .char_indices()
                .nth(60)
                .map_or(lower.len(), |(i, _)| at + i);
            out.push(format!(
                "{word:?} (say {instead}): ...{}...",
                &text[start..end]
            ));
        }
    }
    out
}

#[test]
fn no_client_file_says_place_id_sub_group_or_repository() {
    let package = client_package_text(a_report_with_an_unplaced_group());
    assert!(
        package.contains(UNPLACED_LABEL),
        "anti-vacuity: the group reviewer's unplaced group reaches the package"
    );
    // The formal disclaimers keep their wording (#614), and the JSON's code words are not text a
    // person reads: its keys (`"repositories":`) and the tree level's id (`"level": "subgroup"`).
    // All three are left out of the check.
    let json_key = regex::Regex::new(r#""[a-z_]+"\s*:"#).expect("a valid pattern");
    let package = package
        .replace(AUDIT_REPORT_DISCLAIMER_MULTI, "")
        .replace(AUDIT_REPORT_DISCLAIMER, "")
        .replace("\"subgroup\"", "");
    let package = json_key.replace_all(&package, "");
    let mut found = retired_words_in(&package);
    found.extend(
        retired_words_in(PDF_TEMPLATE)
            .into_iter()
            .map(|f| format!("the PDF template: {f}")),
    );
    assert!(
        found.is_empty(),
        "a client file says a retired word:\n{}",
        found.join("\n")
    );
}

/// Every `.rs` file under `dir`, in order.
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("the checks source folder reads")
        .map(|e| e.expect("a folder entry reads").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Where the checks crate says "repository" on purpose, as (file, the line's text): a code word
/// or a different thing than the repo a client sends us. The layer name the architecture config
/// matches, and the data layer a handler must delegate to (the repository pattern), are not the
/// code repo. The log line is for the machine's own log, not a client file.
const REPOSITORY_STAYS: [(&str, &str); 12] = [
    ("architecture_config.rs", "\"repositories\","),
    (
        "architecture_config.rs",
        "&[\"repositories\", \"repository\"",
    ),
    (
        "handler_no_db_checker.rs",
        "delegate to a service or repository",
    ),
    (
        "handler_no_db_checker.rs",
        "delegate to a service/repository",
    ),
    ("repo_path.rs", "repositories can be opened"),
    // The field of the system map's records (#1674): a name in code, never a message.
    ("build.rs", "repository: &self.repo,"),
    ("build.rs", "repository: self.repo.clone(),"),
    ("services.rs", "repository: repo.to_string(),"),
    // Words looked for in file and folder names, never part of a message.
    ("handler_no_db_checker.rs", "\"repository\","),
    ("handler_no_db_checker.rs", "\"repositories\","),
    // The name of a setting that GitHub gives.
    ("tools.rs", "\"GITHUB_REPOSITORY\","),
    // A word looked for in the name of the object that a query is sent to.
    ("receiver.rs", "\"repository\","),
];

/// The checks crate's finding messages reach the client as the detail of a problem
/// (`onboard/architectural.rs`), so they say repo, never repository. The scan reads the crate's
/// own source, outside tests and comments.
#[test]
fn no_checks_message_says_repository() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../checks/src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 40, "anti-vacuity: the checks source is read");
    let mut found = Vec::new();
    let mut read_lines = 0;
    for path in files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let in_tests = path.components().any(|c| c.as_os_str() == "tests");
        if in_tests || name == "tests.rs" || name.ends_with("_tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("a source file reads");
        // The item after `#[cfg(test)]` (a `mod tests { .. }` block, or `mod tests;`) is skipped
        // by brace depth, and the scan carries on after it.
        let mut after_cfg_test = false;
        let mut depth: i32 = 0;
        for (i, line) in text.lines().enumerate() {
            let t = line.trim();
            if after_cfg_test {
                depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
                if depth <= 0 && (line.contains('}') || t.ends_with(';')) {
                    after_cfg_test = false;
                    depth = 0;
                }
                continue;
            }
            if t.starts_with("#[cfg(test)]") {
                after_cfg_test = true;
                depth = 0;
                continue;
            }
            read_lines += 1;
            if t.starts_with("//")
                || REPOSITORY_STAYS
                    .iter()
                    .any(|(f, l)| name == *f && t.contains(l))
            {
                continue;
            }
            for hit in retired_words_in(line) {
                found.push(format!("{name}:{}: {hit}", i + 1));
            }
        }
    }
    assert!(
        read_lines > 5000,
        "anti-vacuity: lines were read, {read_lines}"
    );
    assert!(
        found.is_empty(),
        "a checks message says repository:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_guard_finds_each_retired_word_with_its_replacement() {
    let found = retired_words_in("The Place id of a Sub-group in one repository.");
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found[0].starts_with("\"place id\" (say Row id)"),
        "{found:?}"
    );
    assert!(
        found[1].starts_with("\"sub-group\" (say Rule group)"),
        "{found:?}"
    );
    assert!(
        found[2].starts_with("\"repositor\" (say repo)"),
        "{found:?}"
    );
    assert!(retired_words_in("A Rule group and its Row id, in one repo.").is_empty());
}
