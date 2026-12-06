//! The limits a call runs under: an output cap, a timeout and, for an agent run, a step limit.
//! Read by the bounded-use check (#382). No extractor story owns these facts yet, so they stay
//! not determined until one does.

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
