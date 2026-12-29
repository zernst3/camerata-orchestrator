//! What a settled question leaves on a row, in fields of their own beside its text: the question,
//! the way back, the places that supply the value and, for one the code doesn't tell, the check
//! with its possible answers. The decision "Depends on a check"
//! (`docs/design/2026-12-29_depends-on-a-check.md`) takes the check from here.

use serde::{Deserialize, Serialize};

use crate::onboard::Finding;

/// The `captures` key that holds the [`Traced`] of a row, as JSON. A bookkeeping key: it names no
/// object the finding is about.
pub const TRACED_CAPTURE: &str = "traced-question";

/// How a question ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Fault,
    NoFault,
    CannotTell,
}

/// A place that supplies the value, as a reader is shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuppliedAt {
    pub repo: String,
    pub path: String,
    pub line: usize,
    /// "from the app itself", "from a request from outside".
    pub from: String,
    /// The agent's words about it.
    pub how: String,
    /// The code that stands there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub between: Vec<Between>,
}

/// What stands between a supplier and the finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Between {
    /// "a check", "a signature or a shared key".
    pub what: String,
    pub path: String,
    pub line: usize,
    pub quote: String,
}

/// Why an answer holds for a place whose file does not have the name that was followed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TiedBy {
    pub how: String,
    pub path: String,
    pub line: usize,
    pub quote: String,
}

/// One possible outcome of the check a person makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckAnswer {
    /// "somebody outside can send the event".
    pub when: String,
    pub because: String,
    /// `None` is "no problem".
    pub severity: Option<String>,
}

/// What a person has to look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub what: String,
    /// Where to look.
    pub how: String,
    /// Two or three.
    pub answers: Vec<CheckAnswer>,
}

/// Another finding that says something else about the same value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disagrees {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub title: String,
    pub why: String,
}

/// Code that an answer names, as it stands there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeAt {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub quote: String,
}

/// Why a rating fell: the effect it rested on, and the code that shows it can't happen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lowered {
    pub effect: String,
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub quote: String,
    pub left: String,
    /// The sentence of the rule that rates what is left.
    pub rule_says: String,
}

/// One traced question, on every row it settled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traced {
    pub question: String,
    pub outcome: Outcome,
    /// One sentence on what settles it.
    pub why: String,
    /// The value that was followed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The names the value arrives under: "event file/uploaded".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reached_by: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppliers: Vec<SuppliedAt>,
    /// The code's own search found nobody in the repositories that supplies the value.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_supplier_found: bool,
    /// The severity of the row before the question was settled.
    pub severity_before: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowered: Option<Lowered>,
    /// The functions a question about what code does was answered from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown_by: Vec<CodeAt>,
    /// The code that rules the finding out for a second reader, who did not see the first answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ruled_out: Vec<CodeAt>,
    /// The answer gave a lower rating without the proof for it, and why the old one stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keeps_rating: Option<String>,
    /// The text of the row before, when a sentence of it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<Check>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disagrees_with: Vec<Disagrees>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tied_by: Option<TiedBy>,
}

impl Traced {
    /// What was traced for `f`, when anything was.
    pub fn of(f: &Finding) -> Option<Self> {
        serde_json::from_str(f.captures.get(TRACED_CAPTURE)?).ok()
    }

    pub(crate) fn put(&self, f: &mut Finding) {
        if let Ok(text) = serde_json::to_string(self) {
            f.captures.insert(TRACED_CAPTURE.to_string(), text);
        }
    }
}
