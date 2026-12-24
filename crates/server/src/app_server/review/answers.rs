//! What the reviewer wrote: for each question what it read in the code and its answer.

use camerata_api_types::app_server::{Fields, Shown};
use serde::Deserialize;

use crate::two_ends::answers::{problem_number, spelling_read, Numbered};
pub use crate::two_ends::answers::{ReadAt, SpellingRead, Verdict};

/// The reviewer's answer to one question.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    pub n: u32,
    pub call: CallRead,
    /// `None` when it found no address that comes close.
    #[serde(default)]
    pub server: Option<ServerRead>,
    pub answer: Verdict,
    pub why: String,
    #[serde(default)]
    pub severity: Option<String>,
    /// The number of the reported problem that may be the same.
    #[serde(default, deserialize_with = "problem_number")]
    pub covered_by: Option<u32>,
    /// What changes how the names are written, when the question asks.
    #[serde(default, deserialize_with = "spelling_read")]
    pub spelling: Option<SpellingRead>,
}

/// The call as the reviewer read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CallRead {
    pub method: Shown<String>,
    pub address: Shown<String>,
    /// Only the names the question is about are asked for.
    #[serde(default)]
    pub sends: Option<Shown<Fields>>,
    #[serde(default)]
    pub reads: Option<Shown<Fields>>,
    /// Whose server the host of the call is, when the code names one.
    #[serde(default)]
    pub host: Option<Host>,
    /// The line that reads a name the server does not send, when the reviewer saw it.
    #[serde(default)]
    pub read_at: Option<ReadAt>,
}

/// Whether a full host in the code is the inspected server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Host {
    ThisServer,
    Another,
    CannotTell,
}

/// The server's side as the reviewer read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ServerRead {
    /// The path in the reviewer's room.
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub end_line: Option<usize>,
    pub method: Shown<String>,
    /// The whole address, with every prefix.
    pub address: Shown<String>,
    #[serde(default)]
    pub needs: Option<Shown<Fields>>,
    #[serde(default)]
    pub gives: Option<Shown<Fields>>,
}

impl ServerRead {
    pub fn last_line(&self) -> usize {
        self.end_line.unwrap_or(self.line).max(self.line)
    }
}

/// The answers of a conversation.
pub type Answers = crate::two_ends::answers::Answers<Answer>;

impl Numbered for Answer {
    fn n(&self) -> u32 {
        self.n
    }
}
