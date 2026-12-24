//! Names that differ only in their spelling (#1776). Many apps and servers change the names on the
//! way (`dueDate` in one, `due_date` in the other) in a setting, a mapper, a serializer, a package
//! or a helper around every request, and then nothing is wrong.
//!
//! Code cannot prove that nothing does. So such a difference is never certain: it becomes a row
//! that is held for a person's decision, with what was read, the places that could change the
//! names, and the one check that settles it. The places found here only help to look.

mod signs;
mod start;

use std::collections::BTreeSet;

use camerata_api_types::app_server::{Difference, What};

use super::answers::Answer;
use super::RepoCode;
use crate::app_server::entries::spells_name;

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
    /// Why there is no difference to ask about: the framework of the server changes it by itself.
    pub by_itself: Option<&'static str>,
}

/// What the row says about a difference that a person has to decide.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    read: Vec<String>,
    not_read: Vec<String>,
    more: usize,
    /// The line that changes the names, when the reviewer read one and names it.
    pub changed_at: Option<String>,
}

impl Spelling {
    pub fn of(d: &Difference, app: &RepoCode, server: &RepoCode) -> Self {
        let sides = match app.repo == server.repo {
            true => vec![app],
            false => vec![app, server],
        };
        let mut found: Vec<Spot> = Vec::new();
        for side in &sides {
            found.extend(lines_of(side, signs::certain));
        }
        found.extend(lines_of(server, start::starts));
        // A mapper holds both spellings, and the one of the other side stands out.
        let holding = |side: &RepoCode, names: &[String]| {
            lines_of(side, |_, text| {
                let lines = (1usize..).zip(text.lines());
                let holds = |line: &str| names.iter().any(|name| spells_name(line, name));
                lines.filter(|(_, l)| holds(l)).map(|(n, _)| n).collect()
            })
        };
        if sides.len() == 2 {
            found.extend(holding(app, &d.other_spelling));
            found.extend(holding(server, &d.names));
        }
        let mut seen = BTreeSet::new();
        found.retain(|spot| seen.insert((spot.path.clone(), spot.line)));
        let more = found.len().saturating_sub(MOST_PLACES);
        found.truncate(MOST_PLACES);
        Spelling {
            places: found,
            more,
            by_itself: converts_by_itself(d),
        }
    }

    /// What the row says after this answer. `read` says whether the reviewer read a line.
    pub fn held(
        &self,
        answer: &Answer,
        code: &[RepoCode],
        read: impl Fn(&str, usize) -> bool,
    ) -> Held {
        let (seen, left): (Vec<&Spot>, Vec<&Spot>) =
            (self.places.iter()).partition(|spot| read(&spot.path, spot.line));
        let shown = |spots: Vec<&Spot>| spots.iter().map(|s| s.shown.clone()).collect();
        let said = answer.spelling.as_ref();
        let changed_at = said
            .and_then(|said| said.changed_at.as_ref())
            .filter(|at| read(&at.path, at.line))
            .and_then(|at| {
                let side = code.iter().find(|c| at.path.starts_with(&c.in_room("")))?;
                let path = at.path.strip_prefix(&side.in_room(""))?;
                let (_, text) = side.files.iter().find(|(own, _)| own == path)?;
                let line = text.lines().nth(at.line.checked_sub(1)?)?;
                let does_something =
                    !signs::is_comment(line) && line.chars().any(char::is_alphanumeric);
                does_something.then(|| in_words(side, path, at.line))
            });
        Held {
            read: shown(seen),
            not_read: shown(left),
            more: self.more,
            changed_at,
        }
    }
}

impl Held {
    /// What was read and what could change the names.
    pub fn in_words(&self) -> String {
        let named = |places: &[String], more: usize| {
            let first: Vec<&str> = places.iter().take(MOST_NAMED).map(String::as_str).collect();
            let more = more + places.len().saturating_sub(MOST_NAMED);
            match more {
                0 => first.join("; "),
                n if first.is_empty() => format!("{n} more"),
                n => format!("{}; and {n} more", first.join("; ")),
            }
        };
        let mut text = "The call and the address of the server were read.".to_string();
        if let Some(at) = &self.changed_at {
            text.push_str(&format!(
                " The reviewer names a line that changes it: {at}."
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

/// The one check that settles such a difference.
pub fn check(d: &Difference) -> String {
    let names: Vec<String> = d.names.iter().map(|n| format!("`{n}`")).collect();
    let names = names.join(", ");
    let call = d.method.as_deref().unwrap_or_default();
    let call = format!("`{}`", format!("{call} {}", d.address).trim());
    match d.what {
        What::NotSent => format!(
            "Look at one real request {call} in the browser's network view: when the server accepts \
             it, nothing is wrong."
        ),
        _ => format!(
            "Look at one real answer of {call} in the browser's network view, and at the page that \
             shows it: when the answer holds {names}, or the page shows the value, nothing is wrong."
        ),
    }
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

/// What a framework does without a line in the code. ASP.NET Core writes the names of an answer in
/// camelCase, and like Go it reads them whatever their case.
fn converts_by_itself(d: &Difference) -> Option<&'static str> {
    let mut pairs = d.names.iter().zip(&d.other_spelling);
    if !pairs.all(|(one, other)| one.eq_ignore_ascii_case(other)) {
        return None;
    }
    let path = &d.compared_with.as_ref()?.place.path;
    let kind = path.rsplit_once('.').map_or("", |(_, kind)| kind);
    let does = matches!(kind, "cs" | "vb" | "fs") || (kind == "go" && d.what == What::NotSent);
    does.then_some(
        "the names differ only in upper and lower case, which the framework of the server changes \
         or accepts without a line in the code",
    )
}

/// The lines `pick` finds in the running code of a side.
fn lines_of(side: &RepoCode, pick: impl Fn(&str, &str) -> Vec<usize>) -> Vec<Spot> {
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
