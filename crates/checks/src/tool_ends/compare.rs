//! Both ends of AI tools held against each other. It sees the common form only.

use std::collections::BTreeSet;

use super::form::{Described, Need, Run, RunBy, ToolEnds, ToolList};
use crate::client_server::Place;

/// What does not agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A model is told about the tool, and the code that runs the others of its list has no such
    /// name.
    NothingRuns {
        /// A name that is run and that no model is told about, when one is close.
        run_instead: Option<String>,
    },
    /// The code needs a field that the description does not have, so the model never gives it.
    FieldNotDescribed {
        field: String,
        /// A described field the code does not read, when one is close.
        described_instead: Option<String>,
    },
}

/// One difference between a tool's description and the code that runs it. Both places are named;
/// which of them is wrong the code does not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub tool: String,
    pub kind: Kind,
    pub described: Place,
    /// Where the field is read, or the code that runs the other tools of the list.
    pub run: Place,
    /// The two names differ only in how they are spelled (`order_id`, `orderId`), so something
    /// between the two ends may convert one into the other.
    pub only_spelling: bool,
}

/// A tool that was not compared, or not in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCompared {
    pub tool: String,
    pub place: Place,
    pub reason: String,
}

/// What the comparison found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Compared {
    pub differences: Vec<Difference>,
    pub not_compared: Vec<NotCompared>,
    /// Leftovers that are no fault: a tool that is run and that no model is told about, a field
    /// the code can do without.
    pub notes: Vec<NotCompared>,
    /// Tools whose two ends say the same.
    pub agree: usize,
}

/// Hold both ends against each other.
pub fn compare(ends: &ToolEnds) -> Compared {
    let mut found = Compared::default();
    let mut seen = BTreeSet::new();
    for (index, tool) in ends.described.iter().enumerate() {
        if !seen.insert(tool.name.as_str()) {
            continue;
        }
        match &tool.by {
            RunBy::Code => {
                let runs: Vec<&Run> = ends.runs_of(&tool.name).collect();
                if runs.is_empty() {
                    nothing_runs(ends, index, &mut found);
                } else {
                    fields(ends, tool, &runs, &mut found);
                }
            }
            RunBy::Itself(Some(run)) => fields(ends, tool, &[run], &mut found),
            RunBy::NotShown => found.not_compared.push(NotCompared {
                tool: tool.name.clone(),
                place: tool.place.clone(),
                reason: "its object may hold the code that runs it, and the code does not show it"
                    .to_string(),
            }),
            RunBy::Itself(None) | RunBy::Elsewhere => {}
        }
    }
    for run in ends.confirmed().flat_map(|d| &d.runs) {
        if seen.insert(run.name.as_str()) {
            found.notes.push(NotCompared {
                tool: run.name.clone(),
                place: run.place.clone(),
                reason: "it is run, and no model is told about it".to_string(),
            });
        }
    }
    found
}

/// A described tool under whose name nothing is run.
fn nothing_runs(ends: &ToolEnds, index: usize, found: &mut Compared) {
    let tool = &ends.described[index];
    let lists: Vec<&ToolList> = ends
        .lists
        .iter()
        .filter(|list| {
            list.tools
                .iter()
                .any(|t| ends.described[*t].name == tool.name)
        })
        .collect();
    if lists.is_empty() {
        // No list the code writes out gives it to a model.
        return;
    }
    let runs_the_others = ends.confirmed().find(|dispatch| {
        dispatch.runs.iter().any(|run| {
            lists
                .iter()
                .flat_map(|list| &list.tools)
                .any(|t| ends.described[*t].name == run.name)
        })
    });
    let open = |reason: String| NotCompared {
        tool: tool.name.clone(),
        place: tool.place.clone(),
        reason,
    };
    let Some(dispatch) = runs_the_others else {
        found.not_compared.push(open(
            "no code was found that runs a tool of its list".to_string(),
        ));
        return;
    };
    let any_name = ends.dispatches.iter().find_map(|d| d.any_name.clone());
    let unread = ends.unread.iter().find(|u| u.hides_code);
    let mentioned = ends.mentions.get(&tool.name);
    let reason = any_name
        .or_else(|| unread.map(|u| u.reason.clone()))
        .or_else(|| {
            mentioned.map(|place| {
                format!(
                    "the name also stands in {}, where nothing is seen to run it",
                    at(place)
                )
            })
        });
    if let Some(reason) = reason {
        found.not_compared.push(open(reason));
        return;
    }
    let leftovers = ends
        .confirmed()
        .flat_map(|d| &d.runs)
        .map(|run| run.name.as_str())
        .filter(|name| !ends.described.iter().any(|d| d.name == *name));
    let run_instead = closest(&tool.name, leftovers);
    found.differences.push(Difference {
        tool: tool.name.clone(),
        only_spelling: run_instead.is_some_and(|other| spelled_alike(&tool.name, other)),
        kind: Kind::NothingRuns {
            run_instead: run_instead.map(str::to_string),
        },
        described: tool.place.clone(),
        run: dispatch.place.clone(),
    });
}

/// The fields the code reads against the ones the model is told about.
fn fields(ends: &ToolEnds, tool: &Described, runs: &[&Run], found: &mut Compared) {
    let same_name: Vec<&Described> = ends
        .described
        .iter()
        .filter(|other| other.name == tool.name)
        .collect();
    let (before, open_before) = (found.differences.len(), found.not_compared.len());
    let mut told = BTreeSet::new();
    for run in runs {
        for (field, read) in &run.reads {
            let has = |d: &&&Described| d.fields.needed.contains_key(field);
            let with = same_name.iter().filter(has).count();
            if with == same_name.len() || !told.insert(field) {
                continue;
            }
            if read.need == Need::Copes {
                found.notes.push(NotCompared {
                    tool: tool.name.clone(),
                    place: read.place.clone(),
                    reason: format!("the code reads `{field}`, which the description does not have, and can do without it"),
                });
                continue;
            }
            let described_instead = unread_instead(tool, runs, field);
            let reason = if with > 0 {
                Some(format!("two descriptions with this name have different fields, and only one has `{field}`"))
            } else if same_name.iter().any(|d| !d.fields.whole) {
                Some(format!("the description may have more fields than the code shows, and the code reads `{field}`"))
            } else if read.need == Need::HandedOn && described_instead.is_none() {
                Some(format!("the code hands `{field}` on, which the description does not have, and may do without it"))
            } else {
                None
            };
            if let Some(reason) = reason {
                found.not_compared.push(NotCompared {
                    tool: tool.name.clone(),
                    place: read.place.clone(),
                    reason,
                });
                continue;
            }
            found.differences.push(Difference {
                tool: tool.name.clone(),
                only_spelling: described_instead.is_some_and(|other| spelled_alike(field, other)),
                kind: Kind::FieldNotDescribed {
                    field: field.clone(),
                    described_instead: described_instead.map(str::to_string),
                },
                described: tool.place.clone(),
                run: read.place.clone(),
            });
        }
    }
    if found.differences.len() == before && found.not_compared.len() == open_before {
        found.agree += 1;
    }
}

/// The described field that `field` may have been: one that no code reads. It is the closest name,
/// or the only one the model must give.
fn unread_instead<'a>(tool: &'a Described, runs: &[&Run], field: &str) -> Option<&'a str> {
    if !runs.iter().all(|run| run.reads_all) {
        return None;
    }
    let unread: Vec<(&str, bool)> = tool
        .fields
        .needed
        .iter()
        .map(|(name, needed)| (name.as_str(), *needed))
        .filter(|(name, _)| !runs.iter().any(|r| r.reads.contains_key(*name)))
        .collect();
    closest(field, unread.iter().map(|(name, _)| *name)).or_else(|| {
        let mut needed = unread.iter().filter(|(_, needed)| *needed);
        match (needed.next(), needed.next()) {
            (Some((only, _)), None) => Some(*only),
            _ => None,
        }
    })
}

/// The words of a name: `get_order`, `getOrder` and `GetOrder` have the same.
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![String::new()];
    let mut was_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (was_lower && c.is_uppercase()) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            if let Some(last) = words.last_mut() {
                last.extend(c.to_lowercase());
            }
        }
        was_lower = c.is_lowercase() || c.is_numeric();
    }
    words.retain(|w| !w.is_empty());
    words
}

fn spelled_alike(one: &str, other: &str) -> bool {
    words(one).concat() == words(other).concat()
}

/// The name that shares the most words with `name`, one in another spelling before all. `None`
/// when no name shares any.
fn closest<'a>(name: &str, others: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let own = words(name);
    others
        .map(|other| {
            let shared = words(other).iter().filter(|w| own.contains(w)).count();
            let score = if spelled_alike(name, other) {
                usize::MAX
            } else {
                shared
            };
            (score, other)
        })
        .filter(|(score, _)| *score > 0)
        // The first of several that are equally close, whatever the order they were found in.
        .max_by(|(a, x), (b, y)| a.cmp(b).then(y.cmp(x)))
        .map(|(_, other)| other)
}

fn at(place: &Place) -> String {
    format!("{}:{}", place.file, place.line)
}

impl Compared {
    /// The result for the operator, one line for each difference and each tool left open.
    pub fn lines(&self) -> Vec<String> {
        let differences = self.differences.iter().map(|d| {
            let (tool, described, run) = (&d.tool, at(&d.described), at(&d.run));
            match &d.kind {
                Kind::NothingRuns { run_instead } => {
                    let instead = run_instead.as_ref().map_or(String::new(), |name| {
                        format!(", and `{name}`, which is not described")
                    });
                    format!("`{tool}` is described in {described} and nothing runs it. {run} runs the other tools of its list{instead}.")
                }
                Kind::FieldNotDescribed {
                    field,
                    described_instead,
                } => {
                    let instead = described_instead.as_ref().map_or(String::new(), |name| {
                        format!(", but `{name}`, which the code does not read")
                    });
                    format!("`{tool}` needs `{field}` in {run}. Its description in {described} has no such field{instead}.")
                }
            }
        });
        let open = self.not_compared.iter().map(|n| {
            format!(
                "`{}` in {} was not compared: {}.",
                n.tool,
                at(&n.place),
                n.reason
            )
        });
        differences.chain(open).collect()
    }
}
