//! Fields inside a field: `rows: [{ name }]` in a description, and `row.name` in the code. One step
//! deep, for an object and for the items of a list.

use std::collections::{BTreeMap, BTreeSet};

use super::compare::{closest, Kind};
use super::fits::{Misfit, Unless};
use super::form::{Described, DescribedFields, How, Need, Run};
use crate::client_server::Place;

/// The fields a description gives an object, or each item of a list, when those are all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    pub of_items: bool,
    pub names: BTreeSet<String>,
}

impl Inside {
    /// The fields of an object with these names.
    pub(super) fn object(names: BTreeSet<String>) -> Option<Self> {
        (!names.is_empty()).then_some(Inside {
            of_items: false,
            names,
        })
    }

    pub(super) fn of(fields: DescribedFields, of_items: bool) -> Option<Self> {
        let is_said = fields.whole && !fields.needed.is_empty();
        is_said.then(|| Inside {
            of_items,
            names: fields.needed.into_keys().collect(),
        })
    }
}

/// The code reads these from the value of one field.
#[derive(Default)]
struct Reads<'r> {
    all: BTreeMap<&'r str, (Need, &'r Place)>,
}

/// What the code reads inside a field that no description of the tool has there.
pub(super) fn misfits(same_name: &[&Described], runs: &[&Run]) -> Vec<Misfit> {
    let mut found = Vec::new();
    let fields: BTreeSet<&String> = runs.iter().flat_map(|run| run.uses.keys()).collect();
    for field in fields {
        let said = same_name.iter().map(|d| {
            let about = d.fields.about.get(field)?;
            about.inside.as_ref()
        });
        let Some(said) = said.collect::<Option<Vec<&Inside>>>() else {
            continue;
        };
        let Some(first) = said.first() else {
            continue;
        };
        let mut reads = Reads::default();
        let uses = runs.iter().filter_map(|run| run.uses.get(field)).flatten();
        for one in uses {
            let How::Inside {
                name,
                of_items,
                need,
            } = &one.how
            else {
                continue;
            };
            if *of_items != first.of_items {
                continue;
            }
            let known = reads.all.entry(name).or_insert((*need, &one.place));
            // Code that asks for it once can do without it.
            known.0 = match (known.0, *need) {
                (Need::Copes, _) | (_, Need::Copes) => Need::Copes,
                (one, other) => one.max(other),
            };
        }
        let is_changed = same_name.iter().any(|d| d.changed.is_some());
        for (name, (need, place)) in &reads.all {
            if said.iter().any(|one| one.names.contains(*name)) {
                continue;
            }
            let unread: Vec<&str> = first.names.iter().map(String::as_str).collect();
            let unread = unread.into_iter().filter(|n| !reads.all.contains_key(n));
            let instead = instead_of(name, unread.collect());
            let full = format!("{field}.{name}");
            let unless = match need {
                Need::Copes | Need::Compared => Some(Unless::Known(format!(
                    "the code reads `{full}`, which the description does not have, and can do without it"
                ))),
                _ if is_changed => Some(Unless::Open(format!(
                    "the code reads `{full}`, which the description does not have as it is written, and code changes it later"
                ))),
                Need::HandedOn if instead.is_none() => Some(Unless::Open(format!(
                    "the code hands `{full}` on, which the description does not have, and may do without it"
                ))),
                _ => None,
            };
            found.push(Misfit {
                kind: Kind::FieldNotDescribed {
                    field: full,
                    has_default: false,
                    described_instead: instead.map(|name| format!("{field}.{name}")),
                },
                place: (*place).clone(),
                unless,
            });
        }
    }
    found
}

/// The described name that no code reads: the closest one, or the only one.
fn instead_of<'n>(name: &str, unread: Vec<&'n str>) -> Option<&'n str> {
    let only = match unread.as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    closest(name, unread.into_iter()).or(only)
}
