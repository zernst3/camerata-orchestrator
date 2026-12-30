//! The texts of a field at which code gives up, whatever else the arguments hold:
//! `if (args.kind === "plane") throw ..`, `else: raise ValueError("unknown kind")`.
//!
//! The statements around the place are walked once for each text the code writes out, and once for
//! a text it never names. What the walk cannot answer counts as a way that may be taken, so only a
//! text that has no way out but the refusal is told.

use std::collections::BTreeSet;

/// Stands for every text the code does not write out.
const ANY_OTHER: &str = "\0";
/// Texts tried at one place.
const MAX_TEXTS: usize = 80;

/// How a list of statements ends for one text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// It gives up.
    Refused,
    /// It leaves some other way, or may.
    Left,
    /// `break`
    Broke,
    /// It goes on with what stands behind.
    On,
}

impl Way {
    /// Either of two may be taken.
    pub(super) fn or(self, other: Way) -> Way {
        match (self, other) {
            (one, other) if one == other => one,
            (Way::Left | Way::Broke, _) | (_, Way::Left | Way::Broke) => Way::Left,
            _ => Way::On,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedTexts {
    /// The texts the code writes out.
    pub(super) named: BTreeSet<String>,
    pub(super) refused: BTreeSet<String>,
    /// Whether it refuses every text it does not write out.
    pub(super) others: bool,
    /// Whether it takes `Plane` for `plane`, so that another spelling says nothing.
    pub(super) is_recast: bool,
}

impl RefusedTexts {
    /// `walk` says how the statements end for one text. It adds each text it meets to `named`.
    pub(super) fn find(mut walk: impl FnMut(&str, &mut Met) -> Way) -> Option<Self> {
        let mut met = Met::default();
        let others = walk(ANY_OTHER, &mut met) == Way::Refused;
        let mut refused = BTreeSet::new();
        let mut done = BTreeSet::new();
        while let Some(text) = met.named.difference(&done).next().cloned() {
            if walk(&text, &mut met) == Way::Refused {
                refused.insert(text.clone());
            }
            done.insert(text);
            if done.len() > MAX_TEXTS {
                return None;
            }
        }
        // Code that ends the same way for every text does not ask for it.
        let is_every = others && refused.len() == done.len();
        let tells_apart = !is_every && (others || !refused.is_empty());
        tells_apart.then_some(RefusedTexts {
            named: done,
            refused,
            others,
            is_recast: met.is_recast,
        })
    }

    /// The first of `values` that it refuses, and those it takes.
    pub(super) fn of(&self, values: &BTreeSet<String>) -> Option<(String, BTreeSet<String>)> {
        let is_refused = |value: &String| match self.named.contains(value) {
            true => self.refused.contains(value),
            false => self.others && !self.is_recast,
        };
        let first = values.iter().find(|value| is_refused(value))?.clone();
        let taken: BTreeSet<String> = match self.others {
            true => self.named.difference(&self.refused).cloned().collect(),
            false => values.iter().filter(|v| !is_refused(v)).cloned().collect(),
        };
        (!taken.is_empty()).then_some((first, taken))
    }
}

/// What a walk came by.
#[derive(Default)]
pub(super) struct Met {
    pub(super) named: BTreeSet<String>,
    pub(super) is_recast: bool,
}

/// Whether a text that a tool answers with says that the call was refused.
pub(super) fn is_a_refusal(text: &str) -> bool {
    let text = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let text = text.to_lowercase();
    let starts = ["error", "invalid", "unknown", "unsupported", "unrecognized"];
    let holds = ["not supported", "must be ", "is not a valid", "not allowed"];
    starts.iter().any(|word| text.starts_with(word)) || holds.iter().any(|word| text.contains(word))
}

/// Whether a function of this name makes such an answer: `errorResult(..)`, `fail(..)`.
pub(super) fn makes_a_refusal(callee: &str) -> bool {
    let last = callee.rsplit('.').next().unwrap_or_default();
    let words = super::compare::words(last);
    let is_it = |word: &String| matches!(word.as_str(), "error" | "fail" | "failure" | "invalid");
    words.iter().any(is_it)
}

/// Whether what stands under this key of an answer says what went wrong.
pub(super) fn tells_of_it(key: &str) -> bool {
    let keys = [
        "error", "message", "msg", "detail", "reason", "text", "content", "output", "result",
    ];
    keys.contains(&key)
}
