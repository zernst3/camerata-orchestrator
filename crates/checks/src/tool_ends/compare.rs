//! Both ends of AI tools held against each other. It sees the common form only.
//!
//! A difference is certain only when nothing on its way was left open. In every other case the
//! tool is named with the line that was not understood.

use std::collections::{BTreeMap, BTreeSet};

mod handed;

use super::fits::{listed, misfits, Unless};
use super::form::{
    Answer, Change, Described, Dispatch, GivesUp, How, Loose, Need, NotRead, Run, RunBy, ToolEnds,
    Unsure,
};
use super::reasons::{
    ANSWERS_ALL, DAMAGED, DAMAGED_DESCRIPTION, HANDED_ON, MAY_BE_ONE, MAY_HAVE_MORE, MAY_HOLD_CODE,
    NAME_LOOKED_UP, NOTHING_SEEN, NO_ANSWER, OF_OTHERS, RENAMED, REQUIRED_SET, SET_AT_TIMES,
    TOOLS_NOT_SHOWN, TWO_DESCRIPTIONS,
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
            RunBy::NotShown if self.runs_by_name(tool).next().is_some() => {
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
            RunBy::NotShown => {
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
                RunBy::Itself(Some(run)) => Some(run),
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
            RunBy::Itself(Some(run)) => Some(run),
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
        let gives_up = runner
            .as_ref()
            .and_then(|(_, runner)| runner.gives_up.as_ref());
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
        let is_spared = |loose: &Loose| {
            let key = (loose.unsure.place.clone(), loose.unsure.reason.clone());
            gives_up.is_some_and(|one| one.spared.contains(&key))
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
            .map(|l| &l.unsure)
            .min_by_key(|u| (u.place.file != tool.place.file, &u.place));
        let unread = self
            .ends
            .unread
            .iter()
            .find(|u| u.hides_code && may_serve(&u.place.file));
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

    /// The fields the code reads against the ones the model is told about.
    fn fields(&mut self, tool: &'a Described, runs: &[&'a Run]) {
        let same_name: Vec<&Described> = self
            .ends
            .described
            .iter()
            .filter(|other| other.name == tool.name && self.serves_both(&other.place, &tool.place))
            // One that holds its own code has nothing to do with another of its name.
            .filter(|other| std::ptr::eq(*other, tool) || !(holds_code(tool) || holds_code(other)))
            // Its provider says what fields it has.
            .filter(|other| std::ptr::eq(*other, tool) || !is_of_provider(other))
            .collect();
        let is_damaged = |file: &str| {
            let mut unread = self.ends.unread.iter();
            unread.any(|u| u.hides_code && u.place.file == file)
        };
        if let Some(lost) = runs.iter().find_map(|run| run.lost.as_ref()) {
            if !self.before_it_goes_out(tool, &same_name, runs) {
                self.open(tool, said(lost), lost.clone());
            }
            return;
        }
        if is_damaged(&tool.place.file) {
            let reason = DAMAGED_DESCRIPTION.to_string();
            self.open(tool, reason, stuck(tool, DAMAGED));
            return;
        }
        let change = same_name.iter().find_map(|d| d.changed.as_ref());
        let is_whole = |d: &&Described| d.fields.whole;
        // Code on the way that writes the name of a field may have put it in or taken it out.
        let places: BTreeMap<&str, Place> = change
            .into_iter()
            .flat_map(|_| self.ends.written.keys())
            .filter_map(|name| Some((name.as_str(), self.written(tool, name)?.clone())))
            .collect();
        // Code that treats every tool of the list alike gives this one another field only where it
        // writes both names, or the name of the tool.
        let is_alone = same_name.iter().any(|d| d.changed_alone);
        let of_tools = self.ends.described.len();
        let ends = self.ends;
        let steps = match change {
            Some(_) => self.steps(tool, &ends.renamed),
            None => Vec::new(),
        };
        let renamed = change.and_then(|_| self.step(tool, &ends.renamed, RENAMED, |_| true));
        let keeps_names = renamed.is_some() && self.keeps_names(tool);
        let is_renamed = |field: &str| {
            let mut unread = tool.fields.needed.keys().filter(|name| {
                let mut runs = runs.iter();
                !runs.any(|run| run.reads.contains_key(*name))
            });
            // A rule for every name does not leave another one as it is. A list has both, and a
            // rule that is not understood may leave some.
            let may_be = |name: &String| {
                ends.stand_together(name, field)
                    || steps.iter().any(|step| step.rule.may_make(name, field))
            };
            renamed.is_some() && (!keeps_names || unread.any(may_be))
        };
        let may_be_added = |field: &str, instead: Option<&str>| {
            if is_renamed(field) {
                return true;
            }
            let is_written = places.contains_key(field);
            // A field for a group of tools leaves none of them with a field that the model must
            // give and nobody reads.
            let is_lost = |d: &&Described| {
                instead.is_some_and(|name| d.fields.needed.get(name) == Some(&true))
            };
            let few = if same_name.iter().all(is_lost) {
                of_tools / 3
            } else {
                0
            };
            let is_for_it = !is_alone && read_by(self.ends, field) <= few.max(1);
            let one = instead.filter(|_| is_written && is_for_it);
            one.map_or(is_written, |instead| {
                may_rename(self.ends, &tool.name, field, instead)
            })
        };
        // A field that the description may have anyway says nothing about new names.
        let more_at = renamed.as_ref().filter(|_| same_name.iter().all(is_whole));
        let more_at = more_at.or(change.map(|change| &change.unsure));
        let more = more_at.map_or_else(|| MAY_HAVE_MORE.to_string(), said);
        let more_at = more_at.map_or_else(|| stuck(tool, MAY_HAVE_MORE), Clone::clone);
        let mut is_silent = true;
        let mut hidden: Vec<String> = Vec::new();
        let mut told = BTreeSet::new();
        let mut taken = BTreeSet::new();
        let swap = swapped(&same_name, runs);
        let swapped = swap.filter(|(_, is_sure)| *is_sure).map(|(name, _)| name);
        let may_be_one = swap.filter(|(_, is_sure)| !is_sure).map(|(name, _)| name);
        let before = self.found.not_compared.len();
        for run in runs {
            for (field, read) in &run.reads {
                let has = |d: &&&Described| d.fields.needed.contains_key(field);
                let with = same_name.iter().filter(has).count();
                if with == same_name.len() || !told.insert(field) {
                    continue;
                }
                let place = spot(&read.place);
                let instead_of = read.instead_of.as_ref();
                let is_old = instead_of.is_some_and(|key| {
                    let mut described = same_name.iter();
                    described.any(|d| d.fields.needed.contains_key(key))
                });
                let described_instead = unread_instead(tool, runs, field).or(swapped);
                let is_spelling = described_instead.is_some_and(|o| spelled_alike(field, o));
                // Nobody reads a field of nearly this name, so this one is meant.
                let is_close =
                    described_instead.is_some_and(|o| closest(field, [o].into_iter()).is_some());
                let has_default = matches!(read.need, Need::Copes | Need::Compared)
                    && !is_refused_without(runs, field);
                // With a default the wish of the model is lost all the same when it stands under
                // another spelling.
                let is_plain = has_default && !is_spelling && swapped.is_none();
                if let Some(unread) = may_be_one.filter(|_| is_plain && !is_old) {
                    is_silent = false;
                    let stuck = Unsure {
                        place: read.place.clone(),
                        reason: MAY_BE_ONE.to_string(),
                    };
                    let reason = format!("no code reads `{unread}`, and the code reads `{field}` in {place}, which the description does not have: they may be one field under two names");
                    self.open(tool, reason, stuck);
                    continue;
                }
                if is_plain || is_old {
                    self.found.notes.push(NotCompared {
                        tool: tool.name.clone(),
                        place: read.place.clone(),
                        reason: format!("the code reads `{field}`, which the description does not have, and can do without it"),
                        is_likely: false,
                        stuck: None,
                    });
                    continue;
                }
                is_silent = false;
                let here = |reason: &str| Unsure {
                    place: read.place.clone(),
                    reason: reason.to_string(),
                };
                let reason = if with > 0 {
                    let reason = format!("two descriptions with this name have different fields, and only one has `{field}`, which the code reads in {place}");
                    Some((reason, here(TWO_DESCRIPTIONS)))
                } else if !same_name.iter().all(is_whole) || may_be_added(field, described_instead)
                {
                    hidden.push(format!("`{field}` in {place}"));
                    continue;
                } else if read.need == Need::HandedOn && described_instead.is_none() {
                    let reason = format!("the code hands `{field}` on, which the description does not have, and may do without it, in {place}");
                    Some((reason, here(HANDED_ON)))
                } else if read.need == Need::OfOthers && !is_close {
                    let reason = format!("the code that reads `{field}` in {place} also gets other objects than the arguments, and the description does not have it");
                    Some((reason, here(OF_OTHERS)))
                } else if read.need == Need::SetAtTimes && !is_spelling {
                    let reason = format!("the code may set `{field}` itself, and the description does not have it, in {place}");
                    Some((reason, here(SET_AT_TIMES)))
                } else {
                    None
                };
                if let Some((reason, stuck)) = reason {
                    // One tool is one question, however many of its fields are in it.
                    let mut known = self.found.not_compared[before..].iter_mut();
                    let is_same = |one: &Option<Unsure>| {
                        one.as_ref().is_some_and(|one| one.reason == stuck.reason)
                    };
                    match known.find(|one| is_same(&one.stuck)) {
                        Some(one) => {
                            one.reason += &format!(", and the same goes for `{field}` in {place}");
                        }
                        None => self.open(tool, reason, stuck),
                    }
                    continue;
                }
                taken.extend(described_instead);
                let difference = Difference {
                    tool: tool.name.clone(),
                    kind: Kind::FieldNotDescribed {
                        field: field.clone(),
                        has_default: has_default || read.need == Need::SetAtTimes,
                        described_instead: described_instead.map(str::to_string),
                    },
                    described: tool.place.clone(),
                    run: read.place.clone(),
                };
                self.difference(difference, is_spelling);
            }
        }
        if !hidden.is_empty() {
            let reason = format!("{more}, and the code reads {}", hidden.join(", "));
            self.open(tool, reason, more_at.clone());
        }
        let required_set = self.ends.required_set.as_ref();
        for misfit in misfits(&same_name, runs) {
            let is_missing = matches!(misfit.kind, Kind::MayBeMissing { .. });
            if let (Some(at), Some(_), true) = (required_set, change, is_missing) {
                is_silent = false;
                let unsure = Unsure {
                    place: at.clone(),
                    reason: REQUIRED_SET.to_string(),
                };
                self.open(tool, said(&unsure), unsure);
                continue;
            }
            if let Some(Unless::Open(reason)) = misfit.unless {
                is_silent = false;
                let unsure = Unsure {
                    place: misfit.place,
                    reason: reason.to_string(),
                };
                self.open(tool, said(&unsure), unsure);
                continue;
            }
            // A schema cannot say "only together with this value", so nobody can put it right.
            if let Some(Unless::Known(reason)) = misfit.unless {
                self.found.notes.push(NotCompared {
                    tool: tool.name.clone(),
                    place: misfit.place,
                    reason,
                    is_likely: false,
                    stuck: None,
                });
                continue;
            }
            is_silent = false;
            let is_wanted = matches!(misfit.unless, Some(Unless::Wanted));
            let difference = Difference {
                tool: tool.name.clone(),
                kind: misfit.kind,
                described: tool.place.clone(),
                run: misfit.place,
            };
            self.difference(difference, is_wanted);
        }
        // The model must give it, so somebody wanted it. One description that asks for it is enough.
        let needed: BTreeSet<&String> = same_name
            .iter()
            .flat_map(|d| &d.fields.needed)
            .filter_map(|(field, needed)| needed.then_some(field))
            .collect();
        // Code that reads nothing at all may only stand in for what runs the tool.
        let reads_any = runs.iter().any(|run| !run.reads.is_empty());
        let mut lost: Vec<String> = Vec::new();
        let mut may_be_gone: Option<&Place> = None;
        for field in needed {
            let is_read = runs.iter().any(|run| run.reads.contains_key(field));
            let is_told = same_name
                .iter()
                .all(|d| d.fields.needed.get(field) == Some(&true));
            let is_handed_on = runs.iter().any(|run| run.answers_all);
            if !is_read
                && !is_handed_on
                && (is_told || is_silent)
                && !taken.contains(field.as_str())
            {
                is_silent = false;
                lost.push(format!("`{field}`"));
                may_be_gone = may_be_gone.or(places.get(field.as_str()));
                may_be_gone = may_be_gone.or(renamed
                    .as_ref()
                    .filter(|_| !keeps_names)
                    .map(|step| &step.place));
            }
        }
        // The other arm may read what this one does not.
        let other_way = runs.iter().find_map(|run| run.other_way.as_ref());
        if let Some(other_way) = other_way.filter(|_| !lost.is_empty()) {
            let reason = format!(
                "no code that was read takes {}, and {}",
                lost.join(", "),
                said(other_way)
            );
            self.open(tool, reason, other_way.clone());
            return;
        }
        if !lost.is_empty() {
            let run = spot(&runs[0].place);
            let them = if lost.len() == 1 { "it" } else { "them" };
            let unless = may_be_gone.map_or(String::new(), |at| {
                format!(", unless {} takes {them} out of the description", spot(at))
            });
            self.found.unread.push(NotCompared {
                tool: tool.name.clone(),
                place: tool.place.clone(),
                reason: format!(
                    "the model must give {}, and the code that runs the tool in {run} never reads {them}{unless}",
                    lost.join(", ")
                ),
                is_likely: reads_any && may_be_gone.is_none(),
                stuck: None,
            });
        }
        if is_silent && same_name.iter().all(is_whole) {
            self.found.agree += 1;
            let change = change.map(|change| change.unsure.clone());
            self.found.as_written.extend(change);
        } else if is_silent {
            self.open(tool, more, more_at);
        }
    }
}

/// Whether the code always gives up when the field is missing: `if not args.get("berth"): raise ..`.
fn is_refused_without(runs: &[&Run], field: &str) -> bool {
    let mut uses = runs.iter().filter_map(|run| run.uses.get(field)).flatten();
    uses.any(|one| {
        let insists = match &one.how {
            How::Insists(insists) => Some(insists),
            _ => None,
        };
        one.always && insists.is_some_and(|i| i.missing && !i.at_times)
    })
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

/// The described field that `field` may have been: one that no code reads. It is the closest name,
/// or the only one the model must give.
fn unread_instead<'a>(tool: &'a Described, runs: &[&Run], field: &str) -> Option<&'a str> {
    let unread: Vec<(&str, bool)> = tool
        .fields
        .needed
        .iter()
        .map(|(name, needed)| (name.as_str(), *needed))
        .filter(|(name, _)| !runs.iter().any(|r| r.reads.contains_key(*name)))
        .filter(|(name, _)| !tool.added.contains(*name))
        .collect();
    closest(field, unread.iter().map(|(name, _)| *name)).or_else(|| {
        let mut needed = unread.iter().filter(|(_, needed)| *needed);
        match (needed.next(), needed.next()) {
            (Some((only, _)), None) => Some(*only),
            _ => None,
        }
    })
}

/// The described field that no code reads, when it is the only one and the code reads exactly one
/// field that no description has. One that lets the model think aloud is never read. The second part
/// is false for two that the model and the code can each do without and that have no word in common:
/// they may well be two fields.
fn swapped<'a>(same_name: &[&'a Described], runs: &[&'a Run]) -> Option<(&'a str, bool)> {
    let described: BTreeSet<&str> = same_name
        .iter()
        .flat_map(|d| d.fields.needed.keys().map(String::as_str))
        .collect();
    let read: BTreeSet<&str> = runs
        .iter()
        .flat_map(|run| run.reads.keys().map(String::as_str))
        .collect();
    let mut unread = described.difference(&read);
    let only = unread.next().filter(|_| unread.next().is_none())?;
    let is_added = same_name.iter().any(|d| d.added.contains::<str>(only));
    let is_thought = words(only).iter().any(|w| THOUGHTS.contains(&w.as_str()));
    let mut others = read.difference(&described);
    let other = others.next().filter(|_| others.next().is_none())?;
    let mut said = same_name.iter();
    let must_be_given = said.any(|d| d.fields.needed.get(*only) == Some(&true));
    let mut reads = runs.iter().filter_map(|run| run.reads.get(*other));
    let is_needed =
        reads.any(|read| read.is_parameter || !matches!(read.need, Need::Copes | Need::Compared));
    let is_akin = words(only).iter().any(|word| words(other).contains(word));
    let is_sure = must_be_given || is_needed || is_akin;
    (!is_thought && !is_added).then_some((*only, is_sure))
}

/// Words of a field the model fills to think, or to tell people what it does.
const THOUGHTS: &[&str] = &[
    "reason",
    "reasoning",
    "rationale",
    "explanation",
    "explain",
    "thought",
    "thoughts",
    "thinking",
    "justification",
    "why",
];

/// The words of a name: `get_order`, `getOrder` and `GetOrder` have the same.
pub(super) fn words(name: &str) -> Vec<String> {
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
pub(super) fn closest<'a>(name: &str, others: impl Iterator<Item = &'a str>) -> Option<&'a str> {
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

/// One difference in a sentence for the reader.
fn sentence(difference: &Difference) -> String {
    let (tool, described) = (&difference.tool, spot(&difference.described));
    let run = spot(&difference.run);
    match &difference.kind {
        Kind::NothingRuns {
            run_instead,
            others,
        } => {
            let instead = run_instead.as_ref().map_or(String::new(), |name| {
                format!(", and `{name}`, which is not described")
            });
            let others = match others {
                1 => "another tool".to_string(),
                count => format!("{count} other tools"),
            };
            format!("`{tool}` is described in {described} and nothing runs it. {run} runs {others} of its list{instead}.")
        }
        Kind::FieldNotDescribed {
            field,
            has_default,
            described_instead,
        } => {
            let needs = if *has_default { "reads" } else { "needs" };
            let instead = described_instead.as_ref().map_or(String::new(), |name| {
                format!(", but `{name}`, which the code does not read")
            });
            format!("`{tool}` {needs} `{field}` in {run}. Its description in {described} has no such field{instead}.")
        }
        Kind::PageWaitsFor { name } => format!(
            "`{tool}` is described in {described} and holds no code, and no page answers it by its name. {run} waits for `{name}`, which the model does not get."
        ),
        Kind::MayBeMissing { field } => format!(
            "`{tool}` uses `{field}` in {run} as if it were always there. Its description in {described} lets the model leave it out."
        ),
        Kind::OtherKind { field, told, does } => format!(
            "`{tool}` calls `{does}` on `{field}` in {run}. Its description in {described} makes `{field}` {told}, which has no `{does}`."
        ),
        Kind::KindRefused { field, told, takes } => format!(
            "`{tool}` checks in {run} that `{field}` is {takes}. Its description in {described} makes `{field}` {told}, so the call is refused."
        ),
        Kind::RefusedWithout { field } => format!(
            "`{tool}` refuses the call in {run} when `{field}` is missing. Its description in {described} lets the model leave it out."
        ),
        Kind::ValueRefused {
            field,
            value,
            allowed,
        } => format!(
            "`{tool}` checks `{field}` in {run} and only takes {}. Its description in {described} also allows `{value}`, which is refused.",
            listed(allowed)
        ),
        Kind::NoSuchValue {
            field,
            value,
            allowed,
        } => format!(
            "`{tool}` waits for `{value}` in `{field}` in {run}. Its description in {described} only allows {}.",
            listed(allowed)
        ),
        Kind::NoSuchTool { instead } => {
            let instead = instead
                .as_ref()
                .map_or(String::new(), |name| format!(", but `{name}`"));
            format!("The code asks for a tool `{tool}` in {run}. The model gets no tool of that name in {described}{instead}.")
        }
    }
}

impl Compared {
    /// The tools of which only the written description was compared.
    fn said_as_written(&self) -> Option<String> {
        let first = self.as_written.iter().min_by_key(|unsure| &unsure.place)?;
        let (count, them) = match self.as_written.len() {
            1 => ("1 tool was".to_string(), "its description"),
            count => (format!("{count} tools were"), "their descriptions"),
        };
        Some(format!(
            "{count} compared with {them} as written, because what the code does with {them} later is not followed, first in {}.",
            spot(&first.place)
        ))
    }

    /// The result for the operator, one line each: what is certain, what a person decides, what
    /// can't be told and what was not read.
    pub fn lines(&self) -> Vec<String> {
        let held = self.held.iter().map(|d| {
            let why = match d.kind {
                Kind::RefusedWithout { .. } => "",
                _ => " The two names differ only in spelling.",
            };
            format!("For a person to decide: {}{why}", sentence(d))
        });
        let doubts = self.not_compared.iter().chain(&self.unread);
        let likely = doubts.filter(|n| n.is_likely);
        let likely = likely.map(|n| {
            format!(
                "Likely a fault, for a person to check: `{}` ({}): {}.",
                n.tool,
                spot(&n.place),
                n.reason
            )
        });
        let unread = self.unread.iter().filter(|n| !n.is_likely).map(|n| {
            format!(
                "Worth knowing about `{}` ({}): {}.",
                n.tool,
                spot(&n.place),
                n.reason
            )
        });
        let open = self.not_compared.iter().filter(|n| !n.is_likely).map(|n| {
            format!(
                "Can't tell whether both ends of `{}` ({}) say the same: {}.",
                n.tool,
                spot(&n.place),
                n.reason
            )
        });
        let not_read = self
            .not_read
            .iter()
            .map(|u| format!("Not read: {}, in {}.", u.reason, spot(&u.place)));
        self.differences
            .iter()
            .map(sentence)
            .chain(held)
            .chain(likely)
            .chain(unread)
            .chain(open)
            .chain(not_read)
            .chain(self.said_as_written())
            .collect()
    }
}
