//! Test 2: each site check is sent the file of each of its cases, planted defect and twin alike,
//! with no model call. Routing is the scan's own (`scan_routing::audit_rules` and
//! `files_for_rule`, with the `applies_to_routing` switch on as it is by default), over the
//! files the inspection's reader admits. A check that names a candidate locator is shown only
//! the located sites, so the locator must also find a site that covers the case's line: a site
//! it misses is a line the model never sees.
//!
//! A case in a file the inspection does not read (`pruned` in the key: a lockfile, generated
//! code) is the other way round: the reader must leave the file out, so no check is ever sent
//! it, and only the secret search reaches it ([`super::deterministic`] proves that half).

use super::key::{marker_line, planted_cases, staged_app, PlantedCase};
use camerata_checks::candidates::{locate, FileCandidates};
use camerata_server::onboard::{read_local_repo_files, scope::RepoScope};
use camerata_server::scan_routing::{audit_rules, files_for_rule, AuditRule};

/// The files the inspection reads from the staged app.
fn admitted_files() -> Vec<(String, String)> {
    let dir = staged_app();
    read_local_repo_files(dir.path(), &RepoScope::none())
        .unwrap()
        .files
}

/// Each case's rule as the scan routes it: its id and directive, with the `applies_to` and
/// `candidates` the rule library declares for it.
fn routed_rule(case: &PlantedCase, corpus: &camerata_rules::RuleSet) -> AuditRule {
    let pair = (
        case.rule_id.clone(),
        format!("acme-spa-supabase: {}", case.rule_id),
    );
    let rules = audit_rules(&[pair], Some(corpus));
    assert_eq!(rules.len(), 1);
    rules.into_iter().next().unwrap()
}

#[tokio::test]
async fn every_case_file_reaches_its_check() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    let files = admitted_files();
    for case in planted_cases() {
        if case.pruned {
            assert!(
                files.iter().all(|(p, _)| p != &case.file),
                "{}: {} is marked as not read, but the inspection reads it",
                case.id,
                case.file
            );
            continue;
        }
        assert!(
            files.iter().any(|(p, _)| p == &case.file),
            "{}: the inspection does not read {}",
            case.id,
            case.file
        );
        let rule = routed_rule(&case, &corpus);
        let sent = files_for_rule(&rule, true, &files);
        assert!(
            sent.iter().any(|(p, _)| p == &case.file),
            "{}: {} is not sent {} (sent: {:?})",
            case.id,
            case.rule_id,
            case.file,
            sent.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn a_check_with_a_locator_is_shown_each_case_line() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    let files = admitted_files();
    let mut located = 0;
    for case in planted_cases().into_iter().filter(|c| !c.pruned) {
        let rule = routed_rule(&case, &corpus);
        let Some(candidates) = rule.candidates else {
            continue;
        };
        located += 1;
        let (_, content) = files
            .iter()
            .find(|(p, _)| p == &case.file)
            .unwrap_or_else(|| panic!("{}: {} is not read", case.id, case.file));
        let line = marker_line(&case);
        match locate(candidates.locator, &case.file, content) {
            Ok(FileCandidates::Sites(sites)) => assert!(
                sites
                    .iter()
                    .any(|s| s.start_line <= line && line <= s.end_line),
                "{}: no {:?} site covers {}:{line}: {sites:?}",
                case.id,
                candidates.locator,
                case.file
            ),
            // A file the locator does not read is carried whole: the line is shown.
            Ok(FileCandidates::NotRead) => {}
            Err(e) => panic!("{}: the locator cannot read {}: {e}", case.id, case.file),
        }
    }
    assert!(located > 0, "no site check names a locator any more");
}
