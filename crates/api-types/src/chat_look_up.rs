//! What the chat may look up in the code a finding was seen in: find a name, open a piece of a
//! file, both at the inspected commit. The limits for one question stand here once, so the app
//! and the server hold the same ones.
//!
//! The model asks by writing a marker in its answer. It never names the repository or the commit:
//! the server takes both from the finding.

use serde::{Deserialize, Serialize};

/// How often the model gets results and answers again, after its first answer to a question.
pub const LOOK_UP_ROUNDS: usize = 2;
/// How many look-ups one question has in all.
pub const LOOK_UPS_PER_QUESTION: usize = 4;
/// The most lines one search brings back; `more` says that there were others.
pub const FIND_MAX_LINES: usize = 50;
/// The most lines one opened piece has.
pub const OPEN_MAX_LINES: usize = 200;

/// One thing to look up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LookUp {
    /// The lines on which exactly this name stands.
    Find { name: String },
    /// These lines of a file, both ends included, counted from 1.
    Open {
        path: String,
        from: usize,
        to: usize,
    },
}

/// `POST /api/projects/:id/chat/look-up[?inspection=<id>]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookUpReq {
    /// The site key of the finding asked about.
    pub key: String,
    /// The code the marks around the finding's text carry ([`CodeAccess::mark`]). The results
    /// stand between marks with the same one.
    pub mark: String,
    /// The model the results go to. The rule for client material is asked about it before
    /// anything is read.
    #[serde(default)]
    pub model: String,
    pub look_ups: Vec<LookUp>,
}

/// Lines of one file, both ends included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub from: usize,
    pub to: usize,
}

/// What came of one look-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookedUp {
    pub look_up: LookUp,
    /// Why nothing was read. Never set for a search that ran and found nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The lines the text shows.
    #[serde(default)]
    pub places: Vec<Place>,
    /// There were more lines than one search brings back.
    #[serde(default)]
    pub more: bool,
    /// What the model reads: redacted, with everything from the repository between the marks.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookUpResp {
    /// One for each look-up asked for, in the same order.
    pub looked_up: Vec<LookedUp>,
}

/// A place an answer names, and whether the model was shown it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedPlace {
    pub place: Place,
    pub shown: bool,
}

/// What the app says below an answer about a row: what was looked at and which places the answer
/// names. Written by the app from what it sent, never by the model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookedAt {
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub commit: String,
    /// Each look-up without its text, so no code is kept with a conversation, and whether all of
    /// what it brought back was in the last request.
    #[serde(default)]
    pub look_ups: Vec<(LookedUp, bool)>,
    #[serde(default)]
    pub named: Vec<NamedPlace>,
    /// What all calls for this question cost together, in millionths of a US dollar, when every one
    /// of them said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
}

/// What the chat can do with the code of the finding asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeAccess {
    /// The random code of the marks around the finding's text. It was drawn after the code was
    /// written, so nothing in the repository can contain it.
    #[serde(default)]
    pub mark: String,
    /// The inspected commit; empty when it is not known.
    #[serde(default)]
    pub commit: String,
    /// The lines of the finding's own file that its text shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Place>,
    /// Why nothing can be looked up; `None` when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

impl CodeAccess {
    /// Whether the chat may look things up for this finding.
    pub fn is_open(&self) -> bool {
        self.refused.is_none() && !self.mark.is_empty() && !self.commit.is_empty()
    }
}

/// Whether `mark` has the form of a mark's code, so a request cannot put any other text there.
pub fn is_mark(mark: &str) -> bool {
    mark.len() == 32
        && mark
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
