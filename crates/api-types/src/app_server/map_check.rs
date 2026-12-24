//! What the map that code reads by itself says of the lists the agents wrote (#1776). For the
//! operator only: it is no problem of the report, and it changes nothing in the comparison.

use super::Place;
use serde::{Deserialize, Serialize};

/// The lists held against the map, for the calls and for the addresses. Added up over many
/// inspections it shows how often an agent misses an entry or writes a wrong one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MapCheck {
    pub calls: Checked,
    pub routes: Checked,
}

/// One kind of entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Checked {
    /// The entries of the lists for which the map says the same.
    pub same: usize,
    /// The places where the two say something else.
    pub different: Vec<ReadTwice>,
    /// What the map read and the lists do not hold.
    pub only_map: Vec<ReadOnce>,
    /// What the lists hold and the map did not read, in files it reads.
    pub only_lists: Vec<ReadOnce>,
    /// The entries of the lists in files the map does not read. Nothing checks them.
    pub not_read: usize,
}

/// The method and the address as one side says them. `None` where it does not say.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Said {
    pub method: Option<String>,
    pub address: Option<String>,
}

/// An entry only one side has.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReadOnce {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    #[serde(flatten)]
    pub said: Said,
}

/// An entry both sides have and read in two ways.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReadTwice {
    pub repo: String,
    #[serde(flatten)]
    pub place: Place,
    pub list: Said,
    pub map: Said,
}
