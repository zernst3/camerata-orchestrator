//! What nobody can tell, by cause: one line for each cause, with the number of messages behind it
//! and its places. It is never a row, because no person can decide it from the code.

use super::compare::{Comparison, Outcome, Reason, Silence};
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

const BUILT: &str = "a name that is put together at run time could fit";

/// A cause with its file, the number of its messages, and its places: repository, file and line.
type Counted = ((String, String, String), usize, Vec<(String, String, u32)>);

pub fn notes(lists: &Lists, found: &Comparison) -> Vec<Note> {
    // The cause, with the file it stands in when that is what a person looks at; the message; and
    // the place.
    let mut items = Vec::new();
    let mut add = |cause: String, file: Option<()>, at: (&str, &Place), message: Option<String>| {
        let (repo, place) = at;
        let (in_repo, in_file) = match file {
            Some(()) => (repo.to_string(), place.file.clone()),
            None => (String::new(), String::new()),
        };
        let place = (repo.to_string(), place.file.clone(), place.line);
        items.push(((cause, in_repo, in_file), message, place));
    };
    for (end, outcome) in lists.ends.iter().zip(&found.outcomes) {
        let reason = match outcome {
            Outcome::NotCompared(reason) => reason,
            Outcome::Silent(Silence::SomethingElse) => {
                add(
                    Reason::NotProven.to_string(),
                    None,
                    (&end.repo, &end.place),
                    None,
                );
                continue;
            }
            _ => continue,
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
    for doubt in &found.doubts {
        let end = &lists.ends[doubt.end];
        let what = words::path(&doubt.path);
        let message = format!("{} {} {} {what}", end.road.name, end.channel, end.name);
        let why = doubt.why.words().to_string();
        add(why, None, (&end.repo, &doubt.place), Some(message));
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
    let note = |((cause, _, _), messages, mut places): Counted| {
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
