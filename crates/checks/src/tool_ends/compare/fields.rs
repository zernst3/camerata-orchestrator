//! The fields of one tool held against what its code reads.

use super::*;

impl<'a> Comparison<'a> {
    /// The fields the code reads against the ones the model is told about.
    pub(super) fn fields(&mut self, tool: &'a Described, runs: &[&'a Run]) {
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
        let takes_more = same_name.iter().any(|d| d.fields.takes_more);
        // One that the model must give and nobody reads is the same field all the same.
        let is_wanted = |name: &str| {
            let mut described = same_name.iter();
            described.all(|d| d.fields.needed.get(name) == Some(&true))
        };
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
        let is_open = same_name.iter().all(is_whole) && more_at.is_none();
        let more = if is_open {
            MAY_GIVE_MORE.to_string()
        } else {
            more_at.map_or_else(|| MAY_HAVE_MORE.to_string(), said)
        };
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
                let is_as_written = |d: &Described| d.changed.is_none() && d.added.is_empty();
                let has = |d: &&&Described| {
                    d.fields.describes(field)
                        || (!is_as_written(d) && d.fields.needed.contains_key(field))
                };
                let with = same_name.iter().filter(has).count();
                if with == same_name.len() || !told.insert(field) {
                    continue;
                }
                // The code tries some names one after the other. One of them is enough, and where
                // the description has none the first stands for all.
                let mut others = read.any_of.iter().filter(|name| *name != field);
                let is_enough = others.any(|name| {
                    let mut described = same_name.iter();
                    described.any(|d| d.fields.needed.contains_key(name))
                });
                if is_enough || read.any_of.first().is_some_and(|first| first != field) {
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
                let mut described = same_name.iter();
                if described.any(|d| d.fields.only_required.contains(field)) {
                    if is_plain {
                        continue;
                    }
                    if described_instead.is_none() {
                        is_silent = false;
                        let stuck = Unsure {
                            place: read.place.clone(),
                            reason: ONLY_REQUIRED.to_string(),
                        };
                        let reason = format!("the description says that `{field}` must be given and does not say what it is, and the code reads it in {place}");
                        self.open(tool, reason, stuck);
                        continue;
                    }
                }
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
                } else if !same_name.iter().all(is_whole)
                    || (takes_more && !described_instead.is_some_and(is_wanted))
                    || may_be_added(field, described_instead)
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
        // The model says yes to something, and what checks the arguments refuses all else.
        let mut is_only_a_yes = true;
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
                let mut about = same_name.iter().map(|d| d.fields.about.get(field));
                is_only_a_yes &= about.all(|about| about.is_some_and(|about| about.is_set));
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
                is_likely: reads_any && may_be_gone.is_none() && !is_only_a_yes,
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
    uses.any(FieldUse::is_refused_without)
}

/// The described field that no code reads, when it is the only one and the code reads exactly one
/// field that no description has. One that lets the model think aloud is never read. The second part
/// is false for two that the model and the code can each do without and that have no word in common:
/// they may well be two fields.
fn swapped<'a>(same_name: &[&'a Described], runs: &[&'a Run]) -> Option<(&'a str, bool)> {
    let described: BTreeSet<&str> = same_name
        .iter()
        .flat_map(|d| d.fields.needed.keys().map(String::as_str))
        .filter(|name| same_name.iter().any(|d| d.fields.describes(name)))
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
