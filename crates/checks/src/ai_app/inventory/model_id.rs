//! The model a call names, and how the map knows it. Filled by the call-site extractor (#458).

use super::fact::Reason;
use serde::{Deserialize, Serialize};

/// The model id a call site uses, with how the code states it. Every case the code does not
/// settle (a function argument, a value from another file, a model picked at runtime) is
/// [`ModelId::NotDetermined`] with its reason, never an empty string and never a guess.
///
/// Every string here is a literal copied from the client's code, one of the few places the map
/// holds one. The extractor that fills it (#458) bounds each value's length and records a
/// literal that looks like a secret (a key or token shape) as not determined, never copied.
///
/// The case is written under `status`, the same key as a [`super::fact::Fact`], so a
/// not-determined model id reads exactly like any other not-determined fact:
/// `{"status": "not determined", "reason": "..."}`. A determined one names how the code states
/// it: `{"status": "literal", "value": "..."}`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum ModelId {
    /// A string literal at the call: `model: "acme-large-2"`.
    #[serde(rename = "literal")]
    Literal { value: String },
    /// A constant in the same file, resolved to its literal: `model: DEFAULT_MODEL`.
    #[serde(rename = "constant")]
    FromConstant { name: String, value: String },
    /// The default of an environment lookup: `process.env.MODEL ?? "acme-large-2"`. The value
    /// the code runs with depends on the environment, so the map records both and says it is a
    /// default.
    #[serde(rename = "environment default")]
    EnvironmentDefault { variable: String, default: String },
    /// The code does not settle the model id.
    #[serde(rename = "not determined")]
    NotDetermined { reason: Reason },
}

impl ModelId {
    /// The value the code states, when it states one (the default, for an environment lookup).
    pub fn value(&self) -> Option<&str> {
        match self {
            ModelId::Literal { value } | ModelId::FromConstant { value, .. } => Some(value),
            ModelId::EnvironmentDefault { default, .. } => Some(default),
            ModelId::NotDetermined { .. } => None,
        }
    }

    /// The one rendering of a model id for every place a reader sees it (the PDF, the
    /// workbook), so they never disagree.
    pub fn display_text(&self) -> String {
        match self {
            ModelId::Literal { value } => value.clone(),
            ModelId::FromConstant { name, value } => format!("{value} (constant {name})"),
            ModelId::EnvironmentDefault { variable, default } => {
                format!("{default} (default when {variable} is not set)")
            }
            ModelId::NotDetermined { reason } => format!("not determined: {reason}"),
        }
    }
}

impl Default for ModelId {
    fn default() -> Self {
        ModelId::NotDetermined {
            reason: Reason::not_extracted(),
        }
    }
}
