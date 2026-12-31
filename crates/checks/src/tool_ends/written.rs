//! Where the code could give a description another name or another field after it was written.
//!
//! The descriptions of a whole app are often cleaned, copied and sent on in ways that no reader
//! follows. Whatever happens there, code that puts a field into a description, or takes one out,
//! has to write the name of that field where it writes about descriptions: with a type of its own
//! (`"harbour": {"type": "string"}`), beside words such as `properties`, or in a call with a tool.
//! A name that stands nowhere like that was not touched on the way.
//!
//! One thing needs no name: another spelling of all of them (`orderId` for `order_id`). Names
//! that differ in nothing else go to a person anyway ([`super::compare`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use super::form::{Need, Run, RunBy, ToolEnds, Written};
use crate::client_server::syntax::in_parallel;
use crate::client_server::Place;
use crate::tool_ends::is_left_out;

/// A file that changes a description, or has it changed, says one of these.
const ABOUT_TOOLS: &[&str] = &["tool", "Tool", "propert", "chema", "arameters", "required"];

/// Fill [`ToolEnds::written`] and [`ToolEnds::required_set`]. Only descriptions that are not
/// followed to their end need it.
pub(super) fn find(files: &[(String, String)], ends: &mut ToolEnds) {
    if ends.described.iter().all(|tool| tool.changed.is_none()) {
        return;
    }
    let names = in_question(ends);
    let code: Vec<(&str, &str)> = files
        .iter()
        .filter(|(path, source)| {
            let is_about = || ABOUT_TOOLS.iter().any(|word| source.contains(word));
            !is_left_out(path) && is_code(path) && is_about()
        })
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    let constants = Mutex::new(HashMap::new());
    let is_a_key = |constant: &str| {
        let mut known = constants.lock().unwrap_or_else(PoisonError::into_inner);
        *known.entry(constant.to_string()).or_insert_with(|| {
            let key = format!("[{constant}]");
            let mut code = files.iter().filter(|(path, _)| is_code(path));
            code.any(|(_, source)| source.contains(&key))
        })
    };
    let of_file = |(path, source): &(&str, &str)| {
        crate::ends_stop::look_now();
        let mut found: BTreeMap<&str, Vec<Written>> = BTreeMap::new();
        let mut known: HashMap<&str, Vec<&Place>> = HashMap::new();
        let lines = Lines::new(source);
        for (at, name) in places_of(source, &names) {
            let line = lines.of(at);
            let known = known
                .entry(name)
                .or_insert_with(|| known_places(ends, path, name));
            let mut known = known.iter();
            let kept = found.get(name).map_or(0, Vec::len);
            if kept == MAX_PLACES || known.any(|one| (one.line..=one.end_line).contains(&line)) {
                continue;
            }
            let end = at + name.len();
            let Some(is_field) = may_set((path, source), at, end, &is_a_key) else {
                continue;
            };
            found.entry(name).or_default().push(Written {
                place: Place {
                    file: (*path).to_string(),
                    line,
                    end_line: line,
                },
                is_field,
                is_of_many: is_of_many(source, at, end),
            });
        }
        (found, required_set(source).map(|at| lines.of(at)))
    };
    let all = in_parallel(&code, of_file);
    let mut written: BTreeMap<String, Vec<Written>> = BTreeMap::new();
    let mut set_anew = None;
    for ((path, _), (found, required)) in code.iter().zip(all) {
        for (name, places) in found {
            written.entry(name.to_string()).or_default().extend(places);
        }
        set_anew = set_anew.or(required.map(|line| Place {
            file: (*path).to_string(),
            line,
            end_line: line,
        }));
    }
    ends.written = written;
    ends.required_set = ends.required_set.take().or(set_anew);
}

/// Where the `names` stand in a file, each on its own and not as a part of another one.
pub(super) fn places_of<'s, 'n: 's>(
    source: &'s str,
    names: &'n BTreeSet<String>,
) -> impl Iterator<Item = (usize, &'n str)> + 's {
    let is_whole = |name: &str| name.chars().all(is_part);
    // A name with other signs in it is searched for as it is.
    let others = names.iter().filter(move |name| !is_whole(name));
    let others = others.flat_map(|name| {
        let places = source.match_indices(name.as_str());
        places.map(move |(at, _)| (at, name.as_str()))
    });
    let words = source.split(|c| !is_part(c)).filter_map(|word| {
        let name = names.get(word).filter(|name| !name.is_empty())?;
        Some((
            word.as_ptr() as usize - source.as_ptr() as usize,
            name.as_str(),
        ))
    });
    words.chain(others)
}

/// A sign that names are made of.
fn is_part(c: char) -> bool {
    c.is_alphanumeric() || "_-$/".contains(c)
}

/// The lines of a file, by where they start.
pub(super) struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    pub(super) fn new(source: &str) -> Self {
        let ends = source.bytes().enumerate().filter(|(_, b)| *b == b'\n');
        Lines {
            starts: ends.map(|(at, _)| at + 1).collect(),
        }
    }

    pub(super) fn of(&self, at: usize) -> u32 {
        let before = self.starts.partition_point(|start| *start <= at);
        u32::try_from(before + 1).unwrap_or(u32::MAX)
    }
}

pub(super) fn is_code(path: &str) -> bool {
    let ending = path.rsplit('.').next().unwrap_or_default();
    matches!(
        ending,
        "py" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts"
    )
}

/// The runs that a description holds itself, and those that a name picks.
pub(super) fn runs(ends: &ToolEnds) -> impl Iterator<Item = &Run> {
    let own = ends.described.iter().filter_map(|tool| match &tool.by {
        RunBy::Itself(Some(run)) => Some(run.as_ref()),
        _ => None,
    });
    own.chain(ends.dispatches.iter().flat_map(|d| &d.runs))
}

/// The names on which the two ends of a tool differ.
pub(super) fn in_question(ends: &ToolEnds) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for tool in ends.described.iter().filter(|tool| tool.changed.is_some()) {
        names.insert(tool.name.clone());
        let own: Vec<&Run> = runs(ends).filter(|run| run.name == tool.name).collect();
        let reads = own.iter().flat_map(|run| &run.reads);
        let unknown = reads.filter(|(field, read)| {
            read.need != Need::Copes || !tool.fields.needed.contains_key(*field)
        });
        names.extend(unknown.map(|(field, _)| field.clone()));
        let is_read = |field: &str| own.iter().any(|run| run.reads.contains_key(field));
        let lost = tool.fields.needed.keys().filter(|field| !is_read(field));
        names.extend(lost.cloned());
    }
    let described: BTreeSet<&str> = ends.described.iter().map(|t| t.name.as_str()).collect();
    let others = runs(ends).map(|run| &run.name);
    names.extend(others.filter(|n| !described.contains(n.as_str())).cloned());
    names.retain(|name| !name.is_empty());
    names
}

/// Where `name` is known to stand: in descriptions as they are written, and where it is read.
pub(super) fn known_places<'a>(ends: &'a ToolEnds, path: &str, name: &str) -> Vec<&'a Place> {
    let described = ends.described.iter().map(|tool| &tool.place);
    let read = runs(ends).flat_map(|run| {
        let read = run.reads.get(name).map(|read| &read.place);
        read.into_iter()
            .chain((run.name == name).then_some(&run.place))
    });
    let all = described.chain(read);
    all.filter(|place| place.file == path).collect()
}

/// Places of one name kept for one file.
const MAX_PLACES: usize = 50;
/// Lines between two names that one change writes.
const TOGETHER: u32 = 20;

/// Whether some change may give `tool` the field `one` for the field `other`: it writes both
/// names, or the new field with a type and the name of the tool.
pub(super) fn may_rename(ends: &ToolEnds, tool: &str, one: &str, other: &str) -> bool {
    let of = |name: &str| ends.written.get(name).into_iter().flatten();
    let of_tool = of(tool).any(|b| {
        let typed = of(one).filter(|a| a.is_field);
        typed.into_iter().any(|a| is_near(&a.place, &b.place))
    });
    let is_change = |one: &&Written| !one.is_of_many;
    of_tool
        || of(one).filter(is_change).any(|a| {
            of(other)
                .filter(is_change)
                .any(|b| is_near(&a.place, &b.place))
        })
}

fn is_near(a: &Place, b: &Place) -> bool {
    a.file == b.file && a.line.abs_diff(b.line) <= TOGETHER
}

/// How many tools read `field` without a word about it in their description. Code that gives a
/// field to every tool is met by code that reads it for every tool.
pub(super) fn read_by(ends: &ToolEnds, field: &str) -> usize {
    let tools = ends.described.iter().filter(|tool| {
        let mut runs = runs(ends).filter(|run| run.name == tool.name);
        !tool.fields.needed.contains_key(field) && runs.any(|run| run.reads.contains_key(field))
    });
    let names: BTreeSet<&str> = tools.map(|tool| tool.name.as_str()).collect();
    names.len()
}

/// How far from a name the words of a schema count.
const NEAR: usize = 300;

/// Whether the quoted name at `start..end` is one of more than two texts of a list or a set.
/// A list of names that belong together changes no name into another.
fn is_of_many(source: &str, start: usize, end: usize) -> bool {
    let from = source[..start].rfind(['[', '{', '(', ']', '}', ')']);
    let to = source[end..].find(['[', '{', '(', ']', '}', ')']);
    let (Some(from), Some(to)) = (from, to) else {
        return false;
    };
    let is_list = source[from..].starts_with(['[', '{', '(']);
    let texts: Vec<&str> = source[from + 1..end + to]
        .split(',')
        .map(str::trim)
        .collect();
    let texts: Vec<&str> = texts.into_iter().filter(|text| !text.is_empty()).collect();
    let is_text = |text: &&str| {
        let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''));
        quote.is_some_and(|quote| text.len() > 1 && text.ends_with(quote))
    };
    // `rename(tool, "port", "harbour")` has a part that is no text.
    is_list && texts.len() > 2 && texts.iter().all(is_text)
}

/// How a name stands where it may be put into an object or taken out of one.
enum Stands<'s> {
    /// With a type, as a field of a schema.
    AsAField,
    /// As a key, in a list or in a call.
    Plain,
    /// `KEY = "harbour"`, by the name of the constant.
    InAConstant(&'s str),
}

/// Whether code may put the name at `start..end` into a description there, or take it out. `true`:
/// it stands there with a type.
fn may_set(
    (path, source): (&str, &str),
    start: usize,
    end: usize,
    is_a_key: &impl Fn(&str) -> bool,
) -> Option<bool> {
    let is_quoted = source[..start].ends_with(['"', '\'']);
    // A key without quotes is the value of a variable in Python.
    let is_variable = path.ends_with(".py") && !is_quoted && !source[..start].ends_with('.');
    if is_variable {
        return None;
    }
    let may_be = match stands(source, start, end)? {
        Stands::AsAField => return Some(true),
        Stands::Plain => is_about_a_schema(source, start, end),
        Stands::InAConstant(constant) => {
            is_about_a_schema(source, start, end) || is_a_key(constant)
        }
    };
    may_be.then_some(false)
}

/// Whether a word near a place says that a schema is written there, or a tool stands in its line.
pub(super) fn is_about_a_schema(source: &str, start: usize, end: usize) -> bool {
    let line = {
        let from = source[..start].rfind('\n').map_or(0, |at| at + 1);
        let to = source[end..].find('\n').map_or(source.len(), |at| end + at);
        &source[from..to]
    };
    let near = near_of(source, start, end);
    ["propert", "chema", "required"]
        .iter()
        .any(|word| near.contains(word))
        || ["tool", "Tool", "TOOL"]
            .iter()
            .any(|word| line.contains(word))
}

/// The code around a place.
pub(super) fn near(source: &str, at: usize) -> &str {
    near_of(source, at, at)
}

fn near_of(source: &str, start: usize, end: usize) -> &str {
    let from = floor(source, start.saturating_sub(NEAR));
    let to = floor(source, (end + NEAR).min(source.len()));
    &source[from..to]
}

fn floor(source: &str, mut at: usize) -> usize {
    while !source.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// How the name at `start..end` stands there. `None`: it is only read, or is no name of a field.
fn stands(source: &str, start: usize, end: usize) -> Option<Stands<'_>> {
    let (before, after) = (&source[..start], &source[end..]);
    let (behind, ahead) = (before.chars().next_back(), after.chars().next());
    if behind.is_some_and(is_part) || ahead.is_some_and(is_part) {
        return None;
    }
    let line = before.rsplit('\n').next().unwrap_or_default();
    let is_deleted = |line: &str| {
        let line = line.trim_start();
        line.starts_with("del ") || line.starts_with("delete ")
    };
    let is_quoted = behind == ahead && matches!(behind, Some('"' | '\''));
    if !is_quoted && behind == Some('.') {
        // `properties.harbour = ..` and `delete properties.harbour`.
        let statement = line.rsplit([';', '{', ')']).next().unwrap_or_default();
        return (is_set(after) || is_deleted(statement)).then_some(Stands::Plain);
    }
    if !is_quoted {
        let is_first = matches!(before.trim_end().chars().next_back(), Some('{' | ','));
        let value = after.trim_start().strip_prefix(':').filter(|_| is_first)?;
        return as_a_key(value.trim_start());
    }
    let before = before[..before.len() - 1].trim_end();
    let after = after[1..].trim_start();
    if before.ends_with(".get(") || after.starts_with("in ") {
        return None;
    }
    if before.ends_with('[') && after.starts_with(']') {
        // `schema["harbour"] = ..`, `del schema["harbour"]`, or a list of one.
        let on = before[..before.len() - 1].chars().next_back();
        let is_list = !on.is_some_and(|c| c.is_alphanumeric() || "_])?.".contains(c));
        let is_written = is_set(&after[1..]) || is_list || is_deleted(line);
        return is_written.then_some(Stands::Plain);
    }
    if let Some(value) = after.strip_prefix(':') {
        return as_a_key(value.trim_start());
    }
    // `== "harbour"` and `case "harbour"` only ask.
    if before.ends_with("==") || after.starts_with("==") || before.ends_with("case") {
        return None;
    }
    if let Some(name) = before
        .strip_suffix('=')
        .filter(|name| !name.ends_with(['!', '<', '>']))
    {
        let name = name.trim_end().rsplit(|c: char| !is_part(c)).next();
        // `type="harbour"` in a call is no constant.
        let in_front = line.trim_start().trim_start_matches("export ");
        let in_front = ["const ", "let ", "var "]
            .iter()
            .find_map(|word| in_front.strip_prefix(word))
            .unwrap_or(in_front);
        let is_statement = name.is_some_and(|name| in_front.starts_with(name));
        return match name {
            Some(name) if is_statement => Some(Stands::InAConstant(name)),
            _ => Some(Stands::Plain),
        };
    }
    Some(Stands::Plain)
}

/// What a key with this value is: a field with its type, or any other key that code sets.
fn as_a_key(value: &str) -> Option<Stands<'static>> {
    const TYPES: &[&str] = &["z.", "v.", "t.", "s.", "Type.", "Schema.", "Field("];
    const IN_A_TYPE: &[&str] = &["type", "$ref", "anyOf", "oneOf", "enum"];
    if value.starts_with('{') {
        let near = &value[..floor(value, NEAR.min(value.len()))];
        let is_typed = IN_A_TYPE.iter().any(|word| near.contains(word));
        return is_typed.then_some(Stands::AsAField);
    }
    if TYPES.iter().any(|library| value.starts_with(library)) {
        return Some(Stands::AsAField);
    }
    let end = value.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'));
    let name = &value[..end.unwrap_or(value.len())];
    let is_named = name.starts_with(|c: char| c.is_alphabetic() || c == '_');
    let is_plain = matches!(
        name,
        "None" | "True" | "False" | "null" | "undefined" | "true" | "false"
    );
    (is_named && !is_plain && !is_type(value, name.len())).then_some(Stands::Plain)
}

fn is_set(after: &str) -> bool {
    let after = after.trim_start();
    after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>")
}

/// `harbour: string;` in a type.
fn is_type(value: &str, end: usize) -> bool {
    matches!(
        &value[..end],
        "string" | "number" | "boolean" | "unknown" | "any" | "object" | "str" | "int" | "float"
    ) && !value[end..].starts_with('(')
}

/// Where the code says anew which fields a model must give: `schema["required"] = list(fields)`.
fn required_set(source: &str) -> Option<usize> {
    let mut all = source.match_indices("required");
    let at = all.find(|(at, word)| {
        let (before, after) = (&source[..*at], &source[at + word.len()..]);
        let after = match before.chars().next_back() {
            Some('.') => after,
            Some('"' | '\'') if before[..before.len() - 1].ends_with('[') => after
                .get(1..)
                .and_then(|a| a.strip_prefix(']'))
                .unwrap_or_default(),
            _ => return false,
        };
        is_set(after) && !says_the_same(after)
    });
    at.map(|(at, _)| at)
}

/// `= other.required`, `= true`: what stood there before, or a word about one field alone.
fn says_the_same(after: &str) -> bool {
    let value = after.trim_start().trim_start_matches('=').trim_start();
    let part = |c: char| !(c.is_alphanumeric() || "_$.?[]\"'!".contains(c));
    let end = value.find(part).unwrap_or(value.len());
    let is_end = !value[end..].trim_start().starts_with(['(', '+', '|', '&']);
    let value = value[..end].trim_end_matches(['!', '.']);
    let is_copy = [".required", "[\"required\"]", "['required']"]
        .iter()
        .any(|word| value.ends_with(word));
    is_end && (is_copy || matches!(value, "true" | "false" | "True" | "False"))
}
