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

impl Supplier {
    /// Whether something in between makes sure that the value is a right one. A login doesn't: a
    /// user who is logged in can still send anything.
    pub fn is_checked(&self) -> bool {
        self.between
            .iter()
            .any(|b| matches!(b.kind, BarrierKind::Check | BarrierKind::Signature))
    }
}

/// A place that has the name and supplies nothing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PassedOver {
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub why: String,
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

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    pub n: u32,
    /// The value that was followed.
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub reached_by: Vec<Hop>,
    #[serde(default)]
    pub suppliers: Vec<Supplier>,
    #[serde(default)]
    pub not_suppliers: Vec<PassedOver>,
    #[serde(default)]
    pub others_can_send: YesNo,
    pub answer: Verdict,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub to_check: Option<ToCheck>,
}

impl Numbered for Answer {
    fn n(&self) -> u32 {
        self.n
    }
}
