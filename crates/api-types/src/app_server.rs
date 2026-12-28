//! The calls an app makes and the addresses a server answers, as an inspection saves them (#1776).
//!
//! The review agents write one entry for each call and each address, code checks every entry
//! against the file, and the two lists are compared, also when the app and its server are two
//! repositories. The design is `docs/design/2026-12-23_compare-app-and-server.md`.
//!
//! # Nothing is guessed
//!
//! What the code does not show is written out with a reason ([`Shown::NotShown`],
//! [`Base::NotShown`]) and never left empty: an empty list says "none", a missing key makes an
//! entry unusable.
//!
//! # Loading
//!
//! A saved block names its [`FORMAT`]. One this build does not know, or cannot read, stays as it
//! was saved ([`Saved::Other`]), so an old build never loses a report over it and never reads it
//! as an empty list.

mod comparison;
mod map_check;
pub use comparison::{
    Agrees, AlreadyReported, Comparison, Corrected, Difference, NotCompared, NotConfirmed,
    OtherLevel, ReportRow, SecondLook, ServerPlace, What,
};
pub use map_check::{Checked, MapCheck, ReadOnce, ReadTwice, Said};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

/// The format this build writes and reads.
pub const FORMAT: u32 = 1;

/// What an inspection saved about the calls and the addresses of its repositories.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AppServer {
    /// The lists of each repository. A repository that is not here gave none.
    #[serde(default)]
    pub repos: BTreeMap<String, Saved<RepoLists>>,
    /// What comparing the lists gave. `None` when they were not compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Saved<Comparison>>,
}

/// A saved block: read, or kept as it was because this build cannot read it.
#[derive(Debug, Clone, PartialEq)]
pub enum Saved<T> {
    Read(T),
    Other(serde_json::Value),
}

impl<T> Saved<T> {
    /// The block, when this build can read it.
    pub fn read(&self) -> Option<&T> {
        match self {
            Saved::Read(block) => Some(block),
            Saved::Other(_) => None,
        }
    }

    /// Why the block cannot be read, in plain words. `None` when it can.
    pub fn problem(&self) -> Option<&'static str> {
        let Saved::Other(raw) = self else {
            return None;
        };
        let format = raw.get("format").and_then(serde_json::Value::as_u64);
        Some(if format.is_some_and(|f| f > u64::from(FORMAT)) {
            "the list was saved by a newer version of Camerata"
        } else {
            "the saved list cannot be read"
        })
    }
}

impl<T: Serialize> Serialize for Saved<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Saved::Read(block) => block.serialize(serializer),
            Saved::Other(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Saved<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let known = raw.get("format").and_then(serde_json::Value::as_u64) == Some(FORMAT.into());
        Ok(match known.then(|| T::deserialize(&raw)) {
            Some(Ok(block)) => Saved::Read(block),
            _ => Saved::Other(raw),
        })
    }
}

/// The two lists of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoLists {
    pub format: u32,
    /// The commit the lists were read at. `None` when the inspection did not record one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub entries: Vec<Entry>,
    /// The entries that did not fit the code and were thrown out, by kind and reason.
    #[serde(default)]
    pub thrown_out: Vec<ThrownOut>,
    /// The parts of the repository that gave no list, or not a whole one.
    #[serde(default)]
    pub gaps: Vec<Gap>,
}

impl Default for RepoLists {
    fn default() -> Self {
        RepoLists {
            format: FORMAT,
            commit: None,
            entries: Vec::new(),
            thrown_out: Vec::new(),
            gaps: Vec::new(),
        }
    }
}

/// How many entries of one kind were thrown out for one reason.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThrownOut {
    /// `call`, `route`, `mount`, `rewrite`, or `entry` when the kind cannot be told.
    pub kind: String,
    pub reason: String,
    pub count: usize,
}

/// A part of the repository that gave no list, or not a whole one, and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Gap {
    pub part: String,
    pub reason: String,
    /// Only calls may be missing, and no address of a server: a client that a tool wrote.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_calls: bool,
}

/// One line of a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    /// The app calls an address.
    Call(Call),
    /// The server answers an address.
    Route(Route),
    /// The server puts a router that stands in another file under a prefix.
    Mount(Mount),
    /// A setting sends the requests to an address on to another one.
    Rewrite(Rewrite),
}

impl Entry {
    /// The word the entry's kind is written as.
    pub fn kind(&self) -> &'static str {
        match self {
            Entry::Call(_) => "call",
            Entry::Route(_) => "route",
            Entry::Mount(_) => "mount",
            Entry::Rewrite(_) => "rewrite",
        }
    }

    pub fn place(&self) -> &Place {
        match self {
            Entry::Call(call) => &call.place,
            Entry::Route(route) => &route.place,
            Entry::Mount(mount) => &mount.place,
            Entry::Rewrite(rewrite) => &rewrite.place,
        }
    }
}

/// The lines of an entry, 1-based, both ends included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Place {
    /// The path from the top of the repository.
    pub path: String,
    pub line: usize,
    pub end_line: usize,
}

/// A value the code shows, or the reason it does not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Shown<T> {
    NotShown { not_shown: String },
    Shown(T),
}

impl<T> Shown<T> {
    pub fn get(&self) -> Option<&T> {
        match self {
            Shown::Shown(value) => Some(value),
            Shown::NotShown { .. } => None,
        }
    }
}

/// A request the app sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    /// Upper case.
    pub method: Shown<String>,
    /// The path behind the base, with `{}` for each part only known while the app runs.
    pub address: Shown<String>,
    pub base: Base,
    #[serde(flatten)]
    pub place: Place,
    /// The names in the body and the query.
    pub sends: Shown<Fields>,
    /// The names the app reads from the answer.
    pub reads: Shown<Fields>,
}

/// Where a call's address starts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Base {
    /// The server the page itself came from.
    SameOrigin,
    /// A setting outside the code, by its name.
    Setting(String),
    /// A host the code names, with its scheme.
    Host(String),
    /// The reason the code does not show it.
    NotShown(String),
}

/// An address the server answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// Upper case, `*` for one that answers every method.
    pub method: Shown<String>,
    /// As the file writes it, with `{}` for one parameter, `{?}` for one that may be left out and
    /// `{*}` for everything below.
    pub address: Shown<String>,
    pub on: On,
    #[serde(flatten)]
    pub place: Place,
    /// The names the server refuses a request without.
    pub needs: Shown<Fields>,
    /// The names in the answer when all goes well.
    pub gives: Shown<Fields>,
}

/// What an address is written on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum On {
    /// The address is whole.
    Server,
    /// A router that another line puts under a prefix ([`Mount`]).
    Router,
}

/// A router put under a prefix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mount {
    /// The prefix, written like the address of a [`Route`].
    pub address: Shown<String>,
    /// The file the router stands in.
    pub file: Shown<String>,
    /// What it is put on: the server itself, or a router that another line puts in place.
    pub on: On,
    #[serde(flatten)]
    pub place: Place,
}

/// A rewrite or a proxy rule: whoever asks for `address` is answered from `to` behind `base`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rewrite {
    /// The addresses it takes, written like the address of a [`Route`].
    pub address: Shown<String>,
    /// Where it sends them.
    pub base: Base,
    /// The address there. A `{}` or `{*}` stands for what stood in `address`.
    pub to: Shown<String>,
    #[serde(flatten)]
    pub place: Place,
}

/// Names of fields. A name inside another is written with a dot (`invoice.due_on`), also when the
/// outer one is a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fields {
    pub names: Vec<String>,
    /// Whether these are all of them. `false`: there may be more.
    pub all: bool,
}

/// The second place of a problem that two places make together (#1776): the server's side of a call
/// that does not agree with it. It is shown beside the row's own place and never counted: the
/// problem is one row with one place and one fix.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ComparedWith {
    pub repo: String,
    pub path: String,
    pub line: usize,
}

impl ComparedWith {
    /// The line every output prints: `Compared with: acme/api / src/orders.js, line 12`.
    pub fn text(&self) -> String {
        format!(
            "Compared with: {} / {}, line {}",
            self.repo, self.path, self.line
        )
    }
}

#[cfg(test)]
mod tests;
