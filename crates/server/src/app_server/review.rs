//! The second look (#1776): before a difference between the lists is a problem, a reviewer opens
//! the code at both places, writes down what it reads there itself and answers.
//!
//! The lists are not shown to it, only the code and a question. Code then holds the answer
//! against the run's trace ([`evidence`]) and compares what the reviewer read instead of what the
//! lists say ([`settle`]). A difference counts only when that comparison shows it again and the
//! reviewer says so too. Everything else ends as "not confirmed" with its reason.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{
    Agrees, Base, Comparison, Difference, Entry, NotConfirmed, RepoLists, Saved, SecondLook,
};

pub mod answers;
mod evidence;
mod settle;
pub mod sheet;
pub mod spelling;

use answers::Answers;
use sheet::Sheet;

use super::fit::Parts;
use super::rewrites::{self, lead, Leads};
use super::target;

use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;
use crate::two_ends::evidence::was_read;
pub use crate::two_ends::{own_words, room_files, RepoCode};

/// Why nobody confirmed a difference. The words follow "not confirmed:".
pub mod reasons {
    pub use crate::two_ends::reasons::*;

    pub const ANOTHER_DIFFERENCE: &str =
        "the reviewer read other code than the lists show, and what that gives was not checked";
    pub const OTHER_ADDRESS: &str =
        "the reviewer names an address that the lines it read do not show";
    pub const ANOTHER_HOST: &str =
        "the reviewer reads that the host the call names is not the inspected server";
    pub const HOST_NOT_CLEAR: &str =
        "the code does not show whether the host the call names is the inspected server";
}

/// The lists and the code that a difference is held against.
pub struct Lists<'a> {
    pub repos: &'a BTreeMap<String, Saved<RepoLists>>,
    pub code: &'a [RepoCode],
}

impl Lists<'_> {
    pub fn code_of(&self, repo: &str) -> Option<&RepoCode> {
        self.code.iter().find(|c| c.repo == repo)
    }

    /// The full host the call of a difference goes to, when the code names one that is not a
    /// machine of the team: it may be somebody else's.
    pub fn host_of(&self, difference: &Difference) -> Option<String> {
        let lists = self.repos.get(&difference.repo).and_then(Saved::read)?;
        let call = lists.entries.iter().find_map(|entry| match entry {
            Entry::Call(call)
                if call.place == difference.place
                    && call.address.get() == Some(&difference.address) =>
            {
                Some(call)
            }
            _ => None,
        })?;
        let (rules, _) = rewrites::rules(lists);
        let base = match lead(&rules, &Parts::of(&difference.address)) {
            Leads::To { base, .. } if call.base == Base::SameOrigin => base,
            _ => &call.base,
        };
        match base {
            Base::Host(host) if !target::inside(host) => Some(host.clone()),
            _ => None,
        }
    }
}

pub type Confirmed = crate::two_ends::Confirmed<Difference>;
pub type Ended = crate::two_ends::Ended<Difference>;

/// What the answers still lack, in words for the reviewer. Empty when every question is settled as
/// far as the reviewer can settle it.
pub fn lacking(sheet: &Sheet, lists: &Lists<'_>, room: &Room, runs: &[AgentRun]) -> Vec<String> {
    let answers = Answers::of(runs);
    let mut out: Vec<String> = answers.unusable.clone();
    for question in &sheet.questions {
        let Err(why) = evidence::check(question, &answers, lists, room, runs, sheet) else {
            continue;
        };
        if !why.to_reviewer.is_empty() {
            out.push(format!("Question {}: {}", question.n, why.to_reviewer));
        }
    }
    out
}

/// Settle the questions of a sheet: what each came to, and the entries that were corrected.
pub fn settle(
    sheet: &Sheet,
    lists: &Lists<'_>,
    first: &Comparison,
    room: &Room,
    runs: &[AgentRun],
    look: &mut SecondLook,
) -> Vec<(usize, Ended)> {
    let answers = Answers::of(runs);
    let one = |question: &sheet::Question| {
        let difference = &first.differences[question.difference];
        match evidence::check(question, &answers, lists, room, runs, sheet) {
            Ok(answer) => {
                let read = |path: &str, line: usize| was_read(path, line, runs, &sheet.excerpts);
                let spelling = question.spelling.as_ref();
                let held = spelling.map(|s| s.held(answer.spelling.as_ref(), lists.code, read));
                settle::settle(difference, answer, held, lists, first, &mut look.corrected)
            }
            Err(why) => Ended::Open(why.reason),
        }
    };
    let ended: Vec<Ended> = sheet.questions.iter().map(one).collect();
    let at = sheet.questions.iter().map(|q| q.difference);
    at.zip(ended).collect()
}

/// Put how each difference ended into the comparison. `ended` is in the order of its differences.
/// The confirmed ones come back with their place in that order, and nothing is lost: what nobody
/// confirmed is kept whole, with why.
pub fn apply(
    done: &mut Comparison,
    ended: Vec<Ended>,
    mut look: SecondLook,
) -> Vec<(usize, Confirmed)> {
    let differences = std::mem::take(&mut done.differences);
    look.asked = differences.len();
    let mut confirmed = Vec::new();
    for (at, (difference, ended)) in differences.into_iter().zip(ended).enumerate() {
        match ended {
            Ended::Confirmed(one) => {
                done.differences.push(one.difference.clone());
                confirmed.push((at, *one));
            }
            Ended::Agrees(why) => look.agree.push(Agrees { difference, why }),
            Ended::Open(why) => look.not_confirmed.push(NotConfirmed { difference, why }),
        }
    }
    look.left_open = look.not_confirmed.len();
    look.corrected.sort();
    look.corrected.dedup();
    done.second_look = Some(look);
    confirmed
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
