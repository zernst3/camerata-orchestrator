//! Both ends of AI tools held against each other. It sees the common form only.
//!
//! A difference is certain only when nothing on its way was left open. In every other case the
//! tool is named with the line that was not understood.

use std::collections::{BTreeMap, BTreeSet};

mod alike;
mod handed;
pub(super) use self::alike::{closest, words};
use self::alike::{spelled_alike, THOUGHTS};
mod fields;
mod lines;

use super::fits::{listed, misfits, Unless};
use super::form::{
    Answer, Change, Described, Dispatch, FieldUse, GivesUp, Loose, Need, NotRead, Run, RunBy,
    ToolEnds, Unsure,
};
use super::reasons::{
    ANSWERS_ALL, DAMAGED, DAMAGED_DESCRIPTION, HANDED_ON, MAY_BE_ONE, MAY_GIVE_MORE, MAY_HAVE_MORE,
    MAY_HOLD_CODE, NAME_LOOKED_UP, NOTHING_SEEN, NO_ANSWER, OF_OTHERS, ONLY_REQUIRED, RENAMED,
    REQUIRED_SET, SET_AT_TIMES, TOOLS_NOT_SHOWN, TWO_DESCRIPTIONS,
};
use super::renames::rules::{Renaming, Rule};
use super::services::Services;
use super::written::{may_rename, read_by, runs};
use crate::client_server::Place;
use crate::ends_shared::spot;

/// What does not agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A model is told about the tool, and the code that runs others of its list has no such
    /// name.
    NothingRuns {
        /// A name that is run and that no model is told about, when one is close.
        run_instead: Option<String>,
        /// How many others of its list that code runs.
        others: usize,
    },
    /// The code reads a field that the description does not have, so the model never gives it.
    FieldNotDescribed {
        field: String,
        /// Whether the code has something else to go on with.
        has_default: bool,
        /// A described field the code does not read, when one is close.
        described_instead: Option<String>,
    },
    /// The code picks among the tools of a model by a name that none of them has.
    NoSuchTool {
        /// A tool of a close name, when there is one.
        instead: Option<String>,
    },
    /// The tool holds no code, and the page waits for a name that no model gets.
    PageWaitsFor { name: String },
    /// The model may leave the field out, and the code uses it as if it were there.
    MayBeMissing { field: String },
    /// The model may leave the field out, and the code gives up without it.
    RefusedWithout { field: String },
    /// The code calls a method that a value of the described kind does not have.
    OtherKind {
        field: String,
        told: &'static str,
        does: String,
    },
    /// The code checks the arguments, and refuses a value of the described kind.
    KindRefused {
        field: String,
        told: &'static str,
        takes: &'static str,
    },
    /// The code checks the arguments, and refuses a value the description allows.
    ValueRefused {
        field: String,
        value: String,
        allowed: BTreeSet<String>,
    },
    /// The code waits for a value that the model may not give.
    NoSuchValue {
        field: String,
        value: String,
        allowed: BTreeSet<String>,
    },
}

/// One difference between a tool's description and the code that runs it. Both places are named;
/// which of them is wrong the code does not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub tool: String,
    pub kind: Kind,
    pub described: Place,
    /// Where the field is read, or the code that runs others of the list.
    pub run: Place,
}

/// A tool that was not compared, or not in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCompared {
    pub tool: String,
    /// Where it is described.
    pub place: Place,
    /// Why, with the line that was not understood.
    pub reason: String,
    /// What is known already speaks for a fault: a person looks at it first.
    pub is_likely: bool,
    /// Where the readers got stuck, and on what. `None`: they understood all of it.
    pub stuck: Option<Unsure>,
}

/// What the comparison found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Compared {
    /// The two ends do not agree, and all of both was understood.
    pub differences: Vec<Difference>,
    /// The two names differ only in how they are spelled (`order_id`, `orderId`), so something
    /// between the two ends may convert one into the other. A person decides.
    /// The same for a field the code refuses to do without, when it says so to the model.
    pub held: Vec<Difference>,
    /// "Can't tell".
    pub not_compared: Vec<NotCompared>,
    /// Fields the model must give that the code never reads. Both ends were understood: what the
    /// model writes there is lost, and nothing fails.
    pub unread: Vec<NotCompared>,
    /// Parts of the repository that may hold tools and were not read.
    pub not_read: Vec<NotRead>,
    /// Leftovers that are no fault: a tool that is run and that no model is told about, a field
    /// the code can do without.
    pub notes: Vec<NotCompared>,
    /// Tools whose two ends say the same.
    pub agree: usize,
    /// Tools whose description goes on where it is not followed: they were compared as it is
    /// written. With the first place of each.
    pub as_written: Vec<Unsure>,
}

struct Comparison<'a> {
    ends: &'a ToolEnds,
    services: Services<'a>,
    found: Compared,
}

/// Hold both ends against each other.
pub fn compare(ends: &ToolEnds) -> Compared {
    let mut comparison = Comparison {
        ends,
        services: Services::new(ends),
        found: Compared::default(),
    };
    let mut seen: Vec<&Described> = Vec::new();
    for tool in &ends.described {
        // One that holds its code is read with that code, whatever else has its name.
        let is_known = !holds_code(tool)
            && seen.iter().any(|other| {
                other.name == tool.name
                    && !holds_code(other)
                    && comparison.serves_both(&other.place, &tool.place)
            });
        if !is_known {
            seen.push(tool);
            comparison.tool(tool);
        }
    }
    comparison.asked();
    let mut found = comparison.found;
    let mut noted: BTreeSet<&str> = ends.described.iter().map(|d| d.name.as_str()).collect();
    for run in ends.confirmed().flat_map(|d| &d.runs) {
        if noted.insert(run.name.as_str()) {
            let reason = if ends.unread.is_empty() {
                "it is run, and no model is told about it"
            } else {
                "it is run, and no description we read has its name"
            };
            found.notes.push(NotCompared {
                tool: run.name.clone(),
                place: run.place.clone(),
                reason: reason.to_string(),
                is_likely: false,
                stuck: None,
            });
        }
    }
    found.not_read.clone_from(&ends.unread);
    found
        .notes
        .extend(ends.notes.iter().map(|(tool, unsure)| NotCompared {
            tool: tool.clone(),
            place: unsure.place.clone(),
            reason: unsure.reason.clone(),
            is_likely: false,
            stuck: None,
        }));
    found
}

impl<'a> Comparison<'a> {
    /// The names the code asks for that no tool beside them has.
    fn asked(&mut self) {
        for asked in &self.ends.asked {
            let close = closest(&asked.name, asked.names.iter().map(String::as_str));
            if asked.whole {
                self.found.differences.push(Difference {
                    tool: asked.name.clone(),
                    kind: Kind::NoSuchTool {
                        instead: close.map(str::to_string),
                    },
                    described: asked.tools.clone(),
                    run: asked.place.clone(),
                });
                continue;
            }
            let reason = format!(
                "the code asks for this name, and the tools the model gets are not all shown in {}",
                spot(&asked.tools)
            );
            self.found.not_compared.push(NotCompared {
                tool: asked.name.clone(),
                place: asked.place.clone(),
                reason,
                is_likely: false,
                stuck: Some(Unsure {
                    place: asked.tools.clone(),
                    reason: TOOLS_NOT_SHOWN.to_string(),
                }),
            });
        }
    }

    fn serves_both(&self, one: &Place, other: &Place) -> bool {
        self.services.may_serve(&one.file, &other.file)
            || self.services.may_serve(&other.file, &one.file)
    }

    fn open(&mut self, tool: &Described, reason: String, stuck: Unsure) {
        self.leave(tool, reason, false, Some(stuck));
    }

    fn leave(&mut self, tool: &Described, reason: String, is_likely: bool, stuck: Option<Unsure>) {
        self.found.not_compared.push(NotCompared {
            tool: tool.name.clone(),
            place: tool.place.clone(),
            reason,
            is_likely,
            stuck,
        });
    }

    /// The code that runs the tool because it asks for its name.
    fn runs_by_name<'t>(
        &self,
        tool: &'t Described,
    ) -> impl Iterator<Item = &'a Run> + use<'a, 't, '_> {
        let dispatches = self.dispatches(tool).into_iter();
        let runs = dispatches.flat_map(|dispatch| &dispatch.runs);
        runs.filter(move |run| run.name == tool.name)
    }

    fn tool(&mut self, tool: &'a Described) {
        match &tool.by {
            RunBy::Code | RunBy::CodeForProvider => {
                let runs: Vec<&Run> = self.runs_by_name(tool).collect();
                if let (true, Some(run)) = (runs.is_empty(), self.registered(tool)) {
                    self.fields(tool, &[run]);
                } else if let (true, Some(run)) = (runs.is_empty(), self.namesake(tool)) {
                    self.fields(tool, &[run]);
                } else if runs.is_empty() {
                    self.nothing_runs(tool);
                } else if tool.by == RunBy::CodeForProvider {
                    self.found.agree += 1;
                } else {
                    self.fields(tool, &runs);
                }
            }
            RunBy::Itself(Some(run)) => self.fields(tool, &[run]),
            RunBy::CodeBeside => self.found.agree += 1,
            // Whoever is asked for by the name is this same code.
            RunBy::NotShown(Some(held))
                if held.is_called
                    && self
                        .runs_by_name(tool)
                        .all(|run| run.reads == held.run.reads) =>
            {
                self.fields(tool, &[&held.run]);
            }
            RunBy::NotShown(_) if self.runs_by_name(tool).next().is_some() => {
                // Code elsewhere asks for the name. A function of the object may still have made
                // other arguments of them, so only what is the same is certain.
                let runs: Vec<&Run> = self.runs_by_name(tool).collect();
                let (sure, asked) = (self.found.differences.len(), self.found.held.len());
                self.fields(tool, &runs);
                let is_more = self.found.differences.len() > sure || self.found.held.len() > asked;
                if is_more {
                    self.found.differences.truncate(sure);
                    self.found.held.truncate(asked);
                    self.open(tool, MAY_HOLD_CODE.to_string(), stuck(tool, MAY_HOLD_CODE));
                }
            }
            RunBy::NotShown(held) => {
                if held
                    .as_ref()
                    .is_some_and(|held| self.is_the_same(tool, &held.run))
                {
                    return;
                }
                self.open(tool, MAY_HOLD_CODE.to_string(), stuck(tool, MAY_HOLD_CODE));
            }
            RunBy::Page(Answer::ByName(_)) => self.found.agree += 1,
            RunBy::Page(Answer::OtherName { name, place }) => {
                self.found.differences.push(Difference {
                    tool: tool.name.clone(),
                    kind: Kind::PageWaitsFor { name: name.clone() },
                    described: tool.place.clone(),
                    run: place.clone(),
                });
            }
            RunBy::Page(answer) => {
                let (reason, stuck) = match answer {
                    Answer::ForAll(place) => (
                        format!("{ANSWERS_ALL} in {}", spot(place)),
                        Unsure {
                            place: place.clone(),
                            reason: ANSWERS_ALL.to_string(),
                        },
                    ),
                    _ => (NO_ANSWER.to_string(), stuck(tool, NO_ANSWER)),
                };
                self.open(tool, reason, stuck);
            }
            RunBy::Itself(None) | RunBy::Elsewhere => {}
        }
    }

    /// Whether `run` reads all that `tool` is described with and nothing else. It may be other
    /// code, so nothing else is said about it.
    fn is_the_same(&mut self, tool: &'a Described, run: &'a Run) -> bool {
        let before = std::mem::take(&mut self.found);
        self.fields(tool, &[run]);
        let found = std::mem::replace(&mut self.found, before);
        let only = Compared {
            agree: 1,
            ..Compared::default()
        };
        let is_same = found == only;
        self.found.agree += usize::from(is_same);
        is_same
    }

    /// The code of the tool that is registered under this name, when the calls of `tool` go to the
    /// server that has it.
    fn registered(&self, tool: &Described) -> Option<&'a Run> {
        let mut loose = self.ends.loose.iter();
        let is_passed_on = loose.any(|one| {
            one.passed_on
                && one.names.has(&tool.name)
                && self
                    .services
                    .may_serve(&one.unsure.place.file, &tool.place.file)
        });
        let mut registered = self
            .ends
            .described
            .iter()
            .filter(|other| is_passed_on && other.name == tool.name)
            .filter_map(|other| match &other.by {
                RunBy::Itself(Some(run)) => Some(run.as_ref()),
                _ => None,
            });
        registered.next().filter(|_| registered.next().is_none())
    }

    /// The code of the one tool that is described with the same constant for its name. The app
    /// tells the model of a tool in one place and makes it in another.
    fn namesake(&self, tool: &Described) -> Option<&'a Run> {
        let described = self.ends.described.iter();
        let same = described.filter(|other| {
            other.name == tool.name && tool.named_at.is_some() && other.named_at == tool.named_at
        });
        let mut runs = same.filter_map(|other| match &other.by {
            RunBy::Itself(Some(run)) => Some(run.as_ref()),
            _ => None,
        });
        runs.next().filter(|_| runs.next().is_none())
    }

    /// Where code that `tool` may meet writes `name` ([`super::written`]).
    fn written(&self, tool: &Described, name: &str) -> Option<&'a Place> {
        let mut places = self.ends.written.get(name)?.iter().map(|one| &one.place);
        places.find(|at| self.services.may_serve(&at.file, &tool.place.file))
    }

    /// Those of `steps` that `tool` may go through.
    fn steps(&self, tool: &Described, steps: &'a [Renaming]) -> Vec<&'a Renaming> {
        let may_go = |step: &&Renaming| {
            let file = &step.place.file;
            self.services.may_serve(file, &tool.place.file)
        };
        steps.iter().filter(may_go).collect()
    }

    /// The first of them that `fits`.
    fn step(
        &self,
        tool: &Described,
        steps: &'a [Renaming],
        reason: &str,
        fits: impl Fn(&Rule) -> bool,
    ) -> Option<Unsure> {
        let mut steps = self.steps(tool, steps).into_iter();
        let step = steps.find(|step| fits(&step.rule))?;
        Some(Unsure {
            place: step.place.clone(),
            reason: reason.to_string(),
        })
    }

    /// Whether some tool that goes the same way as `tool` is read by a name it is described with.
    /// A rule for all fields would have changed that one too.
    fn keeps_names(&self, tool: &Described) -> bool {
        let mut others = self.ends.described.iter().filter(|other| {
            let is_same_way =
                other.changed.is_some() && self.serves_both(&other.place, &tool.place);
            is_same_way || std::ptr::eq(*other, tool)
        });
        others.any(|other| {
            let is_described = |field: &String| other.fields.needed.contains_key(field);
            runs(self.ends)
                .filter(|run| run.name == other.name)
                .any(|run| run.reads.keys().any(is_described))
        })
    }

    /// The code that can run `tool`: that of its own service, or any when it has none.
    fn dispatches(&self, tool: &Described) -> Vec<&'a Dispatch> {
        let others = self.others(tool);
        let own: Vec<&Dispatch> = self
            .ends
            .confirmed()
            .filter(|d| self.services.may_serve(&d.place.file, &tool.place.file))
            .collect();
        let runs_any = |d: &&Dispatch| {
            d.runs
                .iter()
                .any(|r| r.name == tool.name || others.contains(r.name.as_str()))
        };
        if own.iter().any(runs_any) {
            own
        } else {
            self.ends.confirmed().collect()
        }
    }

    /// The names that stand in a list with `tool`.
    fn others(&self, tool: &Described) -> BTreeSet<&'a str> {
        let described = &self.ends.described;
        let lists = self.ends.lists.iter().filter(|list| {
            list.tools
                .iter()
                .any(|t| std::ptr::eq(&described[*t], tool))
        });
        lists
            .flat_map(|list| &list.tools)
            .map(|t| described[*t].name.as_str())
            .filter(|name| *name != tool.name)
            .collect()
    }

    /// A described tool under whose name nothing is run.
    fn nothing_runs(&mut self, tool: &'a Described) {
        let others = self.others(tool);
        let dispatches = self.dispatches(tool);
        let runs_others = |d: &&Dispatch| {
            let names: BTreeSet<&str> = d.runs.iter().map(|r| r.name.as_str()).collect();
            names.intersection(&others).count()
        };
        let runner = dispatches
            .iter()
            .copied()
            .map(|d| (runs_others(&d), d))
            .filter(|(count, _)| *count > 0)
            .max_by(|(a, x), (b, y)| a.cmp(b).then(y.place.cmp(&x.place)));
        let leftovers = || {
            let runs = dispatches.iter().flat_map(|d| &d.runs);
            runs.map(|run| run.name.as_str())
                .filter(|name| !self.ends.described.iter().any(|d| d.name == *name))
        };
        // A new name for this tool alone has to stand somewhere. One for all of its list, such as
        // `shop_` before each, has the old one inside.
        let may_be = |change: &&Change| {
            let mut names = leftovers();
            change.renames
                && (runner.is_none()
                    || names.any(|name| {
                        name.contains(&tool.name) || self.written(tool, name).is_some()
                    }))
        };
        if let Some(change) = tool.changed.as_ref().filter(may_be) {
            self.open(tool, said(&change.unsure), change.unsure.clone());
            return;
        }
        // Another name is looked up for each tool, and a list has this one beside one that is run.
        let is_renamed = tool.changed.as_ref().is_some_and(|change| change.renames);
        let looked_up = self.step(tool, &self.ends.names_looked_up, NAME_LOOKED_UP, |rule| {
            leftovers().any(|name| {
                self.ends.stand_together(&tool.name, name) || rule.may_make(&tool.name, name)
            })
        });
        if let Some(step) = looked_up.filter(|_| is_renamed) {
            self.open(tool, said(&step), step);
            return;
        }
        // One that hands some names on to another that gives up at them.
        let first = runner.iter().map(|(_, runner)| *runner);
        let mut gives_up = first
            .chain(dispatches.iter().copied())
            .filter_map(|d| d.gives_up.as_ref())
            .filter(|one| one.names.has(&tool.name));
        let gives_up = gives_up.next();
        if let Some((reason, only_mentioned, at)) = self.why_open(tool, gives_up) {
            // Others of its list are run, and this name stands only where nothing is.
            let is_likely = only_mentioned && runner.is_some();
            self.leave(tool, reason, is_likely, Some(at));
            return;
        }
        let Some((count, dispatch)) = runner else {
            let is_listed = self.ends.lists.iter().any(|list| {
                let mut tools = list.tools.iter();
                tools.any(|t| std::ptr::eq(&self.ends.described[*t], tool))
            });
            let reason = if is_listed {
                "no code we read runs a tool of its list"
            } else {
                "no code we read runs it, and it stands in no list the code writes out"
            };
            self.open(tool, reason.to_string(), stuck(tool, NOTHING_SEEN));
            return;
        };
        let run_instead = closest(&tool.name, leftovers());
        let is_spelling = run_instead.is_some_and(|other| spelled_alike(&tool.name, other));
        let difference = Difference {
            tool: tool.name.clone(),
            kind: Kind::NothingRuns {
                run_instead: run_instead.map(str::to_string),
                others: count,
            },
            described: tool.place.clone(),
            run: dispatch.place.clone(),
        };
        self.difference(difference, is_spelling);
    }

    fn difference(&mut self, difference: Difference, is_for_a_person: bool) {
        if is_for_a_person {
            self.found.held.push(difference);
        } else {
            self.found.differences.push(difference);
        }
    }

    /// Why a tool that nothing is seen to run may still be run.
    /// Whether its name standing somewhere is all there is, and the place, too.
    fn why_open(
        &self,
        tool: &Described,
        gives_up: Option<&GivesUp>,
    ) -> Option<(String, bool, Unsure)> {
        let may_serve = |file: &str| self.services.may_serve(file, &tool.place.file);
        let gives_up = gives_up.filter(|one| one.names.has(&tool.name));
        let is_of_its_list = gives_up.is_some_and(|one| {
            let mut lists = self.ends.lists.iter();
            lists.any(|list| {
                let mut tools = list.tools.iter();
                one.serves.as_ref() == Some(&list.place)
                    && tools.any(|t| std::ptr::eq(&self.ends.described[*t], tool))
            })
        });
        let is_spared = |loose: &Loose| {
            let key = (loose.unsure.place.clone(), loose.unsure.reason.clone());
            gives_up.is_some_and(|one| {
                one.spared.contains(&key) || (is_of_its_list && one.apart.contains(&key))
            })
        };
        let shown = self
            .ends
            .dispatches
            .iter()
            .filter(|d| !d.uses_arguments && may_serve(&d.place.file))
            .flat_map(|d| &d.runs)
            .find(|r| r.name == tool.name);
        let shown = shown.map(|run| {
            let never = "the code asks for the name and never uses the arguments";
            run.lost.clone().unwrap_or_else(|| Unsure {
                place: run.place.clone(),
                reason: never.to_string(),
            })
        });
        let loose = self
            .ends
            .loose
            .iter()
            .filter(|l| l.names.has(&tool.name) && may_serve(&l.unsure.place.file))
            .filter(|l| !is_spared(l))
            .filter(|l| {
                let file = &l.unsure.place.file;
                !self.services.is_a_script_apart_from(file, &tool.place.file)
            })
            .map(|l| &l.unsure)
            .min_by_key(|u| (u.place.file != tool.place.file, &u.place));
        let unread = self.ends.unread.iter().find(|u| {
            let file = &u.place.file;
            let is_aside = gives_up.is_some_and(|one| !one.on_the_way.contains(file));
            u.hides_code && may_serve(file) && !(is_of_its_list && is_aside)
        });
        let mentioned = self.ends.mentions.get(&tool.name);
        let mentioned = mentioned.into_iter().flatten().find(|p| may_serve(&p.file));
        let not_understood = shown.or_else(|| loose.cloned()).or_else(|| {
            unread.map(|u| Unsure {
                place: u.place.clone(),
                reason: u.reason.clone(),
            })
        });
        if let Some(unsure) = not_understood {
            return Some((said(&unsure), false, unsure));
        }
        let place = mentioned?.clone();
        let reason = format!(
            "the name also stands in {}, where nothing is seen to run it",
            spot(&place)
        );
        let unsure = Unsure {
            place,
            reason: NOTHING_SEEN.to_string(),
        };
        Some((reason, true, unsure))
    }
}

fn is_of_provider(tool: &Described) -> bool {
    matches!(tool.by, RunBy::CodeForProvider | RunBy::CodeBeside)
}

fn holds_code(tool: &Described) -> bool {
    matches!(tool.by, RunBy::Itself(Some(_)))
}

/// Stuck on the description itself.
fn stuck(tool: &Described, reason: &str) -> Unsure {
    Unsure {
        place: tool.place.clone(),
        reason: reason.to_string(),
    }
}

fn said(unsure: &Unsure) -> String {
    format!("{} in {}", unsure.reason, spot(&unsure.place))
}

impl Compared {}
