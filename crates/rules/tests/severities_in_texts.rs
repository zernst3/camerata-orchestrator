//! No rule names a severity in its text that its own limits make unreachable.
//!
//! A rule that isn't a `defect` rates a departure `medium` at most unless it sets a
//! `deviation_ceiling` (`severity_bounds::clamp_deviation_severity`). Ten texts said "high" or
//! "critical" without it, so the finder rated a fault as the text asks and the program pulled it
//! down (owner decision of 2026-12-26: raise the limit wherever the rule's own text says so). A
//! word counts wherever it stands in the text; what isn't a rating of a finding is listed below.
#![allow(clippy::unwrap_used)]

use camerata_rules::severity_bounds::{bounded_severity, severity_rank, BoundKind, BoundedFinding};
use camerata_rules::{corpus_path, load_corpus, Rule, RuleKind};
use std::collections::BTreeSet;

/// Words that name a severity but rate nothing where these phrases hold them.
const NO_RATING: [&str; 10] = [
    "high confidence",
    "high risk",
    "high connection counts",
    "critical items",
    "critical section",
    "so high that it",
    "confidence in the answer feels high",
    "wrong autonomous call there is high",
    "less critical areas",
    "small and medium components",
];

/// Rules whose text rates a fault higher than a departure may go, and why that is right.
const EXCEPTIONS: [(&str, &str); 3] = [
    (
        "GO-GORM-PARAMETERIZED-QUERIES-1",
        "its reasons call SQL injection a critical vulnerability. That names the kind of attack \
         and doesn't rate a finding, and the directive names no severity",
    ),
    (
        "JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1",
        "only the habit is a departure, and it is low on purpose. The shared cache is a fault of a \
         security rule, which is never a departure from medium on, so the limit doesn't touch it \
         (`limits_follow_the_text.rs` of the command line plays it)",
    ),
    (
        "JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1",
        "the same: the habit is low on purpose, and the state shared between visitors is a fault \
         of a security rule",
    ),
];

/// A located departure under one rule.
struct Departure<'a> {
    rule: &'a str,
    severity: String,
}

impl BoundedFinding for Departure<'_> {
    fn severity(&self) -> &str {
        &self.severity
    }
    fn rule_id(&self) -> &str {
        self.rule
    }
    fn bound_kind(&self) -> BoundKind {
        BoundKind::Deviation
    }
    fn is_unlocated(&self) -> bool {
        false
    }
    fn set_severity(&mut self, severity: String) {
        self.severity = severity;
    }
}

/// Everything the rule says about its faults: what it applies to, each option and the reasons.
/// Not its sources, its fixes or the effort of a fix.
fn text_of(rule: &Rule) -> String {
    let mut parts = vec![rule.title.clone(), rule.summary.clone()];
    parts.extend(rule.decision_why.clone());
    for option in &rule.options {
        parts.extend([
            option.label.clone(),
            option.directive.clone(),
            option.why.clone(),
        ]);
    }
    parts.join("\n").to_lowercase()
}

/// The severities that `text` names. A word joined by a hyphen, such as "safety-critical", is
/// another word.
fn named(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|word| ["critical", "high", "medium"].contains(word))
        .collect()
}

/// What the rule's text names and its limits don't let a departure reach.
fn unreachable(rule: &Rule) -> Vec<String> {
    let mut text = text_of(rule);
    for phrase in NO_RATING {
        text = text.replace(phrase, "");
    }
    named(&text)
        .into_iter()
        .filter_map(|severity| {
            let row = Departure {
                rule: &rule.id.0,
                severity: severity.to_string(),
            };
            let kept = bounded_severity(&row, Some(rule));
            (severity_rank(&kept) > severity_rank(severity))
                .then(|| format!("the text says {severity}, a departure stops at {kept}"))
        })
        .collect()
}

#[tokio::test]
async fn every_severity_that_a_text_names_can_be_reached() {
    let library = load_corpus(&corpus_path()).await.expect("corpus loads");
    let mut problems = Vec::new();
    let mut excepted = BTreeSet::new();
    for rule in library.iter().filter(|r| r.kind != Some(RuleKind::Defect)) {
        let found = unreachable(rule);
        if EXCEPTIONS.iter().any(|(id, _)| *id == rule.id.0) {
            if !found.is_empty() {
                excepted.insert(rule.id.0.as_str());
            }
            continue;
        }
        problems.extend(found.iter().map(|p| format!("{}: {p}", rule.id.0)));
    }
    problems.sort();
    assert!(
        problems.is_empty(),
        "set `deviation_ceiling` to the highest severity the text names:\n{}",
        problems.join("\n")
    );
    let stale: Vec<&str> = EXCEPTIONS
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !excepted.contains(id))
        .collect();
    assert!(stale.is_empty(), "no exception any more: {stale:?}");
}

/// A phrase that no text holds would hide a rating that is written later.
#[tokio::test]
async fn every_phrase_that_rates_nothing_is_still_used() {
    let library = load_corpus(&corpus_path()).await.expect("corpus loads");
    let texts: Vec<String> = library.iter().map(text_of).collect();
    for phrase in NO_RATING {
        assert!(
            texts.iter().any(|t| t.contains(phrase)),
            "no rule says \"{phrase}\" any more"
        );
    }
}

/// The search has teeth: it finds a rating in any part of the text, and the limit decides.
#[tokio::test]
async fn a_rating_above_the_limit_is_found() {
    let library = load_corpus(&corpus_path()).await.expect("corpus loads");
    let mut rule = library
        .iter()
        .find(|r| r.id.0 == "ARCH-WORKFLOW-ONE-PATH-1")
        .unwrap()
        .clone();
    rule.deviation_ceiling = None;
    assert_eq!(
        unreachable(&rule),
        ["the text says high, a departure stops at medium"]
    );
    rule.deviation_ceiling = Some("high".to_string());
    assert!(unreachable(&rule).is_empty());
    rule.max_severity = Some("low".to_string());
    assert_eq!(
        unreachable(&rule),
        ["the text says high, a departure stops at low"]
    );
    rule.summary = "It is at least Critical.".to_string();
    assert_eq!(unreachable(&rule).len(), 2);
}
