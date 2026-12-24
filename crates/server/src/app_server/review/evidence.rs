//! Whether an answer rests on the code: the run's trace must show that the reviewer read both
//! places, and that it searched every server before it says that none has an address.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use camerata_api_types::app_server::{Shown, What};

use super::answers::{Answer, Answers, Host, ServerRead, Verdict};
use super::sheet::{Question, Sheet, SHEET_PATH};
use super::{own_words, reasons, Lists, RepoCode};
use crate::ai_audit::agent_finder::room::{Room, MAX_GREP_HITS};
use crate::ai_audit::agent_finder::{AgentRun, ToolEvent};
use crate::app_server::address;
use crate::app_server::fit::says_nothing;
use crate::app_server::servers::{servers, Server};

/// The shortest word a search of the server may rest on.
const MIN_WORD: usize = 3;

/// What an answer lacks.
pub struct Lacks {
    pub to_reviewer: String,
    /// Why the difference is not compared, when it stays that way.
    pub reason: String,
}

fn lacks(to_reviewer: impl Into<String>, reason: &str) -> Lacks {
    Lacks {
        to_reviewer: to_reviewer.into(),
        reason: reason.to_string(),
    }
}

const NO_ANSWER: &str = "the reviewer gave no answer that can be used";
const NOT_READ: &str = "the reviewer did not read the code at both places";
const NOT_SAID: &str = "the reviewer did not say what it read in the code at both places";
const NOT_SEARCHED: &str = "the reviewer did not search the server's code for the address";

/// The answer to `question` when it rests on the code.
pub fn check<'a>(
    question: &Question,
    answers: &'a Answers,
    lists: &Lists<'_>,
    room: &Room,
    runs: &[AgentRun],
    sheet: &Sheet,
) -> Result<&'a Answer, Lacks> {
    let Some(answer) = answers.by_question.get(&question.n) else {
        return Err(lacks("it has no answer.", NO_ANSWER));
    };
    if answer.why.trim().is_empty() {
        return Err(lacks("`why` is empty.", NO_ANSWER));
    }
    if answer.answer == Verdict::CannotTell {
        return Err(Lacks {
            // The reviewer has settled it as far as it can: this never asks again.
            to_reviewer: String::new(),
            reason: format!("{}: {}", reasons::COULD_NOT_TELL, own_words(&answer.why)),
        });
    }
    let read = |(path, lines): &(String, RangeInclusive<usize>)| -> Result<(), Lacks> {
        match first_not_read(path, lines, runs, sheet) {
            None => Ok(()),
            Some(line) => Err(lacks(
                format!("open {path} at line {line} and read the code there."),
                NOT_READ,
            )),
        }
    };
    read(&question.call)?;
    if let Some(there) = &question.server {
        read(there)?;
    }
    match &answer.server {
        Some(server) => {
            if !room.contains(&server.path) || server.line == 0 {
                return Err(lacks(
                    "`path` and `line` of `server` name no code of the room.",
                    NOT_SAID,
                ));
            }
            read(&(server.path.clone(), server.line..=server.last_line()))?;
        }
        // Without one the answer can only be that no address comes close.
        None if question.server.is_some() || answer.answer == Verdict::Agree => {
            return Err(lacks(
                "`server` is missing: write down the address of the server you read, also when it \
                 does not answer the call.",
                NOT_SAID,
            ));
        }
        None => {}
    }
    if question.names_a_host {
        let open = |reason: &str| Lacks {
            to_reviewer: String::new(),
            reason: reason.to_string(),
        };
        match answer.call.host {
            Some(Host::ThisServer) => {}
            Some(Host::Another) => return Err(open(reasons::ANOTHER_HOST)),
            Some(Host::CannotTell) => return Err(open(reasons::HOST_NOT_CLEAR)),
            None => {
                return Err(lacks(
                    "write down as `host` of the call whose server that host is.",
                    reasons::HOST_NOT_CLEAR,
                ))
            }
        }
    }
    if let Some(key) = missing_key(question.what, answer) {
        return Err(lacks(
            format!("write down what you read as {key}."),
            NOT_SAID,
        ));
    }
    if let (Some(spelling), Verdict::Differ) = (&question.spelling, answer.answer) {
        let read =
            |path: &str, line: usize| first_not_read(path, &(line..=line), runs, sheet).is_none();
        spelling
            .is_ruled_out(
                answer.spelling.as_ref(),
                &question.call,
                question.server.as_ref(),
                lists.code,
                read,
            )
            .map_err(|to_reviewer| lacks(to_reviewer, reasons::SPELLING))?;
    }
    if question.what == What::MissingAddress && answer.answer == Verdict::Differ {
        searched(answer, lists, room, runs)?;
    }
    Ok(answer)
}

/// The key the question is about and the answer leaves out.
fn missing_key(what: What, answer: &Answer) -> Option<&'static str> {
    let server = |key: fn(&ServerRead) -> bool| answer.server.as_ref().is_some_and(key);
    match what {
        What::MissingAddress | What::WrongMethod => None,
        What::NotSent if answer.call.sends.is_none() => Some("`sends` of the call"),
        What::NotSent if !server(|s| s.needs.is_some()) => Some("`needs` of the server"),
        What::NotGiven if answer.call.reads.is_none() => Some("`reads` of the call"),
        What::NotGiven if !server(|s| s.gives.is_some()) => Some("`gives` of the server"),
        What::NotSent | What::NotGiven => None,
    }
}

/// The first of the `lines` that no step of the run showed the reviewer, in the file itself or on
/// the sheet.
fn first_not_read(
    path: &str,
    lines: &RangeInclusive<usize>,
    runs: &[AgentRun],
    sheet: &Sheet,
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
        let mut shown = sheet.excerpts.iter();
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

/// Whether every server was searched for the address the reviewer read at the call. A server
/// writes an address in parts, so a search for a word of it is what finds it, not one for the
/// whole.
fn searched(
    answer: &Answer,
    lists: &Lists<'_>,
    room: &Room,
    runs: &[AgentRun],
) -> Result<(), Lacks> {
    let Shown::Shown(written) = &answer.call.address else {
        return Ok(());
    };
    let closest = answer.server.as_ref().and_then(|s| s.address.get());
    let words = telling_words(written, closest.map_or("", String::as_str));
    if words.is_empty() {
        return Ok(());
    }
    let searches: Vec<(&str, Option<&str>)> = runs
        .iter()
        .flat_map(|run| &run.trace)
        .filter_map(|event| match event {
            ToolEvent::Grep { pattern, within } => Some((pattern.as_str(), within.as_deref())),
            _ => None,
        })
        .collect();
    for server in servers(lists.repos) {
        let Some(code) = lists.code_of(server.repo) else {
            continue;
        };
        let owed = files_with_addresses(&server, code);
        let proves = |(pattern, within): &(&str, Option<&str>)| {
            finds_a_word(pattern, &words)
                && covers(room, *within, &owed)
                && room
                    .grep(pattern, *within)
                    .is_ok_and(|hits| hits.len() < MAX_GREP_HITS)
        };
        if !searches.iter().any(proves) {
            return Err(lacks(
                format!(
                    "search all files under {}/ for a word of the address, such as `{}`, in one \
                     search whose result is not cut off, and answer again.",
                    code.folder, words[0]
                ),
                NOT_SEARCHED,
            ));
        }
    }
    Ok(())
}

/// The words of `written` that tell it apart: the ones the closest address lacks, else all that
/// say something. The longest first.
fn telling_words(written: &str, closest: &str) -> Vec<String> {
    let normal = |text: &str| address::normal(text).unwrap_or_default();
    let (written, closest) = (normal(written), normal(closest));
    let there: BTreeSet<&str> = address::words(&closest).collect();
    let all: Vec<&str> = address::words(&written)
        .filter(|w| w.chars().count() >= MIN_WORD && !says_nothing(w))
        .collect();
    let own: Vec<&str> = all
        .iter()
        .filter(|w| !there.contains(*w))
        .copied()
        .collect();
    let mut words = if own.is_empty() { all } else { own };
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    words.into_iter().map(str::to_string).collect()
}

/// Whether a search for `pattern` finds a line that writes one of the `words`, and not just any
/// line.
fn finds_a_word(pattern: &str, words: &[String]) -> bool {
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

/// The files of a server where an address may be written: the ones of the kinds its known
/// addresses stand in.
fn files_with_addresses(server: &Server<'_>, code: &RepoCode) -> Vec<String> {
    fn kind(path: &str) -> &str {
        let name = path.rsplit('/').next().unwrap_or(path);
        name.rsplit_once('.').map_or("", |(_, kind)| kind)
    }
    let kinds: BTreeSet<&str> = server
        .answers
        .iter()
        .map(|a| kind(&a.route.place.path))
        .collect();
    code.files
        .iter()
        .filter(|(path, _)| kinds.contains(kind(path)))
        .map(|(path, _)| code.in_room(path))
        .collect()
}

fn covers(room: &Room, within: Option<&str>, owed: &[String]) -> bool {
    let Some(within) = within else {
        return true;
    };
    let read: BTreeSet<String> = room.glob(within).into_iter().collect();
    owed.iter().all(|path| read.contains(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_counts_only_for_a_word_that_tells_the_address_apart() {
        let words = telling_words("/api/invoices/{}/remind", "/api/invoices/{}");
        assert_eq!(words, ["remind"]);
        for good in ["remind", "/remind", r"['\x22]/?remind", "(?i)Remind|foo"] {
            assert!(finds_a_word(good, &words), "{good}");
        }
        for bad in ["invoices", ".", "/", "invoices/.*/remind", "router", "("] {
            assert!(!finds_a_word(bad, &words), "{bad}");
        }
        // Every word is known, only their order is not: any of them may find it.
        let words = telling_words("/orders/{}/invoices", "/invoices/{}/orders");
        assert_eq!(words, ["invoices", "orders"]);
    }
}
