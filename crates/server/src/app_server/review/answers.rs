//! What the reviewer wrote: for each question what it read in the code and its answer.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{Fields, Shown};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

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
    /// The number of the reported problem that may be the same.
    #[serde(default, deserialize_with = "problem_number")]
    pub covered_by: Option<u32>,
    /// What changes how the names are written, when the question asks.
    #[serde(default, deserialize_with = "spelling_read")]
    pub spelling: Option<SpellingRead>,
}

/// The number of a problem, in any form that shows one. What it says is a help and no part of the
/// answer, so a form that shows none is left out and the answer stays.
fn problem_number<'de, D: Deserializer<'de>>(from: D) -> Result<Option<u32>, D::Error> {
    let written = Value::deserialize(from)?;
    let written = written.get("problem").unwrap_or(&written);
    let number = match written.as_str() {
        Some(text) => text.trim().parse().ok(),
        None => written.as_u64().and_then(|n| u32::try_from(n).ok()),
    };
    Ok(number)
}

/// What the reviewer found out about names that differ only in their spelling.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SpellingRead {
    /// The line that changes one spelling into the other, when it read one.
    #[serde(default)]
    pub changed_at: Option<ReadAt>,
}

/// A help like the number above: written in another form it is left out.
fn spelling_read<'de, D: Deserializer<'de>>(from: D) -> Result<Option<SpellingRead>, D::Error> {
    let written = Value::deserialize(from)?;
    Ok(SpellingRead::deserialize(written).ok())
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
        let value: Value = match serde_json::from_str(text) {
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
