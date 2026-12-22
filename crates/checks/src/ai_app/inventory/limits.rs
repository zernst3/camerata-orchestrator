//! The limits a call runs under: an output cap, a timeout and, for an agent run, a step limit.
//! Read by the bounded-use check (#382). Filled by the limits extractor
//! (`ai_app::extractors::call_context::limits`, the limits part of #786).
//!
//! A limit has two halves. The [`Setting`] says what the code does: it sets the limit at a line,
//! or it does not. [`WhenUnset`] says what holds when the code does not: many libraries have a
//! documented default, so "the code sets no time limit" alone never means "the call can hang".

use super::fact::Fact;
use super::identity::LineRef;
use serde::{Deserialize, Serialize};

/// The limits a call runs under. A limit missing from an older map reads as not extracted.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct CallLimits {
    pub output_cap: Fact<Setting>,
    pub timeout: Fact<Setting>,
    /// Only meaningful for an agent run; a single generation has no steps.
    pub step_limit: Fact<Setting>,
    /// What holds for each limit the code does not set.
    pub unset: UnsetLimits,
    /// Where the code calls the model again with the results of its tools: the first line of a
    /// loop, or of the library call that runs one. `None` when the code shows no such loop.
    pub agent_loop: Option<LineRef>,
}

/// Whether a limit is set, and where.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "state")]
pub enum Setting {
    /// Set at this line (at the call, or in a shared client every call uses).
    #[serde(rename = "set")]
    Set { at: LineRef },
    /// The code shows the limit is not set anywhere that applies.
    #[serde(rename = "not set")]
    NotSet,
}

/// What holds for each limit when the code does not set it.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct UnsetLimits {
    pub output_cap: WhenUnset,
    pub timeout: WhenUnset,
    pub step_limit: WhenUnset,
}

/// What holds for a limit the code does not set, from the library's own documentation. Starts
/// as not read, so a map that does not say never reads as "no limit".
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "state")]
pub enum WhenUnset {
    /// The library's documentation was not read for this limit.
    #[default]
    #[serde(rename = "not read")]
    NotRead,
    /// This kind of call has no such limit (an embedding writes no answer, a single call has no
    /// steps).
    #[serde(rename = "not needed")]
    NotNeeded,
    /// The library documents that there is no limit until the code sets one.
    #[serde(rename = "no limit")]
    NoLimit,
    /// The library sets this limit itself.
    #[serde(rename = "library limit")]
    LibraryLimit { limit: String },
    /// The code turns the limit off at this line, so the library's own does not hold either.
    #[serde(rename = "turned off")]
    TurnedOff { at: LineRef },
}
