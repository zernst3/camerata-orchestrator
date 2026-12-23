//! Which options **Accept alternatives** saves.
//!
//! The recommendations are made for each repository, and a project keeps one option per rule. So a
//! rule is accepted only where every repository that holds it is served by one option; else the
//! reviewer is asked which one, as completing onboarding asks, and nothing is saved before the
//! answer. A rule the inspection could recommend nothing for keeps the option it has.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ai_audit::RuleRecommendation;
use crate::draft_rules::OptionConflict;

/// What accepting saves.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Accepted {
    /// Rule id to the option that is accepted for it.
    pub options: BTreeMap<String, String>,
    /// The rules with no recommendation to accept: the code follows no one option.
    pub none: Vec<String>,
}

/// The options to save for the recommendations of `report`: of every rule, or of `only` (upper
/// case ids). `choices` holds the reviewer's answers by upper case rule id; an answer counts only
/// when it is one of the options the question offered.
pub(crate) fn settle(
    report: &crate::onboard::ScanReport,
    project: &crate::project::Project,
    only: Option<&HashSet<String>>,
    choices: &HashMap<String, String>,
) -> Result<Accepted, Vec<OptionConflict>> {
    let mut out = Accepted::default();
    let mut conflicts = Vec::new();
    let mut rules: Vec<&String> = report.recommendations.keys().collect();
    rules.sort();
    for rule_id in rules {
        let id = rule_id.trim().to_ascii_uppercase();
        if only.is_some_and(|ids| !ids.contains(&id)) {
            continue;
        }
        let recommended = recommended_in(report, rule_id);
        if recommended.is_empty() {
            out.none.push(rule_id.clone());
            continue;
        }
        let options = with_saved(report, project, &id, recommended);
        if let [(Some(option), _)] = options.as_slice() {
            out.options.insert(rule_id.clone(), option.clone());
            continue;
        }
        let answer = choices.get(&id).filter(|answer| {
            options
                .iter()
                .any(|(o, _)| o.as_deref() == Some(answer.as_str()))
        });
        match answer {
            Some(option) => {
                out.options.insert(rule_id.clone(), option.clone());
            }
            None => conflicts.push(OptionConflict::new(
                rule_id,
                options
                    .into_iter()
                    .map(|(option, repos)| {
                        (label_of(report, &id, option.as_deref()), option, repos)
                    })
                    .collect(),
            )),
        }
    }
    if conflicts.is_empty() {
        Ok(out)
    } else {
        Err(conflicts)
    }
}

/// An option (`None`: the rule has none) and the repositories it is for.
type ForRepos = (Option<String>, Vec<String>);

fn put(options: &mut Vec<ForRepos>, option: Option<String>, repo: &str) {
    match options.iter_mut().find(|(o, _)| *o == option) {
        Some((_, repos)) if repos.iter().any(|r| r == repo) => {}
        Some((_, repos)) => repos.push(repo.to_string()),
        None => options.push((option, vec![repo.to_string()])),
    }
}

/// The options recommended for `rule_id`, each with its repositories. A repository the rule says
/// nothing about has a say only when no repository has another.
fn recommended_in(report: &crate::onboard::ScanReport, rule_id: &str) -> Vec<ForRepos> {
    let usable =
        |r: &&RuleRecommendation| !r.no_convention && !r.recommended_option_id.trim().is_empty();
    let by_repo: Vec<&RuleRecommendation> = report
        .recommendations_by_repo
        .iter()
        .filter(|r| r.rule_id.eq_ignore_ascii_case(rule_id) && !r.repo.is_empty())
        .collect();
    let mut out = Vec::new();
    if by_repo.is_empty() {
        // A report that keeps one recommendation per rule: it is for all it inspected.
        if let Some(r) = report.recommendations.get(rule_id).filter(usable) {
            for repo in &report.repos {
                put(&mut out, Some(r.recommended_option_id.clone()), repo);
            }
        }
        return out;
    }
    let applies = by_repo.iter().filter(|r| usable(r)).any(|r| r.applicable);
    for r in by_repo
        .into_iter()
        .filter(|r| usable(r) && (r.applicable || !applies))
    {
        put(&mut out, Some(r.recommended_option_id.clone()), &r.repo);
    }
    out
}

/// `options` with the option the project has saved for the rule in every other repository it
/// holds the rule for.
fn with_saved(
    report: &crate::onboard::ScanReport,
    project: &crate::project::Project,
    id: &str,
    mut options: Vec<ForRepos>,
) -> Vec<ForRepos> {
    let served: HashSet<String> = options
        .iter()
        .flat_map(|(_, repos)| repos.iter().cloned())
        .collect();
    let rules = &project.ruleset;
    let saved = rules
        .selections
        .iter()
        .chain(&rules.cross_repo)
        .chain(&rules.process)
        .filter(|s| s.rule_id.trim().eq_ignore_ascii_case(id));
    for s in saved {
        let repos = if s.repos.is_empty() {
            &project.repos
        } else {
            &s.repos
        };
        let option = s.chosen_option.clone().or_else(|| default_of(report, id));
        for repo in repos.iter().filter(|r| !served.contains(*r)) {
            put(&mut options, option.clone(), repo);
        }
    }
    options
}

fn proposed<'a>(
    report: &'a crate::onboard::ScanReport,
    id: &str,
) -> Option<&'a crate::onboard::ProposedRule> {
    report
        .proposed_rules
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(id))
}

fn default_of(report: &crate::onboard::ScanReport, id: &str) -> Option<String> {
    proposed(report, id)?.default_option.clone()
}

fn label_of(report: &crate::onboard::ScanReport, id: &str, option: Option<&str>) -> String {
    let Some(option) = option else {
        return "no option".to_string();
    };
    proposed(report, id)
        .and_then(|r| r.options.iter().find(|o| o.id == option))
        .map(|o| o.label.clone())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| option.to_string())
}

#[cfg(test)]
#[path = "accept_options_tests.rs"]
mod tests;
