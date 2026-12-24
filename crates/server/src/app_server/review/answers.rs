//! What the reviewer wrote: for each question what it read in the code and its answer.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{Fields, Shown};
use serde::Deserialize;

use crate::ai_audit::agent_finder::AgentRun;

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
    #[serde(default)]
    pub covered_by: Option<CoveredBy>,
    /// Whether something in between changes how the names are written, when the question asks.
    #[serde(default)]
    pub spelling: Option<SpellingRead>,
}

/// The reported problem that the reviewer says is this difference, in fields that code can check.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "Covered")]
pub struct CoveredBy {
    pub problem: u32,
    /// The kind of fault the problem reports, as a difference is called.
    pub kind: String,
    /// The names it is about, or the call for an address or a method.
    pub names: Vec<String>,
}

/// As it is written. A bare number says too little for one row to stand for both: the two rows
/// only name each other.
#[derive(Deserialize)]
#[serde(untagged)]
enum Covered {
    Number(u32),
    Fields {
        problem: u32,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        names: Vec<String>,
    },
}

impl From<Covered> for CoveredBy {
    fn from(written: Covered) -> Self {
        let (problem, kind, names) = match written {
            Covered::Number(problem) => (problem, String::new(), Vec::new()),
            Covered::Fields {
                problem,
                kind,
                names,
            } => (problem, kind, names),
        };
        CoveredBy {
            problem,
            kind,
            names,
        }
    }
}

/// What the reviewer found out about names that differ only in their spelling.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SpellingRead {
    /// Whether the names go from one side to the other as they are written.
    pub stays: bool,
    /// Where the app would change them.
    #[serde(default)]
    pub app: Option<ReadAt>,
    /// Where the server would.
    #[serde(default)]
    pub server: Option<ReadAt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Agree,
    Differ,
    CannotTell,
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

/// A line in the reviewer's room.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReadAt {
    pub path: String,
    pub line: usize,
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

/// The answers of a conversation. A later answer to a question replaces the earlier one.
#[derive(Debug, Default)]
pub struct Answers {
    pub by_question: BTreeMap<u32, Answer>,
    /// What could not be read, in words for the reviewer.
    pub unusable: Vec<String>,
}

impl Answers {
    pub fn of(runs: &[AgentRun]) -> Self {
        let mut out = Answers::default();
        for run in runs {
            // What an earlier turn wrote wrongly was asked for again.
            out.unusable.clear();
            for (path, text) in &run.outputs {
                let name = path.rsplit('/').next().unwrap_or(path);
                if name.starts_with("answers") && name.ends_with(".json") {
                    out.read(name, text);
                }
            }
        }
        out
    }

    fn read(&mut self, name: &str, text: &str) {
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(e) => {
                self.unusable.push(format!("{name} is not valid JSON: {e}"));
                return;
            }
        };
        let Some(items) = value.get("answers").unwrap_or(&value).as_array() else {
            self.unusable
                .push(format!("{name} must hold a JSON array of answers"));
            return;
        };
        for (at, item) in items.iter().enumerate() {
            match Answer::deserialize(item) {
                Ok(answer) => {
                    self.by_question.insert(answer.n, answer);
                }
                Err(e) => self
                    .unusable
                    .push(format!("answer {} of {name} cannot be used: {e}", at + 1)),
            }
        }
    }
}
