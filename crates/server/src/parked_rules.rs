//! The rules an inspection leaves out because their language is switched off (#1787), as this
//! server sets, applies and records it.
//!
//! Which languages are off is decided by [`LanguageParking`] and carried by the rule library an
//! inspection loads ([`RuleSet::parking`]). From there:
//!
//! * a rule of such a language is not proposed ([`crate::onboard::propose_rules_from_library`]);
//! * one that is selected all the same (a saved project, an earlier draft) is not run
//!   ([`crate::onboard::inspectable_rules_for_scan`], the one scan set of the AI review, the
//!   linters, the checks and the estimate);
//! * a tool that runs for another rule reports nothing for it ([`drop_tool_findings`]);
//! * the run's ledger keeps what was left out ([`ParkedRules`]), and Coverage says it. An
//!   inspection reads its own record, so an earlier one says what it said, whatever is switched
//!   on or off later.

use camerata_rules::RuleSet;
use serde::{Deserialize, Serialize};

use crate::feature_flags::LanguageParking;
use crate::onboard::{Finding, SelectedRule};
use crate::project::Project;

/// The operator's setting, for a caller that holds no [`crate::feature_flags::FeatureFlags`]
/// (the command line). As with the flags of a test's `AppState`, everything is on in this
/// crate's own unit tests; a test of the switch passes the parking it means.
pub fn operator_parking() -> LanguageParking {
    if cfg!(test) {
        LanguageParking::none()
    } else {
        LanguageParking::from_environment()
    }
}

/// What an inspection left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkedRules {
    /// The library folders of the languages that were off.
    #[serde(default)]
    pub languages: Vec<String>,
    /// The selected rules that were not run for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_run: Vec<ParkedRule>,
}

/// A selected rule that was not run because its language was off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkedRule {
    pub rule_id: String,
    /// The library folder of its language.
    pub language: String,
    /// The repositories it is for. Empty: every one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<String>,
}

impl ParkedRules {
    /// What an inspection of `selected` with the library `corpus` leaves out.
    pub fn of_run(selected: &[SelectedRule], corpus: Option<&RuleSet>) -> Self {
        let Some(corpus) = corpus else {
            return Self::default();
        };
        Self {
            languages: corpus.parking().groups(),
            not_run: selected
                .iter()
                .filter_map(|r| {
                    let language = corpus.parked_language(corpus.get_by_id(&r.id)?)?;
                    Some(ParkedRule {
                        rule_id: r.id.clone(),
                        language: language.group.to_string(),
                        repos: r.repos.clone(),
                    })
                })
                .collect(),
        }
    }

    /// Whether nothing was off.
    pub fn is_none(&self) -> bool {
        self.languages.is_empty() && self.not_run.is_empty()
    }

    /// The languages that were off, for the text about a stack.
    pub fn parking(&self) -> LanguageParking {
        LanguageParking::of_groups(&self.languages)
    }

    /// One line per language with selected rules for `repo` that were not run.
    pub fn not_run_lines(&self, repo: &str) -> Vec<String> {
        let parking = self.parking();
        parking
            .languages()
            .iter()
            .filter_map(|language| {
                let ids: std::collections::BTreeSet<&str> = self
                    .not_run
                    .iter()
                    .filter(|r| r.language == language.group)
                    .filter(|r| r.repos.is_empty() || r.repos.iter().any(|x| x == repo))
                    .map(|r| r.rule_id.as_str())
                    .collect();
                let (count, verb) = match ids.len() {
                    0 => return None,
                    1 => ("1 selected rule".to_string(), "was"),
                    n => (format!("{n} selected rules"), "were"),
                };
                let name = language.name;
                Some(format!(
                    "{name}: {count} {verb} not run, because the rules for {name} were not applied \
                     in this inspection: {}.",
                    ids.into_iter().collect::<Vec<_>>().join(", ")
                ))
            })
            .collect()
    }
}

/// Whether an inspection with `corpus` leaves the rule `id` out for its language.
pub fn is_parked(corpus: Option<&RuleSet>, id: &str) -> bool {
    corpus.is_some_and(|c| {
        c.get_by_id(id)
            .is_some_and(|rule| c.parked_language(rule).is_some())
    })
}

/// Leave out what a tool reported for a parked rule: Semgrep runs its whole rule file as soon as
/// one selected rule needs it.
pub(crate) fn drop_tool_findings(findings: &mut Vec<Finding>, corpus: Option<&RuleSet>) {
    findings.retain(|f| {
        let ours = crate::external_tool_floor_category(&f.rule_id).unwrap_or(&f.rule_id);
        !is_parked(corpus, ours)
    });
}

/// The saved rules of `project` for `repos` that `selected` does not name and `corpus` leaves
/// out. The screen does not list them, so its request cannot either: added to the selection, the
/// inspection records that they were not run.
pub(crate) fn saved_and_parked(
    project: &Project,
    repos: &[String],
    selected: &[SelectedRule],
    corpus: Option<&RuleSet>,
) -> Vec<SelectedRule> {
    let mut out: Vec<SelectedRule> = Vec::new();
    for saved in crate::draft_rules::saved(project, repos) {
        let named = |r: &SelectedRule| r.id.eq_ignore_ascii_case(&saved.rule_id);
        if is_parked(corpus, &saved.rule_id) && !selected.iter().chain(&out).any(named) {
            out.push(SelectedRule {
                id: saved.rule_id,
                directive: String::new(),
                repos: saved.repos,
            });
        }
    }
    out
}

#[cfg(test)]
#[path = "parked_rules_tests.rs"]
mod tests;
