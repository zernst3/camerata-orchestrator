//! The no-entry twins of the sample app's key (#835): beside every case that must produce an
//! entry in the map, a call site that must produce none, both in the key. The map is built
//! through the registry entry point, [`model_call_inventory`], as an inspection builds it.

use super::*;
use crate::ai_app::sample_tests::{planted_cases, sample_files, sample_root, Expect, PlantedCase};

fn marker_line(case: &PlantedCase) -> u32 {
    let source = std::fs::read_to_string(sample_root().join(&case.file)).unwrap();
    let line = source
        .lines()
        .position(|l| l.contains(&case.marker))
        .unwrap_or_else(|| panic!("{}: marker not found", case.id));
    u32::try_from(line + 1).unwrap()
}

/// A case of the map, not of a rule: the call-site extractor must give an entry at its line.
/// The tools and stores cases (#460) are not: they hold a call's tool list, a store entry or a
/// migration line, which `tools_and_stores/tests/sample.rs` checks.
fn is_call_site_case(case: &PlantedCase) -> bool {
    case.rule_id.is_none()
        && case.issue != 460
        && matches!(case.expect, Expect::Entry | Expect::NotDetermined)
}

#[test]
fn every_call_site_case_in_the_key_has_a_no_entry_twin_beside_it() {
    let cases = planted_cases();
    let missing: Vec<&str> = cases
        .iter()
        .filter(|c| is_call_site_case(c))
        .filter(|c| {
            !cases.iter().any(|t| {
                t.expect == Expect::NoEntry
                    && t.twin_of.as_deref() == Some(c.id.as_str())
                    && t.file == c.file
            })
        })
        .map(|c| c.id.as_str())
        .collect();
    assert!(
        missing.is_empty(),
        "call-site cases with no `no entry` twin in the same file: {missing:?}"
    );
}

#[test]
fn every_no_entry_twin_gives_no_entry_in_the_map() {
    let files = sample_files();
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let inv = model_call_inventory(&repo, AiAppDomain::Armed).unwrap();
    let cases = planted_cases();
    let twins: Vec<&PlantedCase> = cases
        .iter()
        .filter(|c| c.expect == Expect::NoEntry)
        .collect();
    assert!(!twins.is_empty());
    for twin in twins {
        let of = twin
            .twin_of
            .as_deref()
            .unwrap_or_else(|| panic!("{}: a no entry twin names its case", twin.id));
        let pair = cases
            .iter()
            .find(|c| c.id == of)
            .unwrap_or_else(|| panic!("{}: twin of {of}, which is not in the key", twin.id));
        assert!(
            is_call_site_case(pair),
            "{}: {of} is not a call-site case",
            twin.id
        );
        assert_eq!(
            twin.file, pair.file,
            "{}: a twin sits beside its case",
            twin.id
        );
        assert!(
            twin.rule_id.is_none(),
            "{}: a twin is not a rule case",
            twin.id
        );
        let line = marker_line(twin);
        let at: Vec<&CallSite> = inv
            .map
            .call_sites()
            .iter()
            .filter(|s| s.location().file.as_str() == twin.file && s.location().line == line)
            .collect();
        assert!(
            at.is_empty(),
            "{}: {}:{line} has an entry: {at:#?}",
            twin.id,
            twin.file
        );
    }
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
}
