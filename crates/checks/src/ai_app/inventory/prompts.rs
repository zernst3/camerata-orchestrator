//! Where a call's prompts live. Filled by the prompt extractor (#459). The map never holds
//! prompt text: a prompt can be the client's core product and can hold pasted secrets, so the
//! map records where it is and what kind it is, and a reviewer opens the file.
//!
//! A prompt whose kind the code does not settle (a file read whose path the code builds at
//! runtime) is still listed, with its kind not determined and the reason (schema version 6).

use super::fact::Fact;
use super::identity::{LineSpan, RepoPath};
use serde::{Deserialize, Serialize};

/// One prompt a call sends.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PromptRef {
    /// Which position the text takes in the call.
    pub role: PromptRole,
    /// Where the prompt is written.
    pub span: LineSpan,
    /// How the prompt is made, or not determined with the reason (schema version 6: before it
    /// the kind was always set, so a prompt the extractor could not place had to be left out).
    pub kind: Fact<PromptKind>,
    /// A size class by character count (thresholds live with the extractor).
    #[serde(default)]
    pub size: Fact<PromptSize>,
    /// Whether a value that traces to a request field, a user message or a database read is
    /// placed into the text (same function only).
    #[serde(default)]
    pub includes_input: Fact<bool>,
    /// A note on how far the extractor followed the prompt: "not traced" when the text, or a
    /// part of it, is assembled in another function the prompt extractor does not follow. `None`
    /// when nothing is left unfollowed.
    #[serde(default)]
    pub note: Option<PromptNote>,
}

/// A note on a prompt. The wording is fixed here, so every place a reader sees it says the same
/// thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PromptNote {
    /// The text, or a part of it, is assembled in another function (a parameter, a helper's
    /// return, an imported function), which the prompt extractor does not follow (#459 scope).
    #[serde(rename = "not traced")]
    NotTraced,
}

impl PromptNote {
    /// The words a reader sees.
    pub fn display_text(self) -> &'static str {
        match self {
            PromptNote::NotTraced => "not traced",
        }
    }
}

/// The position a prompt takes in a call. The instruction position (system, developer,
/// instructions) is the one untrusted text must stay out of (#375).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PromptRole {
    /// The system, developer or instructions argument.
    #[serde(rename = "instruction")]
    Instruction,
    /// The message list or the plain prompt argument.
    #[serde(rename = "messages")]
    Messages,
}

/// How a prompt is made.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum PromptKind {
    /// Fixed text written at the call or in the same function.
    #[serde(rename = "inline literal")]
    InlineLiteral,
    /// Read from a template file in the repository.
    #[serde(rename = "template file")]
    TemplateFile { path: RepoPath },
    /// A constant defined in another file.
    #[serde(rename = "constant in another file")]
    ConstantInOtherFile,
    /// Loaded at runtime from outside the repository.
    #[serde(rename = "loaded at runtime")]
    LoadedAtRuntime,
    /// Assembled from variables.
    #[serde(rename = "built from variables")]
    BuiltFromVariables,
}

/// A prompt's size class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PromptSize {
    #[serde(rename = "short")]
    Short,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "long")]
    Long,
}
