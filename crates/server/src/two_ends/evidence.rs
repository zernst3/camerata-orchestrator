//! Whether an answer rests on the code: the run's trace shows what the reviewer read and searched.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use super::sheet::{Excerpt, SHEET_PATH};
use crate::ai_audit::agent_finder::room::{Room, MAX_GREP_HITS};
use crate::ai_audit::agent_finder::{AgentRun, ToolEvent};

/// What an answer lacks.
pub struct Lacks {
    /// Empty when the reviewer has settled it as far as it can, so that it is not asked again.
    pub to_reviewer: String,
    /// Why the difference is not compared, when it stays that way.
    pub reason: String,
}

pub fn lacks(to_reviewer: impl Into<String>, reason: &str) -> Lacks {
    Lacks {
        to_reviewer: to_reviewer.into(),
        reason: reason.to_string(),
    }
}

pub const NO_ANSWER: &str = "the reviewer gave no answer that can be used";
pub const NOT_READ: &str = "the reviewer did not read the code at both places";
pub const NOT_SAID: &str = "the reviewer did not say what it read in the code at both places";

/// An error with the first of the `lines` that the reviewer did not read.
pub fn all_read(
    path: &str,
    lines: &RangeInclusive<usize>,
    runs: &[AgentRun],
    sheet: &[Excerpt],
) -> Result<(), Lacks> {
    match first_not_read(path, lines, runs, sheet) {
        None => Ok(()),
        Some(line) => Err(lacks(
            format!("open {path} at line {line} and read the code there."),
            NOT_READ,
        )),
    }
}

/// Whether a step of the run showed the reviewer this line.
pub fn was_read(path: &str, line: usize, runs: &[AgentRun], sheet: &[Excerpt]) -> bool {
    first_not_read(path, &(line..=line), runs, sheet).is_none()
}

/// The first of the `lines` that no step of the run showed the reviewer, in the file itself or on
/// the sheet.
fn first_not_read(
    path: &str,
    lines: &RangeInclusive<usize>,
    runs: &[AgentRun],
    sheet: &[Excerpt],
) -> Option<usize> {
    let whole = |of: &str| {
        let mut shown = runs.iter().flat_map(|r| &r.shown_in_full);
        shown.any(|p| plain(p) == of)
    };
    if whole(path) {
        return None;
    }
    let reads: Vec<(&str, usize, usize)> = runs
        .iter()
        .flat_map(|run| &run.trace)
        .filter_map(|event| match event {
            ToolEvent::Read {
                path,
                first_line,
                lines_returned,
                ..
            } => Some((plain(path), *first_line, first_line + lines_returned)),
            _ => None,
        })
        .collect();
    let read = |of: &str, line: usize| {
        let mut there = reads.iter().filter(|(p, _, _)| *p == of);
        there.any(|(_, from, end)| (*from..*end).contains(&line))
    };
    let on_sheet = |line: usize| {
        let mut shown = sheet.iter();
        shown.any(|e| {
            e.path == path
                && e.lines.contains(&line)
                && read(SHEET_PATH, e.at + line - e.lines.start())
        })
    };
    lines
        .clone()
        .find(|line| !read(path, *line) && !on_sheet(*line))
}

fn plain(path: &str) -> &str {
    path.trim_start_matches("./")
}

/// Whether one search of the run finds a line that writes one of the `words`, over all files of
/// `owed`, with a result that was not cut off.
pub fn searched(room: &Room, runs: &[AgentRun], words: &[String], owed: &[String]) -> bool {
    let mut events = runs.iter().flat_map(|run| &run.trace);
    events.any(|event| match event {
        ToolEvent::Grep { pattern, within } => {
            let within = within.as_deref();
            finds_a_word(pattern, words)
                && covers(room, within, owed)
                && room
                    .grep(pattern, within)
                    .is_ok_and(|hits| hits.len() < MAX_GREP_HITS)
        }
        _ => false,
    })
}

/// Whether a search for `pattern` finds a line that writes one of the `words`, and not just any
/// line.
pub(crate) fn finds_a_word(pattern: &str, words: &[String]) -> bool {
    let Ok(pattern) = regex::Regex::new(pattern) else {
        return false;
    };
    if pattern.is_match("('/zq')") {
        return false;
    }
    let forms = |w: &String| [format!("('/{w}')"), format!("(\"/{w}\")"), w.clone()];
    words
        .iter()
        .any(|w| forms(w).iter().any(|line| pattern.is_match(line)))
}

fn covers(room: &Room, within: Option<&str>, owed: &[String]) -> bool {
    let Some(within) = within else {
        return true;
    };
    let read: BTreeSet<String> = room.glob(within).into_iter().collect();
    owed.iter().all(|path| read.contains(path))
}
