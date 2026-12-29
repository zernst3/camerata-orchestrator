//! The inspection screen's ticks and picks beside the project's saved rules: what a new scan
//! starts from, what an adoption or an accepted option changes, what a hidden proposal keeps, and
//! the question **Complete onboarding** asks when a rule has different options per repository.

use crate::cockpit::long_text::RuleWords;
use std::collections::{HashMap, HashSet};

use super::super::rules::{chosen_key, selection_key};
use super::*;

/// Repository (or the one-repository key) -> the ids ticked in it.
pub(super) type Ticks = HashMap<String, Vec<String>>;
/// `chosen_key(repository, rule)` -> the option picked.
pub(super) type Picks = HashMap<String, String>;

/// A rule the project had saved when the scan ran, as the scan answers it.
#[derive(Clone, PartialEq, Debug, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct SavedRuleView {
    pub rule_id: String,
    /// The project's list it is in: `selections`, `cross_repo` or `process`.
    #[serde(default)]
    pub list: String,
    #[serde(default)]
    pub chosen_option: Option<String>,
    /// Empty: the whole project.
    #[serde(default)]
    pub repos: Vec<String>,
}

impl SavedRuleView {
    fn is(&self, rule: &ProposedRuleView, repo: &str) -> bool {
        let list = match rule.scope.as_str() {
            "cross-repo" => "cross_repo",
            "process" => "process",
            _ => "selections",
        };
        self.rule_id == rule.id
            && self.list == list
            && (self.repos.is_empty() || self.repos.iter().any(|r| r == repo))
    }
}

/// The `data-control` mark of **Complete onboarding**.
pub(super) const CTRL_COMPLETE: &str = "complete-onboarding";
pub(super) const CTRL_START_OVER: &str = "start-over";

/// The key the ticks of `repo` are kept under in a scan of `repos`.
fn ticks_key(repos: &[String], repo: &str) -> String {
    selection_key(if repos.len() > 1 { repo } else { "" })
}

/// The ticks a scan opens with: in each repository the recommended rules and the ones the project
/// has saved for it. A single repository with nothing saved has no entry: the table then opens
/// with the recommended ones itself.
pub(super) fn first_ticks(report: &ScanReportView) -> Ticks {
    let mut out = Ticks::new();
    for repo in &report.repos {
        let saved = |r: &ProposedRuleView| report.saved_rules.iter().any(|s| s.is(r, repo));
        let one = report.repos.len() == 1;
        if one && !report.proposed_rules.iter().any(saved) {
            continue;
        }
        let ids = report
            .proposed_rules
            .iter()
            .filter(|r| {
                saved(r)
                    || (r.effective_auto_recommended()
                        && (one || r.repos.iter().any(|x| x == repo)))
            })
            .map(|r| r.id.clone())
            .collect();
        out.insert(ticks_key(&report.repos, repo), ids);
    }
    out
}

/// The options a scan opens with: the one the project has saved for the rule, else its default.
pub(super) fn first_picks(report: &ScanReportView) -> Picks {
    let mut out = Picks::new();
    for repo in &report.repos {
        for r in &report.proposed_rules {
            let saved = report
                .saved_rules
                .iter()
                .find(|s| s.is(r, repo))
                .and_then(|s| s.chosen_option.clone())
                .filter(|o| r.options.iter().any(|x| x.id == *o));
            if let Some(option) = saved.or_else(|| r.default_option.clone()) {
                out.insert(chosen_key(repo, &r.id), option);
            }
        }
    }
    out
}

/// Take the ticks of proposals this version does not show out of `ticks`, and return them: the
/// rules table writes only what it lists, so they are kept aside and saved with the draft again.
/// A tick whose id is also a shown rule's is that rule's.
pub(super) fn set_hidden_aside(
    scan: &ScanReportView,
    shown: &ScanReportView,
    ticks: &mut Ticks,
) -> Ticks {
    let listed: HashSet<&str> = shown.proposed_rules.iter().map(|r| r.id.as_str()).collect();
    let hidden: HashSet<&str> = scan
        .proposed_rules
        .iter()
        .map(|r| r.id.as_str())
        .filter(|id| !listed.contains(id))
        .collect();
    let mut aside = Ticks::new();
    for (repo, ids) in ticks {
        let (out, stay): (Vec<_>, Vec<_>) =
            ids.drain(..).partition(|id| hidden.contains(id.as_str()));
        *ids = stay;
        if !out.is_empty() {
            aside.insert(repo.clone(), out);
        }
    }
    aside
}

/// `ticks` with the ones that were set aside, for the draft.
pub(super) fn with_hidden(mut ticks: Ticks, aside: &Ticks) -> Ticks {
    for (repo, ids) in aside {
        let entry = ticks.entry(repo.clone()).or_default();
        for id in ids {
            if !entry.contains(id) {
                entry.push(id.clone());
            }
        }
    }
    ticks
}

/// Put an adoption that was just saved for `destination` into the ticks and picks on screen.
pub(super) fn adopt_on_screen(
    ticks: &mut Ticks,
    picks: &mut Picks,
    repos: &[String],
    destination: &str,
    adopted: &[AdoptedRule],
) {
    if !repos.iter().any(|r| r == destination) {
        return;
    }
    let key = ticks_key(repos, destination);
    for rule in adopted {
        // With no entry the table has not been drawn yet; it opens with the recommended rules.
        if let Some(ids) = ticks.get_mut(&key) {
            if !ids.contains(&rule.rule_id) {
                ids.push(rule.rule_id.clone());
            }
        }
        picks.insert(
            chosen_key(destination, &rule.rule_id),
            rule.option_id.clone(),
        );
    }
}

/// Put `option` as the pick of `rule` in each of `repos`.
pub(super) fn pick_everywhere(picks: &mut Picks, repos: &[String], rule: &str, option: &str) {
    for repo in repos {
        picks.insert(chosen_key(repo, rule), option.to_string());
    }
}

/// What **Accept** answers: how many options the project has saved, and how many wait for
/// **Complete onboarding** because their rule is not one of the project's yet.
pub(super) fn accepted_line(accepted: usize, waiting: usize) -> String {
    let saved = format!("Accepted {accepted} alternative(s).");
    if waiting == 0 {
        return saved;
    }
    format!(
        "{saved} {waiting} more picked: a rule that is not saved to the project yet is saved with \
         its option when you complete onboarding."
    )
}

/// Why onboarding was not completed.
#[derive(Clone, PartialEq, Debug, Default, serde::Deserialize)]
pub(in crate::cockpit) struct CompleteRefusal {
    #[serde(default)]
    pub message: String,
    /// The rules whose option differs between repositories.
    #[serde(default)]
    pub conflicts: Vec<OptionConflict>,
}

impl CompleteRefusal {
    pub(super) fn of(message: &str) -> Self {
        Self {
            message: message.to_string(),
            conflicts: Vec::new(),
        }
    }

    /// What is left to ask once `rule` is answered.
    pub(super) fn without(mut self, rule: &str) -> Option<Self> {
        self.conflicts.retain(|c| c.rule_id != rule);
        (!self.conflicts.is_empty()).then_some(self)
    }

    /// The repositories the question about `rule` names.
    pub(super) fn repos_of(&self, rule: &str) -> Vec<String> {
        let asked = self.conflicts.iter().filter(|c| c.rule_id == rule);
        asked
            .flat_map(|c| c.options.iter().flat_map(|o| o.repos.iter().cloned()))
            .collect()
    }
}

#[derive(Clone, PartialEq, Debug, serde::Deserialize)]
pub(in crate::cockpit) struct OptionConflict {
    pub rule_id: String,
    pub options: Vec<ConflictOption>,
}

#[derive(Clone, PartialEq, Debug, serde::Deserialize)]
pub(in crate::cockpit) struct ConflictOption {
    /// `None`: the rule has no option there.
    #[serde(default)]
    pub option: Option<String>,
    pub label: String,
    pub repos: Vec<String>,
}

/// The scan's proposal of `rule`.
pub(super) fn proposed<'a>(
    rules: &'a [ProposedRuleView],
    rule: &str,
) -> Option<&'a ProposedRuleView> {
    rules
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(rule.trim()))
}

fn option_label(rules: &[ProposedRuleView], rule: &str, option: &str) -> String {
    proposed(rules, rule)
        .and_then(|r| r.options.iter().find(|o| o.id == option))
        .map_or_else(|| option.to_string(), |o| o.label.clone())
}

/// The question an adoption for `destination` asks about the rules another repository has saved
/// with another option.
pub(super) fn adoption_question(
    elsewhere: &[SavedElsewhere],
    destination: &str,
    adopted: &[AdoptedRule],
    rules: &[ProposedRuleView],
) -> CompleteRefusal {
    let conflicts: Vec<OptionConflict> = elsewhere
        .iter()
        .filter_map(|saved| {
            let rule = adopted.iter().find(|r| r.rule_id == saved.rule_id)?;
            let label = |o: &String| option_label(rules, &saved.rule_id, o);
            Some(OptionConflict {
                rule_id: saved.rule_id.clone(),
                options: vec![
                    ConflictOption {
                        label: rule.label.clone(),
                        option: Some(rule.option_id.clone()),
                        repos: vec![destination.to_string()],
                    },
                    ConflictOption {
                        label: saved
                            .option
                            .as_ref()
                            .map_or_else(|| "no option".to_string(), label),
                        option: saved.option.clone(),
                        repos: saved.repos.clone(),
                    },
                ],
            })
        })
        .collect();
    let named: Vec<String> = conflicts
        .iter()
        .map(|c| {
            let options: Vec<String> = c
                .options
                .iter()
                .map(|o| format!("\"{}\" in {}", o.label, o.repos.join(", ")))
                .collect();
            format!("{}: {}", c.rule_id, options.join(" and "))
        })
        .collect();
    CompleteRefusal {
        message: format!(
            "Nothing was saved yet. A project keeps one option per rule, and these rules have \
             another one in another repository. {}. Choose one option for each, then save again.",
            named.join("; ")
        ),
        conflicts,
    }
}

/// `adopted` with the reviewer's answers in place of the options the question was about.
pub(super) fn with_answers(
    adopted: &mut [AdoptedRule],
    answers: &std::collections::HashMap<String, String>,
    rules: &[ProposedRuleView],
) {
    for rule in adopted {
        match answers.get(&rule.rule_id) {
            Some(option) if *option != rule.option_id => {
                rule.label = option_label(rules, &rule.rule_id, option);
                rule.option_id = option.clone();
            }
            _ => {}
        }
    }
}

/// Whether the question is about more than one repository.
fn several(conflict: &OptionConflict) -> bool {
    let mut repos = conflict.options.iter().flat_map(|o| &o.repos);
    let first = repos.next();
    repos.any(|r| Some(r) != first)
}

/// The refusal, with one button per option of each rule it names: the project keeps one option
/// per rule, and the reviewer says which.
#[component]
pub(super) fn OptionConflicts(
    refusal: CompleteRefusal,
    on_choose: Callback<(String, String)>,
) -> Element {
    rsx! {
        div { class: "onboard-option-conflicts", role: "alert", "data-control": "option-conflicts",
            p { RuleWords { text: refusal.message.clone() } }
            for conflict in refusal.conflicts.iter().cloned() {
                div { key: "{conflict.rule_id}", class: "onboard-option-conflict",
                    span { class: "rule-modal-id", "{conflict.rule_id}" }
                    for choice in conflict.options.iter().cloned() {
                        if let Some(option) = choice.option.clone() {
                            button {
                                key: "{option}",
                                class: "btn-edit-sm",
                                "data-control": "use-option-{option}",
                                title: "For {choice.repos.join(\", \")}",
                                onclick: {
                                    let rule = conflict.rule_id.clone();
                                    move |_| on_choose.call((rule.clone(), option.clone()))
                                },
                                "Use \u{201c}{choice.label}\u{201d}"
                                if several(&conflict) {
                                    " in every repository"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
