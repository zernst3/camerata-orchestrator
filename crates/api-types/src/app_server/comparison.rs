//! What comparing the calls with the addresses gave (#1776), as an inspection saves it.

use super::{MapCheck, Place, FORMAT};
use serde::{Deserialize, Serialize};

/// What comparing the calls with the addresses gave.
///
/// No call is lost: `calls` is `compared` and `outside` and the length of `not_compared` together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub format: u32,
    /// The calls in the lists.
    pub calls: usize,
    /// The calls that were compared with a server.
    pub compared: usize,
    /// The calls to an address outside the app.
    pub outside: usize,
    /// The calls that could not be compared, each with its reason.
    pub not_compared: Vec<NotCompared>,
    /// The compared calls whose names were all compared too.
    pub fields_compared: usize,
    /// The compared calls with names that could not be compared, each once with its reasons.
    pub fields_not_compared: Vec<NotCompared>,
    /// Where the two sides differ. With a [`SecondLook`] these are the ones it confirmed.
    pub differences: Vec<Difference>,
    /// What reading the code at both places again gave. `None` when nobody read it again: then no
    /// difference is confirmed and none is a problem of the report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_look: Option<SecondLook>,
    /// The lists held against the map that code reads by itself, for the operator. `None` when it
    /// was not done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_check: Option<MapCheck>,
}

/// What the reviewer found when it read the code of each difference again, without the lists.
///
/// `asked` is the confirmed differences, `agree` and `left_open` together. A confirmed difference
/// has a row of its own or stands in `already_reported`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SecondLook {
    /// The differences the lists showed.
    pub asked: usize,
    /// The ones where the reviewer read code that agrees.
    pub agree: Vec<Agrees>,
    /// How many stay open. A report from before `not_confirmed` has only this number.
    pub left_open: usize,
    /// The ones that stay open, with all that the comparison found out. Both sides were compared,
    /// so they are never among the calls that could not be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_confirmed: Vec<NotConfirmed>,
    /// The entries of the lists that say something else than the reviewer read.
    pub corrected: Vec<Corrected>,
    /// The confirmed differences whose row stands on the same line for the same problem: two calls
    /// written on one line. Nothing else takes the row of a difference away.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub already_reported: Vec<AlreadyReported>,
}

/// A confirmed difference and the row of the report that stands for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlreadyReported {
    pub difference: Difference,
    pub row: ReportRow,
}

/// A row of the report, by where it stands and what it is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportRow {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub title: String,
}

/// A difference of the lists that the code does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agrees {
    pub difference: Difference,
    /// The reviewer's words.
    pub why: String,
}

/// A difference that the comparison shows and no reviewer confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotConfirmed {
    pub difference: Difference,
    /// Why nobody confirmed it.
    pub why: String,
}

/// An entry of a list that was corrected for one comparison. The list itself stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Corrected {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    /// `call` or `route`.
    pub kind: String,
    /// The keys that were wrong. Empty for an entry the list did not hold at all.
    pub keys: Vec<String>,
}

impl Default for Comparison {
    fn default() -> Self {
        Comparison {
            format: FORMAT,
            calls: 0,
            compared: 0,
            outside: 0,
            not_compared: Vec::new(),
            fields_compared: 0,
            fields_not_compared: Vec::new(),
            differences: Vec::new(),
            second_look: None,
            map_check: None,
        }
    }
}

/// A call that could not be compared, or not all of its names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NotCompared {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    /// In plain words.
    pub reason: String,
}

/// One place where the app and its server do not agree. The first ones count most.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub what: What,
    /// The repository of the call.
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    /// The method of the call. `None` when the code does not show it.
    pub method: Option<String>,
    /// The address of the call.
    pub address: String,
    /// The repository of the server.
    pub server: String,
    /// The address on the server the call was compared with. For a missing address the closest
    /// one, `None` when none is close.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compared_with: Option<ServerPlace>,
    /// The methods the server answers there, or the names that one side lacks.
    #[serde(default)]
    pub names: Vec<String>,
    /// How the other side writes `names`, one for one, when they differ only in their spelling
    /// (`due_date` and `dueDate`): something in between may change them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_spelling: Vec<String>,
    /// Which of `names` the other side has at another level (`items` and `data.items`), and where.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_level: Vec<OtherLevel>,
    /// Set when the places in `other_level` are certain to hold the values that are meant: the
    /// whole answer or request stands at another level.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_moved: bool,
    /// Set when the code does not show which server answers and the other calls showed it: how
    /// many of them fit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked_out_from: Option<usize>,
}

/// A name that one side wants and the other side has somewhere else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherLevel {
    pub name: String,
    /// The places on the other side that end in the name, or lead to it without its first parts.
    pub at: Vec<String>,
    /// Set when `at` is the one name the other side has, and nothing shows what is inside it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inside_not_shown: bool,
}

/// What differs, in the order the differences are looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// The server has no such address.
    MissingAddress,
    /// The server has the address and answers other methods there.
    WrongMethod,
    /// The app leaves out names the server refuses the request without.
    NotSent,
    /// The app reads names the server does not send.
    NotGiven,
}

/// A place on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerPlace {
    #[serde(flatten)]
    pub place: Place,
    /// The method there. `None` when the code does not show it.
    pub method: Option<String>,
    /// The whole address there, with its prefix.
    pub address: String,
}
