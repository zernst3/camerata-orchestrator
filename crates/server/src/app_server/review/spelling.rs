//! Names that differ only in their spelling (#1776). Many apps and servers change the names on the
//! way (`dueDate` in one, `due_date` in the other) in a setting, a mapper, a serializer or a helper
//! around every request, and then nothing is wrong.
//!
//! No list of patterns knows every converter. So such a difference is certain only when the
//! reviewer has read all of this and says that nothing converts: every line in either repository
//! that holds the spelling of the other side, the file that starts the server with what it mounts,
//! and the code that the request and its answer go through. What was not read, not found, or is
//! more than a reviewer is asked to read leaves the difference open, and the reason says which.

mod signs;
mod start;
mod way;

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_server::{Difference, What};

use super::answers::{ReadAt, SpellingRead};
use super::RepoCode;
use crate::app_server::entries::spells_name;
pub use way::Index;
use way::Lines;

/// The most lines with a sign of a conversion the reviewer is asked to read, and the most lines in
/// the files of the app's helpers that work with names. Code with more of them changes names as a
/// rule.
const MOST_SIGNS: usize = 40;
/// The most lines with the spelling of the other side.
const MOST_SPELLED: usize = 200;
/// The most lines in all.
const MOST_LINES: usize = 3000;

/// How many places the reviewer is told of at once when it left them out.
const MOST_NAMED: usize = 40;

/// What a question about the spelling of names needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelling {
    /// The lines that have to be read, by file and with their path in the room.
    pub places: Vec<Lines>,
    /// Why the difference stays open, whatever the reviewer reads.
    pub never: Option<String>,
    /// The folders of the two sides in the room.
    app: String,
    server: String,
    /// The call and what it goes through in the app.
    way: Vec<Lines>,
}

/// Why the question stays open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaysOpen {
    /// What the reviewer still has to do, empty when nothing helps.
    pub to_reviewer: String,
    pub reason: String,
}

impl StaysOpen {
    fn as_it_is(reason: &str) -> Self {
        StaysOpen {
            to_reviewer: String::new(),
            reason: reason.to_string(),
        }
    }
}

impl Spelling {
    pub fn of(
        d: &Difference,
        app: &RepoCode,
        server: &RepoCode,
        call: &Lines,
        route: Option<&Lines>,
    ) -> Self {
        let is_one = app.repo == server.repo;
        let mut places: Vec<Lines> = Vec::new();
        let mut never: Vec<String> = Vec::new();

        let spelled = other_spelling(d, app, server, is_one);
        if spelled.len() > MOST_SPELLED {
            never.push(too_many(
                "lines hold the spelling of the other side",
                MOST_SPELLED,
            ));
        }
        places.extend(spelled);

        let sides = if is_one { vec![app] } else { vec![app, server] };
        let signs: Vec<Lines> = sides
            .iter()
            .flat_map(|side| lines_of(side, side.files.iter().map(|(p, _)| p), signs::certain))
            .collect();
        if signs.len() > MOST_SIGNS {
            never.push(too_many("lines may change names", MOST_SIGNS));
        }
        places.extend(signs);

        let own = way::way(app, call);
        // What the helpers of the call import counts too, unlike everything its page imports.
        let helpers: BTreeSet<&String> = own.places.iter().map(|(path, _)| path).collect();
        let helpers = helpers.into_iter().filter(|path| **path != call.0);
        let near: BTreeSet<String> = helpers
            .flat_map(|path| way::files_from(app, path, 1))
            .collect();
        let files = app.files.iter().map(|(p, _)| p);
        let near = files.filter(|path| near.contains(&app.in_room(path)));
        let with_names = lines_of(app, near, |_, text| signs::with_names(text));
        if with_names.len() > MOST_SIGNS {
            let what = "lines in the files that the call goes through work with names";
            never.push(too_many(what, MOST_SIGNS));
        }
        places.extend(with_names);

        let mut ways = Vec::new();
        ways.extend(route.map(|route| way::way(server, route)));
        let starts = start::starts(server, route.map(|(path, _)| path.as_str()));
        if starts.is_empty() {
            never.push("the file that starts the server was not found".to_string());
        } else if starts.len() > start::MOST_STARTS {
            never.push(too_many("files start a server", start::MOST_STARTS));
        } else {
            ways.extend(starts.iter().map(|path| way::way_of_start(server, path)));
        }
        if own.is_cut || ways.iter().any(|way| way.is_cut) {
            let what = "places lie on the way of the request through the code";
            never.push(too_many(what, way::MOST_PLACES));
        }
        places.extend(own.places.iter().cloned());
        places.extend(ways.into_iter().flat_map(|way| way.places));
        if let Some(why) = converts_by_itself(d) {
            never.push(why);
        }

        let places = merged(places, [app, server]);
        let lines: usize = places.iter().map(|(_, l)| l.end() + 1 - l.start()).sum();
        if lines > MOST_LINES {
            never.push(too_many("lines would have to be read", MOST_LINES));
        }
        Spelling {
            places,
            never: (!never.is_empty()).then(|| format!("{ONLY_SPELLED}{}", never.join("; "))),
            app: app.folder.clone(),
            server: server.folder.clone(),
            way: own.places,
        }
    }

    /// Whether the reviewer showed that the names arrive as they are written.
    pub fn is_ruled_out(
        &self,
        said: Option<&SpellingRead>,
        code: &[RepoCode],
        read: impl Fn(&str, usize) -> bool,
    ) -> Result<(), StaysOpen> {
        if let Some(why) = &self.never {
            return Err(StaysOpen::as_it_is(why));
        }
        let not_said = |to_reviewer: String| StaysOpen {
            to_reviewer,
            reason: format!(
                "{ONLY_SPELLED}the reviewer did not show the places where it would be changed"
            ),
        };
        let Some(said) = said else {
            return Err(not_said(
                "write down `spelling`: whether the names stay as they are written, and the lines \
                 of the app and of the server where they would be changed."
                    .to_string(),
            ));
        };
        if !said.stays {
            return Err(StaysOpen::as_it_is(&format!(
                "{ONLY_SPELLED}the reviewer says that something in between changes it or may"
            )));
        }
        for (side, folder, at) in [
            ("app", &self.app, &said.app),
            ("server", &self.server, &said.server),
        ] {
            let Some(at) = at.as_ref().filter(|at| holds_code(at, folder, code)) else {
                return Err(not_said(format!(
                    "`{side}` of `spelling` names no line of code in {folder}/: write down where \
                     the {side} would change the names."
                )));
            };
            if !read(&at.path, at.line) {
                return Err(not_said(format!(
                    "open {} at line {} and read the code there.",
                    at.path, at.line
                )));
            }
            let is_on_it = |(path, lines): &Lines| *path == at.path && lines.contains(&at.line);
            if side == "app" && !self.way.iter().any(is_on_it) {
                return Err(not_said(format!(
                    "{} line {} of `app` is neither the call nor in a function it goes through: \
                     write down the line where the names of this request would change.",
                    at.path, at.line
                )));
            }
        }
        self.all_read(read)
    }

    fn all_read(&self, read: impl Fn(&str, usize) -> bool) -> Result<(), StaysOpen> {
        let missing = |(path, lines): &Lines| {
            let first = lines.clone().find(|line| !read(path, *line))?;
            Some((path.clone(), first..=*lines.end()))
        };
        let left: Vec<Lines> = self.places.iter().filter_map(missing).collect();
        let Some((path, lines)) = left.first() else {
            return Ok(());
        };
        let named: Vec<String> = left.iter().take(MOST_NAMED).map(in_words).collect();
        let more = match left.len().saturating_sub(MOST_NAMED) {
            0 => String::new(),
            n => format!("; and {n} more places of the question"),
        };
        Err(StaysOpen {
            to_reviewer: format!(
                "read the code that may change the spelling of the names: {}{more}.",
                named.join("; ")
            ),
            reason: format!(
                "{ONLY_SPELLED}the reviewer did not read every place that may change it: {} left \
                 out, the first is {path} at line {}",
                left.len(),
                lines.start()
            ),
        })
    }
}

/// How every reason begins.
const ONLY_SPELLED: &str =
    "the two sides only spell a name differently, and it is not certain that \
                            nothing in between changes the spelling: ";

fn too_many(what: &str, most: usize) -> String {
    format!("more than {most} {what}, and {most} is the most that is followed and read")
}

/// Lines in words for the reviewer.
pub fn in_words((path, lines): &Lines) -> String {
    if lines.start() == lines.end() {
        format!("{path} at line {}", lines.start())
    } else {
        format!("{path} at line {} to {}", lines.start(), lines.end())
    }
}

/// What a framework does without a line in the code. ASP.NET Core writes the names of an answer in
/// camelCase, and like Go it reads them whatever their case.
fn converts_by_itself(d: &Difference) -> Option<String> {
    let mut pairs = d.names.iter().zip(&d.other_spelling);
    if !pairs.all(|(one, other)| one.eq_ignore_ascii_case(other)) {
        return None;
    }
    let path = &d.compared_with.as_ref()?.place.path;
    let kind = path.rsplit_once('.').map_or("", |(_, kind)| kind);
    let does = matches!(kind, "cs" | "vb" | "fs") || (kind == "go" && d.what == What::NotSent);
    does.then(|| {
        "the names differ only in upper and lower case, which the framework of the server changes \
         or accepts without a line in the code"
            .to_string()
    })
}

/// Every line that holds the spelling of the other side: the server's in the app, the app's in the
/// server, and both when one repository holds the two.
fn other_spelling(d: &Difference, app: &RepoCode, server: &RepoCode, is_one: bool) -> Vec<Lines> {
    let holding = |side: &RepoCode, names: &[&String]| {
        let files = side.files.iter().map(|(p, _)| p);
        lines_of(side, files, |path, text| {
            if signs::holds_no_running_code(path) {
                return Vec::new();
            }
            let lines = (1usize..).zip(text.lines());
            let holds = |line: &str| names.iter().any(|name| spells_name(line, name));
            lines.filter(|(_, l)| holds(l)).map(|(n, _)| n).collect()
        })
    };
    let apps: Vec<&String> = d.names.iter().collect();
    let servers: Vec<&String> = d.other_spelling.iter().collect();
    if is_one {
        let both: Vec<&String> = apps.into_iter().chain(servers).collect();
        return holding(app, &both);
    }
    let mut found = holding(app, &servers);
    found.extend(holding(server, &apps));
    found
}

/// The lines `pick` finds in these files, each by itself.
fn lines_of<'a>(
    side: &RepoCode,
    files: impl Iterator<Item = &'a String>,
    pick: impl Fn(&str, &str) -> Vec<usize>,
) -> Vec<Lines> {
    let mut found = Vec::new();
    for path in files {
        let own = side.in_room(path);
        let text = way::file(side, &own).unwrap_or_default();
        found.extend(pick(path, text).into_iter().map(|n| (own.clone(), n..=n)));
    }
    found
}

/// The places by file and line, the ones that touch put together, none beyond the end of its file.
fn merged(places: Vec<Lines>, sides: [&RepoCode; 2]) -> Vec<Lines> {
    let mut by_file: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    for (path, lines) in places {
        let there = by_file.entry(path).or_default();
        there.push((*lines.start(), *lines.end()));
    }
    let mut out = Vec::new();
    for (path, mut lines) in by_file {
        let text = sides.iter().find_map(|side| way::file(side, &path));
        let last = text.map_or(0, |text| text.lines().count());
        lines.sort_unstable();
        let mut one: Option<(usize, usize)> = None;
        for (from, to) in lines {
            let to = to.min(last);
            if from > to {
                continue;
            }
            match &mut one {
                Some((_, end)) if from <= *end + 1 => *end = (*end).max(to),
                _ => {
                    out.extend(one.map(|(a, b)| (path.clone(), a..=b)));
                    one = Some((from, to));
                }
            }
        }
        out.extend(one.map(|(a, b)| (path.clone(), a..=b)));
    }
    out
}

/// Whether a line stands in a folder of the room and does something.
fn holds_code(at: &ReadAt, folder: &str, code: &[RepoCode]) -> bool {
    let side = code.iter().find(|c| c.folder == folder);
    side.is_some_and(|side| way::does_something(side, &at.path, at.line))
}
