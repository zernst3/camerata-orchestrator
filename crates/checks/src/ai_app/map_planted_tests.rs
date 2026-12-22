//! Every map check over the keyed sample app (`acme-ai-sample`): each rule case of a map rule in
//! the key holds, or waits for the extractor that fills the fact it reads.
//!
//! The lane plan on #369 builds the map checks against hand-made maps before their extractors
//! land (each check's own tests prove the rule on the facts). This test runs the real map of the
//! sample app (`model_calls::model_call_inventory`, the call sites and their runtime) through
//! every registered check. A rule case whose fact no extractor fills yet cannot hold here, so it
//! is listed in [`AWAITING_EXTRACTOR`] with the story that fills it. Until then it must still be
//! honest: a coverage note on its call, never a finding the key does not plant and never
//! silence. When the extractor lands and the case holds, this test fails until the case leaves
//! the list, so the list can only shrink.

use crate::ai_app::inventory::{AiInventory, CallSite};
use crate::ai_app::registry::{registered_checks, run_checks, AiCheckReport};
use crate::ai_app::sample_tests::{planted_cases, sample_root, Expect, PlantedCase};
use crate::arch_checker::{RepoView, ViolationGrade};
use crate::model_calls::{model_call_inventory, AiAppDomain};
use std::path::Path;

/// Rule cases whose fact no extractor fills yet: (case id, the story that fills the fact).
const AWAITING_EXTRACTOR: &[(&str, u32)] = &[
    // Endpoints and their caller check: the entrypoints part of #786.
    ("caller-check-edge-function", 786),
    ("caller-check-verified-user-twin", 786),
    ("caller-check-shared-auth-undetermined", 786),
];

/// Every source file of the sample app, as the pattern test reads it: the key and the READMEs
/// are not part of the app.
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
    std::fs::read_to_string(sample_root().join(&case.file))
        .unwrap()
        .lines()
        .position(|line| line.contains(&case.marker))
        .map(|i| i + 1)
        .unwrap_or_else(|| panic!("{}: marker not found", case.id))
}

/// The sample app's map and every registered check's report over it.
fn sample_report() -> (AiInventory, AiCheckReport) {
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = model_call_inventory(&repo, AiAppDomain::Armed)
        .expect("the armed sample app has a map")
        .map;
    let report = run_checks(&map, &repo, &registered_checks());
    (map, report)
}

/// The rule ids the registered map checks answer.
fn map_rule_ids() -> Vec<&'static str> {
    registered_checks()
        .iter()
        .flat_map(|c| c.rule_ids().iter().copied())
        .collect()
}

/// The map rule cases of the key.
fn map_cases() -> Vec<PlantedCase> {
    let ids = map_rule_ids();
    planted_cases()
        .into_iter()
        .filter(|c| c.rule_id.as_deref().is_some_and(|r| ids.contains(&r)))
        .collect()
}

/// The call sites in `file`.
fn calls_in<'m>(map: &'m AiInventory, file: &str) -> Vec<&'m CallSite> {
    map.call_sites()
        .iter()
        .filter(|s| s.location().file.as_str() == file)
        .collect()
}

/// Whether `case` holds in the report, as its key says.
fn holds(case: &PlantedCase, map: &AiInventory, report: &AiCheckReport) -> bool {
    let rule = case.rule_id.as_deref().unwrap();
    let line = marker_line(case);
    let defects_in_file = report
        .violations
        .iter()
        .filter(|v| v.rule_id == rule && v.file == case.file)
        .collect::<Vec<_>>();
    let calls = calls_in(map, &case.file);
    let notes_on_file_calls = report
        .coverage_notes
        .iter()
        .filter(|n| n.rule_id == rule)
        .filter(|n| calls.iter().any(|c| Some(c.id()) == n.entry.as_ref()))
        .collect::<Vec<_>>();
    match case.expect {
        Expect::Finding => defects_in_file
            .iter()
            .any(|v| v.line == line && v.grade == ViolationGrade::Defect),
        Expect::NoFinding => defects_in_file.is_empty() && notes_on_file_calls.is_empty(),
        Expect::NotDetermined => {
            let at_line: Vec<_> = calls
                .iter()
                .filter(|c| c.location().line as usize == line)
                .collect();
            defects_in_file.is_empty()
                && report.coverage_notes.iter().any(|n| {
                    n.rule_id == rule
                        && at_line.iter().any(|c| Some(c.id()) == n.entry.as_ref())
                        && case
                            .reason
                            .as_deref()
                            .is_none_or(|words| n.reason.as_str().contains(words))
                })
        }
        // `entry` and `no entry` are map cases with no rule id, so `map_cases` never hands one
        // here; a rule case that expects one is a key error, never a pass.
        Expect::Entry | Expect::NoEntry => panic!(
            "{}: a map rule case expects a finding, no finding or not determined, not {:?}",
            case.id, case.expect
        ),
    }
}

#[test]
fn every_rule_case_of_a_map_rule_holds_or_waits_for_its_extractor() {
    let (map, report) = sample_report();
    let cases = map_cases();
    assert!(!cases.is_empty(), "no map rule case in the key");
    for case in &cases {
        let waiting = AWAITING_EXTRACTOR.iter().find(|(id, _)| *id == case.id);
        let ok = holds(case, &map, &report);
        match waiting {
            None => assert!(ok, "{}: the case does not hold: {report:#?}", case.id),
            Some((_, issue)) => {
                assert!(
                    !ok,
                    "{}: the case holds now; remove it from AWAITING_EXTRACTOR (#{issue})",
                    case.id
                );
                // Honest while it waits: no Defect in the file unless the key plants one there,
                // and a coverage note on a call the case is about (its file, or for a notice the
                // calls under its folder), never silence.
                let rule = case.rule_id.as_deref().unwrap();
                if case.expect != Expect::Finding {
                    assert!(
                        report
                            .violations
                            .iter()
                            .all(|v| !(v.rule_id == rule && v.file == case.file)),
                        "{}: {report:#?}",
                        case.id
                    );
                }
                let folder = case.file.split('/').next().unwrap();
                let noted = report.coverage_notes.iter().any(|n| {
                    n.rule_id == rule
                        && n.entry.as_ref().is_some_and(|id| {
                            map.call_site(id).is_some_and(|c| {
                                c.location().file.as_str() == case.file
                                    || c.location()
                                        .file
                                        .as_str()
                                        .starts_with(&format!("{folder}/"))
                            })
                        })
                });
                assert!(noted, "{}: silent while it waits: {report:#?}", case.id);
            }
        }
    }
    for (id, _) in AWAITING_EXTRACTOR {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "{id} is listed as waiting but is not a map rule case in the key"
        );
    }
}

#[test]
fn every_map_rule_has_a_planted_finding_and_a_twin() {
    let cases = planted_cases();
    for rule in map_rule_ids() {
        let of_rule = || cases.iter().filter(|c| c.rule_id.as_deref() == Some(rule));
        assert!(
            of_rule().any(|c| c.expect == Expect::Finding),
            "{rule} has no planted finding"
        );
        assert!(
            of_rule().any(|c| c.expect == Expect::NoFinding),
            "{rule} has no negative twin"
        );
        assert!(
            of_rule().any(|c| c.expect == Expect::NotDetermined),
            "{rule} has no planted case it cannot decide"
        );
    }
}

/// No map finding anywhere in the sample app that the key does not plant.
#[test]
fn the_sample_app_has_no_unplanted_map_finding() {
    let (_, report) = sample_report();
    let planted: Vec<(String, usize, String)> = map_cases()
        .iter()
        .filter(|c| c.expect == Expect::Finding)
        .map(|c| (c.file.clone(), marker_line(c), c.rule_id.clone().unwrap()))
        .collect();
    for v in &report.violations {
        assert!(
            planted.contains(&(v.file.clone(), v.line, v.rule_id.clone())),
            "unplanted map finding: {v:?}"
        );
    }
}
