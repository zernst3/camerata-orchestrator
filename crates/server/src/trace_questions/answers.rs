//! What the agent writes about a question, read from the files it left.

use serde::Deserialize;

use crate::two_ends::answers::Numbered;

/// How the value gets from one piece of code to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Event,
    Queue,
    Job,
    Function,
    /// An address of a server, also of a webhook.
    Address,
    Table,
    /// Anything the code has no search for.
    #[serde(other)]
    Other,
}

impl By {
    /// The word for it in a sentence.
    pub fn word(self) -> &'static str {
        match self {
            By::Event => "event",
            By::Queue => "queue",
            By::Job => "job",
            By::Function => "function",
            By::Address => "address",
            By::Table => "table",
            By::Other => "way",
        }
    }
}

/// One step on the way back: the name the value arrives under.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Hop {
    pub kind: By,
    #[serde(default)]
    pub name: String,
}

/// Where a supplier has the value from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    /// A request from outside, before anybody checked it.
    Outside,
    /// What a user stored.
    UserData,
    OtherSystem,
    /// The app builds the value itself.
    App,
}

impl From {
    pub fn words(self) -> &'static str {
        match self {
            From::Outside => "from a request from outside",
            From::UserData => "from data a user stored",
            From::OtherSystem => "from another system",
            From::App => "from the app itself",
        }
    }
}

/// What stands between the source and the finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarrierKind {
    /// The code looks at the value and refuses a wrong one.
    Check,
    /// A signature or a shared key shows who sent it.
    Signature,
    /// Somebody has to be logged in. That says nothing about the value.
    Login,
    /// The value is stored in between, in a column whose type or constraint takes no wrong one.
    Column,
    #[serde(other)]
    Other,
}

/// Lines of a file, with the code that stands there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Quoted {
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub end_line: Option<usize>,
    #[serde(default)]
    pub quote: String,
}

impl Quoted {
    pub fn lines(&self) -> std::ops::RangeInclusive<usize> {
        self.line..=self.end_line.unwrap_or(self.line).max(self.line)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Barrier {
    pub kind: BarrierKind,
    #[serde(flatten)]
    pub at: Quoted,
}

/// One place that supplies the value.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Supplier {
    #[serde(flatten)]
    pub at: Quoted,
    pub from: From,
    /// Where it has the value from, in a few words.
    #[serde(default)]
    pub how: String,
    #[serde(default)]
    pub between: Vec<Barrier>,
}

/// A place that has the name and supplies nothing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PassedOver {
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NotThrough {
    pub name: String,
    #[serde(default)]
    pub why: String,
}

/// How a place whose file does not have the name the answer followed belongs to the answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Tie {
    /// The number of the place.
    pub place: u32,
    /// The name that stands at both ends, in the spelling of the place's file.
    pub name: String,
    /// Where it stands in the file of the place.
    pub line: usize,
    #[serde(default)]
    pub quote: String,
    /// Where it stands in the code the answer is about, when the answer quotes no such line yet.
    #[serde(default)]
    pub to: Option<Quoted>,
    #[serde(default)]
    pub how: String,
}

/// What a question asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asks {
    /// What a function does. Its definition answers that, whoever calls it.
    Code,
    /// Where a value comes from.
    #[default]
    #[serde(other)]
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YesNo {
    Yes,
    No,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Fault,
    NoFault,
    CannotTell,
}

/// One possible outcome of the check a person has to make.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Possible {
    pub when: String,
    #[serde(default)]
    pub because: String,
    /// `critical`, `high`, `medium`, `low` or `none`.
    pub severity: String,
}

/// What a person has to look at when the code doesn't say.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ToCheck {
    pub what: String,
    #[serde(rename = "where")]
    pub place: String,
    pub answers: Vec<Possible>,
}

/// What a lower rating rests on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Rating {
    /// What goes wrong by the finding's own words, copied from it.
    pub effect: String,
    /// The code that shows it can't happen.
    pub disproved_by: Quoted,
    /// What is still wrong without it.
    #[serde(default)]
    pub left: String,
    /// The sentence of the finding's rule that rates what is left.
    #[serde(default)]
    pub rule_says: String,
    /// A new headline, when the old one says the effect.
    #[serde(default)]
    pub title: Option<String>,
}

/// Another finding that says something else about the same value.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Disagrees {
    /// Its number on the sheet.
    pub finding: u32,
    #[serde(default)]
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    pub n: u32,
    /// The places of the question it is about. Empty is all that have no answer of their own.
    #[serde(default)]
    pub places: Vec<u32>,
    #[serde(default)]
    pub asks: Asks,
    /// For a question about what code does: the functions that show it.
    #[serde(default)]
    pub shown_by: Vec<Quoted>,
    /// For the places in files that do not have the first name of `reached_by`.
    #[serde(default)]
    pub ties: Vec<Tie>,
    /// The value that was followed.
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub reached_by: Vec<Hop>,
    #[serde(default)]
    pub suppliers: Vec<Supplier>,
    #[serde(default)]
    pub not_suppliers: Vec<PassedOver>,
    /// Names the reported file receives something under, and why the value does not come that way.
    #[serde(default)]
    pub not_through: Vec<NotThrough>,
    #[serde(default)]
    pub others_can_send: YesNo,
    pub answer: Verdict,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub severity: Option<String>,
    /// Why the finding may be rated lower than it is.
    #[serde(default)]
    pub rating: Option<Rating>,
    /// Sentences of the finding that are no longer right, copied from it.
    #[serde(default)]
    pub outdated: Vec<String>,
    #[serde(default)]
    pub to_check: Option<ToCheck>,
    /// The problem in one line, for a question that nobody reported as a problem yet.
    #[serde(default)]
    pub title: Option<String>,
    /// The number of the finding that already reports it.
    #[serde(default)]
    pub same_as: Option<u32>,
    #[serde(default)]
    pub disagrees: Vec<Disagrees>,
}

impl Answer {
    /// The code the answer rests on: the suppliers with what stands in between, and the functions.
    pub fn quoted(&self) -> impl Iterator<Item = &Quoted> {
        let suppliers = self.suppliers.iter().flat_map(|s| {
            let between = s.between.iter().map(|b| &b.at);
            std::iter::once(&s.at).chain(between)
        });
        suppliers.chain(&self.shown_by)
    }
}

/// More places than this no question has numbers for.
const MOST_PLACES: u32 = 1000;

impl Numbered for Answer {
    /// A question may have an answer for each place, so the first place is part of the number.
    fn n(&self) -> u32 {
        let first = self.places.iter().min().copied().unwrap_or(0);
        self.n
            .saturating_mul(MOST_PLACES)
            .saturating_add(first.min(MOST_PLACES - 1))
    }
}

/// The answer for one place of a question: the one that names the fewest places beside it. An
/// answer that names none is for every place without one of its own.
pub fn for_place<'a>(
    answers: impl Iterator<Item = &'a Answer>,
    n: u32,
    place: u32,
) -> Option<&'a Answer> {
    answers
        .filter(|a| a.n == n && (a.places.is_empty() || a.places.contains(&place)))
        .min_by_key(|a| match a.places.len() {
            0 => usize::MAX,
            named => named,
        })
}
