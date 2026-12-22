//! Quarterly review 2027-Q1 (issue #1221): the Go, Java and Ruby rules whose text reported correct
//! code as wrong or missed a real problem.
//!
//! These rules have no check in code. A model reads the rule's text and judges the client's code by
//! it, so the text IS the check. `fixtures/corrected_reporting/*.toml` holds two cases for each
//! corrected rule:
//!
//! - `correct`: code that its publisher calls correct. The text the inspection sends must allow it in
//!   words (`correct_text`), so it stays silent.
//! - `unsafe`: the fault the rule exists for. The same text must still forbid it in words
//!   (`unsafe_text`), so quieting a false report never quiets the real one.
//!
//! `gone` lists the words that caused the false report. They may not come back in any field.
//!
//! What this does NOT prove: that a model draws the right conclusion. No model is called here.

use camerata_rules::{load_corpus, Rule, RuleOption, DEFAULT_CORPUS_PATH};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cases {
    case: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    rule: String,
    /// The correct code, for the reader of a failure.
    correct: String,
    correct_text: String,
    /// The option whose directive carries `correct_text`; the default option when absent.
    correct_in: Option<String>,
    /// The unsafe code, for the reader of a failure.
    r#unsafe: String,
    unsafe_text: String,
    /// The option whose directive carries `unsafe_text`; the default option when absent.
    unsafe_in: Option<String>,
    /// An option that describes correct code and so may not carry `violates`.
    not_a_fault: Option<String>,
    gone: Vec<String>,
}

fn option<'a>(rule: &'a Rule, id: Option<&str>) -> &'a RuleOption {
    let id = id
        .or(rule.default_option.as_deref())
        .unwrap_or_else(|| panic!("{:?}: no default option", rule.id));
    rule.options
        .iter()
        .find(|o| o.id == id)
        .unwrap_or_else(|| panic!("{:?}: no option {id}", rule.id))
}

async fn check(file: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = dir.join("tests/fixtures/corrected_reporting").join(file);
    let text = std::fs::read_to_string(&path).expect("the case file is readable");
    let cases: Cases = toml::from_str(&text).expect("the case file parses");
    assert!(!cases.case.is_empty(), "{file} holds no case");

    let corpus = Path::new(DEFAULT_CORPUS_PATH);
    let set = load_corpus(corpus).await.expect("the shipped corpus loads");
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for case in &cases.case {
        let id = case.rule.as_str();
        assert!(seen.insert(id), "{id} has two cases in {file}");
        let rule = set
            .get_by_id(id)
            .unwrap_or_else(|| panic!("{id} is not in the corpus"));

        let allows = option(rule, case.correct_in.as_deref());
        if !allows.directive.contains(&case.correct_text) {
            problems.push(format!(
                "{id}: `{}` does not allow the correct code: {}",
                allows.id, case.correct
            ));
        }
        let forbids = option(rule, case.unsafe_in.as_deref());
        if !forbids.directive.contains(&case.unsafe_text) {
            problems.push(format!(
                "{id}: `{}` no longer names the unsafe code: {}",
                forbids.id, case.r#unsafe
            ));
        }
        if case.unsafe_in.is_some() && !forbids.violates {
            problems.push(format!("{id}: `{}` is no longer a fault", forbids.id));
        }
        if let Some(o) = &case.not_a_fault {
            if option(rule, Some(o)).violates {
                problems.push(format!("{id}: `{o}` reports correct code as a fault"));
            }
        }
        let mut fields = vec![rule.title.as_str(), rule.summary.as_str()];
        fields.extend(rule.decision_why.as_deref());
        for o in &rule.options {
            fields.extend([o.label.as_str(), o.directive.as_str(), o.why.as_str()]);
            fields.extend(o.remediation.as_deref());
        }
        for old in &case.gone {
            if fields.iter().any(|f| f.contains(old.as_str())) {
                problems.push(format!("{id}: the wrong text is back: {old:?}"));
            }
        }
    }
    assert!(problems.is_empty(), "{file}:\n{}", problems.join("\n"));
}

#[tokio::test]
async fn corrected_go_rules_allow_correct_code_and_still_name_the_fault() {
    check("go.toml").await;
}

#[tokio::test]
async fn corrected_ruby_rules_allow_correct_code_and_still_name_the_fault() {
    check("ruby.toml").await;
}

#[tokio::test]
async fn corrected_java_rules_allow_correct_code_and_still_name_the_fault() {
    check("java.toml").await;
}
