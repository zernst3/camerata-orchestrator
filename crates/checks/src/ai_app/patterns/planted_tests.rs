//! Every pattern checker over the keyed sample app (`acme-ai-sample`): each rule case in the key
//! holds. A new pattern rule adds its source and key files; this test needs no edit.

use std::path::Path;

use super::checkers;
use crate::ai_app::sample_tests::{planted_cases, sample_root, Expect, PlantedCase};
use crate::arch_checker::{checker_applies, ArchViolation, RepoView, ViolationGrade};

/// Every source file of the sample app, as (path relative to the sample root, text). The key
/// and the READMEs are not part of the app.
fn sample_files() -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if rel != "planted" {
                    walk(root, &path, out);
                }
            } else if !rel.ends_with(".md") {
                out.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let root = sample_root();
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out.sort();
    out
}

fn marker_line(case: &PlantedCase) -> usize {
    let source = std::fs::read_to_string(sample_root().join(&case.file)).unwrap();
    source
        .lines()
        .position(|line| line.contains(&case.marker))
        .map(|i| i + 1)
        .unwrap_or_else(|| panic!("{}: marker not found", case.id))
}

/// The pattern findings in the sample app, gathered the way an inspection gathers them: a
/// checker runs only when one of its rule ids is selected (here, the rules the key plants) and
/// one of its interest globs matches a file of the app.
fn findings() -> Vec<ArchViolation> {
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let selected: Vec<String> = planted_cases()
        .into_iter()
        .filter_map(|c| c.rule_id)
        .collect();
    checkers()
        .iter()
        .filter(|c| {
            c.rule_ids()
                .iter()
                .any(|id| selected.iter().any(|s| s == id))
        })
        .filter(|c| checker_applies(c.as_ref(), &files))
        .flat_map(|c| c.check(&repo))
        .collect()
}

#[test]
fn every_rule_case_of_a_pattern_rule_holds_in_the_sample_app() {
    let found = findings();
    let ids: Vec<&str> = checkers()
        .iter()
        .flat_map(|c| c.rule_ids().iter().copied())
        .collect();
    for case in planted_cases() {
        let Some(rule) = case.rule_id.as_deref().filter(|r| ids.contains(r)) else {
            continue;
        };
        let in_file: Vec<&ArchViolation> = found
            .iter()
            .filter(|v| v.rule_id == rule && v.file == case.file)
            .collect();
        match case.expect {
            Expect::Finding => {
                let line = marker_line(&case);
                assert!(
                    in_file
                        .iter()
                        .any(|v| v.line == line && v.grade == ViolationGrade::Defect),
                    "{}: no {rule} finding at {}:{line}: {in_file:?}",
                    case.id,
                    case.file
                );
            }
            Expect::NoFinding => {
                assert!(in_file.is_empty(), "{}: {in_file:?}", case.id);
            }
            // A rule case the rule cannot decide: a Not assessed row at the line, never a Defect.
            Expect::NotDetermined => {
                let line = marker_line(&case);
                assert!(
                    in_file
                        .iter()
                        .any(|v| v.line == line && v.grade == ViolationGrade::NotAssessed),
                    "{}: no {rule} Not assessed row at {}:{line}: {in_file:?}",
                    case.id,
                    case.file
                );
                assert!(
                    in_file.iter().all(|v| v.grade != ViolationGrade::Defect),
                    "{}: {in_file:?}",
                    case.id
                );
            }
            // A map case, never a rule case (a key file with a rule id never expects these).
            Expect::Entry | Expect::NoEntry => {}
        }
    }
}

#[test]
fn every_pattern_rule_has_a_planted_case_and_a_twin() {
    let cases = planted_cases();
    assert!(!checkers().is_empty(), "no pattern checker is registered");
    for checker in checkers() {
        for rule in checker.rule_ids() {
            let of_rule = || cases.iter().filter(|c| c.rule_id.as_deref() == Some(*rule));
            assert!(
                of_rule().any(|c| c.expect == Expect::Finding),
                "{rule} has no planted finding"
            );
            assert!(
                of_rule().any(|c| c.expect == Expect::NoFinding),
                "{rule} has no negative twin"
            );
        }
    }
}

/// #371's double-report case: the switch is reported once, and its text points to the public
/// environment variable rule for the key instead of repeating it.
#[test]
fn the_public_key_case_is_one_finding_that_points_to_the_other_rule() {
    let found = findings();
    let in_file: Vec<&ArchViolation> = found
        .iter()
        .filter(|v| v.file == "web/src/components/DemoChat.tsx")
        .collect();
    assert_eq!(in_file.len(), 1, "{in_file:?}");
    assert!(
        in_file[0]
            .message
            .contains("JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1"),
        "{}",
        in_file[0].message
    );
}

/// No row anywhere in the sample app that the key does not plant: a Defect only at a planted
/// finding, a Not assessed row only at a planted rule case marked not determined.
#[test]
fn the_sample_app_has_no_unplanted_pattern_finding() {
    let planted = |expect: Expect| -> Vec<(String, usize)> {
        planted_cases()
            .iter()
            .filter(|c| c.expect == expect && c.rule_id.is_some())
            .map(|c| (c.file.clone(), marker_line(c)))
            .collect()
    };
    let findings_planted = planted(Expect::Finding);
    let undetermined_planted = planted(Expect::NotDetermined);
    for v in findings() {
        let at = (v.file.clone(), v.line);
        let allowed = match v.grade {
            ViolationGrade::NotAssessed => undetermined_planted.contains(&at),
            _ => findings_planted.contains(&at),
        };
        assert!(allowed, "unplanted row: {v:?}");
    }
}
