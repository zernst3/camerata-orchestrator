//! Two ends of an app held against each other (#1776): the app and its server, the app and its
//! database. What one side writes has to fit what the other one has.
//!
//! Finding the differences is the work of each comparison. What happens to them then is the same
//! for all and stands here: a reviewer reads the code at both places again ([`look`]), code holds
//! its answer against what it really read ([`evidence`]), and what is confirmed becomes a row of
//! the report ([`rows`]). [`Ends`] is what a comparison says about itself. Its first user is
//! [`crate::app_server`].
//!
//! A difference counts only when the reviewer says so and its answer rests on the code. Everything
//! else stays open with its reason.

pub mod answers;
pub mod evidence;
pub(crate) mod in_scan;
pub(crate) mod rows;
pub mod sheet;
pub mod spelling;

use camerata_api_types::app_server::{ComparedWith, Place};

use crate::ai_audit::agent_finder::reply::Problem;
use crate::ai_audit::agent_finder::room::Room;
use crate::ai_audit::agent_finder::AgentRun;
use sheet::{Reported, Sheet};
use spelling::{Held, Spelled};

/// How many differences one call of the reviewer is given.
pub const PER_SHEET: usize = 20;

/// The names of a comparison in the run: in its checkpoint, its costs and its lists.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    /// The rule a difference falls under.
    pub rule: &'static str,
    /// The checkpoint of the second look. A resume finds its stored answers under it.
    pub checkpoint: &'static str,
    /// What the app is compared with, as in "the app compared with its server".
    pub with: &'static str,
    pub brief: &'static str,
    /// The stage of the ledger that counts the new rows, and what it says of them.
    pub stage: &'static str,
    pub added: &'static str,
    /// What the row about names in two spellings says of their cause.
    pub one_cause: &'static str,
}

/// A comparison of two ends, as the steps after it need it.
pub(crate) trait Ends: Sync {
    const STEP: Step;
    type Difference: Clone + Sync;
    type Question: Sync;

    fn code(&self) -> &[RepoCode];

    /// What seems to differ, in the order of the comparison.
    fn differences(&self) -> &[Self::Difference];

    /// Where the app writes it.
    fn place(d: &Self::Difference) -> (&str, &Place);

    /// The questions for the differences at `these` places.
    fn sheet(&self, these: &[usize], known: &[Reported]) -> Sheet<Self::Question>;

    /// The difference a question is about, by its place, and the reported problems it offers.
    fn asked(question: &Self::Question) -> (usize, &[u32]);

    /// What the answers still lack, in words for the reviewer.
    fn lacking(&self, sheet: &Sheet<Self::Question>, room: &Room, runs: &[AgentRun])
        -> Vec<String>;

    /// What each question of the sheet came to.
    fn settle(
        &mut self,
        sheet: &Sheet<Self::Question>,
        room: &Room,
        runs: &[AgentRun],
    ) -> Vec<(usize, Ended<Self::Difference>)>;

    /// Whether a reported row stands where the difference is.
    fn is_at_its_place(&self, row: &Reported, d: &Self::Difference) -> bool;

    /// Whether two differences are one problem that shows in two places.
    fn is_one_problem(a: &Self::Difference, b: &Self::Difference) -> bool;

    /// The other end: a server or a database, by the name it keeps from run to run.
    fn other_end(d: &Self::Difference) -> String;

    /// What kind of name differs. All names of one kind that only their spelling sets apart between
    /// an app and one other end are one row.
    fn kind(d: &Self::Difference) -> &'static str;

    /// Where such a name is asked for, and both ways to write it.
    fn spelled(d: &Self::Difference) -> Spelled;

    /// The checks that settle such differences.
    fn check(all: &[&Self::Difference]) -> String;

    /// What the report calls it.
    fn title(one: &Confirmed<Self::Difference>) -> &'static str;

    /// The other end, for the row.
    fn other_place(d: &Self::Difference) -> Option<ComparedWith>;

    /// The text of the row. It stands at `line`, which holds `code`.
    fn problem(n: u32, one: &Confirmed<Self::Difference>, line: usize, code: String) -> Problem;
}

/// A difference both the comparison and the reviewer show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed<D> {
    pub difference: D,
    /// `critical`, `high`, `medium` or `low`.
    pub severity: String,
    /// The number of the reported problem that the reviewer says is this one. It only links the two.
    pub covered_by: Option<u32>,
    /// Where the app reads the name the other side does not give, when that is known: the call
    /// often stands in another file, and the reader has to look here.
    pub read_at: Option<Place>,
    /// Set when only the spelling differs: a person decides.
    pub held: Option<Held>,
    /// Set when the files prove the difference and the reviewer reads it the other way: what it
    /// said, and where. A person decides.
    pub disagrees: Option<String>,
}

/// How one difference ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended<D> {
    Confirmed(Box<Confirmed<D>>),
    /// The code agrees; the reviewer's words.
    Agrees(String),
    /// Nobody confirmed it, and why.
    Open(String),
}

/// Why nobody confirmed a difference, whatever is compared. The words follow "not confirmed:".
pub mod reasons {
    pub const DID_NOT_RUN: &str = "the check of this difference did not run";
    pub const FAILED: &str = "the check of this difference failed";
    pub const REFUSED_AGAIN: &str =
        "the model refused to check this difference, and refused again \
                                     when the inspection was resumed";
    pub const FAILED_AGAIN: &str =
        "the check of this difference failed, and failed again when the \
                                    inspection was resumed";
    pub const NO_RULE: &str = "the rule is not part of the inspection of this repository";
    pub const CONTRADICTS_ITSELF: &str =
        "the reviewer's answer does not follow from what it read in the code";
    pub const COULD_NOT_TELL: &str = "the reviewer could not tell from the code";
}

/// The end of a sentence about differences that nobody confirmed: why a resume does not help. Empty
/// when no check was given up.
pub fn given_up<'a>(whys: impl IntoIterator<Item = &'a str>) -> &'static str {
    let mut words = "";
    for why in whys {
        match why {
            reasons::REFUSED_AGAIN => {
                return ", because the model refused the check, also when the inspection was resumed"
            }
            reasons::FAILED_AGAIN => {
                words = ", because the check failed, also when the inspection was resumed"
            }
            _ => {}
        }
    }
    words
}

/// The severity the reviewer gives. With a `doubt` it is at most `medium`.
pub fn severity(given: Option<&str>, doubt: bool) -> String {
    let given = given.unwrap_or("").trim().to_ascii_lowercase();
    match given.as_str() {
        "critical" | "high" if doubt => "medium".to_string(),
        "critical" | "high" | "medium" | "low" => given,
        _ => "medium".to_string(),
    }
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

    pub fn text_of(&self, path: &str) -> Option<&str> {
        let mut files = self.files.iter();
        files.find(|(p, _)| p == path).map(|(_, t)| t.as_str())
    }
}

/// The files of every repository as the reviewer's room holds them.
pub fn room_files(code: &[RepoCode]) -> Vec<(String, String)> {
    code.iter()
        .flat_map(|r| r.files.iter().map(|(p, t)| (r.in_room(p), t.clone())))
        .collect()
}

/// The repository and the path a path of the reviewer's room stands for.
pub fn out_of_room<'a, 'p>(code: &'a [RepoCode], path: &'p str) -> Option<(&'a RepoCode, &'p str)> {
    code.iter().find_map(|c| {
        let own = path.strip_prefix(&c.folder)?.strip_prefix('/')?;
        Some((c, own))
    })
}

#[cfg(test)]
mod tests;
