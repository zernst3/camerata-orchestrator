//! What the readers could not follow, as questions for a reviewer: one for each cause, however
//! many tools it leaves open. The answers come back in the common form, so [`compare`] weighs
//! them like everything else.
//!
//! This makes the question and takes the answer. It calls no model: that belongs in the agent
//! layer. An answer counts for a tool only when its lines hold ([`lines`]): the picked line has
//! the tool's name and leads to code, the called line calls it, and each field stands on the line
//! given for it. Otherwise the tool stays open. A tool that nothing runs, says the reviewer, goes
//! to a person ([`apply`]).
//!
//! [`compare`]: super::compare

pub mod answer;
pub mod apply;
mod lines;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::compare::Compared;
use super::form::ToolEnds;
use crate::client_server::Place;

/// The places named in one question.
const MAX_PLACES: usize = 5;

/// One cause, and what it leaves open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub reason: String,
    pub places: BTreeSet<Place>,
    /// Names of the tools that this leaves open.
    pub tools: BTreeSet<String>,
    /// Tools may be described here that the readers did not see.
    pub finds_tools: bool,
    /// The readers do not know every field the model is told about.
    pub asks_told: bool,
}

/// The questions about one repository. What was understood in full is not asked about, a likely
/// fault included.
pub fn questions(ends: &ToolEnds, found: &Compared) -> Vec<Question> {
    let mut by_cause: BTreeMap<&str, Question> = BTreeMap::new();
    for open in &found.not_compared {
        let Some(stuck) = &open.stuck else {
            continue;
        };
        let question = by_cause.entry(&stuck.reason).or_insert_with(|| Question {
            reason: stuck.reason.clone(),
            places: BTreeSet::new(),
            tools: BTreeSet::new(),
            finds_tools: false,
            asks_told: false,
        });
        question.places.insert(stuck.place.clone());
        question.tools.insert(open.tool.clone());
        let is_damaged = |file: &str| ends.unread.iter().any(|u| u.place.file == file);
        question.asks_told |= ends
            .described
            .iter()
            .filter(|d| d.name == open.tool)
            .any(|d| d.changed.is_some() || !d.fields.whole || is_damaged(&d.place.file));
    }
    let mut questions: Vec<Question> = by_cause.into_values().collect();
    // Every part that was not read is one cause: tools may be missing.
    if !ends.unread.is_empty() {
        let reasons: BTreeSet<&str> = ends.unread.iter().map(|u| u.reason.as_str()).collect();
        let (same, others): (Vec<_>, Vec<_>) = questions
            .into_iter()
            .partition(|q| reasons.contains(q.reason.as_str()));
        questions = others;
        questions.push(Question {
            reason: reasons.into_iter().collect::<Vec<_>>().join("; "),
            places: ends.unread.iter().map(|u| u.place.clone()).collect(),
            tools: same.into_iter().flat_map(|q| q.tools).collect(),
            finds_tools: true,
            asks_told: true,
        });
    }
    questions
}

impl Question {
    /// The exact text a reviewer gets, beside the files.
    pub fn text(&self, ends: &ToolEnds) -> String {
        let mut text = String::from(INTRO);
        let places = self.places.iter().take(MAX_PLACES);
        let places: Vec<String> = places.map(|p| format!("{}:{}", p.file, p.line)).collect();
        let _ = writeln!(text, "Stuck on: {}", self.reason);
        let _ = writeln!(text, "At: {}", places.join(", "));
        let tools: Vec<String> = self.tools.iter().map(|name| named(ends, name)).collect();
        if !tools.is_empty() {
            let _ = writeln!(text, "Tools: {}", tools.join(", "));
        }
        if self.finds_tools {
            text.push_str(FIND);
        }
        text.push_str(FORM);
        if self.asks_told {
            text.push_str(TOLD);
        }
        text.push_str(RUN);
        if self.asks_told {
            text.push_str(TOLD_RULES);
        }
        text.push_str(RUN_RULES);
        text
    }
}

fn named(ends: &ToolEnds, name: &str) -> String {
    let place = ends.described.iter().find(|d| d.name == name);
    place.map_or(format!("`{name}`"), |d| {
        format!("`{name}` ({}:{})", d.place.file, d.place.line)
    })
}

const INTRO: &str = "\
Some code of this app tells an AI model which tools it has: a name and the fields the model fills
in. Other code runs a tool when the model asks for it. A program compared the two and got stuck.
Read the files and say what the code does. Do not say whether it is right, and do not guess.

";
const FIND: &str = "\
Find every tool that a model is told about in the files with these places, and answer for each.
";
const FORM: &str = "
Write one block for each tool and nothing else:

TOOL <name>
";
const TOLD: &str = "\
SENT AS <the name the model sees> AT <file>:<line>
TOLD <field> <required or optional> AT <file>:<line>
";
const RUN: &str = "\
PICKED AT <file>:<line>
CALLED AT <file>:<line>
CONVERTED AT <file>:<line> FROM <name as the model gives it> TO <name the code gets>
READS <field> <needed or optional> AT <file>:<line>

with NOT CONVERTED in place of the CONVERTED lines when every name reaches the code as the model
gives it. Or, in place of PICKED and all lines after it, one of these lines:

NOTHING RUNS IT
CAN'T TELL <what is not shown>

";
const TOLD_RULES: &str = "\
- TOLD: one line for each field the model is told about, with every change the code makes to the
  description before it is sent.
";
const RUN_RULES: &str = "\
- PICKED: the line where this tool's own name stands and leads to its code: a comparison, a case, a
  table entry, the name in an object that also holds the code, or the function, class or file that
  is found by the name. It is not the line that looks up any tool by its name. For a tool that
  runs when no other name fits: the else, the default, or the line after the last branch.
- CALLED: the line that calls this tool's code. It can be the same line.
- CONVERTED: some code between the model and the tool's code may change the names of the fields,
  for example to camel case, or a class may give them names of its own. Give the line that calls
  it, once for each field of this tool that has another name after it, also when the code then
  reads the old name.
- READS: one line for each field the code takes from what the model gave, in every function it is
  handed to, also a field that the model is not told about. Give the line where the field's name
  stands, and the name exactly as it stands there. A value the app puts in itself is not one. A
  class or schema that only checks the fields reads none: give the line after it that takes the
  field.
- needed: without it the code fails or does the wrong thing. optional: the code has a default,
  checks for it, or reads it only where another field is missing.
- A list of rights, a label, a log line or a message for an unknown tool runs nothing.
- Each line must exist in the files as you give it.
";
