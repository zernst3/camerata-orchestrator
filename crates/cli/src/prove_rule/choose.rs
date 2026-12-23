//! Which rules can be proven: the refusals before any call, and the text of a control run.

use camerata_rules::merged_ids::current_id;
use camerata_rules::{Rule, RuleKind, RuleOption, RuleSet};
use camerata_server::onboard::SelectedRule;
use camerata_server::runtime_audit::{EOL_RULE_ID, VULN_RULE_ID};

/// The rules no inspection hands to the AI because an automatic check alone answers them. The
/// other rules with `inspectable = false` are about the way of working and have no code to read.
pub const ANSWERED_BY_A_CHECK: [&str; 2] = [EOL_RULE_ID, VULN_RULE_ID];

/// Whether an inspection of this version hands `rule` to the AI by itself: such a rule needs a
/// case, and any other is refused.
pub fn read_by_the_ai(library: &RuleSet, rule: &Rule) -> bool {
    refusal_for(library, rule).is_none()
}

/// The language that parks `rule` in this version, by its name. The one place that asks: the
/// library an inspection loads carries the languages that are switched off.
fn parked(library: &RuleSet, rule: &Rule) -> Option<&'static str> {
    library.parked_language(rule).map(|language| language.name)
}

fn refusal_for(library: &RuleSet, rule: &Rule) -> Option<String> {
    let id = rule.id_str();
    if ANSWERED_BY_A_CHECK.contains(&id) {
        return Some(format!(
            "{id} is answered by an automatic check and by no AI. The free tests cover it, so a \
             paid run would show nothing."
        ));
    }
    if !rule.is_inspectable() {
        return Some(format!(
            "{id} is about the way of working and no inspection looks for it in code, so there is \
             nothing to prove."
        ));
    }
    if let Some(language) = parked(library, rule) {
        return Some(format!(
            "{id} is parked in this version: the rules for {language} are switched off, so no \
             inspection uses it."
        ));
    }
    if rule.is_opt_in_only() {
        return Some(format!(
            "{id} is off by default: no inspection uses it unless somebody selects it for a project."
        ));
    }
    if !rule.is_auto_recommended() {
        return Some(format!(
            "{id} is not verified yet, so no inspection uses it by itself."
        ));
    }
    None
}

/// Why `id` cannot be proven, or `None`.
pub fn refusal(library: &RuleSet, id: &str) -> Option<String> {
    match library.get_by_id(id) {
        Some(rule) => refusal_for(library, rule),
        None if current_id(id) != id => Some(format!(
            "{id} is part of {} now. Give that id.",
            current_id(id)
        )),
        None => Some(format!("{id} is not a rule of the library.")),
    }
}

/// The part of an inspection's selection that is `rule`, or `None` when the inspection does not
/// select it for this code.
pub fn narrowed(selection: &[SelectedRule], rule: &str) -> Option<Vec<SelectedRule>> {
    let only: Vec<SelectedRule> = selection.iter().filter(|r| r.id == rule).cloned().collect();
    (!only.is_empty()).then_some(only)
}

/// The title of the control run's rule.
pub const UNRELATED_TITLE: &str = "File names that carry a date write it as year, month and day";
/// The directive of the control run's rule: it says nothing about any fault of a case.
pub const UNRELATED_DIRECTIVE: &str = "A file name that carries a date writes the date as year, \
    month and day, for example `report-2026-01-31.csv`, so that a list of files sorted by name is \
    also sorted by time. The fault is a file name with the day or the month first. A file name \
    without a date is correct.";

/// The library with the text of `rule` replaced by the unrelated one. The id, the severity limits
/// and the files the rule applies to stay, so only what the model is told about it changes.
pub fn with_unrelated_text(library: &RuleSet, rule: &str) -> RuleSet {
    let mut out = RuleSet::default().parked_by(library.parking().clone());
    for r in library.iter() {
        let mut r = r.clone();
        if r.id_str() == rule {
            r.title = UNRELATED_TITLE.to_string();
            r.summary = UNRELATED_TITLE.to_string();
            r.decision_question = None;
            r.decision_why = None;
            r.sources.clear();
            r.kind = Some(RuleKind::Defect);
            r.default_option = Some("date-year-first".to_string());
            r.options = vec![RuleOption {
                id: "date-year-first".to_string(),
                label: UNRELATED_TITLE.to_string(),
                directive: UNRELATED_DIRECTIVE.to_string(),
                why: String::new(),
                remediation: None,
                finding_headline: None,
                finding_detail: None,
                escalation: None,
                effort: None,
                violates: false,
            }];
        }
        out.push(r);
    }
    out
}

/// The selection of a control run: the same rule with the unrelated directive.
pub fn with_unrelated_directive(selection: &[SelectedRule]) -> Vec<SelectedRule> {
    selection
        .iter()
        .map(|r| SelectedRule {
            directive: UNRELATED_DIRECTIVE.to_string(),
            ..r.clone()
        })
        .collect()
}
