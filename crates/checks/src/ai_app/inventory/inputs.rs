//! The data each call sends to a model. Filled by the inputs extractor (#461). Names only: the
//! map records the variable or field name as written, never a value.

use super::identity::LineRef;
use serde::{Deserialize, Serialize};

/// One input that reaches a call's prompt or tool arguments.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DataInput {
    /// Where the value comes from.
    pub source: InputSource,
    /// The variable or field name as written in the code.
    pub name: String,
    /// Where the input joins the call.
    pub at: LineRef,
    /// A hint from the name alone, when it has one.
    pub hint: Option<DataHint>,
}

/// Where an input's value comes from. `fetched web content` and `uploaded file` are kept apart
/// from `file read` (PO addition on #461): untrusted content is the first leg of a
/// trust-boundary path (#728).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum InputSource {
    #[serde(rename = "request field")]
    RequestField,
    #[serde(rename = "user message")]
    UserMessage,
    #[serde(rename = "database read")]
    DatabaseRead,
    #[serde(rename = "file read")]
    FileRead,
    #[serde(rename = "fetched web content")]
    FetchedWebContent,
    #[serde(rename = "uploaded file")]
    UploadedFile,
    #[serde(rename = "environment")]
    Environment,
    #[serde(rename = "constant")]
    Constant,
    #[serde(rename = "unknown")]
    Unknown,
}

/// A hint read from a name. A hint, never a claim: the wording is fixed here so every place a
/// reader sees it says the same thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DataHint {
    /// The field name is on the reviewed personal-data name list (email, phone and similar).
    #[serde(rename = "name suggests personal data")]
    NameSuggestsPersonalData,
}

impl DataHint {
    /// The words a reader sees.
    pub fn display_text(self) -> &'static str {
        match self {
            DataHint::NameSuggestsPersonalData => "name suggests personal data",
        }
    }
}
