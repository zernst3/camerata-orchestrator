//! The result as lines for the operator. Each row of [`Comparison::rows`] is one line, and each
//! [`Note`](super::Note) one more.

use std::collections::BTreeSet;

use super::compare::{Comparison, Difference, Kind, Like};
use super::fields::words;
use super::form::{End, Lists, Side};
use super::nameless::NAMELESS;
use super::notes::notes;
use crate::client_server::Place;
use crate::ends_notes::listed;
use crate::ends_shared::spot;

impl Comparison {
    /// What the operator reads: the numbers, each difference, and what nobody can tell. Empty when
    /// the code has nothing to do with messages.
    pub fn lines(&self, lists: &Lists) -> Vec<String> {
        let notes = notes(lists, self);
        if lists.ends.is_empty() && notes.is_empty() {
            return Vec::new();
        }
        // An answer is part of the message it answers.
        let ends = lists.ends.iter().filter(|e| !e.road.is_of_answers());
        let (sent, received): (Vec<&End>, Vec<&End>) = ends.partition(|e| e.side == Side::Sends);
        // `send("move", a); send("move", b);` on one line is one place.
        let count = |ends: Vec<&End>| {
            let places = ends.into_iter().map(|e| {
                let at = (&e.repo, &e.place.file, e.place.line);
                (at, e.road.name, &e.channel, &e.name)
            });
            places.collect::<BTreeSet<_>>().len()
        };
        let (sent, received) = (count(sent), count(received));
        let mut lines = vec![format!(
            "Sent in {sent}, received in {received}, to look at: {}.",
            self.rows()
        )];
        let rows = self.differences.iter().enumerate().filter(|(at, d)| {
            let other = d.alike.as_ref().and_then(|a| a.difference);
            other.is_none_or(|other| other >= *at)
        });
        lines.extend(rows.map(|(_, d)| sentence(d, &lists.ends)));
        lines.extend(notes.iter().map(|note| {
            let places = by_file(&note.places);
            match note.messages {
                0 => format!("Not read: {}, in {places}.", note.cause),
                1 => format!("Can't tell about 1 message: {}, in {places}.", note.cause),
                n => format!(
                    "Can't tell about {n} messages: {}, in {places}.",
                    note.cause
                ),
            }
        }));
        lines
    }
}

/// The most lines that are named of one file. The rest is counted.
const MOST_LINES: usize = 5;

/// Places in the order of their files, each file once: `src/a.ts:3, 9, src/b.ts:4`.
fn by_file(places: &[(String, Place)]) -> String {
    let mut files: Vec<(String, Vec<u32>)> = Vec::new();
    for (repo, place) in places {
        let file = format!("{repo} {}", place.file);
        match files.iter_mut().find(|(known, _)| *known == file) {
            Some((_, lines)) => lines.push(place.line),
            None => files.push((file, vec![place.line])),
        }
    }
    listed(files.into_iter().map(|(file, lines)| {
        let named: Vec<String> = lines.iter().take(MOST_LINES).map(u32::to_string).collect();
        let named = named.join(", ");
        match lines.len().saturating_sub(MOST_LINES) {
            0 => format!("{file}:{named}"),
            more => format!("{file}:{named} and {more} more"),
        }
    }))
}

fn in_repo(repo: &str, place: &Place) -> String {
    format!("{repo} {}", spot(place))
}

fn sentence(difference: &Difference, ends: &[End]) -> String {
    let place = |at: &usize| in_repo(&ends[*at].repo, &ends[*at].place);
    let mut places: Vec<String> = Vec::new();
    for place in difference.ends.iter().map(place) {
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let places = listed(places);
    let what = difference.ends.first().map_or_else(String::new, |at| {
        let end = &ends[*at];
        match end.channel.to_string().as_str() {
            _ if end.name.plain() == Some(NAMELESS) => format!("{NAMELESS} ({})", end.road.name),
            "" | "*" => format!("`{}` ({})", end.name, end.road.name),
            channel => format!("`{}` on `{channel}` ({})", end.name, end.road.name),
        }
    });
    let mut line = match difference.kind {
        Kind::NobodyReceives => format!("{what} is sent in {places}, and nothing receives it."),
        Kind::NobodySends => format!("{what} is received in {places}, and nothing sends it."),
        Kind::OtherParts => {
            let Some((part, end)) = difference.part.as_ref().zip(difference.ends.first()) else {
                return what;
            };
            let reads = in_repo(&ends[*end].repo, &part.read);
            let gives = listed(difference.ends[1..].iter().map(place));
            let instead = part.instead.as_deref();
            let words = words::sentence(
                part.wrong,
                (&part.path, part.name.as_deref()),
                instead,
                (&reads, &gives),
            );
            format!("{what}: {words}")
        }
    };
    if let Some(alike) = &difference.alike {
        let other = alike.ends.first().map(|at| &ends[*at].name);
        let others = listed(alike.ends.iter().map(place));
        let why = match alike.why {
            Like::SameSide => "stands on the same side of the connection",
            Like::Spelling => "is nearly the same name",
            Like::Writing => "is the same name in other letters or signs",
            Like::NotStarted => "has the same name, and nothing starts it",
            Like::LooseToo => "has no other end either",
            Like::LooseBesideOpen => {
                "has no other end either, unless a name that is put together at run time is one"
            }
        };
        if let Some(other) = other {
            line += &format!(" `{other}` in {others} {why}.");
        }
    }
    if let Some((repo, place)) = &difference.told {
        line += &format!(" A text speaks of it in {}.", in_repo(repo, place));
    }
    if let Some((repo, place)) = &difference.beside {
        line += &format!(" Its channel also stands in {}.", in_repo(repo, place));
    }
    match difference.is_held() {
        true => format!("For a person to decide: {line}"),
        false => line,
    }
}
