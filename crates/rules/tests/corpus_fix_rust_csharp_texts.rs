//! Corpus review Q1 2027, corrected Rust and C# rules: the text sent to the finder.
//!
//! The finder reads the DEFAULT option's directive for every rule, and the other options only in
//! the alternatives pass, which leaves out `defect` rules. A rule that calls correct code wrong is
//! therefore corrected only when the exception stands in the default directive itself.
//!
//! One file per rule under `fixtures/rust_csharp_texts/`. Each case is a short piece of code and
//! the phrase of the rule that settles it:
//! - `[[silent]]`: correct code. `because` must stand in the default directive, or in an accepted
//!   option where the rule has no presumed answer.
//! - `[[reported]]`: the unsafe case. `because` must stand in the default directive or in the
//!   directive of a `violates` option, so quieting the false report did not quiet the real one.
//! - `gone`: phrases of the old text that no field of the rule may hold any more.
//!
//! These cases check the text, not a model's answer: no model runs in a test.

use camerata_rules::{corpus_path, load_corpus_lenient, Rule};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextCases {
    rule: String,
    #[serde(default)]
    gone: Vec<String>,
    #[serde(default)]
    silent: Vec<Case>,
    #[serde(default)]
    reported: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    code: String,
    because: String,
}

/// Every fixture, sorted by file name.
fn all_cases() -> Vec<TextCases> {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/rust_csharp_texts"
    );
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("fixture folder")
        .map(|entry| entry.expect("fixture entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| {
            let text = std::fs::read_to_string(path).expect("read fixture");
            toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        })
        .collect()
}

/// The directives that say what is accepted: the default option's, which the finder reads for every
/// inspection. A rule without a presumed answer has no default, so every option that is not a fault
/// counts there.
fn accepted_directives(rule: &Rule) -> Vec<&str> {
    let accepted: Vec<&str> = match rule.default_option.as_deref() {
        Some(id) => rule
            .options
            .iter()
            .filter(|option| option.id == id)
            .map(|option| option.directive.as_str())
            .collect(),
        None => rule
            .options
            .iter()
            .filter(|option| !option.violates)
            .map(|option| option.directive.as_str())
            .collect(),
    };
    assert!(!accepted.is_empty(), "{} has an accepted option", rule.id.0);
    accepted
}

/// Every text of the rule in which an old, wrong phrase could still stand.
fn all_texts(rule: &Rule) -> Vec<&str> {
    let mut texts = vec![rule.title.as_str(), rule.summary.as_str()];
    texts.extend(rule.decision_why.as_deref());
    for option in &rule.options {
        texts.extend([
            option.label.as_str(),
            option.directive.as_str(),
            option.why.as_str(),
        ]);
        texts.extend(option.remediation.as_deref());
    }
    texts
}

#[tokio::test]
async fn corrected_texts_keep_correct_code_silent_and_the_unsafe_case_reported() {
    let (corpus, errors) = load_corpus_lenient(&corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

    let mut problems = Vec::new();
    for cases in all_cases() {
        let id = &cases.rule;
        let rule = corpus
            .get_by_id(id)
            .unwrap_or_else(|| panic!("{id} is in the corpus"));
        let accepted = accepted_directives(rule);
        for case in &cases.silent {
            if !accepted.iter().any(|text| text.contains(&case.because)) {
                problems.push(format!(
                    "{id}: correct code `{}` is not covered: no accepted directive holds `{}`",
                    case.code, case.because
                ));
            }
        }
        for case in &cases.reported {
            let named = accepted.iter().any(|text| text.contains(&case.because))
                || rule
                    .options
                    .iter()
                    .any(|o| o.violates && o.directive.contains(&case.because));
            if !named {
                problems.push(format!(
                    "{id}: unsafe code `{}` is no longer named: no directive holds `{}`",
                    case.code, case.because
                ));
            }
        }
        for phrase in &cases.gone {
            if all_texts(rule).iter().any(|text| text.contains(phrase)) {
                problems.push(format!("{id}: the old text `{phrase}` is still there"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A rule whose correct code was reported needs the unsafe twin too, and the other way round.
#[test]
fn every_text_fixture_has_both_twins() {
    let cases = all_cases();
    assert!(!cases.is_empty(), "the fixture folder holds cases");
    for c in cases {
        assert!(
            !c.silent.is_empty() && !c.reported.is_empty(),
            "{} needs a silent and a reported case",
            c.rule
        );
    }
}
