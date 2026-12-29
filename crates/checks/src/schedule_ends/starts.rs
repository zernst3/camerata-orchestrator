//! What a schedule starts by its name instead of an address, such as a task, a script or a command,
//! and the times that schedules are written with.

use super::form::{NotCompared, Why};
use super::times::Fault;
use crate::client_server::Place;
use crate::ends_shared::spot;

/// What the name of a start names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thing {
    /// A task of a queue, or a function that a list of schedules names.
    Task,
    /// A file that is run.
    File,
    /// A name under `scripts` in `package.json`.
    Script,
    /// A command of `manage.py`.
    Command,
    /// A target of a Makefile.
    Target,
    /// A function that is deployed by itself.
    Function,
    /// The part of a worker that the clock calls.
    Handler,
}

/// The other end of a start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Found,
    /// A package, a tool or the system brings it.
    Elsewhere,
    /// Nothing has the name. The place is the nearest thing, when there is one.
    Missing(Option<Place>),
    /// The same, and a file that was read decides it: `package.json` has no such script.
    NotThere(Option<Place>),
    /// The function is there, and nothing makes it a task.
    NoTask(Place),
    NotShown(Why),
}

/// One thing that a schedule starts by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub thing: Thing,
    pub name: String,
    pub end: End,
    pub place: Place,
}

/// One time of a schedule that could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Time {
    pub written: String,
    pub fault: Option<Fault>,
    pub place: Place,
}

/// A start with no other end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    pub thing: Thing,
    pub name: String,
    pub at: Place,
    pub other: Option<Place>,
    /// The function is there and is no task.
    pub is_there: bool,
}

/// The result: read = agree + elsewhere + wrong + not compared.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Starts {
    pub read: usize,
    pub agree: usize,
    pub elsewhere: usize,
    pub wrong: Vec<Wrong>,
    pub not_compared: Vec<NotCompared>,
    /// Every time that could be read, and those that are wrong.
    pub times: usize,
    pub wrong_times: Vec<Time>,
}

/// `files_whole` is false when the list of files was cut off: then nothing is called missing.
pub(super) fn compare(starts: &[Start], times: &[Time], files_whole: bool) -> Starts {
    let mut found = Starts {
        read: starts.len(),
        times: times.len(),
        wrong_times: times
            .iter()
            .filter(|t| t.fault.is_some())
            .cloned()
            .collect(),
        ..Starts::default()
    };
    for start in starts {
        let mut open = |why| {
            found.not_compared.push(NotCompared {
                address: Some(start.name.clone()),
                why,
                at: start.place.clone(),
                because_of: None,
            });
        };
        let (other, is_there) = match &start.end {
            End::Found => {
                found.agree += 1;
                continue;
            }
            End::Elsewhere => {
                found.elsewhere += 1;
                continue;
            }
            End::NotShown(why) => {
                open(*why);
                continue;
            }
            End::Missing(_) if !files_whole => {
                open(Why::ListCutOff);
                continue;
            }
            End::Missing(other) | End::NotThere(other) => (other.clone(), false),
            End::NoTask(other) => (Some(other.clone()), true),
        };
        found.wrong.push(Wrong {
            thing: start.thing,
            name: start.name.clone(),
            at: start.place.clone(),
            other,
            is_there,
        });
    }
    found
}

impl Wrong {
    /// The difference in words. Always a fixed text.
    pub fn words(&self) -> &'static str {
        match self.thing {
            Thing::Task if self.is_there => {
                "the schedule names a function that nothing makes a task"
            }
            Thing::Task => "no code has the task that the schedule names",
            Thing::File => "the file that the schedule runs isn't in the repository",
            Thing::Script => "`package.json` has no script with the name that the schedule runs",
            Thing::Command => "no command has the name that the schedule runs",
            Thing::Target => "the Makefile has no target with the name that the schedule runs",
            Thing::Function => "no function has the name that the schedule calls",
            Thing::Handler => "the worker has a schedule, and its code has no such function",
        }
    }
}

impl Starts {
    /// How many differences there are.
    pub fn rows(&self) -> usize {
        self.wrong.len() + self.wrong_times.len()
    }

    /// The numbers, each sentence with a space in front. Nothing when there is nothing to count.
    pub(super) fn numbers(&self) -> String {
        let mut said = String::new();
        if self.read > 0 {
            said = format!(
                " Schedules that start something by its name: {}. Found: {}, brought by a package \
                 or a tool: {}, missing: {}, nobody can tell: {}.",
                self.read,
                self.agree,
                self.elsewhere,
                self.wrong.len(),
                self.not_compared.len(),
            );
        }
        if self.times > 0 {
            let wrong = self.wrong_times.len();
            said += &format!(" Times read: {}, wrong: {wrong}.", self.times);
        }
        said
    }

    pub(super) fn sentences(&self) -> impl Iterator<Item = String> + '_ {
        let wrong = self.wrong.iter().map(|w| {
            let other = w.other.as_ref();
            let other = other.map_or_else(String::new, |o| format!(" See {}.", spot(o)));
            format!("`{}` in {}: {}.{other}", w.name, spot(&w.at), w.words())
        });
        let times = self.wrong_times.iter().map(|t| {
            let words = t.fault.map_or("", Fault::words);
            format!("`{}` in {}: {words}.", t.written, spot(&t.place))
        });
        wrong.chain(times)
    }
}

/// A name as it may be shown: a plain one that holds no secret.
pub(super) fn shown(name: &str) -> Option<String> {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_./:-@".contains(c);
    let is_short = !name.is_empty() && name.len() <= 160;
    (is_short
        && name.chars().all(is_plain)
        && camerata_secrets::detect_client_secrets(name).is_empty())
    .then(|| name.to_string())
}

pub(super) fn at(path: &str, line: usize) -> Place {
    let line = u32::try_from(line).unwrap_or(u32::MAX);
    Place {
        file: path.to_string(),
        line,
        end_line: line,
    }
}

/// Whether two names are one name written differently: a mistake of one or two letters, or one word
/// more, less or other among at least three.
pub(super) fn is_near(one: &str, other: &str) -> bool {
    if crate::setting_ends::names::is_slip(one, other) {
        return true;
    }
    let words = |name: &str| -> Vec<String> {
        let parts = name.split(|c: char| !c.is_ascii_alphanumeric());
        parts
            .filter(|w| !w.is_empty())
            .map(str::to_ascii_lowercase)
            .collect()
    };
    let (a, b) = (words(one), words(other));
    let shared = a.iter().filter(|w| b.contains(w)).count();
    shared >= 2 && shared + 1 >= a.len().max(b.len())
}
