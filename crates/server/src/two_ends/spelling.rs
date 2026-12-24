//! Names that differ only in their spelling (#1776). Many apps change the names on the way
//! (`dueDate` in one, `due_date` in the other) in a setting, a mapper, a serializer, a package or a
//! helper around every request, and then nothing is wrong.
//!
//! Code cannot prove that nothing does. So such a difference is never certain: it becomes a row
//! that is held for a person's decision, with what was read, the places that could change the
//! names, and the one check that settles it. The places found here only help to look.

pub(crate) mod signs;

use std::collections::BTreeSet;

use camerata_api_types::site_key::OneCall;

use super::answers::SpellingRead;
use super::{out_of_room, RepoCode, Step};

/// The most lines the reviewer is asked to look at.
const MOST_PLACES: usize = 40;
/// The most lines a row names in one list.
const MOST_NAMED: usize = 8;

/// A line that could change how a name is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// Its file in the reviewer's room.
    pub path: String,
    pub line: usize,
    /// The place in words for a reader of the report.
    shown: String,
}

/// What a question about the spelling of names needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelling {
    pub places: Vec<Spot>,
    /// How many more there are than the reviewer is asked to look at.
    pub more: usize,
    /// Why there is no difference to ask about: a framework changes it by itself.
    pub by_itself: Option<&'static str>,
}

/// What the row says about a difference that a person has to decide.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    read: Vec<String>,
    not_read: Vec<String>,
    more: usize,
    /// The lines that change the names, by the reviewer, who read them. Code can't tell whether they
    /// do.
    changed_at: Vec<String>,
}

/// One place of the app that writes names in another way than the other end does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelled {
    /// The call or the query, with its file.
    pub call: String,
    pub line: usize,
    /// The names in both spellings.
    pub names: String,
    /// The place of the other end, or nothing when no file has it.
    pub there: String,
    /// Whether the code does not show which other end the call goes to, and it was worked out.
    pub worked_out: bool,
}

impl Spelled {
    /// The call as a later run knows it again: its own line and the place of the other end may
    /// change without it.
    pub fn as_call(&self) -> OneCall {
        OneCall {
            what: format!("{}: {}", self.call, self.names),
            line: self.line,
        }
    }
}

impl Spelling {
    /// The first of the places `found`, each once.
    pub fn new(mut found: Vec<Spot>, by_itself: Option<&'static str>) -> Self {
        let mut seen = BTreeSet::new();
        found.retain(|spot| seen.insert((spot.path.clone(), spot.line)));
        let more = found.len().saturating_sub(MOST_PLACES);
        found.truncate(MOST_PLACES);
        Spelling {
            places: found,
            more,
            by_itself,
        }
    }

    /// What the row says after an answer. `read` says whether the reviewer read a line.
    pub fn held(
        &self,
        said: Option<&SpellingRead>,
        code: &[RepoCode],
        read: impl Fn(&str, usize) -> bool,
    ) -> Held {
        let (seen, left): (Vec<&Spot>, Vec<&Spot>) =
            (self.places.iter()).partition(|spot| read(&spot.path, spot.line));
        let shown = |spots: Vec<&Spot>| spots.iter().map(|s| s.shown.clone()).collect();
        let changed_at = said
            .and_then(|said| said.changed_at.as_ref())
            .filter(|at| read(&at.path, at.line))
            .and_then(|at| {
                let (side, path) = out_of_room(code, &at.path)?;
                let line = side.text_of(path)?.lines().nth(at.line.checked_sub(1)?)?;
                let does_something =
                    !signs::is_comment(line) && line.chars().any(char::is_alphanumeric);
                does_something.then(|| in_words(side, path, at.line))
            });
        Held {
            read: shown(seen),
            not_read: shown(left),
            more: self.more,
            changed_at: changed_at.into_iter().collect(),
        }
    }
}

impl Held {
    /// What was read for several differences together.
    pub fn of_all<'h>(all: impl IntoIterator<Item = &'h Held>) -> Held {
        let mut whole = Held::default();
        let add = |to: &mut Vec<String>, from: &[String]| {
            for place in from {
                if !to.contains(place) {
                    to.push(place.clone());
                }
            }
        };
        for one in all {
            add(&mut whole.read, &one.read);
            add(&mut whole.not_read, &one.not_read);
            add(&mut whole.changed_at, &one.changed_at);
            whole.more = whole.more.max(one.more);
        }
        whole.not_read.retain(|place| !whole.read.contains(place));
        whole
    }

    /// What was read and what could change the names. `both` names the two places.
    pub fn in_words(&self, both: &str) -> String {
        let named = |places: &[String], more: usize| {
            let first: Vec<&str> = places.iter().take(MOST_NAMED).map(String::as_str).collect();
            let more = more + places.len().saturating_sub(MOST_NAMED);
            match more {
                0 => first.join("; "),
                n if first.is_empty() => format!("{n} more"),
                n => format!("{}; and {n} more", first.join("; ")),
            }
        };
        let mut text = format!("{both} were read.");
        if !self.changed_at.is_empty() {
            let (this, one) = match self.changed_at.len() {
                1 => ("this line", "the one that changes"),
                _ => ("these lines", "the ones that change"),
            };
            text.push_str(&format!(
                " The reviewer names {this} as {one} it: {}. Look there first.",
                named(&self.changed_at, 0)
            ));
        }
        if !self.read.is_empty() {
            let read = named(&self.read, 0);
            text.push_str(&format!(
                " These places could change the spelling and were read: {read}."
            ));
        }
        if !self.not_read.is_empty() || self.more > 0 {
            let left = named(&self.not_read, self.more);
            text.push_str(&format!(
                " These could change it and were not read: {left}."
            ));
        }
        if self.read.is_empty() && self.not_read.is_empty() {
            text.push_str(" No place that could change the spelling was found.");
        }
        text
    }
}

/// The most places that the row about several differences lists.
const MOST_LISTED: usize = 60;

/// What the row about several differences says: every place on a line of its own, what was read and
/// the check.
pub fn in_one_row(all: &[Spelled], step: &Step, kind: &str, held: &str, check: &str) -> String {
    let mut by_place: Vec<(&Spelled, Vec<String>)> = Vec::new();
    for one in all {
        let names = format!("{}{}", one.names, one.there);
        let is_it = |(known, _): &&mut (&Spelled, Vec<String>)| {
            (&known.call, known.line) == (&one.call, one.line)
        };
        match by_place.iter_mut().find(is_it) {
            Some((_, known)) => known.push(names),
            None => by_place.push((one, vec![names])),
        }
    }
    let count = match by_place.len() {
        1 => "1 place".to_string(),
        n => format!("{n} places"),
    };
    let worked_out = all.iter().filter(|one| one.worked_out).count();
    let (mark, worked_out) = match worked_out {
        0 => ("", String::new()),
        n => {
            let (mark, calls) = match n == all.len() {
                true => (
                    "",
                    "The code does not show which server answers these calls.",
                ),
                false => (
                    " *",
                    "* The code does not show which server answers this call.",
                ),
            };
            let how = "That it is this one was worked out from the other calls of the app.";
            (mark, format!("{calls} {how}\n"))
        }
    };
    let more = by_place.len().saturating_sub(MOST_LISTED);
    let listed = by_place.iter().take(MOST_LISTED);
    let mut listed: String = listed
        .map(|(one, names)| {
            let mark = if one.worked_out { mark } else { "" };
            let names = names.join(", ");
            format!("- {}, line {}: {names}{mark}\n", one.call, one.line)
        })
        .collect();
    if more > 0 {
        listed.push_str(&format!(
            "- and {more} more, which the saved report lists\n"
        ));
    }
    let (with, cause) = (step.with, step.one_cause);
    format!(
        "The app and {with} write the names of {kind} in two ways, in {count}:\n{listed}{worked_out}\
         Only the spelling differs, and something on the way may change it. {cause} {held} {check} A \
         request that does not go the same way needs a look of its own."
    )
}

/// Lines in words for the reviewer.
pub fn on_sheet(places: &[Spot]) -> Vec<String> {
    let mut by_file: Vec<(&str, Vec<String>)> = Vec::new();
    for spot in places {
        let line = spot.line.to_string();
        match by_file.iter_mut().find(|(path, _)| *path == spot.path) {
            Some((_, lines)) => lines.push(line),
            None => by_file.push((&spot.path, vec![line])),
        }
    }
    by_file
        .into_iter()
        .map(|(path, lines)| format!("{path} at line {}", lines.join(", ")))
        .collect()
}

/// The lines `pick` finds in the running code of a side.
pub fn lines_of(side: &RepoCode, pick: impl Fn(&str, &str) -> Vec<usize>) -> Vec<Spot> {
    let files = side.files.iter();
    files
        .filter(|(path, _)| !signs::holds_no_running_code(path))
        .flat_map(|(path, text)| {
            let lines = pick(path, text).into_iter();
            lines.map(|line| Spot {
                path: side.in_room(path),
                line,
                shown: in_words(side, path, line),
            })
        })
        .collect()
}

fn in_words(side: &RepoCode, path: &str, line: usize) -> String {
    format!("`{path}` line {line} in {}", side.repo)
}
