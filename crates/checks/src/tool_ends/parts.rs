//! Which part of a tool's description a value is, and what a change to it opens.
//!
//! A description counts as written only when every use of it was understood: it is sent, passed
//! on, copied as it is, or read. A change to a field, or a use that no reader follows, leaves the
//! fields open ([`super::form::Described::changed`]).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use super::form::{Change, Described, Unsure};

/// How deep in a description a value stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    /// Several tools, by place or by key.
    List,
    /// One tool, or the `function` inside it.
    Tool,
    Schema,
    /// `properties` or `required`.
    Fields,
}

/// A part of the descriptions of some tools: indexes into [`super::form::ToolEnds::described`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) level: Level,
    pub(super) tools: BTreeSet<usize>,
}

/// What a use of a description leaves open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Opens {
    Fields,
    /// The name as well, so any code may run the tool.
    Name,
}

/// The keys under which a tool holds its schema.
pub(super) const SCHEMAS: &[&str] = &["input_schema", "inputSchema", "parameters"];
/// The keys under which a request takes its tools.
pub(super) const TOOLS: &[&str] = &["tools", "functions"];
/// Keys of a schema that say nothing about which fields there are.
const PLAIN: &[&str] = &[
    "type",
    "description",
    "title",
    "examples",
    "default",
    "$schema",
    "$id",
    "strict",
];

impl Level {
    /// The part under `key`, or under one the code does not show.
    pub(super) fn under(self, key: Option<&str>) -> Option<Level> {
        match (self, key) {
            (Level::List, Some("length")) => None,
            (Level::List, Some(key)) if TOOLS.contains(&key) => Some(Level::List),
            (Level::List, _) | (Level::Tool, Some("function")) => Some(Level::Tool),
            (Level::Tool, Some(key)) if SCHEMAS.contains(&key) => Some(Level::Schema),
            (Level::Schema, Some("properties" | "required")) => Some(Level::Fields),
            _ => None,
        }
    }

    /// The part an object is that holds this one under `key`.
    pub(super) fn around(self, key: Option<&str>) -> Option<Level> {
        match (self, key) {
            (Level::Tool, Some("function")) => Some(Level::Tool),
            (Level::Schema, Some(key)) if SCHEMAS.contains(&key) => Some(Level::Tool),
            (Level::Fields, Some("properties" | "required")) => Some(Level::Schema),
            (Level::List | Level::Tool, _) => Some(Level::List),
            _ => None,
        }
    }

    /// What it opens when `key`, or one the code does not show, is set or taken away.
    pub(super) fn opens(self, key: Option<&str>) -> Option<Opens> {
        match (self, key) {
            // Another tool, which is read where it is written.
            (Level::List, Some(_)) => None,
            (Level::List | Level::Tool, None) | (Level::Tool, Some("name" | "function")) => {
                Some(Opens::Name)
            }
            (Level::Tool, Some(key)) => SCHEMAS.contains(&key).then_some(Opens::Fields),
            (Level::Schema, Some(key)) if PLAIN.contains(&key) => None,
            (Level::Schema | Level::Fields, _) => Some(Opens::Fields),
        }
    }

    /// What a use opens that no reader follows.
    pub(super) fn lost(self) -> Opens {
        match self {
            Level::List | Level::Tool => Opens::Name,
            Level::Schema | Level::Fields => Opens::Fields,
        }
    }
}

impl Part {
    pub(super) fn one(level: Level, tool: usize) -> Part {
        Part {
            level,
            tools: BTreeSet::from([tool]),
        }
    }

    pub(super) fn at(self, level: Level) -> Part {
        Part { level, ..self }
    }

    pub(super) fn under(self, key: Option<&str>) -> Option<Part> {
        let level = self.level.under(key)?;
        Some(self.at(level))
    }

    /// One value that may be either. A list and one of its tools are a list.
    pub(super) fn join(one: Option<Part>, other: Option<Part>) -> Option<Part> {
        match (one, other) {
            (Some(one), Some(mut other)) => {
                other.tools.extend(one.tools);
                other.level = other.level.min(one.level);
                Some(other)
            }
            (one, other) => one.or(other),
        }
    }

    /// Both in one object: `{ ...tool, input_schema }` is a tool.
    pub(super) fn mix(one: Option<Part>, other: Option<Part>) -> Option<Part> {
        let levels = [&one, &other].map(|part| part.as_ref().map(|part| part.level));
        let level = levels.into_iter().flatten().max()?;
        Part::join(one, other).map(|part| part.at(level))
    }
}

/// The names of fields that one change puts into a description, each with whether the model must
/// give it.
#[derive(Default)]
pub(super) struct Named {
    fields: RefCell<BTreeMap<String, bool>>,
    /// The change does more than that.
    does_more: Cell<bool>,
}

impl Named {
    /// What `key` opens at `level` when it is set. The name of a field is kept.
    pub(super) fn opens(&self, level: Level, key: Option<&str>) -> Option<Opens> {
        let opens = level.opens(key);
        match (level, key) {
            (Level::Fields, Some(key)) => {
                self.fields.borrow_mut().entry(key.to_string()).or_default();
            }
            _ if opens.is_some() => self.does_more.set(true),
            _ => {}
        }
        opens
    }

    /// `field` is put into the list of those that the model must give. `None`: it is not shown.
    pub(super) fn must_be_given(&self, field: Option<String>) {
        match field {
            Some(field) => {
                self.fields.borrow_mut().insert(field, true);
            }
            None => self.does_more.set(true),
        }
    }

    /// The tools of `part` have these fields as well from now on. Gives back whether the change
    /// is nothing but that.
    pub(super) fn give(&self, described: &mut [Described], part: Option<&Part>) -> bool {
        let names = self.fields.take();
        for tool in part.into_iter().flat_map(|part| &part.tools) {
            let Some(tool) = described.get_mut(*tool) else {
                continue;
            };
            for (name, must) in &names {
                if !tool.fields.needed.contains_key(name) {
                    tool.added.insert(name.clone());
                }
                *tool.fields.needed.entry(name.clone()).or_default() |= must;
            }
        }
        !self.does_more.take() && !names.is_empty()
    }
}

/// Leave the tools of `part` open. The first place of each kind is kept.
pub(super) fn open(described: &mut [Described], part: &Part, opens: Opens, unsure: &Unsure) {
    let is_alone = part.tools.len() == 1;
    for tool in &part.tools {
        let Some(tool) = described.get_mut(*tool) else {
            continue;
        };
        let renames = opens == Opens::Name;
        tool.changed_alone |= is_alone;
        if tool.changed.as_ref().is_none_or(|c| renames && !c.renames) {
            tool.changed = Some(Change {
                unsure: unsure.clone(),
                renames,
            });
        }
    }
}
