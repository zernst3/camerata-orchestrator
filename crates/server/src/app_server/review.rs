//! The second look (#1776): before a difference between the lists is a problem, a reviewer opens
//! the code at both places, writes down what it reads there itself and answers.
//!
//! The lists are not shown to it, only the code and a question. Code then holds the answer
//! against the run's trace ([`evidence`]) and compares what the reviewer read instead of what the
//! lists say ([`settle`]). A difference counts only when that comparison shows it again and the
//! reviewer says so too. Everything else ends as "not compared" with its reason.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{
    Base, Comparison, Difference, Entry, Place, RepoLists, Saved, SecondLook, What,
};

pub mod answers;
mod evidence;
mod settle;
pub mod sheet;
pub mod spelling;

use answers::Answers;
use sheet::Sheet;
use spelling::Held;

use super::fit::Parts;
use super::rewrites::{self, lead, Leads};
use super::target;

use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;

/// How many differences one call of the reviewer is given.
pub const PER_SHEET: usize = 20;

/// Why a difference stays open. The words follow "not compared:".
pub mod reasons {
    pub const DID_NOT_RUN: &str = "the check of this difference did not run";
    pub const NO_RULE: &str = "the rule is not part of the inspection of this repository";
    pub const CONTRADICTS_ITSELF: &str =
        "the reviewer's answer does not follow from what it read in the code";
    pub const ANOTHER_DIFFERENCE: &str =
        "the reviewer read other code than the lists show, and what that gives was not checked";
    pub const OTHER_ADDRESS: &str =
        "the reviewer names an address that the lines it read do not show";
    pub const ANOTHER_HOST: &str =
        "the reviewer reads that the host the call names is not the inspected server";
    pub const HOST_NOT_CLEAR: &str =
        "the code does not show whether the host the call names is the inspected server";
    pub const COULD_NOT_TELL: &str = "the reviewer could not tell from the code";
    /// The place the reviewer names follows.
    pub const SPELLING: &str =
        "the two sides only spell a name differently, and the reviewer read the line that changes it";
}

/// Words of a model for the operator: on one line, without signs a terminal acts on, and with a
/// secret value they quote replaced.
pub fn own_words(text: &str) -> String {
    let shown: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut words = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::onboard::redact::redact_string(&mut words);
    words
}

/// The code of one repository of the run.
pub struct RepoCode {
    pub repo: String,
    /// As a model sees it: secret values replaced, lines unchanged.
    pub files: Vec<(String, String)>,
    /// The folder it stands in while the reviewer reads.
    pub folder: String,
}

impl RepoCode {
    /// The repositories in the order of their names, each in a folder of its own.
    pub fn of_run(repos: impl IntoIterator<Item = (String, Vec<(String, String)>)>) -> Vec<Self> {
        let mut repos: Vec<_> = repos.into_iter().collect();
        repos.sort_by(|a, b| a.0.cmp(&b.0));
        repos
            .into_iter()
            .enumerate()
            .map(|(at, (repo, mut files))| {
                files.sort_by(|a, b| a.0.cmp(&b.0));
                let name = repo.trim_end_matches(['/', '\\']);
                let name: String = name
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(name)
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect();
                RepoCode {
                    folder: format!("{}-{}", at + 1, name.to_ascii_lowercase()),
                    repo,
                    files,
                }
            })
            .collect()
    }

    /// The path of one of its files in the reviewer's room.
    pub fn in_room(&self, path: &str) -> String {
        format!("{}/{path}", self.folder)
    }
}

/// The files of every repository as the reviewer's room holds them.
pub fn room_files(code: &[RepoCode]) -> Vec<(String, String)> {
    code.iter()
        .flat_map(|r| r.files.iter().map(|(p, t)| (r.in_room(p), t.clone())))
        .collect()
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

/// A difference both the comparison and the reviewer show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    pub difference: Difference,
    /// `critical`, `high`, `medium` or `low`.
    pub severity: String,
    /// The number of the reported problem that the reviewer says is this one. It only links the two.
    pub covered_by: Option<u32>,
    /// Where the app reads the name the server does not send, when that is known: the call often
    /// stands in another file, and the reader has to look here.
    pub read_at: Option<Place>,
    /// Set when only the spelling differs: a person decides.
    pub held: Option<Held>,
}

/// How one difference ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Confirmed(Box<Confirmed>),
    /// The code agrees; the reviewer's words.
    Agrees(String),
    /// Not compared, and why.
    Open(String),
}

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
                let read = |path: &str, line: usize| evidence::was_read(path, line, runs, sheet);
                let spelling = question.spelling.as_ref();
                let held = spelling.map(|s| s.held(answer, lists.code, read));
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
/// The confirmed ones come back with their place in that order, and nothing is lost: what stays
/// open moves to what was not compared.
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
            Ended::Agrees(why) => look
                .agree
                .push(camerata_api_types::app_server::Agrees { difference, why }),
            Ended::Open(reason) => {
                look.left_open += 1;
                leave_open(done, &difference, reason);
            }
        }
    }
    look.corrected.sort();
    look.corrected.dedup();
    done.second_look = Some(look);
    confirmed
}

fn leave_open(done: &mut Comparison, difference: &Difference, reason: String) {
    let left = camerata_api_types::app_server::NotCompared {
        repo: difference.repo.clone(),
        place: difference.place.clone(),
        reason,
    };
    if matches!(difference.what, What::MissingAddress | What::WrongMethod) {
        done.compared = done.compared.saturating_sub(1);
        done.not_compared.push(left);
        return;
    }
    let mut open = done.fields_not_compared.iter_mut();
    match open.find(|o| (&o.repo, &o.place) == (&left.repo, &left.place)) {
        Some(there) if there.reason.contains(&left.reason) => {}
        Some(there) => there.reason = format!("{}; {}", there.reason, left.reason),
        None => {
            done.fields_compared = done.fields_compared.saturating_sub(1);
            done.fields_not_compared.push(left);
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
