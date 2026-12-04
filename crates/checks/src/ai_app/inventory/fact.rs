//! "Determined" and "not determined" as first-class values.
//!
//! The owner's rule for the AI map (#369, 2026-12-02): where the code does not settle a
//! question, the answer is "not determined". It goes to the coverage statement (#725) and is
//! never a guessed finding. So the map never says "nothing" when it means "could not tell": every
//! fact the map carries is a [`Fact`] or a [`Traced`] list, and the "could not tell" side always
//! carries a [`Reason`] that cannot be empty.
//!
//! On the wire both read as plain words: `{"status": "not determined", "reason": "..."}`.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The reason every field starts with before its extractor has run: the map is honest that it
/// did not look, rather than reporting "none".
pub const NOT_EXTRACTED: &str = "not extracted by this inspection";

/// Why a value is not determined, in plain words a client can read. Never empty: the
/// constructor and the deserializer both refuse an empty or blank reason, so "not determined"
/// always arrives with its reason.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Reason(String);

/// A [`Reason`] was built from an empty or blank string.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a not-determined reason must not be empty")]
pub struct EmptyReason;

impl Reason {
    /// Build a reason, trimming surrounding whitespace. Refuses an empty or blank reason.
    pub fn new(text: impl Into<String>) -> Result<Self, EmptyReason> {
        let text = text.into();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(EmptyReason);
        }
        Ok(Reason(trimmed.to_string()))
    }

    /// The reason every field carries until its extractor runs ([`NOT_EXTRACTED`]).
    pub fn not_extracted() -> Self {
        Reason(NOT_EXTRACTED.to_string())
    }

    /// The reason text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Reason {
    type Error = EmptyReason;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Reason::new(text)
    }
}

impl From<Reason> for String {
    fn from(reason: Reason) -> Self {
        reason.0
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One fact about the code: either the code settles it, or it is not determined and says why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum Fact<T> {
    /// The code settles the value.
    #[serde(rename = "determined")]
    Determined { value: T },
    /// The code does not settle the value. Goes to the coverage statement, never a finding.
    #[serde(rename = "not determined")]
    NotDetermined { reason: Reason },
}

impl<T> Fact<T> {
    /// A determined value.
    pub fn determined(value: T) -> Self {
        Fact::Determined { value }
    }

    /// A value the code does not settle, with its reason.
    pub fn not_determined(reason: Reason) -> Self {
        Fact::NotDetermined { reason }
    }

    /// The starting state of every fact: not determined, because nothing has looked yet.
    pub fn not_extracted() -> Self {
        Fact::NotDetermined {
            reason: Reason::not_extracted(),
        }
    }

    /// The value when determined.
    pub fn value(&self) -> Option<&T> {
        match self {
            Fact::Determined { value } => Some(value),
            Fact::NotDetermined { .. } => None,
        }
    }

    /// The reason when not determined.
    pub fn reason(&self) -> Option<&Reason> {
        match self {
            Fact::Determined { .. } => None,
            Fact::NotDetermined { reason } => Some(reason),
        }
    }

    /// Whether the code settles this fact.
    pub fn is_determined(&self) -> bool {
        matches!(self, Fact::Determined { .. })
    }
}

impl<T> Default for Fact<T> {
    fn default() -> Self {
        Fact::not_extracted()
    }
}

/// Whether a [`Traced`] list is everything the code holds, or only what the extractor could
/// follow.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum Completeness {
    /// The extractor followed every path it needed to: the list is the whole answer, and an
    /// empty list really means none.
    #[serde(rename = "complete")]
    Complete,
    /// Something was not followed (a helper in another file, a set built at runtime). The list
    /// holds only what was seen, and the reason says what was not.
    #[serde(rename = "not determined")]
    NotDetermined { reason: Reason },
}

/// A list the code may only partly show (prompts, tools, inputs, outputs). `items` is what the
/// extractor saw; `completeness` says whether that is all of it. An empty list with
/// `Complete` means "none"; an empty list with `NotDetermined` means "could not tell", which is
/// how every list starts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Traced<T> {
    pub items: Vec<T>,
    pub completeness: Completeness,
}

impl<T> Traced<T> {
    /// A list that is the whole answer.
    pub fn complete(items: Vec<T>) -> Self {
        Traced {
            items,
            completeness: Completeness::Complete,
        }
    }

    /// A list that holds only what was seen, with the reason the rest is not determined.
    pub fn partial(items: Vec<T>, reason: Reason) -> Self {
        Traced {
            items,
            completeness: Completeness::NotDetermined { reason },
        }
    }

    /// The starting state of every list: nothing seen, because nothing has looked yet.
    pub fn not_extracted() -> Self {
        Traced::partial(Vec::new(), Reason::not_extracted())
    }

    /// Whether the list is the whole answer.
    pub fn is_complete(&self) -> bool {
        matches!(self.completeness, Completeness::Complete)
    }
}

impl<T: Ord> Traced<T> {
    /// Sort and de-duplicate the items, so the order an extractor found them in never reaches
    /// the output.
    pub(crate) fn normalize(&mut self) {
        self.items.sort();
        self.items.dedup();
    }
}

impl<T> Default for Traced<T> {
    fn default() -> Self {
        Traced::not_extracted()
    }
}
