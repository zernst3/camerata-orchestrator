//! How sure the remaining-cost figure of a saved inspection is (#1124, the #576 rule).
//!
//! The server computes it once, from the same rule the resume plan prints ("up to", "at least",
//! "not known"), and sends it with the saved listing. The app reads it and never recomputes it.
//! A missing or unrecognized kind reads as [`EstimateKind::NotKnown`]: a cost that is not known
//! must never read as a dollar figure, so an old or unknown server fails closed.

use serde::{Deserialize, Serialize};

/// What the remaining-cost figure of a saved inspection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EstimateKind {
    /// Every piece of work left is priced: the figure is the cost.
    Known,
    /// Part of the work left is priced and part is not: the figure is the priced lower bound.
    AtLeast,
    /// Nothing that is left can be priced: there is no figure to show.
    #[default]
    #[serde(other)]
    NotKnown,
}
