//! Which options **Accept alternatives** saves.
//!
//! The recommendations are made for each repository, and a project keeps one option per rule. So a
//! rule is accepted only where every repository that holds it is served by one option; else the
//! reviewer is asked which one, as completing onboarding asks, and nothing is saved before the
//! answer. A rule the inspection could recommend nothing for keeps the option it has.
//!
//! What a person chose is never replaced without a question. An option set with **Change** (a
//! ruling, or an option the rule was inspected with again) takes the place of the recommendation
//! for its repository. An option that is picked in the open draft, else saved, and is not the
//! rule's default is offered beside a recommendation that differs from it. A rule at its default
//! takes the recommendation. A repository without a recommendation keeps the option it has.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use camerata_api_types::decisions::{StandardChoice, StandardRuling};

use crate::ai_audit::RuleRecommendation;
use crate::draft_rules::{ConflictOption, InDraft, OptionConflict};

/// What accepting saves.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Accepted {
    /// Rule id to the option that is accepted for it.
    pub options: BTreeMap<String, String>,
    /// The rules with no option to accept: the code follows no one option and nobody set one.
    pub none: Vec<String>,
}

/// What a rule's option is read from.
pub(crate) struct Sources<'a> {
    pub report: &'a crate::onboard::ScanReport,
    pub project: &'a crate::project::Project,
    /// The active rulings on this inspection.
    pub rulings: &'a [StandardRuling],
    /// What the open draft holds ([`crate::draft_rules::Draft::held`]).
    pub draft: &'a HashMap<(String, String), InDraft>,
}

/// The options to save: of every rule with a recommendation or a ruling, or of `only` (upper case
/// ids). `choices` holds the reviewer's answers by upper case rule id; an answer counts only when
/// it is one of the options the question offered.
pub(crate) fn settle(
    from: &Sources,
    only: Option<&HashSet<String>>,
    choices: &HashMap<String, String>,
) -> Result<Accepted, Vec<OptionConflict>> {
    let mut rules: BTreeMap<String, &str> = BTreeMap::new();
    let recommended = from.report.recommendations.keys().map(String::as_str);
    for rule_id in recommended.chain(from.rulings.iter().map(|r| r.rule_id.as_str())) {
        rules
            .entry(rule_id.trim().to_ascii_uppercase())
            .or_insert(rule_id);
    }
    let mut out = Accepted::default();
    let mut conflicts = Vec::new();
    for (id, rule_id) in rules {
        if only.is_some_and(|ids| !ids.contains(&id)) {
            continue;
        }
        let options = from.options_of(&id);
        if options.is_empty() {
            out.none.push(rule_id.to_string());
            continue;
        }
        if let [only] = options.as_slice() {
            if let Some(option) = &only.option {
                out.options.insert(rule_id.to_string(), option.clone());
                continue;
            }
        }
        let answer = choices.get(&id).filter(|answer| {
            options
                .iter()
                .any(|o| o.option.as_deref() == Some(answer.as_str()))
        });
        match answer {
            Some(option) => {
                out.options.insert(rule_id.to_string(), option.clone());
            }
            None => {
                let mut options = options;
                for o in &mut options {
                    o.label = label_of(from.report, &id, o.option.as_deref());
                }
                conflicts.push(OptionConflict::new(rule_id, options));
            }
        }
    }
    if conflicts.is_empty() {
        Ok(out)
    } else {
        Err(conflicts)
    }
}

/// Offer `option` (`None`: the rule has none) for `repo`, which has it or is only `recommended` it.
fn put(options: &mut Vec<ConflictOption>, option: Option<String>, repo: &str, recommended: bool) {
    let at = options
        .iter()
        .position(|o| o.option == option)
        .unwrap_or_else(|| {
            options.push(ConflictOption {
                option,
                ..ConflictOption::default()
            });
            options.len() - 1
        });
    let offered = &mut options[at];
    if !offered.repos.iter().any(|r| r == repo) {
        offered.repos.push(repo.to_string());
        if recommended {
            offered.recommended_for.push(repo.to_string());
        }
    }
}

/// What the inspection says about a rule in one repository.
enum Says<'a> {
    /// The reviewer set this option on the inspection.
    Set(&'a str),
    Recommends(&'a str),
    /// There is nothing the rule is about. The option is only the one the rule ran with, and takes
    /// no other one's place.
    NothingToJudge(&'a str),
    Nothing,
}

/// Whether a recommendation names an option.
fn usable(r: &RuleRecommendation) -> bool {
    !r.no_convention && !r.recommended_option_id.trim().is_empty()
}

impl Sources<'_> {
    /// The options to choose from for rule `id`, each with its repositories, the inspected ones
    /// first. Empty when there is nothing to accept.
    fn options_of(&self, id: &str) -> Vec<ConflictOption> {
        let mut out = Vec::new();
        let mut open: Vec<&str> = Vec::new();
        let mut nothing_to_judge: Vec<(&str, &str)> = Vec::new();
        let inspected: BTreeSet<&str> = self.report.repos.iter().map(String::as_str).collect();
        for repo in &self.report.repos {
            match self.says(id, repo) {
                Says::Set(option) => put(&mut out, Some(option.to_string()), repo, false),
                Says::Recommends(option) => {
                    if let Some(own) = self.chosen_by_hand(id, repo) {
                        put(&mut out, Some(own), repo, false);
                    }
                    put(&mut out, Some(option.to_string()), repo, true);
                }
                Says::NothingToJudge(option) => {
                    open.push(repo);
                    nothing_to_judge.push((repo, option));
                }
                Says::Nothing => open.push(repo),
            }
        }
        if out.is_empty() && nothing_to_judge.is_empty() {
            return out;
        }
        let outside = self.project.repos.iter().map(String::as_str);
        for repo in open
            .into_iter()
            .chain(outside.filter(|r| !inspected.contains(r)))
        {
            if let Some(option) = self.held(id, repo) {
                put(&mut out, option, repo, false);
            }
        }
        // The rule applies nowhere and nobody holds it: the option it ran with.
        if out.is_empty() {
            for (repo, option) in nothing_to_judge {
                put(&mut out, Some(option.to_string()), repo, false);
            }
        }
        out
    }

    fn says(&self, id: &str, repo: &str) -> Says<'_> {
        if let Some(ruling) = crate::conventions::effective_ruling(self.rulings, repo, id) {
            return match &ruling.choice {
                StandardChoice::Accept { option_id } => Says::Set(option_id),
                StandardChoice::LeaveToClient => Says::Nothing,
            };
        }
        let mut by_repo = self
            .report
            .recommendations_by_repo
            .iter()
            .filter(|r| r.rule_id.trim().eq_ignore_ascii_case(id) && !r.repo.is_empty())
            .peekable();
        let found = if by_repo.peek().is_some() {
            by_repo.rfind(|r| r.repo == repo)
        } else {
            // A report that keeps one recommendation per rule: it is for all it inspected.
            let mut by_rule = self.report.recommendations.iter();
            by_rule
                .find(|(rule, _)| rule.trim().eq_ignore_ascii_case(id))
                .map(|(_, r)| r)
        };
        match found.filter(|r| usable(r)) {
            None => Says::Nothing,
            Some(r) if r.operator_chosen => Says::Set(&r.recommended_option_id),
            Some(r) if r.applicable => Says::Recommends(&r.recommended_option_id),
            Some(r) => Says::NothingToJudge(&r.recommended_option_id),
        }
    }

    /// The option `repo` has for rule `id` when it is not the rule's default: someone chose it.
    fn chosen_by_hand(&self, id: &str, repo: &str) -> Option<String> {
        let draft = self.draft.get(&(repo.to_string(), id.to_string()));
        let default = default_of(self.report, id).or_else(|| draft.and_then(|d| d.default.clone()));
        self.held(id, repo)?.filter(|o| Some(o) != default.as_ref())
    }

    /// The option rule `id` has in `repo` now: picked in the open draft, else saved, else the
    /// default it is ticked with. `None` when `repo` does not hold the rule.
    fn held(&self, id: &str, repo: &str) -> Option<Option<String>> {
        let draft = self.draft.get(&(repo.to_string(), id.to_string()));
        if let Some(pick) = draft.and_then(|d| d.pick.clone()) {
            return Some(Some(pick));
        }
        let rules = &self.project.ruleset;
        let saved = rules
            .selections
            .iter()
            .chain(&rules.cross_repo)
            .chain(&rules.process)
            .filter(|s| s.rule_id.trim().eq_ignore_ascii_case(id))
            .find(|s| {
                s.repos.is_empty()
                    || crate::normalize_repos(&s.repos, &self.project.repos)
                        .iter()
                        .any(|r| r == repo)
            });
        match saved {
            Some(s) => Some(
                s.chosen_option
                    .clone()
                    .or_else(|| default_of(self.report, id)),
            ),
            None => draft.map(|d| d.default.clone()),
        }
    }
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
