//! What nobody can tell, by cause: one line for each cause, with the number of messages behind it
//! and its places. It is never a row, because no person can decide it from the code.

use std::collections::{BTreeMap, BTreeSet};

use super::compare::{Comparison, Outcome, Reason};
use super::form::Lists;
use super::readers::is_compared;
use crate::client_server::Place;

/// One cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub cause: String,
    /// The messages that nobody can tell about because of it. None for a tool that isn't read.
    pub messages: usize,
    /// The repositories and the places of the cause.
    pub places: Vec<(String, Place)>,
}

const BUILT: &str = "a name that is put together at run time could fit";

#[derive(Default)]
struct Found {
    messages: BTreeSet<String>,
    places: BTreeSet<(String, String, u32)>,
}

pub fn notes(lists: &Lists, found: &Comparison) -> Vec<Note> {
    // The cause, and the file it stands in when that is what a person looks at.
    let mut causes: BTreeMap<(String, String, String), Found> = BTreeMap::new();
    let mut add = |cause: String, file: Option<()>, at: (&str, &Place), message: Option<String>| {
        let (repo, place) = at;
        let (in_repo, in_file) = match file {
            Some(()) => (repo.to_string(), place.file.clone()),
            None => (String::new(), String::new()),
        };
        let known = causes.entry((cause, in_repo, in_file)).or_default();
        known.messages.extend(message);
        let place = (repo.to_string(), place.file.clone(), place.line);
        known.places.insert(place);
    };
    for (end, outcome) in lists.ends.iter().zip(&found.outcomes) {
        let Outcome::NotCompared(reason) = outcome else {
            continue;
        };
        let message = Some(format!("{} {} {}", end.road.name, end.channel, end.name));
        let own = (end.repo.as_str(), &end.place);
        match reason {
            Reason::BuiltAtRunTime => add(BUILT.to_string(), Some(()), own, message),
            Reason::NotShown(why) => add((*why).to_string(), Some(()), own, message),
            Reason::MayBe { repo, place, why } => {
                add(
                    why.unwrap_or(BUILT).to_string(),
                    Some(()),
                    (repo, place),
                    message,
                );
            }
            Reason::NotRead { repo, place, why } => {
                add(why.clone(), Some(()), (repo, place), message);
            }
            Reason::NoOtherSide => add(format!("{reason}: {}", end.road.name), None, own, message),
            Reason::Outside(_) => add(reason.to_string(), None, own, message),
            Reason::NotProven => add(reason.to_string(), Some(()), own, message),
        }
    }
    for gap in &lists.gaps {
        if let Some(road) = gap.road.filter(|road| !is_compared(road)) {
            add(
                format!("{}: {road}", gap.why),
                None,
                (&gap.repo, &gap.place),
                None,
            );
        }
    }
    let note = |((cause, _, _), found): ((String, String, String), Found)| Note {
        cause,
        messages: found.messages.len(),
        places: found
            .places
            .into_iter()
            .map(|(repo, file, line)| {
                let place = Place {
                    file,
                    line,
                    end_line: line,
                };
                (repo, place)
            })
            .collect(),
    };
    let mut notes: Vec<Note> = causes.into_iter().map(note).collect();
    // The cause that hides most first.
    notes.sort_by_key(|note| std::cmp::Reverse(note.messages));
    notes
}
