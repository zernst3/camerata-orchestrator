//! #1602: rebuilding an older inspection's rule selection from its record, and checking it
//! against the stored rule fingerprint.

use super::*;
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{AuditedRef, ScanReport};
use crate::scan_ledger::RuleTier;

const API: &str = "acme/api";
const WEB: &str = "acme/web";

fn rule_with_options(id: &str, domain: &str) -> camerata_rules::Rule {
    let mut rule = camerata_rules::bare_rule(id, domain);
    rule.options = ["a", "b"]
        .into_iter()
        .map(|o| camerata_rules::RuleOption {
            id: o.to_string(),
            label: o.to_uppercase(),
            directive: format!("{id}: do it the {o} way"),
            why: String::new(),
            remediation: None,
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
            violates: false,
        })
        .collect();
    rule.default_option = Some("a".to_string());
    rule
}

/// The rules the fixture inspection ran with: two universal ones, one Rust one, one TypeScript
/// one.
fn library() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule_with_options("ACME-ALL-1", "universal"));
    set.push(rule_with_options("ACME-ALL-2", "universal"));
    set.push(rule_with_options("ACME-RUST-1", "rust"));
    set.push(rule_with_options("ACME-TS-1", "typescript"));
    set
}

/// The selection the fixture's scan ran, in the shape a scan receives it (rule, its repos).
fn ran() -> Vec<crate::onboard::SelectedRule> {
    let sel = |id: &str, repos: &[&str]| crate::onboard::SelectedRule {
        id: id.to_string(),
        directive: format!("{id}: do it the a way"),
        repos: repos.iter().map(|r| r.to_string()).collect(),
    };
    vec![
        sel("ACME-ALL-1", &[API, WEB]),
        sel("ACME-ALL-2", &[API, WEB]),
        sel("ACME-RUST-1", &[API]),
        sel("ACME-TS-1", &[WEB]),
    ]
}

/// The fingerprint a scan of `selected` computes with `rules`, exactly as `audit_repos` does.
fn fingerprint(
    selected: &[crate::onboard::SelectedRule],
    rules: &camerata_rules::RuleSet,
) -> String {
    crate::scan_cache::rules_fingerprint_with_content(selected.iter().map(|r| {
        (
            r.id.as_str(),
            r.repos.as_slice(),
            rules
                .get_by_id(&r.id)
                .map(camerata_rules::Rule::content_hash),
        )
    }))
}

/// A two-repo inspection (`acme/api` Rust, `acme/web` TypeScript) whose ledger records `ran`
/// the way a scan does: each rule's binding noted, one entry per (rule, repo) it ran on, and the
/// always-on secret check recorded on both repos though it was not selected. Its fingerprint is
/// `fingerprint_from`'s.
fn inspection(
    ran: &[crate::onboard::SelectedRule],
    fingerprint_from: &[crate::onboard::SelectedRule],
) -> InspectionEntry {
    let rules = library();
    let mut report = ScanReport::gated(&[API.to_string(), WEB.to_string()]);
    report.gated = false;
    report.message = None;
    report.provenance.audited_refs = [API, WEB]
        .iter()
        .map(|r| AuditedRef {
            repo: r.to_string(),
            sha: Some("abc".to_string()),
            ..AuditedRef::default()
        })
        .collect();
    report.provenance.audited_rule_ids = ran.iter().map(|r| r.id.clone()).collect();
    report.provenance.rules_fingerprint = fingerprint(fingerprint_from, &rules);
    for rule in ran {
        report.ledger.note_rule_scope(&rule.id, &rule.repos);
        for repo in &rule.repos {
            report
                .ledger
                .record_rule(repo, rule.id.clone(), RuleTier::Semantic, true, None, 3, 0);
        }
    }
    for repo in [API, WEB] {
        report.ledger.record_rule(
            repo,
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            true,
            None,
            3,
            0,
        );
    }
    InspectionEntry::from_report("p-1", report, InspectionKind::Full)
}

fn pairs(rows: &[SelectedRule]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = rows
        .iter()
        .map(|r| (r.id.clone(), r.repo.clone()))
        .collect();
    out.sort();
    out
}

fn expected_pairs() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = [
        ("ACME-ALL-1", API),
        ("ACME-ALL-1", WEB),
        ("ACME-ALL-2", API),
        ("ACME-ALL-2", WEB),
        ("ACME-RUST-1", API),
        ("ACME-TS-1", WEB),
    ]
    .iter()
    .map(|(i, r)| (i.to_string(), r.to_string()))
    .collect();
    out.sort();
    out
}

#[test]
fn the_rebuild_returns_exactly_the_armed_pairs_and_verifies_against_the_fingerprint() {
    let rules = library();
    let entry = inspection(&ran(), &ran());
    let rebuilt = reconstruct_selected_rules(&entry, RuleSource::InspectionCopy(&rules), None);
    assert_eq!(pairs(&rebuilt.rules), expected_pairs());
    assert!(rebuilt.fingerprint_verified, "{rebuilt:?}");
    assert_eq!(rebuilt.reason, None);
    assert_eq!(rebuilt.recomputed_fingerprint, entry.rules_fingerprint);
    assert!(rebuilt.rules.iter().all(|r| r.source
        == SelectionSource::Reconstructed {
            fingerprint_verified: true,
            reason: None
        }));
    // Nobody chose an option: each rule ran under its default option's directive.
    let rust = rebuilt
        .rules
        .iter()
        .find(|r| r.id == "ACME-RUST-1")
        .unwrap();
    assert_eq!(rust.directive, "ACME-RUST-1: do it the a way");
}

#[test]
fn a_selection_that_differs_by_one_pair_is_kept_but_not_verified() {
    let rules = library();
    let mut other = ran();
    // The fingerprint was computed from a selection with the Rust rule on both repos.
    other[2].repos = vec![API.to_string(), WEB.to_string()];
    let entry = inspection(&ran(), &other);
    let rebuilt = reconstruct_selected_rules(&entry, RuleSource::InspectionCopy(&rules), None);
    assert_eq!(
        pairs(&rebuilt.rules),
        expected_pairs(),
        "the record is kept"
    );
    assert!(!rebuilt.fingerprint_verified);
    let reason = rebuilt.reason.clone().unwrap();
    assert!(reason.contains("does not match"), "{reason}");
    assert_eq!(
        rebuilt_line(&rebuilt.rules).unwrap(),
        format!("Rules this inspection ran, rebuilt from its record (not verified: {reason})")
    );
}

#[test]
fn an_entry_the_ledger_says_was_not_armed_for_a_repo_is_left_out() {
    let rules = library();
    let mut entry = inspection(&ran(), &ran());
    // A rule with no binding noted (an older ledger): it ran on one repo and the ledger says it
    // was not armed for the other.
    entry
        .report
        .provenance
        .audited_rule_ids
        .push("ACME-EXTRA-1".to_string());
    entry
        .report
        .ledger
        .record_rule(API, "ACME-EXTRA-1", RuleTier::Semantic, true, None, 3, 0);
    entry.report.ledger.record_rule(
        WEB,
        "ACME-EXTRA-1",
        RuleTier::Semantic,
        false,
        Some("not armed for this repo".to_string()),
        0,
        0,
    );
    let rebuilt = reconstruct_selected_rules(&entry, RuleSource::InspectionCopy(&rules), None);
    let got = pairs(&rebuilt.rules);
    assert!(
        got.contains(&("ACME-EXTRA-1".to_string(), API.to_string())),
        "{got:?}"
    );
    assert!(
        !got.contains(&("ACME-EXTRA-1".to_string(), WEB.to_string())),
        "{got:?}"
    );
    // The always-on secret check was not selected: it is not part of the selection.
    assert!(!got.iter().any(|(id, _)| id == "SEC-NO-HARDCODED-SECRETS-1"));
}

#[test]
fn the_app_shape_one_entry_per_rule_and_repo_verifies_from_the_ledger_pairs() {
    let rules = library();
    // The app's per-repo tables send one entry per (rule, repo).
    let per_repo: Vec<crate::onboard::SelectedRule> = ran()
        .into_iter()
        .flat_map(|r| {
            r.repos
                .clone()
                .into_iter()
                .map(move |repo| crate::onboard::SelectedRule {
                    id: r.id.clone(),
                    directive: r.directive.clone(),
                    repos: vec![repo],
                })
        })
        .collect();
    let entry = inspection(&per_repo, &per_repo);
    let rebuilt = reconstruct_selected_rules(&entry, RuleSource::InspectionCopy(&rules), None);
    assert_eq!(pairs(&rebuilt.rules), expected_pairs());
    assert!(rebuilt.fingerprint_verified, "{rebuilt:?}");
}

#[test]
fn the_runs_own_request_wins_with_its_directives_when_it_matches() {
    let rules = library();
    let mut asked = ran();
    asked[2].directive = "ACME-RUST-1: do it the b way".to_string();
    let entry = inspection(&asked, &asked);
    let rebuilt =
        reconstruct_selected_rules(&entry, RuleSource::InspectionCopy(&rules), Some(&asked));
    assert!(rebuilt.fingerprint_verified);
    assert_eq!(pairs(&rebuilt.rules), expected_pairs());
    let rust = rebuilt
        .rules
        .iter()
        .find(|r| r.id == "ACME-RUST-1")
        .unwrap();
    assert_eq!(rust.directive, "ACME-RUST-1: do it the b way");
}

#[test]
fn rules_read_from_the_live_library_say_so_when_they_do_not_verify() {
    let entry = inspection(&ran(), &ran());
    let mut edited = rule_with_options("ACME-RUST-1", "rust");
    edited.summary = "edited since the inspection".to_string();
    let mut changed = camerata_rules::RuleSet::default();
    for r in library().iter().filter(|r| r.id.0 != "ACME-RUST-1") {
        changed.push(r.clone());
    }
    changed.push(edited);
    let rebuilt = reconstruct_selected_rules(&entry, RuleSource::LiveLibrary(&changed), None);
    assert!(!rebuilt.fingerprint_verified);
    assert!(
        rebuilt
            .reason
            .as_deref()
            .unwrap()
            .contains("current rule library"),
        "{:?}",
        rebuilt.reason
    );
}

#[test]
fn a_recorded_selection_is_one_row_per_rule_and_repo_and_a_project_level_rule_covers_every_repo() {
    let mut selected = ran();
    selected.push(crate::onboard::SelectedRule {
        id: "ACME-PROJECT-1".to_string(),
        directive: "everywhere".to_string(),
        repos: Vec::new(),
    });
    let rows = recorded_selection(&selected, &[API.to_string(), WEB.to_string()]);
    let mut want = expected_pairs();
    want.push(("ACME-PROJECT-1".to_string(), API.to_string()));
    want.push(("ACME-PROJECT-1".to_string(), WEB.to_string()));
    want.sort();
    assert_eq!(pairs(&rows), want);
    assert!(rows.iter().all(|r| r.source == SelectionSource::Recorded));
    assert_eq!(rebuilt_line(&rows), None);
}

#[test]
fn a_verified_rebuild_reads_as_verified_above_the_table() {
    let rules = library();
    let rebuilt = reconstruct_selected_rules(
        &inspection(&ran(), &ran()),
        RuleSource::InspectionCopy(&rules),
        None,
    );
    assert_eq!(
        rebuilt_line(&rebuilt.rules).as_deref(),
        Some("Rules this inspection ran, rebuilt from its record (verified)")
    );
}
