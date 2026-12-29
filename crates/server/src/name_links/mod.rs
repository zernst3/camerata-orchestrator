//! Files that belong together through a NAME and not through an import: the sender and the receiver
//! of an event, the producer and the worker of a queue, the caller and the handler of an address.
//!
//! A part of a repository is shown the files its code imports. The file that sends the event a job
//! runs on is not among them, because the two know each other by the event's name alone. So an
//! agent that reads the job can't tell who fills the event in. [`NameLinks`] finds those files, and
//! [`super::ai_audit::agent_finder::room::Room`] shows them beside the imports, behind
//! `CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS`.
//!
//! One table ([`shapes`]) says what sending and receiving look like, one line for each library and
//! side. A new library is one more line. The reading is by text, in any language, and never decides
//! that something is a fault: a link too many shows one file more. The careful comparison of both
//! ends is [`camerata_checks::message_ends`].
//!
//! Names come from the inspected code. They are material: [`shown_name`] takes the control
//! characters out and cuts them, so a name can't look like a line of ours.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use camerata_checks::extract::paths::is_test_path;
use camerata_checks::message_ends::{Pattern, Piece};
use regex::Regex;

mod address;
pub(crate) mod open;
pub mod shapes;
#[cfg(test)]
mod tests;

/// What a name names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Event,
    Queue,
    Job,
    Address,
}

impl Kind {
    /// The word for it in a sentence.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Event => "event",
            Kind::Queue => "queue",
            Kind::Job => "job",
            Kind::Address => "address",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// Sends the event, adds to the queue, starts the job, calls the address.
    Sends,
    /// Runs on it, or answers.
    Receives,
}

/// One place that sends or receives by a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedEnd {
    pub kind: Kind,
    pub side: Side,
    pub name: Pattern,
    pub path: String,
    /// 1-based.
    pub line: usize,
}

impl NamedEnd {
    /// Whether both speak of the same thing: two messages of one name, or an address and the route
    /// that may answer it.
    fn same_name(&self, other: &NamedEnd) -> bool {
        match (self.kind, other.kind) {
            (Kind::Address, Kind::Address) => address::may_meet(&self.name, &other.name),
            (Kind::Address, _) | (_, Kind::Address) => false,
            _ => has_words(&self.name) && has_words(&other.name) && self.name.overlaps(&other.name),
        }
    }
}

/// Whether a call of one address and a route of the other may meet.
pub(crate) fn addresses_meet(a: &Pattern, b: &Pattern) -> bool {
    address::may_meet(a, b)
}

/// Whether enough of the name stands in the code to link two files by it.
fn has_words(name: &Pattern) -> bool {
    let letters = name.pieces().iter().map(|piece| match piece {
        Piece::Text(text) => text.chars().filter(|c| c.is_alphanumeric()).count(),
        _ => 0,
    });
    letters.sum::<usize>() >= 3
}

/// A name as a text of ours may show it: on one line, without control characters, cut. What stands
/// in the place of a value that is put together at run time is `{value}`.
pub fn shown_name(name: &Pattern) -> String {
    let text: String = name
        .pieces()
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.as_str(),
            _ => "{value}",
        })
        .collect();
    crate::two_ends::own_words(&cut(&text, 100))
}

/// The start of a text, without signs that nobody sees and that turn round what is shown.
pub(crate) fn cut(text: &str, most: usize) -> String {
    let is_unseen = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let text: String = text.chars().filter(|c| !is_unseen(*c)).collect();
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text,
    }
}

/// All named ends of one repository, by file.
#[derive(Debug, Default)]
pub struct NameLinks {
    by_file: BTreeMap<String, Vec<NamedEnd>>,
}

/// A file that is linked to a part by a name, with the places in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    pub path: String,
    /// Whether the file sends something the part receives. Those say where a value comes from.
    pub sends: bool,
    pub places: Vec<NamedEnd>,
}

impl NameLinks {
    /// Read both sides of everything the table knows, in the files of one repository.
    pub fn read(files: &[(String, String)]) -> Self {
        Self::read_with(files, &Constants::read(files))
    }

    /// The same, with constants that may stand in other repositories.
    pub(crate) fn read_with(files: &[(String, String)], constants: &Constants) -> Self {
        let mut by_file = BTreeMap::new();
        for (path, text) in files {
            let ends = ends_of(path, text, constants);
            if !ends.is_empty() {
                by_file.insert(path.clone(), ends);
            }
        }
        Self { by_file }
    }

    /// Every end, in the order of the paths.
    pub fn ends(&self) -> impl Iterator<Item = &NamedEnd> {
        self.by_file.values().flatten()
    }

    /// The files outside `part` that have the other side of a name the part uses, by path.
    pub fn of_part(&self, part: &BTreeSet<&str>) -> Vec<Linked> {
        let own: Vec<&NamedEnd> = part
            .iter()
            .filter_map(|path| self.by_file.get(*path))
            .flatten()
            .collect();
        if own.is_empty() {
            return Vec::new();
        }
        let others = self
            .by_file
            .iter()
            .filter(|(path, _)| !part.contains(path.as_str()));
        others
            .filter_map(|(path, ends)| {
                let places: Vec<NamedEnd> = ends
                    .iter()
                    .filter(|end| own.iter().any(|o| o.side != end.side && o.same_name(end)))
                    .cloned()
                    .collect();
                (!places.is_empty()).then(|| Linked {
                    path: path.clone(),
                    sends: places.iter().any(|p| p.side == Side::Sends),
                    places,
                })
            })
            .collect()
    }
}

/// The most places whose code the neighbours file quotes, and how much of each.
const MOST_QUOTED: usize = 12;
/// The most files the neighbours file names, and the most places of one. The rest is counted: a name
/// that half the repository uses would fill the file otherwise.
const MOST_LINKED: usize = 40;
const MOST_PLACES_OF_A_FILE: usize = 3;
const LINES_AROUND: usize = 8;
const MOST_LETTERS_OF_A_LINE: usize = 300;

/// What the neighbours file says about `files`: each with its places and, for a file the room
/// doesn't hold whole (`true` when it does), the code around the first of them. The texts are the
/// redacted ones.
pub(crate) fn section<'a>(files: impl Iterator<Item = (&'a Linked, &'a str, bool)>) -> String {
    let mut out = String::from(
        "\nFiles linked to this part by a name, not by an import (an event, a queue, a job or an \
         address). The code below is quoted from them:\n",
    );
    let mut quoted = 0;
    // Those that send come first.
    let mut files: Vec<_> = files.collect();
    files.sort_by_key(|(file, _, _)| (!file.sends, &file.path));
    let more = files.len().saturating_sub(MOST_LINKED);
    for (file, text, whole) in files.into_iter().take(MOST_LINKED) {
        out.push_str(&format!("  {}\n", crate::two_ends::own_words(&file.path)));
        for place in file.places.iter().take(MOST_PLACES_OF_A_FILE) {
            let what = match (place.kind, place.side) {
                (Kind::Address, Side::Sends) => "calls the address",
                (Kind::Address, Side::Receives) => "answers the address",
                (_, Side::Sends) => "sends to the",
                (_, Side::Receives) => "receives from the",
            };
            let kind = match place.kind {
                Kind::Address => String::new(),
                kind => format!(" {}", kind.word()),
            };
            let name = shown_name(&place.name);
            out.push_str(&format!("    line {}: {what}{kind} `{name}`\n", place.line));
        }
        let unnamed = file.places.len().saturating_sub(MOST_PLACES_OF_A_FILE);
        if unnamed > 0 {
            out.push_str(&format!("    and {unnamed} more places\n"));
        }
        let Some(first) = file
            .places
            .first()
            .filter(|_| !whole && quoted < MOST_QUOTED)
        else {
            continue;
        };
        quoted += 1;
        let from = first.line.saturating_sub(LINES_AROUND).max(1);
        let lines = text.lines().enumerate().skip(from - 1);
        for (n, line) in lines.take(2 * LINES_AROUND + 1) {
            let line = cut(line, MOST_LETTERS_OF_A_LINE);
            out.push_str(&format!("      {} | {line}\n", n + 1));
        }
    }
    if more > 0 {
        out.push_str(&format!(
            "  and {more} more files. Search for the names above to find them.\n"
        ));
    }
    out
}

/// The texts that constants stand for, by the last word of the constant: `EVENTS.PAID` is `PAID`.
#[derive(Debug, Default)]
pub(crate) struct Constants(HashMap<String, Constant>);

#[derive(Debug, Default)]
struct Constant {
    texts: BTreeSet<String>,
    /// Defined by itself (`const PAID = '...'`), and not only as the key of an object.
    by_itself: bool,
}

/// A constant, as code uses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Word<'a> {
    pub text: &'a str,
    /// The key of an object: used as `EVENTS.paid` or `EVENTS['paid']`.
    pub of_an_object: bool,
}

/// A word with more texts than this says nothing about which of them is meant.
const MAX_TEXTS_OF_A_CONSTANT: usize = 3;

/// The keys that a message, a job or a request is written with. They hold a name and are none.
const KEYS_OF_A_CALL: &[&str] = &[
    "action",
    "channel",
    "event",
    "eventName",
    "href",
    "id",
    "job",
    "jobName",
    "key",
    "kind",
    "label",
    "message",
    "method",
    "name",
    "path",
    "pattern",
    "queue",
    "queueName",
    "queueUrl",
    "route",
    "subject",
    "text",
    "title",
    "to",
    "topic",
    "type",
    "url",
    "value",
];

impl Constants {
    pub(crate) fn read<'f>(files: impl IntoIterator<Item = &'f (String, String)>) -> Self {
        static FIND: OnceLock<Option<Regex>> = OnceLock::new();
        let find = FIND.get_or_init(|| {
            Regex::new(r#"\b([A-Za-z_$][\w$]*)\s*(?::\s*[A-Za-z]\w*\s*)?([:=])\s*(?:"([^"\n]{1,200})"|'([^'\n]{1,200})')"#).ok()
        });
        let mut found: HashMap<String, Constant> = HashMap::new();
        for (path, text) in files {
            if is_test_path(path) {
                continue;
            }
            for hit in find.iter().flat_map(|find| find.captures_iter(text)) {
                let value = hit.get(3).or_else(|| hit.get(4));
                let (word, by_itself) = (&hit[1], &hit[2] == "=");
                if !by_itself && KEYS_OF_A_CALL.contains(&word) {
                    continue;
                }
                if let Some(value) = value {
                    let constant = found.entry(word.to_string()).or_default();
                    constant.texts.insert(value.as_str().to_string());
                    constant.by_itself |= by_itself;
                }
            }
        }
        Self(found)
    }

    /// What `EVENTS.PAID` may stand for.
    pub(crate) fn texts_of(&self, constant: &str) -> Vec<&str> {
        let word = constant.rsplit('.').next().unwrap_or(constant);
        let texts = self.0.get(word).map(|constant| &constant.texts);
        let few = texts.filter(|texts| texts.len() <= MAX_TEXTS_OF_A_CONSTANT);
        few.map_or_else(Vec::new, |t| t.iter().map(String::as_str).collect())
    }

    /// The constants that may stand for `text`, also those that have other texts elsewhere.
    pub(crate) fn words_of(&self, text: &str) -> BTreeSet<Word<'_>> {
        let words = self.0.iter();
        words
            .filter(|(word, constant)| word.len() > 2 && constant.texts.contains(text))
            .map(|(word, constant)| Word {
                text: word,
                of_an_object: !constant.by_itself,
            })
            .collect()
    }
}

/// Every end in one file.
fn ends_of(path: &str, text: &str, constants: &Constants) -> Vec<NamedEnd> {
    if is_test_path(path) || is_text(path) {
        return Vec::new();
    }
    let lines = Lines::of(text);
    let mut ends: Vec<NamedEnd> = address::of_path(path).into_iter().collect();
    for shape in shapes::all() {
        for hit in shape.find.captures_iter(text) {
            let Some((at, written)) = shapes::written(&hit) else {
                continue;
            };
            let line = lines.line(at);
            if is_comment(lines.text(text, line)) {
                continue;
            }
            let names: Vec<Pattern> = match written {
                shapes::Written::Text(name) => vec![Pattern::text(name)],
                shapes::Written::Template(name) => vec![template(name)],
                shapes::Written::Constant(constant) => {
                    let known = constants.texts_of(constant);
                    match known.as_slice() {
                        // A setting has no text in the code, and its own name is as good.
                        [] if constant.contains("env.") => {
                            vec![Pattern::text(
                                constant.rsplit('.').next().unwrap_or(constant),
                            )]
                        }
                        texts => texts.iter().map(|t| Pattern::text(t)).collect(),
                    }
                }
            };
            for name in names {
                let name = match shape.kind {
                    Kind::Address if !address::is_one(&name) => continue,
                    Kind::Address => address::whole(name),
                    _ => name,
                };
                if name.plain().is_some_and(shapes::is_everyday) {
                    continue;
                }
                let end = NamedEnd {
                    kind: shape.kind,
                    side: shape.side,
                    name,
                    path: path.to_string(),
                    line,
                };
                if !ends.contains(&end) {
                    ends.push(end);
                }
            }
        }
    }
    ends.sort_by_key(|end| end.line);
    ends
}

/// The text between backticks: each `${...}` is a part that is put together at run time.
fn template(text: &str) -> Pattern {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        pieces.push(Piece::Text(before.to_string()));
        pieces.push(Piece::Open);
        rest = after.split_once('}').map_or("", |(_, rest)| rest);
    }
    pieces.push(Piece::Text(rest.to_string()));
    Pattern::new(pieces)
}

/// Documents run nothing.
pub(crate) fn is_text(path: &str) -> bool {
    [".md", ".mdx", ".txt", ".rst"]
        .iter()
        .any(|end| path.ends_with(end))
}

pub(crate) fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "* ", "*/", "<!--", "--"]
        .iter()
        .any(|s| line.starts_with(s))
        || (line.starts_with('#') && !line.starts_with("#[") && !line.starts_with("#("))
}

/// Where the lines of a text start.
pub(crate) struct Lines(Vec<usize>);

impl Lines {
    pub(crate) fn of(text: &str) -> Self {
        let breaks = text.match_indices('\n').map(|(at, _)| at + 1);
        Self(std::iter::once(0).chain(breaks).collect())
    }

    /// The 1-based line that holds the byte `at`.
    pub(crate) fn line(&self, at: usize) -> usize {
        self.0.partition_point(|start| *start <= at)
    }

    pub(crate) fn text<'t>(&self, text: &'t str, line: usize) -> &'t str {
        let start = self.0.get(line.saturating_sub(1)).copied().unwrap_or(0);
        text.get(start..)
            .and_then(|t| t.lines().next())
            .unwrap_or("")
    }
}
