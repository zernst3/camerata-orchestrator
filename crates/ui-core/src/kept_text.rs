//! Half a reason typed, kept for its place in the code (decision 6 of the navigation plan).
//!
//! A reason is typed in three prompts: the table's, the code viewer's and the stacked view's. Their
//! text belongs to the places it is for and the kind of decision, not to the window that asked for
//! it and not to the inspection: a new inspection finds it at the same place. Only a stored
//! decision or **Cancel** ends it.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::edits::EditField;

use crate::tree::batch::BatchPlan;
use crate::triage::TriageState;

/// What the text is about to do at its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// The reason of a decision. `now` is tech debt to resolve now.
    Decide { state: TriageState, now: bool },
    /// A new summary of a group.
    Summary,
    /// One of a group's two client reasons.
    Why(EditField),
}

/// The places a text is for, and what it is about to do there. A reason for several places is for
/// exactly those: neither for one of them nor for more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextOf {
    places: BTreeSet<String>,
    kind: TextKind,
}

impl TextOf {
    /// The reason for `state` on one place.
    pub fn decision(place: impl Into<String>, state: TriageState) -> Self {
        Self::decisions([place.into()], state, false)
    }

    /// One reason for `state` on all of `places`.
    pub fn decisions(
        places: impl IntoIterator<Item = String>,
        state: TriageState,
        now: bool,
    ) -> Self {
        Self {
            places: places.into_iter().collect(),
            kind: TextKind::Decide { state, now },
        }
    }

    /// The reason for a decision on a group: it is for the rows the decision would write.
    pub fn batch(plan: &BatchPlan, state: TriageState) -> Self {
        let now = plan.state == camerata_api_types::decisions::DecisionState::TechDebtNow;
        let rows = plan.keys.iter().chain(plan.by_name.iter()).cloned();
        Self::decisions(rows, state, now)
    }

    /// The new summary of the group `node`.
    pub fn summary(node: impl Into<String>) -> Self {
        Self {
            places: [node.into()].into(),
            kind: TextKind::Summary,
        }
    }

    /// The new text of the client reason `field` of the group `node`.
    pub fn why(node: impl Into<String>, field: EditField) -> Self {
        Self {
            places: [node.into()].into(),
            kind: TextKind::Why(field),
        }
    }

    /// What it is about to do, in the words of the prompts.
    pub fn doing(&self) -> String {
        match self.kind {
            TextKind::Decide { state, .. } => state.label().to_string(),
            TextKind::Summary => "Summary".to_string(),
            TextKind::Why(_) => "Client reason".to_string(),
        }
    }
}

/// A text that was typed and is not stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HalfTyped {
    /// The new summary or client reason; empty for a decision.
    pub text: String,
    pub reason: String,
}

impl HalfTyped {
    pub fn reason(reason: impl Into<String>) -> Self {
        Self {
            text: String::new(),
            reason: reason.into(),
        }
    }

    fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.reason.trim().is_empty()
    }
}

/// One kept text with where it was typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptText {
    pub of: TextOf,
    pub typed: HalfTyped,
    /// The inspection it was typed in and its place as that inspection named it.
    pub inspection: String,
    pub place: String,
}

impl KeptText {
    /// What a person copies: the new text and the reason for it.
    pub fn to_copy(&self) -> String {
        let parts = [self.typed.text.trim(), self.typed.reason.trim()];
        parts
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The texts of one project that are typed and not stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptTexts {
    /// By the order they were begun in.
    all: BTreeMap<u64, KeptText>,
    next: u64,
}

impl KeptTexts {
    /// Keep what is typed for `of` now. An empty field ends its text.
    pub fn note(&mut self, of: TextOf, typed: HalfTyped, inspection: &str, place: &str) {
        let at = self.at(&of);
        if typed.is_blank() {
            if let Some(at) = at {
                self.all.remove(&at);
            }
            return;
        }
        let at = at.unwrap_or_else(|| {
            self.next += 1;
            self.next
        });
        let text = KeptText {
            of,
            typed,
            inspection: inspection.to_string(),
            place: place.to_string(),
        };
        self.all.insert(at, text);
    }

    /// What was typed for `of` and is not stored.
    pub fn typed(&self, of: &TextOf) -> Option<&HalfTyped> {
        self.at(of).map(|at| &self.all[&at].typed)
    }

    /// The reason a field opens with: what was typed for it goes before `filled_in`.
    pub fn reason_or(&self, of: &TextOf, filled_in: String) -> String {
        self.typed(of).map_or(filled_in, |t| t.reason.clone())
    }

    /// **Cancel**, or the decision was stored.
    pub fn end(&mut self, of: &TextOf) {
        if let Some(at) = self.at(of) {
            self.all.remove(&at);
        }
    }

    /// What was typed in `inspection`, for the person who reads it again.
    pub fn typed_in<'a>(&'a self, inspection: &'a str) -> impl Iterator<Item = &'a KeptText> {
        self.all
            .values()
            .filter(move |t| t.inspection == inspection)
    }

    fn at(&self, of: &TextOf) -> Option<u64> {
        let found = self.all.iter().find(|(_, t)| t.of == *of);
        found.map(|(at, _)| *at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IGNORE: TriageState = TriageState::Ignored;

    fn note(texts: &mut KeptTexts, of: &TextOf, reason: &str) {
        texts.note(
            of.clone(),
            HalfTyped::reason(reason),
            "insp-1",
            "src/a.rs:3",
        );
    }

    #[test]
    fn a_text_is_kept_for_its_place_and_kind_of_decision() {
        let mut texts = KeptTexts::default();
        let of = TextOf::decision("a", IGNORE);
        note(&mut texts, &of, "called by refl");
        assert_eq!(texts.typed(&of).unwrap().reason, "called by refl");
        assert_eq!(texts.typed(&TextOf::decision("b", IGNORE)), None);
        let other = TextOf::decision("a", TriageState::FalsePositive);
        assert_eq!(texts.typed(&other), None);
    }

    #[test]
    fn an_empty_field_cancel_or_a_stored_decision_ends_the_text() {
        let mut texts = KeptTexts::default();
        let of = TextOf::decision("a", IGNORE);
        note(&mut texts, &of, "called");
        note(&mut texts, &of, "  ");
        assert_eq!(
            texts,
            KeptTexts {
                next: 1,
                ..KeptTexts::default()
            }
        );
        note(&mut texts, &of, "called");
        texts.end(&of);
        assert_eq!(texts.typed(&of), None);
        texts.end(&of);
    }

    #[test]
    fn a_reason_for_several_places_is_for_exactly_those() {
        let mut texts = KeptTexts::default();
        let of = |places: &[&str]| {
            TextOf::decisions(places.iter().map(|p| p.to_string()), IGNORE, false)
        };
        note(&mut texts, &of(&["a", "b"]), "both are generated");
        assert!(texts.typed(&of(&["b", "a"])).is_some(), "in any order");
        for other in [&["a"][..], &["b"], &["a", "b", "c"], &["a", "c"]] {
            assert_eq!(texts.typed(&of(other)), None, "{other:?}");
        }
    }

    #[test]
    fn what_was_typed_goes_before_the_reason_filled_in() {
        let mut texts = KeptTexts::default();
        let of = TextOf::decision("a", IGNORE);
        assert_eq!(texts.reason_or(&of, "from memory".into()), "from memory");
        note(&mut texts, &of, "typed");
        assert_eq!(texts.reason_or(&of, "from memory".into()), "typed");
    }

    #[test]
    fn a_text_says_where_it_was_typed_and_what_to_copy() {
        let mut texts = KeptTexts::default();
        note(&mut texts, &TextOf::decision("a", IGNORE), " called ");
        let typed = HalfTyped {
            text: "A new summary".into(),
            reason: "clearer".into(),
        };
        texts.note(TextOf::summary("n"), typed, "insp-2", "Rule A");
        let found: Vec<_> = texts.typed_in("insp-1").map(KeptText::to_copy).collect();
        assert_eq!(found, ["called"]);
        let other: Vec<_> = texts.typed_in("insp-2").map(KeptText::to_copy).collect();
        assert_eq!(other, ["A new summary\n\nclearer"]);
        assert_eq!(texts.typed_in("insp-3").count(), 0);
    }
}
