//! Where a call's output goes, and which identity the call runs with. Filled by the outputs
//! and identity extractor (#724). Facts only: whether a sink is safe is a check's question
//! (#374).

use super::identity::LineRef;
use serde::{Deserialize, Serialize};

/// One place a call's output reaches.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OutputSink {
    pub kind: SinkKind,
    pub at: LineRef,
}

/// The kinds of place model output can reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SinkKind {
    #[serde(rename = "returned to the browser")]
    ReturnedToBrowser,
    #[serde(rename = "database write")]
    DatabaseWrite,
    #[serde(rename = "raw SQL")]
    RawSql,
    #[serde(rename = "HTML render")]
    HtmlRender,
    #[serde(rename = "shell or eval")]
    ShellOrEval,
    #[serde(rename = "file write")]
    FileWrite,
    #[serde(rename = "outbound message")]
    OutboundMessage,
    #[serde(rename = "permission or access decision")]
    PermissionDecision,
    #[serde(rename = "another model call")]
    AnotherModelCall,
    #[serde(rename = "logged")]
    Logged,
    #[serde(rename = "unknown")]
    Unknown,
}

/// The identity a call's surrounding code acts with, where the code shows it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RunsAs {
    pub kind: RunsAsKind,
    /// The line that shows it (the client construction or the token read).
    pub at: LineRef,
}

/// The identities the map tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RunsAsKind {
    /// A privileged service key that bypasses per-user access rules.
    #[serde(rename = "service role")]
    ServiceRole,
    /// The signed-in user's own token or session.
    #[serde(rename = "signed-in user")]
    SignedInUser,
}
