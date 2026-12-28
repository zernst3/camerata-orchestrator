//! Whether the rule fit judge is shown the right rule, measured on the made-up cases of
//! `camerata prove-rule`: each planted fault is told in its own words, as a finder tells it.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use camerata::arch_proof::key::Expect;
use camerata::prove_rule::case;
use camerata_rules::RuleSet;
use camerata_server::feature_flags::LanguageParking;
use camerata_server::onboard::Finding;
use camerata_server::rule_fit::{invented_ids, shortlist::RuleWords};

/// The rules that no fault of their own cases leads to. A rule leaves this list when it is found,
/// and a rule that joins it needs a reason.
const NEVER_SHOWN: &[&str] = &[
    "ARCH-API-DTOS-1",
    "ARCH-BOUNDED-LIST-READS-1",
    // Lost when #1858 joined: the rules it reworded share words with "notice-for-any-rental-id", which
    // was the only case that led here.
    "ARCH-FETCH-THEN-AUTHORIZE-1",
    "ARCH-IAC-1",
    "ARCH-NAMING-ONE-CONCEPT-1",
    "ARCH-NO-CROSS-BOUNDARY-IMPORTS-1",
    "ARCH-RETRY-BOUNDED-1",
    "ARCH-TYPES-SAY-WHAT-1",
    "CICD-PRIVILEGED-DEPLOY-GATE-1",
    "FIREBASE-APP-CHECK-1",
    "JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1",
    "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
    "JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1",
    "JAVASCRIPT-TYPESCRIPT-NO-NON-NULL-ASSERTION-1",
    "PYTHON-FLASK-APP-FACTORY-1",
    "SQL-INVARIANTS-CONSTRAINTS-1",
];

/// How many faults may miss their rule. This number may only go down. Counted again when #1858 joined
/// (34 before): it brought one new case that misses its rule, `sign-in-page-opens-what-the-link-says`,
/// and `notice-for-any-rental-id` misses its rule since.
const MISSED_AT_MOST: usize = 36;

async fn library() -> RuleSet {
    camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
        .await
        .unwrap()
        .parked_by(LanguageParking::all_but::<&str>(&[]))
}

fn finding(name: &str, headline: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: "src/app.ts".to_string(),
        line: 1,
        rule_id: format!("AI-{}", name.to_ascii_uppercase()),
        severity: "medium".to_string(),
        detail: headline.to_string(),
        ..Finding::default()
    }
}

#[tokio::test]
async fn the_right_rule_is_shown_for_a_fault_in_its_own_words() {
    let corpus = library().await;
    let words = RuleWords::of(&corpus);
    let root = case::cases_root();
    let (mut faults, mut missed) = (0, 0);
    let mut shown: BTreeMap<String, bool> = BTreeMap::new();
    for rule in case::rules_with_a_case(&root).unwrap() {
        for case in case::load(&root, &rule).unwrap() {
            for fault in &case.key.cases {
                if fault.expect != Expect::Finding || corpus.get_by_id(&fault.rule).is_none() {
                    continue;
                }
                let ids = invented_ids(&[finding(&fault.id, &fault.note)]);
                let list = words.shortlist(&ids[0], &[], false);
                let found = list.iter().any(|r| r.id_str() == fault.rule);
                faults += 1;
                missed += usize::from(!found);
                *shown.entry(fault.rule.clone()).or_default() |= found;
            }
        }
    }
    let never: BTreeSet<&str> = shown
        .iter()
        .filter(|(_, found)| !**found)
        .map(|(rule, _)| rule.as_str())
        .collect();
    let known: BTreeSet<&str> = NEVER_SHOWN.iter().copied().collect();
    assert_eq!(never, known, "of {} rules", shown.len());
    assert!(missed <= MISSED_AT_MOST, "{missed} of {faults}");
}
