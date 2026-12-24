//! The one form of both ends. It names no framework and holds no value.

use std::collections::{BTreeMap, BTreeSet};

use crate::client_server::Place;

/// The longest name that is taken for one.
const MAX_NAME: usize = 80;

/// The name of a setting: capitals, digits and underscores. Anything else is not kept, because a
/// line of a key can stand where a name is expected.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettingName(String);

impl SettingName {
    pub fn read(text: &str) -> Option<Self> {
        let is_name = text.len() <= MAX_NAME
            && text.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
            && text.chars().any(|c| c.is_ascii_uppercase())
            && text
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && camerata_secrets::detect_client_secrets(text).is_empty();
        is_name.then(|| SettingName(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether the code can do without a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// The code stops without it, or uses it as it is.
    Needed,
    /// A default, a test or a comparison stands beside it.
    Optional,
    NotShown,
}

/// What kind of file reads a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    App,
    /// A script or the settings of a tool.
    Script,
}

/// One place where the code reads a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub name: SettingName,
    pub need: Need,
    pub side: Side,
    /// The platform sets it by itself where this code runs.
    pub given: bool,
    /// The folder of the package that reads it, empty for the top of the repository.
    pub unit: String,
    pub place: Place,
}

/// What kind of file sets a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// It shows a person what to set.
    Example,
    /// It runs live.
    Deployment,
}

/// One place where a file sets a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub name: SettingName,
    pub kind: Kind,
    pub unit: String,
    pub place: Place,
}

/// An example file, also one that names nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Example {
    pub unit: String,
    pub place: Place,
}

/// What something that is not read may hide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hides {
    /// Any name the code reads.
    Read,
    /// Any name a file sets.
    Set,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotRead {
    pub place: Place,
    pub why: Why,
    pub hides: Hides,
}

/// Both ends of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ends {
    pub reads: Vec<Read>,
    pub sets: Vec<Set>,
    pub examples: Vec<Example>,
    pub not_read: Vec<NotRead>,
    /// Names that stand as a word in a file no reader knows, or in a comment of an example file.
    pub mentioned: BTreeSet<SettingName>,
    /// Names that stand as a word in any code or any other file that may use them.
    pub used: BTreeSet<SettingName>,
}

/// Why something is not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    NameNotShown,
    HandedOnWhole,
    FileNotRead,
    OtherLanguage,
    ValueNotClosed,
    NeedNotShown,
    NamesHidden,
    ListCutOff,
    NoExample,
    ExampleNotKept,
}

impl Why {
    /// The reason in words. Always a fixed text, so nothing of a file can get out through it.
    pub fn words(self) -> &'static str {
        match self {
            Why::NameNotShown => "the code puts the name together while it runs",
            Why::HandedOnWhole => "all settings are handed to code that is not followed",
            Why::FileNotRead => "a file, or a part of it, could not be read",
            Why::OtherLanguage => "a file in a language that is not read yet reads settings",
            Why::ValueNotClosed => "a value in the example file has no end",
            Why::NeedNotShown => "the code doesn't show whether it can do without the setting",
            Why::NamesHidden => "a part that is not read may hold the name",
            Why::ListCutOff => "not every file of the repository was looked at",
            Why::NoExample => "no example file stands for this part of the repository",
            Why::ExampleNotKept => {
                "the example file names fewer than half of the needed settings, so it is no list"
            }
        }
    }
}

/// Why a name that no file sets is correct all the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quiet {
    Optional,
    Platform,
    OnlyScripts,
    MentionedElsewhere,
}

/// A needed setting that no file mentions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub name: SettingName,
    /// Where the code reads it.
    pub at: Vec<Place>,
    /// The example file that leaves it out.
    pub example: Place,
}

/// Two names that were probably meant to be one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherName {
    pub read: SettingName,
    pub at: Vec<Place>,
    pub set: SettingName,
    pub set_at: Place,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCompared {
    pub name: SettingName,
    pub why: Why,
    pub at: Vec<Place>,
}

/// The result for one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comparison {
    /// Different names the code reads.
    pub names: usize,
    pub agree: usize,
    pub quiet: BTreeMap<Quiet, usize>,
    /// One finding for the project, whatever the number of names.
    pub missing: Vec<Missing>,
    pub other_names: Vec<OtherName>,
    pub not_compared: Vec<NotCompared>,
    /// Names an example file sets and no code reads: a count and no fault, because a library may
    /// read them itself.
    pub set_and_not_read: usize,
    pub not_read: Vec<NotRead>,
}
