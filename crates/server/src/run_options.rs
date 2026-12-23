//! The option of every rule one inspection was made with, kept in its ledger.
//!
//! A project's saved rules are not enough to know them. An option picked on the rules screen is
//! saved only when onboarding is completed, and the inspection, its triage and its client package
//! all come before that. The saved rules can also change after the run. So the run records what it
//! used, for each repository, and the exports read it from there ([`for_report`]).
//!
//! The options travel as one map of upper case rule id to option id, which is what
//! [`crate::routes::chat_models::project_chosen_options`] makes from the saved rules. One rule can
//! have been inspected with another option in another repository, so the map also holds an entry
//! under repository and rule; read it with [`of`], never by the rule id alone.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// One rule that ran with another option than its default in one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOption {
    pub repo: String,
    /// Upper case.
    pub rule_id: String,
    pub option_id: String,
}

/// The entry of one rule in one repository. No repository or rule holds the separator.
fn key(repo: &str, rule_id: &str) -> String {
    format!(
        "{}\u{0}{}",
        repo.trim().to_ascii_lowercase(),
        rule_id.trim().to_ascii_uppercase()
    )
}

/// The option of `rule_id` in `repo`: the repository's own entry, else the rule's. `None` when the
/// rule's default stands.
pub fn of<'a>(options: &'a HashMap<String, String>, repo: &str, rule_id: &str) -> Option<&'a str> {
    options
        .get(&key(repo, rule_id))
        .or_else(|| options.get(&rule_id.trim().to_ascii_uppercase()))
        .map(String::as_str)
}

/// What the run records for `repo`: the rules of `options` that do not run with their default, in
/// the order of their ids. A rule the library does not hold is recorded as it is.
pub fn recorded(
    repo: &str,
    options: &HashMap<String, String>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<RunOption> {
    let is_default = |rule_id: &str, option: &str| {
        corpus
            .and_then(|c| c.get_by_id(rule_id))
            .is_some_and(|r| r.default_option.as_deref() == Some(option))
    };
    let mut out: Vec<RunOption> = options
        .iter()
        .filter(|(rule_id, option)| !is_default(rule_id, option))
        .map(|(rule_id, option)| RunOption {
            repo: repo.to_string(),
            rule_id: rule_id.clone(),
            option_id: option.clone(),
        })
        .collect();
    out.sort_by(|a, b| a.rule_id.cmp(&b.rule_id));
    out
}

/// The options the exports of `report` use: the ones its run was made with. Over them goes an
/// option that came out of the run itself and was then settled for the project: a recommendation
/// of the report that the project now holds as its choice, or that the operator had the rule
/// judged under again. `saved` is what the project holds now ([`of`]'s map by rule alone); it is
/// used as it is for an inspection made before the run recorded its options.
pub fn for_report(
    report: &crate::onboard::ScanReport,
    saved: &HashMap<String, String>,
) -> HashMap<String, String> {
    let Some(ran_with) = report.ledger.rule_options() else {
        return saved.clone();
    };
    let mut in_repo: HashMap<String, String> = HashMap::new();
    let mut by_rule: HashMap<String, Vec<&str>> = HashMap::new();
    for o in ran_with {
        in_repo.insert(key(&o.repo, &o.rule_id), o.option_id.clone());
        by_rule
            .entry(o.rule_id.to_ascii_uppercase())
            .or_default()
            .push(&o.option_id);
    }
    // By the rule alone, for a row that names no repository: only an option every repository of
    // the inspection used.
    let mut out: HashMap<String, String> = by_rule
        .into_iter()
        .filter(|(_, used)| {
            used.len() == report.repos.len() && used.windows(2).all(|two| two[0] == two[1])
        })
        .map(|(rule, used)| (rule, used[0].to_string()))
        .collect();
    out.extend(in_repo);
    for rec in &report.recommendations_by_repo {
        let rule = rec.rule_id.trim().to_ascii_uppercase();
        let option = rec.recommended_option_id.trim();
        if option.is_empty() {
            continue;
        }
        if rec.operator_chosen || saved.get(&rule).map(String::as_str) == Some(option) {
            out.insert(key(&rec.repo, &rule), option.to_string());
        }
    }
    out
}

#[cfg(test)]
#[path = "run_options_tests.rs"]
mod tests;
