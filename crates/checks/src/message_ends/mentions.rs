//! Names that also stand in a text that isn't read as an end: a file in another language, a
//! setting, an address in a script, or read code that does something else with the name. What such
//! a text does with it nobody can tell, so the name's other end may be there. That holds for every
//! library and every language, without a list of either.
//!
//! A comment or a document runs nothing, so it hides nothing: the difference stands, and a person
//! decides it with the line in front of them.

mod compared;
mod files;
mod on_the_way;
mod own_fields;
pub(super) mod own_functions;
mod sending;
mod silent;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::code::Code;
use super::constants::{self, By, Climbed};
use super::fields::kinds::HOLDERS;
use super::fields::Body;
use super::form::{End, Gap, Lists, OtherEnd, Road, Side};
use super::pattern::{Fit, Pattern, Piece};
use super::readers::apart::BUILT;
use super::readers::supabase::BROADCAST;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};
use crate::client_server::Place;
use compared::is_only_compared;
use files::is_in_comment;
pub(super) use files::{of_file, only_tells};
use sending::{may_send, MaySend, Senders};
use silent::{is_a_table, is_given_to_a_log, is_log, is_table_in_sql, logs};

const WHY: &str = "the name also stands here, and this is not read as a sender or a receiver";
const WHY_CHANNEL: &str =
    "the queue or channel also stands here, and this is not read as a sender or a receiver";

/// What a text is, which says how a name stands in it. In the order in which one is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A file that isn't read.
    File,
    /// A whole text in read code.
    Literal,
    /// The name of a function in an object: `{ paid: show }`.
    Key,
    /// Sentences: a comment, a document.
    Prose,
}

/// A text that is not read as an end.
#[derive(Debug, Clone)]
pub(super) struct Other<'t> {
    kind: Kind,
    repo: &'t str,
    path: &'t str,
    /// Where `text` begins in the file.
    line: u32,
    text: &'t str,
    /// The parts of `text` that a reader has read as an end, in order.
    read: Vec<(usize, usize)>,
    /// What the code around it says when it holds the start of a channel.
    may_send: MaySend,
    /// Whether Socket.IO is followed in it down to the place that puts a name together.
    is_followed: bool,
}

impl Other<'_> {
    /// Whether a text stands in it that no reader has read as an end.
    fn holds(&self, text: &str) -> bool {
        let mut places = self.text.match_indices(text);
        places.any(|(at, _)| {
            let next = self.read.partition_point(|(_, end)| *end <= at);
            self.read.get(next).is_none_or(|(start, _)| *start > at)
        })
    }

    pub(super) fn followed(self, is_followed: bool) -> Self {
        Other {
            is_followed,
            ..self
        }
    }
}

/// The texts of the read files that no end was read from.
pub(super) fn of_code<'t>(code: &Code<'_, 't>, repo: &'t str, found: &mut Vec<Other<'t>>) {
    of_constants(code, repo, found);
    let logs = logs(code);
    let mut given = HashMap::new();
    let in_logs = Climbed::default();
    for (file, module) in code.program.files() {
        let tree = &module.tree;
        let path = code.program.path(file);
        let comments = comments(module).into_iter();
        for (line, text) in comments.filter(|(_, text)| !files::is_for_a_tool(text)) {
            found.push(Other {
                kind: Kind::Prose,
                repo,
                path,
                line,
                text,
                read: Vec::new(),
                may_send: MaySend::Yes,
                is_followed: false,
            });
        }
        for node in tree.subtree(tree.root()) {
            let at = At { file, node };
            let Some((kind, text)) = text_of(code, module, at) else {
                continue;
            };
            let mut is_silent = || {
                code.is_only_logged(at)
                    || is_a_table(code, module, at)
                    || is_log(code, &logs, &in_logs, at)
                    || is_given_to_a_log(code, &mut given, at)
            };
            if !code.is_read_as_an_end(at) && !is_silent() {
                found.push(Other {
                    kind,
                    repo,
                    path,
                    line: tree.line(node),
                    text,
                    read: Vec::new(),
                    may_send: may_send(tree, node),
                    is_followed: false,
                });
            }
        }
    }
}

/// The places that use a constant an end was read from, and that no end was read from.
fn of_constants<'t>(code: &Code<'_, 't>, repo: &'t str, found: &mut Vec<Other<'t>>) {
    for used in constants::uses(code) {
        let written = code.program.text(used.text);
        let text = written
            .get(1..written.len().saturating_sub(1))
            .unwrap_or_default();
        let (repo, path, line) = match used.by {
            By::Read(at) => {
                let place = Place::of(code.program, at);
                (repo, code.program.path(at.file), place.line)
            }
            By::Unread(file, at) => {
                let file = code.elsewhere.file(file);
                let before = file.text.get(..at).unwrap_or_default();
                let line = u32::try_from(before.matches('\n').count() + 1).unwrap_or(1);
                (file.repo, file.path, line)
            }
        };
        found.push(Other {
            kind: Kind::Literal,
            repo,
            path,
            line,
            text,
            read: Vec::new(),
            may_send: MaySend::Yes,
            is_followed: false,
        });
    }
}

/// The comments of a file with their lines. The syntax tree leaves them out.
fn comments<'s>(module: &Module<'s>) -> Vec<(u32, &'s str)> {
    let tree = &module.tree;
    let (from, to) = tree.span(tree.root());
    let source = tree.between(from, to);
    // `"https://..."` holds no comment.
    let is_text = |kind: &str| matches!(kind, "string" | "template_string" | "regex" | "jsx_text");
    let mut texts = tree
        .subtree(tree.root())
        .filter(|node| is_text(tree.kind(*node)))
        .map(|node| tree.span(node))
        .peekable();
    let mut found = Vec::new();
    let mut line = u32::try_from(tree.between(0, from).matches('\n').count() + 1).unwrap_or(1);
    let (mut at, mut counted) = (0, 0);
    while let Some(slash) = source[at..].find('/').map(|slash| at + slash) {
        while texts.next_if(|(_, end)| *end <= from + slash).is_some() {}
        if let Some((_, end)) = texts.next_if(|(start, _)| *start <= from + slash) {
            at = end - from;
            continue;
        }
        let rest = &source[slash..];
        let len = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            rest.find("*/").map_or(rest.len(), |end| end + 2)
        } else {
            at = slash + 1;
            continue;
        };
        let lines = source[counted..slash].matches('\n').count();
        line = line.saturating_add(u32::try_from(lines).unwrap_or(0));
        counted = slash;
        found.push((line, &rest[..len]));
        at = slash + len;
    }
    found
}

fn text_of<'s>(code: &Code<'_, 's>, module: &Module<'s>, at: At) -> Option<(Kind, &'s str)> {
    let tree = &module.tree;
    let text = tree.text(at.node);
    let up = tree.parent(at.node);
    let inner = || {
        text.get(1..text.len().saturating_sub(1))
            .unwrap_or_default()
    };
    match tree.kind(at.node) {
        "string" => {
            let is_no_text = match tree.kind(up) {
                // A type sends and receives nothing.
                "literal_type" | "property_signature" | "method_signature" => true,
                // The name of a file or a package.
                "import_statement" | "export_statement" => true,
                "arguments" => module.required(tree.parent(up)).is_some(),
                _ => false,
            };
            (!is_no_text).then(|| (Kind::Literal, inner()))
        }
        "template_string" => Some((Kind::Literal, inner())),
        "property_identifier" => {
            let value = match tree.kind(up) {
                "pair" => tree.child(up, "value"),
                "method_definition" if tree.is(tree.parent(up), "object") => Some(up),
                "member_expression" => {
                    let set = tree.parent(up);
                    // `Session.prototype.create = ...` is a method, as in a class.
                    let of = tree.child(up, "object").map_or("", |of| tree.text(of));
                    let is_set = tree.is(set, "assignment_expression")
                        && !of.ends_with(".prototype")
                        && tree.child(set, "left") == Some(up);
                    is_set.then(|| tree.child(set, "right")).flatten()
                }
                _ => None,
            };
            let may_run = value.is_some_and(|value| may_be_function(code, at, value));
            may_run.then_some((Kind::Key, text))
        }
        "shorthand_property_identifier" => {
            may_be_function(code, at, at.node).then_some((Kind::Key, text))
        }
        _ => None,
    }
}

/// `{ paid: true }` handles nothing.
fn may_be_function(code: &Code<'_, '_>, at: At, value: NodeId) -> bool {
    let value = At { node: value, ..at };
    let kind = code.program.kind(value);
    is_function(kind)
        || matches!(kind, "identifier" | "shorthand_property_identifier")
            && match code.program.value(value) {
                Value::Code(found) => found == value || is_function(code.program.kind(found)),
                Value::Param(..) | Value::Absent => false,
                _ => true,
            }
}

/// A name or a channel that has no other end so far.
struct Wanted {
    text: String,
    /// `mail:` stands for every name that begins like it.
    is_start: bool,
    /// Something is put before it at run time: `${shop}:orders`.
    is_rest: bool,
    is_channel: bool,
    /// The words of it, without signs and capitals.
    words: Vec<String>,
    /// Whether it can be no word of a sentence.
    is_distinct: bool,
    ends: Vec<Road>,
    pattern: Pattern,
    /// Whether a text that isn't read as an end may be its other end all the same.
    may_be_there: bool,
}

/// Add what the other texts hold of the names that have no other end.
pub(super) fn add(lists: &mut Lists, others: &[Other<'_>]) {
    let wanted = wanted(&lists.ends, others);
    if wanted.is_empty() {
        return;
    }
    let search = Search::new(&wanted);
    // By the name, and whether the text was passed over.
    let mut first: BTreeMap<(usize, bool), (Kind, &Other<'_>, usize)> = BTreeMap::new();
    let senders = Senders::new(&wanted, others);
    for other in others {
        let shown = senders.in_text(other);
        search.look(other, |one, kind, at| {
            if kind != Kind::Prose && !wanted[one].may_be_there {
                return;
            }
            let may_send = match kind {
                Kind::Prose => MaySend::Yes,
                _ => shown.may_meet(&wanted[one], at),
            };
            if may_send == MaySend::Never {
                return;
            }
            let one = (one, may_send == MaySend::Perhaps);
            let known = first.get(&one);
            let key = |(kind, o, at): (Kind, &Other<'_>, usize)| {
                let is_built = o.path.ends_with(BUILT);
                (
                    is_built,
                    kind,
                    o.repo.to_string(),
                    o.path.to_string(),
                    o.line,
                    at,
                )
            };
            let new = (kind, other, at);
            if known.is_none_or(|k| key(new) < key(*k)) {
                first.insert(one, new);
            }
        });
    }
    for ((one, is_passed_over), (kind, other, at)) in first {
        let one = &wanted[one];
        let before = other.text.get(..at).unwrap_or_default();
        let lines = u32::try_from(before.matches('\n').count()).unwrap_or(0);
        let line = other.line.saturating_add(lines);
        let (channel, name) = match one.is_channel {
            true => (one.pattern.clone(), Pattern::any()),
            false => (Pattern::any(), one.pattern.clone()),
        };
        let into = match kind {
            // It runs nothing. A person sees it beside the difference.
            Kind::Prose => &mut lists.told,
            _ if is_passed_over => &mut lists.beside,
            Kind::File | Kind::Literal | Kind::Key => &mut lists.gaps,
        };
        into.extend(one.ends.iter().map(|road| Gap {
            repo: other.repo.to_string(),
            place: Place {
                file: other.path.to_string(),
                line,
                end_line: line,
            },
            why: if one.is_channel { WHY_CHANNEL } else { WHY }.to_string(),
            side: None,
            road: Some(road.name),
            channel: channel.clone(),
            name: name.clone(),
            is_channel_in_text: one.is_channel,
            is_built: false,
        }));
    }
}

/// A text, and whether it is a start, a rest and a channel.
type Words = (String, bool, bool, bool);
/// The roads of its ends, and whether a text may hold their other end.
type Ends = (BTreeSet<Road>, bool);

/// The event of `events.data.type`, or more than that.
fn event_of(channel: &Pattern) -> Option<&str> {
    let Some(Piece::Text(text)) = channel.pieces().first() else {
        return None;
    };
    let (event, _) = text.rsplit_once('.')?;
    Some(match event.rsplit_once('.') {
        Some((outer, holder)) if HOLDERS.contains(&holder) => outer,
        _ => event,
    })
}

fn wanted(ends: &[End], others: &[Other<'_>]) -> Vec<Wanted> {
    // Who sends or takes a type of an event also names the event somewhere. When every place
    // with the event is read, a word somewhere is just a word.
    let events = ends.iter().filter(|end| end.road.is_type_of_an_event());
    let events: BTreeSet<&str> = events.filter_map(|end| event_of(&end.channel)).collect();
    let is_named = |event: &&str| {
        let mut texts = others.iter().filter(|other| other.kind != Kind::Prose);
        texts.any(|text| text.holds(event))
    };
    let named: BTreeSet<&str> = events.into_iter().filter(is_named).collect();
    let may_be_elsewhere = |end: &End| {
        let event = event_of(&end.channel).filter(|_| end.road.is_type_of_an_event());
        event.is_none_or(|event| named.contains(event))
    };
    let mut plain: HashMap<(&str, Side, &str), Vec<&Pattern>> = HashMap::new();
    for end in ends {
        if let Some(name) = end.name.plain() {
            let key = (end.road.name, end.side, name);
            plain.entry(key).or_default().push(&end.channel);
        }
    }
    let is_met = |end: &End| {
        // The database or another program may send the same event with other fields.
        let is_shown = matches!(end.body, Body::Taken(_)) && end.side == Side::Receives;
        if end.road.name == BROADCAST.name && is_shown {
            return false;
        }
        let others = end
            .name
            .plain()
            .and_then(|name| plain.get(&(end.road.name, end.side.other(), name)));
        others.is_some_and(|all| all.iter().any(|c| c.fits(&end.channel) == Fit::Yes))
    };
    let mut found: BTreeMap<Words, Ends> = BTreeMap::new();
    for end in ends {
        if matches!(end.other_end, OtherEnd::TheLibrary | OtherEnd::NotNeeded) || is_met(end) {
            continue;
        }
        let name = match end.name.pieces() {
            [Piece::Text(name)] => Some((name, false)),
            [Piece::Text(start), Piece::Any] => Some((start, true)),
            _ => None,
        };
        if let Some((name, is_start)) = name {
            let key = (name.clone(), is_start, false, false);
            let of = found.entry(key).or_default();
            of.0.insert(end.road);
            of.1 |= may_be_elsewhere(end);
        }
        // `topic:${id}` is one topic for each record. Its fixed part says which they are.
        let pieces = end.channel.pieces();
        let texts = pieces.iter().enumerate();
        let mut texts = texts.filter_map(|(at, piece)| match piece {
            Piece::Text(text) if text.contains(char::is_alphanumeric) => Some((at, text)),
            _ => None,
        });
        if let (true, Some((at, channel))) = (end.road.takes_whole_channels, texts.next()) {
            let key = (channel.clone(), at + 1 < pieces.len(), at > 0, true);
            let of = found.entry(key).or_default();
            of.0.insert(end.road);
            of.1 |= may_be_elsewhere(end);
        }
    }
    let read = |((text, is_start, is_rest, is_channel), (ends, may_be_there)): (Words, Ends)| {
        let words = words_in(&text);
        let has_sign = text.contains(|c: char| !c.is_alphanumeric());
        let before = is_rest.then_some(Piece::Any);
        let more = is_start.then_some(Piece::Any);
        let pieces = before
            .into_iter()
            .chain([Piece::Text(text.clone())])
            .chain(more);
        Wanted {
            is_distinct: has_sign || words.len() > 1,
            pattern: Pattern::new(pieces),
            words,
            ends: ends.into_iter().collect(),
            text,
            is_start,
            is_rest,
            is_channel,
            may_be_there,
        }
    };
    let found = found.into_iter().map(read);
    // A name of signs alone (`*`) can't be told from anything else.
    found.filter(|one| !one.words.is_empty()).collect()
}

/// Finds all names in one pass over a text.
struct Search<'w> {
    wanted: &'w [Wanted],
    /// The names by the first run of letters in them, with the place of that run in the name.
    by_first: HashMap<String, Vec<(usize, usize)>>,
    /// The names by their last word: `on_order_paid` ends like `order:paid`.
    by_last: HashMap<&'w str, Vec<usize>>,
}

impl<'w> Search<'w> {
    fn new(wanted: &'w [Wanted]) -> Self {
        let mut by_first: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let mut by_last: HashMap<&str, Vec<usize>> = HashMap::new();
        for (at, one) in wanted.iter().enumerate() {
            if let Some((start, run)) = runs(&one.text).next() {
                let found = by_first.entry(run.to_lowercase()).or_default();
                found.push((at, start));
            }
            if let (Some(last), false) = (one.words.last(), one.is_channel || one.is_start) {
                by_last.entry(last).or_default().push(at);
            }
        }
        Search {
            wanted,
            by_first,
            by_last,
        }
    }

    /// Calls `found` with each name that stands in the text, with what it stands in and with the
    /// place.
    fn look(&self, other: &Other<'_>, mut found: impl FnMut(usize, Kind, usize)) {
        let text = other.text;
        let mut read = other.read.iter().peekable();
        for (at, run) in runs(text) {
            while read.next_if(|(_, end)| *end <= at).is_some() {}
            if read.peek().is_some_and(|(start, _)| *start <= at) {
                continue;
            }
            let lower = run.to_lowercase();
            for (one, offset) in self.by_first.get(&lower).into_iter().flatten() {
                let Some(start) = at.checked_sub(*offset) else {
                    continue;
                };
                let one_of = &self.wanted[*one];
                if !self.stands(one_of, other, other.kind, start) {
                    continue;
                }
                let is_told = other.kind == Kind::File && is_in_comment(text, start);
                let kind = if is_told { Kind::Prose } else { other.kind };
                let line = text[..start].rfind('\n').map_or(0, |n| n + 1);
                let is_there = !is_told
                    || self.stands(one_of, other, kind, start)
                        && !files::is_for_a_tool(text[line..].trim_start());
                if is_there && !is_table_in_sql(other, start) {
                    found(*one, kind, start);
                }
            }
            if other.kind == Kind::File {
                let words = words_in(run);
                let last = words
                    .last()
                    .and_then(|last| self.by_last.get(last.as_str()));
                for one in last.into_iter().flatten() {
                    let name = &self.wanted[*one].words;
                    if other.is_followed
                        && self.wanted[*one].ends.iter().all(|r| r.names_say_enough)
                    {
                        continue;
                    }
                    let is_longer = words.len() > name.len();
                    let is_it = (is_longer || name.len() > 1) && words.ends_with(name);
                    if is_it && !is_in_comment(text, at) {
                        found(*one, Kind::File, at);
                    }
                }
            }
        }
    }

    fn stands(&self, one: &Wanted, other: &Other<'_>, kind: Kind, start: usize) -> bool {
        let text = other.text;
        let end = start + one.text.len();
        // The library is followed in Python, down to the place that puts a name together.
        let is_followed = other.is_followed && one.ends.iter().all(|road| road.names_say_enough);
        let is_built = kind == Kind::File
            && !one.is_channel
            && !is_followed
            && starts_built(text, start, one)
            && !(other.path.ends_with(".py") && is_only_compared(text, start));
        let Some(here) = text.get(start..end) else {
            return is_built;
        };
        let any_case = one.ends.iter().any(|road| road.any_case);
        if here != one.text && !(any_case && here.eq_ignore_ascii_case(&one.text)) {
            return is_built;
        }
        let (before, after) = (&text[..start], &text[end..]);
        // `rooms` is no `room${id}`.
        let goes_on = |c: char| one.is_channel && c.is_alphabetic();
        if one.is_start && one.text.ends_with(goes_on) && after.starts_with(goes_on) {
            return is_built;
        }
        let is_whole = is_end(before.chars().rev()) && (one.is_start || is_end(after.chars()));
        let is_quote = |c: Option<char>| matches!(c, Some('"' | '\'' | '`'));
        let after = after.strip_prefix('\\').unwrap_or(after);
        let is_quoted = is_quote(before.chars().next_back())
            && (one.is_start || is_quote(after.chars().next()));
        let is_all = (one.is_rest || before.is_empty()) && (one.is_start || after.is_empty());
        match kind {
            Kind::Key => is_all && !one.is_channel,
            // `update` is a word of SQL. What it sends stands between quotes.
            Kind::File if !one.is_channel && !other.path.ends_with(".sql") => {
                // `message="Released"` is a variable of a script, and `join(room)` a function.
                let is_word = other.path.ends_with(".sh")
                    || other.path.ends_with(".py")
                        && one.ends.iter().all(|road| road.is_by_type())
                        && !is_text_of_python(before, after);
                is_whole && (one.is_distinct || is_quoted || !is_word)
            }
            Kind::Literal if is_all => true,
            Kind::File | Kind::Literal | Kind::Prose => is_quoted || (one.is_distinct && is_whole),
        }
    }
}

/// Whether a word of a Python file stands in a text, or is the name of an argument.
fn is_text_of_python(before: &str, after: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or(before);
    let mut quote = None;
    for sign in line.chars() {
        match quote {
            Some(open) if open == sign => quote = None,
            None if matches!(sign, '"' | '\'') => quote = Some(sign),
            _ => {}
        }
    }
    let is_argument = after.starts_with('=') && !after.starts_with("==");
    quote.is_some() || is_argument && line.trim_end().ends_with(['(', ','])
}

/// Whether the text puts a name together that begins like this one: `f"order:{kind}"`,
/// `'order:' . $kind`.
fn starts_built(text: &str, start: usize, one: &Wanted) -> bool {
    let signs = one
        .text
        .char_indices()
        .filter(|(_, c)| !c.is_alphanumeric());
    let before = text.get(..start).unwrap_or_default();
    signs.into_iter().any(|(at, sign)| {
        let beginning = &one.text[..at + sign.len_utf8()];
        let rest = text.get(start..).and_then(|t| t.strip_prefix(beginning));
        let goes_on = rest.and_then(|rest| rest.chars().next());
        // "Could not send the report.": a sentence that is over.
        let is_sentence = sign == '.' && before.ends_with(' ') && goes_on != Some('{');
        at > 0
            && !is_sentence
            && is_end(before.chars().rev())
            && matches!(goes_on, Some('"' | '\'' | '`' | '{' | '$' | '%' | '#'))
    })
}

/// Whether a name ends here, seen from it: no letter comes next, also not behind a sign that
/// joins words.
fn is_end(mut next: impl Iterator<Item = char>) -> bool {
    let is_letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let first = next.next();
    match first {
        Some('-' | '.' | '/' | ':') => !is_letter(next.next()),
        _ => !is_letter(first),
    }
}

/// The runs of letters, digits and `_`, with their places.
fn runs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let is_in = |c: char| c.is_alphanumeric() || c == '_';
    let mut at = 0;
    std::iter::from_fn(move || {
        crate::ends_stop::look();
        let start = at + text[at..].find(is_in)?;
        let len = text[start..].find(|c| !is_in(c));
        at = len.map_or(text.len(), |len| start + len);
        Some((start, &text[start..at]))
    })
}

/// `order`, `paid` for `order:paid`, `orderPaid` and `ORDER_PAID`.
pub(super) fn words_in(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut last: Option<char> = None;
    for c in text.chars() {
        if c.is_alphanumeric() {
            let is_new = match last {
                Some(last) => !last.is_alphanumeric() || (c.is_uppercase() && !last.is_uppercase()),
                None => true,
            };
            if is_new {
                words.push(String::new());
            }
            if let Some(word) = words.last_mut() {
                word.extend(c.to_lowercase());
            }
        }
        last = Some(c);
    }
    words
}
