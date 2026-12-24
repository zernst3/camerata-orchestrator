//! What the reviewer wrote, read from the files it left.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::ai_audit::agent_finder::AgentRun;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Agree,
    Differ,
    CannotTell,
}

/// A line in the reviewer's room.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReadAt {
    pub path: String,
    pub line: usize,
}

/// What the reviewer found out about names that differ only in their spelling.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SpellingRead {
    /// The line that changes one spelling into the other, when it read one.
    #[serde(default)]
    pub changed_at: Option<ReadAt>,
}

/// The number of a problem, in any form that shows one. What it says is a help and no part of the
/// answer, so a form that shows none is left out and the answer stays.
pub fn problem_number<'de, D: Deserializer<'de>>(from: D) -> Result<Option<u32>, D::Error> {
    let written = Value::deserialize(from)?;
    let written = written.get("problem").unwrap_or(&written);
    let number = match written.as_str() {
        Some(text) => text.trim().parse().ok(),
        None => written.as_u64().and_then(|n| u32::try_from(n).ok()),
    };
    Ok(number)
}

/// A help like the number above: written in another form it is left out.
pub fn spelling_read<'de, D: Deserializer<'de>>(from: D) -> Result<Option<SpellingRead>, D::Error> {
    let written = Value::deserialize(from)?;
    Ok(SpellingRead::deserialize(written).ok())
}

/// One answer: it names its question.
pub trait Numbered: DeserializeOwned {
    fn n(&self) -> u32;
}

/// The answers of a conversation. A later answer to a question replaces the earlier one.
#[derive(Debug)]
pub struct Answers<A> {
    pub by_question: BTreeMap<u32, A>,
    /// What could not be read, in words for the reviewer.
    pub unusable: Vec<String>,
}

impl<A: Numbered> Answers<A> {
    pub fn of(runs: &[AgentRun]) -> Self {
        let mut out = Answers {
            by_question: BTreeMap::new(),
            unusable: Vec::new(),
        };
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
            match A::deserialize(item) {
                Ok(answer) => {
                    self.by_question.insert(answer.n(), answer);
                }
                Err(e) => self
                    .unusable
                    .push(format!("answer {} of {name} cannot be used: {e}", at + 1)),
            }
        }
    }
}
