//! Whether an answer rests on the code: the run's trace must show that the reviewer read both
//! places, and that it searched every server before it says that none has an address.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use camerata_api_types::app_server::{Shown, What};

use super::answers::{Answer, Answers, Host, ServerRead, Verdict};
use super::sheet::{Question, Sheet};
use super::{own_words, reasons, Lists, RepoCode};
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;
use crate::app_server::address;
use crate::app_server::fit::says_nothing;
use crate::app_server::servers::{servers, Server};
use crate::two_ends::evidence::{self, lacks, Lacks, NOT_SAID, NO_ANSWER};

/// The shortest word a search of the server may rest on.
const MIN_WORD: usize = 3;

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
    let spelling = question.spelling.as_ref();
    if let Some(why) = spelling.and_then(|s| s.by_itself) {
        return Err(lacks("", why));
    }
    // Names that only their spelling sets apart are left to a person, whatever it can tell.
    if answer.answer == Verdict::CannotTell && spelling.is_none() {
        return Err(Lacks {
            // The reviewer has settled it as far as it can: this never asks again.
            to_reviewer: String::new(),
            reason: format!("{}: {}", reasons::COULD_NOT_TELL, own_words(&answer.why)),
        });
    }
    let read = |(path, lines): &(String, RangeInclusive<usize>)| {
        evidence::all_read(path, lines, runs, &sheet.excerpts)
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
    for server in servers(lists.repos) {
        let Some(code) = lists.code_of(server.repo) else {
            continue;
        };
        let owed = files_with_addresses(&server, code);
        if !evidence::searched(room, runs, &words, &owed) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::two_ends::evidence::finds_a_word;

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
