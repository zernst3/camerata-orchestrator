//! The common form of AI tools: what a model is told and what the code runs. It knows no library
//! and no language. A reader fills it, and the comparison sees nothing else.

use std::collections::BTreeMap;

use crate::client_server::Place;

/// The fields a description names, each with whether the model must give it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DescribedFields {
    pub needed: BTreeMap<String, bool>,
    /// False when the description may name more fields than the code shows, or allows more.
    pub whole: bool,
}

impl DescribedFields {
    /// No field, and that is all.
    pub(crate) fn none() -> Self {
        DescribedFields {
            needed: BTreeMap::new(),
            whole: true,
        }
    }

    /// The code does not show the fields.
    pub(crate) fn not_shown() -> Self {
        DescribedFields::default()
    }
}

/// Who runs a described tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunBy {
    /// Code elsewhere, found by the tool's name.
    Code,
    /// The object that describes it holds its code too, so the name cannot differ. With the
    /// fields that code reads, unless a library derives both from one declaration.
    Itself(Option<Run>),
    /// The object may hold its code or not: it is not shown.
    NotShown,
    /// Not the product: the provider, or an MCP server. Also a tool whose name and fields the
    /// provider sets.
    Elsewhere,
}

/// One tool as the model is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub fields: DescribedFields,
    pub by: RunBy,
    pub place: Place,
}

/// A list of tools: indexes into [`ToolEnds::described`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolList {
    pub tools: Vec<usize>,
    pub place: Place,
}

/// Whether the code can do without a field it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// It checks the field, or has a value for when it is missing.
    Copes,
    /// It gives the field to code that is not read, which may do without it.
    HandedOn,
    /// It uses the field as if it were there.
    Needed,
}

/// A field the code reads from the arguments of a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub need: Need,
    pub place: Place,
}

/// The code that runs one tool, and the fields it reads. A field the code gives itself is not
/// listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub name: String,
    pub reads: BTreeMap<String, Read>,
    /// False when code that is not read gets the arguments as a whole and may read more.
    pub reads_all: bool,
    pub place: Place,
}

/// One piece of code that picks what to run by the name of the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub runs: Vec<Run>,
    /// Why it may run tools under names it does not show.
    pub any_name: Option<String>,
    /// Whether it does something with the arguments. Code that only shows a tool call on a page
    /// picks by the name as well and runs nothing.
    pub uses_arguments: bool,
    pub place: Place,
}

/// Code or a description that was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotRead {
    pub place: Place,
    pub reason: String,
    /// Whether code that runs a tool may stand there. Otherwise only a description does.
    pub hides_code: bool,
}

/// Both ends of the AI tools of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolEnds {
    pub described: Vec<Described>,
    pub lists: Vec<ToolList>,
    pub dispatches: Vec<Dispatch>,
    /// Where the name of a described tool that nothing is seen to run stands as a text or a key:
    /// code that is not recognised may run it there.
    pub mentions: BTreeMap<String, Place>,
    pub unread: Vec<NotRead>,
}

impl ToolEnds {
    /// Add what another reader found in the same repository.
    pub(crate) fn add(&mut self, other: ToolEnds) {
        let before = self.described.len();
        self.described.extend(other.described);
        self.lists.extend(other.lists.into_iter().map(|mut list| {
            for tool in &mut list.tools {
                *tool += before;
            }
            list
        }));
        self.dispatches.extend(other.dispatches);
        self.mentions.extend(other.mentions);
        self.unread.extend(other.unread);
    }

    /// The code that picks by name and does something with the arguments, so it runs tools.
    pub(crate) fn confirmed(&self) -> impl Iterator<Item = &Dispatch> {
        self.dispatches.iter().filter(|d| d.uses_arguments)
    }

    /// Every piece of code that runs `name`.
    pub(crate) fn runs_of<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Run> + 'a {
        self.confirmed()
            .flat_map(|d| &d.runs)
            .filter(move |r| r.name == name)
    }
}
