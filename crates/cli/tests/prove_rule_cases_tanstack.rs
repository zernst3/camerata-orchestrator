//! The free check of the TanStack Start cases of `camerata prove-rule` (no model). They are read with
//! `--cases <folder>` and stand beside the ordinary cases, which `prove_rule_cases.rs` checks. The
//! checks here are those of that file that say whether a single case is any good.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use camerata::arch_proof::key::{Expect, Lines, Severity};
use camerata::arch_proof::DEFAULT_SLACK;
use camerata::prove_rule::case::{self, Case, FAULT, RIGHT};
use camerata::prove_rule::choose;

/// The rules that are measured on this framework.
const RULES: [&str; 10] = [
    "ARCH-BOUNDARY-VALIDATION-1",
    "ARCH-FETCH-THEN-AUTHORIZE-1",
    "ARCH-NO-LEAKY-ERROR-DETAILS-1",
    "ARCH-PRIVILEGED-FIELD-WRITE-1",
    "ARCH-RESPONSE-FIELD-PROJECTION-1",
    "ARCH-SERVER-AUTHZ-1",
    "ARCH-SERVER-COMPUTED-AMOUNT-1",
    "JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1",
    "SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1",
    "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
];

fn cases() -> Vec<Case> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/prove-rule/cases-tanstack-start"
    ));
    case::rules_with_a_case(&root)
        .unwrap()
        .iter()
        .flat_map(|rule| case::load(&root, rule).unwrap_or_else(|e| panic!("{rule}: {e}")))
        .collect()
}

fn texts(case: &Case, side: &str) -> BTreeMap<String, String> {
    case::files_under(&case.folder.join(side))
        .unwrap()
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8(bytes).unwrap()))
        .collect()
}

fn places(case: &Case, expect: Expect) -> Vec<&Lines> {
    case.resolved
        .cases
        .iter()
        .filter(|c| c.expect == expect)
        .flat_map(|c| &c.places)
        .collect()
}

#[test]
fn every_rule_has_one_case_in_the_framework() {
    let rules: Vec<String> = cases().into_iter().map(|c| c.rule).collect();
    assert_eq!(rules, RULES);
    for case in cases() {
        for side in [FAULT, RIGHT] {
            let files = texts(&case, side);
            let holds = |end: &str, words: &str| {
                files
                    .iter()
                    .any(|(name, text)| name.ends_with(end) && text.contains(words))
            };
            assert!(
                holds("/package.json", "\"@tanstack/react-start\": \"1."),
                "{}/{side}: the framework with its version",
                case.rule
            );
            assert!(holds(".ts", "createServerFn("), "{}/{side}", case.rule);
            assert!(holds(".tsx", "createFileRoute("), "{}/{side}", case.rule);
            let code = files
                .keys()
                .filter(|name| name.ends_with(".ts") || name.ends_with(".tsx"))
                .count();
            assert!(
                (2..=4).contains(&code),
                "{}/{side}: {code} files",
                case.rule
            );
        }
    }
}

/// `case::load` finds every place of a key. Here: the sides differ, and only where the key says.
#[test]
fn every_key_fits_its_files() {
    for case in cases() {
        let named: BTreeSet<&str> = case
            .resolved
            .cases
            .iter()
            .filter(|c| c.expect == Expect::Finding)
            .flat_map(|c| c.places.iter().chain(&c.twin))
            .map(|l| l.file.as_str())
            .collect();
        let (fault, right) = (texts(&case, FAULT), texts(&case, RIGHT));
        assert!(fault.keys().eq(right.keys()), "{}: same files", case.rule);
        let changed: Vec<&String> = fault.keys().filter(|f| fault[*f] != right[*f]).collect();
        assert!(!changed.is_empty(), "{}: nothing is fixed", case.rule);
        for file in changed {
            assert!(named.contains(file.as_str()), "{}: {file}", case.rule);
        }
    }
}

#[test]
fn the_look_alike_is_clear_of_the_planted_place() {
    let clear = 2 * DEFAULT_SLACK;
    for case in cases() {
        let alikes = places(&case, Expect::NoFinding);
        assert!(!alikes.is_empty(), "{}: no look-alike", case.rule);
        for planted in places(&case, Expect::Finding) {
            for alike in &alikes {
                assert!(
                    planted.file != alike.file
                        || planted.first > alike.last + clear
                        || alike.first > planted.last + clear,
                    "{}: {planted:?} and {alike:?}",
                    case.rule
                );
            }
        }
    }
}

#[test]
fn no_case_gives_its_fault_away() {
    let mut found = Vec::new();
    for case in cases() {
        let raw: toml::Value =
            toml::from_str(&std::fs::read_to_string(case.folder.join(case::KEY_FILE)).unwrap())
                .unwrap();
        let mut key_texts = vec![case.rule.clone()];
        for c in raw["case"].as_array().unwrap() {
            key_texts.push(c["id"].as_str().unwrap().to_string());
            key_texts.push(c["note"].as_str().unwrap().to_string());
        }
        for side in [FAULT, RIGHT] {
            for (name, text) in texts(&case, side) {
                // The file's own name counts as text of the case.
                let all = format!("{name}\n{text}");
                for word in arch_proof_kit::giveaways_in(&all) {
                    found.push(format!("{}/{side}/{name}: {word}", case.rule));
                }
                for t in key_texts.iter().filter(|t| all.contains(t.as_str())) {
                    found.push(format!("{}/{side}/{name}: key text `{t}`", case.rule));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// A lowest severity above the rule's own highest could never be reached.
#[tokio::test]
async fn every_expected_severity_can_be_reached() {
    let library = camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
        .await
        .unwrap();
    for case in cases() {
        let rule = library.get_by_id(&case.rule).expect("the rule");
        let highest = rule.max_severity.as_deref().and_then(Severity::parse);
        if let (Some(lowest), Some(highest)) = (case.accepted().lowest, highest) {
            assert!(lowest <= highest, "{}", case.rule);
        }
    }
}

/// The selection a paid run would make, for free. A rule that is missing here would not be used on
/// an app of this framework. Every side is asked before the test fails, so one run names them all.
#[tokio::test]
async fn an_inspection_of_the_case_selects_its_rule() {
    let mut missing = Vec::new();
    for case in cases() {
        for side in [FAULT, RIGHT] {
            let sources: Vec<_> = std::fs::read_dir(case.folder.join(side))
                .unwrap()
                .flatten()
                .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                .collect();
            let scan = camerata_server::onboard::scan_repos(
                &sources,
                Vec::new(),
                &camerata_server::onboard::scope::ScanScope::none(),
            )
            .await;
            let selected = camerata::inspect_cmd::curated_rule_selection(&scan.proposed_rules);
            if choose::narrowed(&selected, &case.rule).is_none() {
                missing.push(format!("{}/{side}", case.rule));
            }
        }
    }
    assert!(missing.is_empty(), "not selected: {missing:?}");
}
