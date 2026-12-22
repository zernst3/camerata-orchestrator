//! Rules that describe a choice (#1706): what a model is told about them and which answers the
//! code refuses.
//!
//! A rule of kind `decision` offers ways that are equally good, and one of kind
//! `decision_with_floor` offers such ways beside shapes that are always wrong. Sent to a model
//! with the text of the default way alone ("X is forbidden in feature code"), every use of
//! another accepted way reads as a mistake. So every path that puts a rule's text in front of a
//! model asks this module for it ([`text_for_model`]), and the finder's answers are checked
//! against the same options ([`Choice`]).
//!
//! What stays reportable: a code base that mixes the ways, a way that is always wrong and, where
//! the project chose a way itself, a departure from that one.

use camerata_rules::{Rule, RuleKind};

/// The sentence every choice rule's text opens with.
pub const CHOICE_SENTENCE: &str =
    "This rule describes a choice, not a mistake. Every accepted way \
     below is right: code that uses any one of them consistently follows this rule, so never \
     report it only for not using another way.";

/// The other half of [`CHOICE_SENTENCE`]: a way that is accepted can still do harm at a place, and
/// that harm is reported like any other.
pub const HARM_SENTENCE: &str =
    "Harm that you can see at a place (data lost, somebody let in, a crash, slow at the real \
     size) is a problem of its own, with its own label and severity, whichever way the place uses.";

/// What is left to report under a choice rule.
const REPORT_SENTENCE: &str =
    "Report under this rule code that needs one of the ways and uses none, a mix of the ways with \
     no reason for it";

/// Options of rules of kind `decision` that leave a client less safe although the library does
/// not mark them (the kind permits no mark). Told "every way is right", a reviewer would pass
/// over them, so they are treated as always wrong until the library itself says so. An entry goes
/// once its rule is corrected: a test fails when the option is gone, marked or of another kind.
const UNMARKED_UNSAFE: &[(&str, &str)] = &[
    ("RUBY-RAILS-NO-SECRETS-IN-CODE-1", "plain-config-files"),
    ("RUBY-RAILS-NO-SECRETS-IN-CODE-1", "dotenv-committed"),
    ("SEC-NO-RAW-SQL-CONCAT-1", "escape-then-concatenate"),
    (
        "JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1",
        "pages-live-anywhere-under-app-that-is-convenient",
    ),
];

/// Whether an option of a rule is a fault: the library marks it, or it is one of
/// [`UNMARKED_UNSAFE`].
pub fn is_fault(rule_id: &str, option_id: &str, marked: bool) -> bool {
    marked
        || UNMARKED_UNSAFE
            .iter()
            .any(|(r, o)| r.eq_ignore_ascii_case(rule_id) && *o == option_id)
}

/// Whether a kind describes a choice between equally good ways.
pub fn is_choice_kind(kind: Option<RuleKind>) -> bool {
    match kind {
        Some(RuleKind::Decision | RuleKind::DecisionWithFloor) => true,
        Some(RuleKind::Defect | RuleKind::DefaultWithExceptions) | None => false,
    }
}

/// Whether `rule` describes a choice: its kind says so and it has at least two options.
pub fn is_choice(rule: &Rule) -> bool {
    is_choice_kind(rule.kind()) && rule.options.len() >= 2
}

/// How much of a rule's summary [`Choice::short_text`] keeps.
const SHORT_SUMMARY: usize = 110;

/// One way of a choice rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub id: String,
    pub label: String,
    pub directive: String,
    /// Always wrong, however consistently it is used.
    pub fault: bool,
}

/// The ways a choice rule offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub ways: Vec<Way>,
    pub default: Option<String>,
}

impl Choice {
    /// The choice `rule` describes, or `None` for a rule that describes none.
    pub fn of(rule: &Rule) -> Option<Self> {
        is_choice(rule).then(|| Self {
            ways: rule
                .options
                .iter()
                .map(|o| Way {
                    id: o.id.clone(),
                    label: o.label.clone(),
                    directive: o.directive.clone(),
                    fault: is_fault(rule.id_str(), &o.id, o.violates),
                })
                .collect(),
            default: rule.default_option.clone(),
        })
    }

    /// The way that was picked for this project, read from the directive the rule is audited
    /// under: the option with that text, when it is an accepted way and not the rule's default.
    /// A project keeps the default as its choice for every rule it adopted, so the default is no
    /// evidence that anyone chose.
    pub fn picked(&self, directive: &str) -> Option<&Way> {
        let directive = directive.trim();
        self.ways.iter().find(|w| {
            !directive.is_empty()
                && w.directive.trim() == directive
                && !w.fault
                && self.default.as_deref() != Some(w.id.as_str())
        })
    }

    /// The rule's text for a model: the sentence, every way with its mark and what to report.
    pub fn text(&self, directive: &str) -> String {
        let picked = self.picked(directive);
        let mut out = String::new();
        match picked {
            Some(way) => out.push_str(&format!(
                "This rule describes a choice, and this project uses the way `{}`. Report code \
                 that departs from it and code that needs one of the ways and uses none. A project \
                 may choose any accepted way, so never call the way itself a mistake.",
                way.id
            )),
            None => out.push_str(&format!("{CHOICE_SENTENCE} {REPORT_SENTENCE}")),
        }
        let faults = self.ways.iter().any(|w| w.fault);
        match (picked.is_some(), faults) {
            (true, true) => out.push_str(" Also report every use of a way marked ALWAYS WRONG."),
            (false, true) => out.push_str(" and every use of a way marked ALWAYS WRONG."),
            (true, false) => {}
            (false, false) => out.push('.'),
        }
        out.push_str(&format!(" {HARM_SENTENCE} The ways:"));
        for w in &self.ways {
            let mark = if w.fault {
                " (ALWAYS WRONG)"
            } else if picked.is_some_and(|p| p.id == w.id) {
                " (this project's way)"
            } else {
                " (accepted)"
            };
            let text = if w.directive.trim().is_empty() {
                &w.label
            } else {
                &w.directive
            };
            out.push_str(&format!("\n  * `{}`{mark}: {}", w.id, text.trim()));
        }
        out
    }

    /// One line for a list of rules with no room for the ways' full text: the start of the rule's
    /// own `summary`, what a choice rule covers, then the ways. The lists cut a long line, so what
    /// must not be lost comes first.
    pub fn short_text(&self, summary: &str) -> String {
        let labels = |fault: bool| -> String {
            self.ways
                .iter()
                .filter(|w| w.fault == fault)
                .map(|w| w.label.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        };
        let wrong = labels(true);
        let summary = summary.trim();
        let mut out: String = summary.chars().take(SHORT_SUMMARY).collect();
        if summary.chars().count() > SHORT_SUMMARY {
            out.push_str("...");
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str("A choice: each accepted way is right, using none is not.");
        if !wrong.is_empty() {
            out.push_str(&format!(" Always wrong: {wrong}."));
        }
        out.push_str(&format!(" Ways: {}", labels(false)));
        out
    }
}

/// The text of a rule in front of a model: `directive` as it is for a rule that describes no
/// choice (or one the library does not hold), else [`Choice::text`].
pub fn text_for_model(rule: Option<&Rule>, directive: &str) -> String {
    rule.and_then(Choice::of)
        .map_or_else(|| directive.to_string(), |c| c.text(directive))
}

/// `(rule id, text)` of `rules` (rule id and directive) for a prompt that lists rules.
pub fn texts_for_model<'a>(
    rules: impl IntoIterator<Item = (&'a str, &'a str)>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<(String, String)> {
    rules
        .into_iter()
        .map(|(id, directive)| {
            let rule = corpus.and_then(|c| {
                c.get_by_id(id)
                    .or_else(|| c.get_by_id(&id.to_ascii_uppercase()))
            });
            (id.to_string(), text_for_model(rule, directive))
        })
        .collect()
}

#[cfg(test)]
#[path = "choice_rules/tests.rs"]
mod tests;
