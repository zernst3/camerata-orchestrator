//! What the reviewer of an app and its database writes.

use serde::Deserialize;

use crate::two_ends::answers::{
    problem_number, spelling_read, Answers as AnswersOf, Numbered, SpellingRead, Verdict,
};

pub type Answers = AnswersOf<Answer>;

/// The reviewer's answer to one question.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    pub n: u32,
    pub query: QueryRead,
    /// `None` when no schema file says anything about the name.
    #[serde(default)]
    pub schema: Option<SchemaRead>,
    pub answer: Verdict,
    pub why: String,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default, deserialize_with = "problem_number")]
    pub covered_by: Option<u32>,
    #[serde(default, deserialize_with = "spelling_read")]
    pub spelling: Option<SpellingRead>,
}

impl Numbered for Answer {
    fn n(&self) -> u32 {
        self.n
    }
}

/// The query as the reviewer read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct QueryRead {
    /// The table or the function.
    pub of: String,
    /// The columns or the arguments.
    #[serde(default)]
    pub names: Vec<String>,
    /// Whether the code shows every one.
    #[serde(default)]
    pub all: bool,
}

/// Lines of a schema file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SchemaRead {
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub end_line: Option<usize>,
}

impl SchemaRead {
    pub fn last_line(&self) -> usize {
        self.end_line.unwrap_or(self.line).max(self.line)
    }
}
