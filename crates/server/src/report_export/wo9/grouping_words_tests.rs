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
