//! What nobody can tell, by cause: one line for each cause, with the number of messages behind it
//! and its places. It is never a row, because no person can decide it from the code.

use std::collections::BTreeSet;

use super::compare::{Comparison, NameOnly, Outcome, Reason, Silence};
use super::fields::words;
use super::form::Lists;
use super::readers::is_compared;
use crate::client_server::Place;
use crate::ends_notes::by_cause;

/// One cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub cause: String,
    /// The messages that nobody can tell about because of it. None for a tool that isn't read.
    pub messages: usize,
    /// The repositories and the places of the cause.
    pub places: Vec<(String, Place)>,
}

const ONE_END: &str = "the other end of events that a library or another page may send or take";
const HANDED_ON: &str =
    "the fields of messages that a receiver hands on whole, or takes in a way the code doesn't show";
const OF_KIND: &str = "the fields of messages of this kind";
const BUILT: &str = "a name that is put together at run time could fit";

/// A cause, the number of its messages, and its places: repository, file and line.
type Counted = (String, usize, Vec<(String, String, u32)>);

pub fn notes(lists: &Lists, found: &Comparison) -> Vec<Note> {
    // The cause, the message and the place.
    let mut items = Vec::new();
    let mut add = |cause: String, (repo, place): (&str, &Place), message: Option<String>| {
        let place = (repo.to_string(), place.file.clone(), place.line);
        items.push((cause, message, place));
    };
    for (end, outcome) in lists.ends.iter().zip(&found.outcomes) {
        let reason = match outcome {
            Outcome::NotCompared(reason) => reason,
            Outcome::Silent(Silence::OneEnd) => {
                add(ONE_END.to_string(), (&end.repo, &end.place), None);
                continue;
            }
            Outcome::Silent(Silence::SomethingElse) => {
                add(Reason::NotProven.to_string(), (&end.repo, &end.place), None);
                continue;
            }
            _ => continue,
        };
        let message = Some(format!("{} {} {}", end.road.name, end.channel, end.name));
        let own = (end.repo.as_str(), &end.place);
        match reason {
            Reason::BuiltAtRunTime => add(BUILT.to_string(), own, message),
            Reason::NotShown(why) => add((*why).to_string(), own, message),
            Reason::MayBe { repo, place, why } => {
                add(why.unwrap_or(BUILT).to_string(), (repo, place), message);
            }
            Reason::NotRead { repo, place, why } => {
                add(why.clone(), (repo, place), message);
            }
            Reason::NoOtherSide | Reason::Outside(_) => add(reason.to_string(), own, message),
            Reason::NotProven => add(reason.to_string(), own, message),
        }
    }
    for doubt in &found.doubts {
        let end = &lists.ends[doubt.end];
        let what = words::path(&doubt.path);
        let message = format!("{} {} {} {what}", end.road.name, end.channel, end.name);
        let why = doubt.why.words().to_string();
        // The one sender that hands on a whole object, for all that is read of it.
        let place = match doubt.by.map(|by| &lists.ends[by]) {
            Some(by) => (by.repo.as_str(), &by.place),
            None => (end.repo.as_str(), &doubt.place),
        };
        add(why, place, Some(message));
    }
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    for (at, why) in &found.by_name_only {
        let end = &lists.ends[*at];
        let cause = match why {
            NameOnly::HandedOn => HANDED_ON.to_string(),
            // One place says it for the kind.
            NameOnly::Kind if !kinds.insert(end.road.name) => continue,
            NameOnly::Kind => format!("{OF_KIND}: {}", end.road.name),
        };
        add(cause, (&end.repo, &end.place), None);
    }
    for gap in &lists.gaps {
        if let Some(road) = gap.road.filter(|road| !is_compared(road)) {
            add(
                format!("{}: {road}", gap.why),
                (&gap.repo, &gap.place),
                None,
            );
        }
    }
    let note = |(cause, messages, mut places): Counted| {
        places.sort();
        let places = places.into_iter().map(|(repo, file, line)| {
            let end_line = line;
            (
                repo,
                Place {
                    file,
                    line,
                    end_line,
                },
            )
        });
        Note {
            cause,
            messages,
            places: places.collect(),
        }
    };
    by_cause(items).into_iter().map(note).collect()
}
