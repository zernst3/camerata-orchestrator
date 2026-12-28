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
//! the project chose a way itself, a departure from that one. A rule marked `note_only` in its
//! file has nothing left to report: the model is told so ([`NOTE_ONLY_SENTENCE`]), and harm at a
//! place is a problem of its own there as everywhere.

use std::collections::HashMap;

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

/// What a rule that never reports a fault says in place of [`REPORT_SENTENCE`].
pub const NOTE_ONLY_SENTENCE: &str =
    "Report nothing under this rule, also not a mix of the ways or a place that uses none of \
     them. The rule only notes which way the app does it, so its ways are counted where you are \
     asked for them and nothing else is said.";

/// Options of rules of kind `decision` that leave a client less safe although the library does
/// not mark them (the kind permits no mark). Told "every way is right", a reviewer would pass
/// over them, so they are treated as always wrong until the library itself says so. An entry goes
/// once its rule is corrected: a test fails when the option is gone, marked or of another kind.
const UNMARKED_UNSAFE: &[(&str, &str)] = &[
    ("RUBY-RAILS-NO-SECRETS-IN-CODE-1", "plain-config-files"),
    ("RUBY-RAILS-NO-SECRETS-IN-CODE-1", "dotenv-committed"),
    (
        "RUST-DIOXUS-5",
        "side-effects-run-directly-in-the-component-body",
    ),
];

/// Options of rules of kind `decision` that are never called right, with what the model is told in
/// place of it. The first group are the ways that get a mark with a limit in #1666: marked ALWAYS
/// WRONG they would report correct code, and called right they would hide the harm. The second are
/// ways whose harm is judged on its own. An entry of the first group goes once the library marks
/// it: a test fails when the option is gone, marked or of another kind.
const NEVER_CALLED_RIGHT: &[(&str, &str, &str)] = &[
    (
        "GO-GRPC-PROTO-GENERATED-IMMUTABLE-1",
        "hand-edited-generated",
        "a problem where the file holds something that its `.proto` does not have",
    ),
    (
        "RUST-SQLX-CONNECTION-POOL-SIZED-1",
        "create-connection-per-query",
        "a problem in a running server; a one-time script is fine",
    ),
];

/// What a model is told about an option that is never called right, or `None` for any other.
fn limit_of(rule_id: &str, option_id: &str) -> Option<&'static str> {
    NEVER_CALLED_RIGHT
        .iter()
        .find(|(r, o, _)| r.eq_ignore_ascii_case(rule_id) && *o == option_id)
        .map(|(_, _, limit)| *limit)
}

/// Whether an option may be called right wherever it is used: no fault, and none of
/// [`NEVER_CALLED_RIGHT`]. Only then can a finding be refused for calling it wrong.
pub fn is_accepted(rule_id: &str, option_id: &str, marked: bool) -> bool {
    !is_fault(rule_id, option_id, marked) && limit_of(rule_id, option_id).is_none()
}

/// The mark of an option in a list for a model: always wrong, its limit, or accepted.
pub fn mark_of(rule_id: &str, option_id: &str, marked: bool) -> &'static str {
    if is_fault(rule_id, option_id, marked) {
        "ALWAYS WRONG"
    } else {
        limit_of(rule_id, option_id).unwrap_or("accepted")
    }
}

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

/// How the library words a fault inside the text of an accepted way: what is wrong there, how
/// severe it is or what is worth a note. The sentences that say what is right ("not a fault", "no
/// fault") hold none of them.
const FAULT_WORDING: &[&str] = &[
    "the fault ",
    "one fault ",
    "two faults",
    "same fault",
    "is a fault",
    "as a fault",
    "worth a note",
    "worth a low",
    "worth a medium",
    "remark is due",
    "note is due",
    "it is low",
    "it is medium",
    "it is high",
    "it is critical",
    "that is low",
    "that is medium",
    "that is high",
    "that is critical",
    "at least high",
    "low severity",
    "low-severity",
    "only a mix",
    "only a codebase that mixes",
    // One rule each words it like this. The full stop and the verb keep "both are lower" and "as low
    // as" out.
    "both are low.",
    "report a mix as low",
    "the gap is low.",
];

/// Whether the text of `rule`, a rule that describes a choice, names a fault beside its accepted
/// ways: "Worth a note is a component that repeats a request". Read from the texts of the accepted
/// ways, which the finder is given; a way that is always wrong is a fault as a whole and doesn't
/// count here.
pub fn names_a_fault(rule: &Rule) -> bool {
    is_choice(rule) && text_names_a_fault(rule)
}

/// The same for a rule with one right way and exceptions: "The fault is a page that asks for every
/// row". Its ways marked `violates` are departures from the right one and say nothing here.
pub fn names_a_fault_beside_its_default(rule: &Rule) -> bool {
    rule.kind() == Some(RuleKind::DefaultWithExceptions) && text_names_a_fault(rule)
}

fn text_names_a_fault(rule: &Rule) -> bool {
    rule.options
        .iter()
        .filter(|o| is_accepted(rule.id_str(), &o.id, o.violates))
        .any(|o| {
            let words: Vec<&str> = o.directive.split_whitespace().collect();
            let text = words.join(" ").to_lowercase();
            FAULT_WORDING.iter().any(|w| text.contains(w))
        })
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
    /// What the model reads beside the way ([`mark_of`]).
    pub mark: &'static str,
}

/// The ways a choice rule offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub ways: Vec<Way>,
    pub default: Option<String>,
    /// The rule never reports a fault (`note_only` in its file).
    pub note_only: bool,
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
                    mark: mark_of(rule.id_str(), &o.id, o.violates),
                })
                .collect(),
            default: rule.default_option.clone(),
            note_only: rule.note_only,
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
            _ if self.note_only => {
                out.push_str(&format!("{CHOICE_SENTENCE} {NOTE_ONLY_SENTENCE}"));
            }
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
            _ if self.note_only => {}
            (true, true) => out.push_str(" Also report every use of a way marked ALWAYS WRONG."),
            (false, true) => out.push_str(" and every use of a way marked ALWAYS WRONG."),
            (true, false) => {}
            (false, false) => out.push('.'),
        }
        out.push_str(&format!(" {HARM_SENTENCE} The ways:"));
        for w in &self.ways {
            let own = picked.is_some_and(|p| p.id == w.id);
            let mark = match (own, w.mark) {
                (true, "accepted") => " (this project's way)".to_string(),
                (true, limit) => format!(" (this project's way; {limit})"),
                (false, mark) => format!(" ({mark})"),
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
        out.push_str(if self.note_only {
            "A choice that is only noted: nothing is a fault under this rule."
        } else {
            "A choice: each accepted way is right, using none is not."
        });
        if !wrong.is_empty() {
            out.push_str(&format!(" Always wrong: {wrong}."));
        }
        out.push_str(&format!(" Ways: {}", labels(false)));
        out
    }
}

/// The options chosen for a run (uppercase rule id to option id): `chosen`, the saved project's,
/// and over it each option that was picked for this inspection. A pick reaches the server only as
/// the directive its rule is audited under, so it is read back from there, for every rule that
/// offers options and not only for one that describes a choice. The default's own text says that
/// the rule runs with its default, whatever is saved: a saved option would have sent its text.
pub fn chosen_with_picks<'a>(
    chosen: &HashMap<String, String>,
    rules: impl IntoIterator<Item = (&'a str, &'a str)>,
    corpus: &camerata_rules::RuleSet,
) -> HashMap<String, String> {
    let mut out = chosen.clone();
    for (id, directive) in rules {
        let directive = directive.trim();
        let Some(rule) = corpus.get_by_id(id).filter(|r| r.options.len() >= 2) else {
            continue;
        };
        let sent = |o: &&camerata_rules::RuleOption| {
            !directive.is_empty() && o.directive.trim() == directive
        };
        let default = rule.default_option.as_deref();
        let id = id.trim().to_ascii_uppercase();
        if rule
            .options
            .iter()
            .filter(sent)
            .any(|o| Some(o.id.as_str()) == default)
        {
            out.remove(&id);
        } else if let Some(o) = rule
            .options
            .iter()
            .filter(sent)
            .find(|o| !is_fault(rule.id_str(), &o.id, o.violates))
        {
            out.insert(id, o.id.clone());
        }
    }
    out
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
