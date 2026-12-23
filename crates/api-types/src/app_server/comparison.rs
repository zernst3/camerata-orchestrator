//! What comparing the calls with the addresses gave (#1776), as an inspection saves it.

use super::{Place, FORMAT};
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
    /// Why names were left out, and at how many compared calls. A call counts once for each
    /// reason.
    pub fields_not_compared: Vec<Counted>,
    /// Where the two sides differ. Each is checked by the reviewer before it is a problem.
    pub differences: Vec<Difference>,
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
        }
    }
}

/// A call that could not be compared.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NotCompared {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    /// In plain words.
    pub reason: String,
}

/// How often a reason came up.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Counted {
    pub reason: String,
    pub count: usize,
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
    /// Set when the code does not show the server's address and the other calls showed which
    /// server it is: how many of them fit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked_out_from: Option<usize>,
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
