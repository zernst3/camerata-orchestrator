//! Steps that give every field another name, whatever it is called. The new names are made while the
//! app runs, or stand in a list or a data file somewhere else, so no search for a name
//! ([`super::written`]) finds them:
//!
//! ```text
//! props["p_" + key] = props.pop(key)
//! {NAMES.get(key, key): value for key, value in props.items()}
//! Object.fromEntries(Object.entries(props).map(([key, value]) => [`p_${key}`, value]))
//! ```
//!
//! A step that writes a value back under its own key copies, sorts, cleans or checks. It is none.

use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) mod rules;
mod steps;

use self::rules::{Files, Renaming, Rule};
use self::steps::{may_have_steps, steps};
use super::form::ToolEnds;
use super::together;
use super::written::{is_about_a_schema, is_code, near};
use crate::client_server::syntax::in_parallel;
use crate::client_server::Place;
use crate::tool_ends::is_left_out;

/// Calls between the code about tools and a helper that renames.
const MAX_HOPS: usize = 3;
/// How far the brackets of a call are read.
const NEAR: usize = 400;
/// A step, before it is known whether tools go through it.
struct Step {
    place: Place,
    at: usize,
    /// The object it takes the values from.
    from: String,
    /// It gives the tool itself another name.
    of_name: bool,
    /// What it does to a name.
    rule: Rule,
    /// The function it stands in.
    function: Option<String>,
    /// That one stands inside another function.
    is_inner: bool,
}

/// A function that holds a step, or uses one that does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Helper {
    file: String,
    name: String,
    /// It stands inside another function, so no other file can call it.
    is_inner: bool,
}

impl Helper {
    /// Whether a file may mean this function by its name: it is the same, or names the other.
    fn is_known_to(&self, path: &str, source: &str) -> bool {
        let mut parts = self.file.rsplit('/');
        let file = parts.next().unwrap_or(&self.file);
        let stem = file.split('.').next().unwrap_or(file);
        let folder = parts.next();
        path == self.file
            || (!self.is_inner
                && (source.contains(stem) || folder.is_some_and(|folder| source.contains(folder))))
    }
}

impl Step {
    fn helper(&self) -> Option<Helper> {
        self.function.as_ref().map(|name| Helper {
            file: self.place.file.clone(),
            name: name.clone(),
            is_inner: self.is_inner,
        })
    }
}

/// Fill [`ToolEnds::renamed`] and [`ToolEnds::names_looked_up`].
pub(super) fn find(files: &[(String, String)], ends: &mut ToolEnds) {
    if ends.described.iter().all(|tool| tool.changed.is_none()) {
        return;
    }
    let code: Vec<(&str, &str)> = files
        .iter()
        .filter(|(path, _)| !is_left_out(path) && is_code(path))
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    let may_be: Vec<_> = code.iter().filter(|(_, s)| may_have_steps(s)).collect();
    let all = in_parallel(&may_be, |(path, source)| {
        crate::ends_stop::look_now();
        let steps = steps(path, source).into_iter();
        steps
            .map(|step| (is_about(source, step.at, &step.from), step))
            .collect::<Vec<_>>()
    });
    let (own, others): (Vec<_>, Vec<_>) =
        all.into_iter().flatten().partition(|(is_own, _)| *is_own);
    let helpers = others.iter().filter_map(|(_, step)| step.helper());
    let used = used_for_tools(&code, helpers.collect());
    let others = others
        .into_iter()
        .filter(|(_, step)| step.helper().is_some_and(|helper| used.contains(&helper)));
    let mut all: Vec<Step> = own
        .into_iter()
        .chain(others)
        .map(|(_, step)| step)
        .collect();
    all.sort_by(|a, b| a.place.cmp(&b.place));
    let (names, fields): (Vec<Step>, Vec<Step>) = all.into_iter().partition(|step| step.of_name);
    let shown = Files::new(files);
    let renaming = |step: Step| Renaming {
        rule: step.rule.looked_for(&step.place.file, &shown),
        place: step.place,
    };
    ends.renamed = fields.into_iter().map(renaming).collect();
    ends.names_looked_up = names.into_iter().map(renaming).collect();
    if !(ends.renamed.is_empty() && ends.names_looked_up.is_empty()) {
        let at = ends.renamed.iter().chain(&ends.names_looked_up);
        let at: BTreeSet<&str> = at.map(|step| step.place.file.as_str()).collect();
        let at: Vec<&str> = code
            .iter()
            .filter(|(path, _)| at.contains(path))
            .map(|(_, source)| *source)
            .collect();
        ends.together = together::find(files, &at, ends);
    }
}

/// Whether `given`, which is used at a place, is a description or a part of one, or what a model
/// gives a tool.
fn is_about(source: &str, at: usize, given: &str) -> bool {
    if !speaks_of_tools(source) {
        return false;
    }
    let has = |words: &[&str]| words.iter().any(|word| given.contains(word));
    has(&[
        "ropert",
        "chema",
        "tool",
        "Tool",
        "TOOL",
        "arameters",
        "rguments",
    ]) || is_near_properties(source, at)
        || has(&["props", "param", "fields", "args", "nput"]) && is_about_a_schema(source, at, at)
}

/// Whether a file has a word about tools or schemas anywhere. In one without any, `properties` are
/// those of something else, such as an event that is counted. What it does for tools shows in the
/// code that calls it.
fn speaks_of_tools(source: &str) -> bool {
    [
        "tool", "Tool", "TOOL", "chema", "CHEMA", "arameter", "input_",
    ]
    .iter()
    .any(|word| source.contains(word))
}

/// `node["properties"]` or `schema.properties` stands near.
fn is_near_properties(source: &str, at: usize) -> bool {
    let near = near(source, at);
    ["\"properties\"", "'properties'", ".properties"]
        .iter()
        .any(|word| near.contains(word))
}

fn line_at(source: &str, at: usize) -> &str {
    let from = source[..at].rfind('\n').map_or(0, |at| at + 1);
    let to = source[at..].find('\n').map_or(source.len(), |end| at + end);
    &source[from..to]
}

/// Those of `helpers` that code about tools uses, itself or through other functions.
fn used_for_tools(code: &[(&str, &str)], helpers: BTreeSet<Helper>) -> BTreeSet<Helper> {
    // Each function that is asked about now, with the helpers it leads to.
    let mut asked: BTreeMap<Helper, BTreeSet<Helper>> = BTreeMap::new();
    for helper in helpers {
        asked.insert(helper.clone(), BTreeSet::from([helper]));
    }
    let mut seen: BTreeSet<Helper> = BTreeSet::new();
    let mut used = BTreeSet::new();
    for _ in 0..MAX_HOPS {
        if asked.is_empty() {
            break;
        }
        let mut by_name: HashMap<&str, Vec<&Helper>> = HashMap::new();
        for helper in asked.keys() {
            by_name.entry(&helper.name).or_default().push(helper);
        }
        let found = in_parallel(code, |(path, source)| {
            crate::ends_stop::look_now();
            let mut found = Vec::new();
            let mut functions: Option<Vec<Function<'_>>> = None;
            let mut known_here: HashMap<&str, Vec<Helper>> = HashMap::new();
            for (at, name) in used_names(source) {
                let Some(helpers) = by_name.get(name) else {
                    continue;
                };
                let known = known_here.entry(name).or_insert_with(|| {
                    let known = helpers.iter().filter(|one| one.is_known_to(path, source));
                    known.map(|one| (*one).clone()).collect()
                });
                if known.is_empty() || !is_a_use(source, at) || is_run_as_a_tool(source, at, name) {
                    continue;
                }
                let given = given_at(source, at, name);
                let user = if is_about(source, at, given) {
                    None
                } else {
                    let all = functions.get_or_insert_with(|| functions_of(source));
                    let before = all.partition_point(|one| one.start <= at);
                    // It hands on what it was given itself.
                    let user = before.checked_sub(1).map(|last| &all[last]);
                    let user = user.filter(|user| user.name != name && user.takes(given));
                    let Some(user) = user else {
                        continue;
                    };
                    Some(Helper {
                        file: (*path).to_string(),
                        name: user.name.to_string(),
                        is_inner: false,
                    })
                };
                found.push((known.clone(), user));
            }
            found
        });
        let mut next: BTreeMap<Helper, BTreeSet<Helper>> = BTreeMap::new();
        for (known, user) in found.into_iter().flatten() {
            let first = known.iter().flat_map(|one| &asked[one]).cloned();
            match user {
                None => used.extend(first),
                Some(user) if !seen.contains(&user) => {
                    next.entry(user).or_default().extend(first);
                }
                Some(_) => {}
            }
        }
        seen.extend(asked.into_keys());
        next.retain(|user, _| !seen.contains(user));
        asked = next;
    }
    used
}

/// Every name that is called or handed on, and where: `moved(x)`, `.map(moved)`.
fn used_names(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let is_part = |byte: u8| byte.is_ascii_alphanumeric() || b"_$".contains(&byte) || byte > 127;
    let bytes = source.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || loop {
        while at < bytes.len() && !is_part(bytes[at]) {
            at += 1;
        }
        let start = at;
        while at < bytes.len() && is_part(bytes[at]) {
            at += 1;
        }
        let end = *bytes.get(at)?;
        if b"(),".contains(&end) {
            return Some((start, &source[start..at]));
        }
    })
}

/// Whether a name is used at a place, and not made or imported there.
fn is_a_use(source: &str, at: usize) -> bool {
    let line = line_at(source, at);
    let before = &line[..at - offset(source, line)];
    let is_made = before.ends_with("def ") || before.ends_with("function ");
    let is_imported = line.trim_start().starts_with("import ") || line.contains(" import ");
    !is_made && !is_imported
}

/// Whether a function is handed on as the code of a tool: `mcp.tool(tags)(berths)`,
/// `Tool(name="berths", handler=berths)`. What it does with data of its own renames no field.
fn is_run_as_a_tool(source: &str, at: usize, name: &str) -> bool {
    if source[at + name.len()..].starts_with('(') {
        return false;
    }
    let line = line_at(source, at);
    let before = line[..at - offset(source, line)].trim_end();
    let word = before.trim_end_matches([':', '=', ' ', '"', '\'']);
    let is_under_a_key = word.len() < before.len()
        && [
            "handler",
            "execute",
            "invoke",
            "run",
            "func",
            "fn",
            "callback",
            "coroutine",
        ]
        .iter()
        .any(|key| word.ends_with(key));
    let is_registered = [
        ".tool(",
        "add_tool(",
        "registerTool(",
        "register_tool(",
        "function_tool(",
    ]
    .iter()
    .any(|call| before.contains(call));
    is_under_a_key || is_registered
}

/// What a function gets at a place: `node, names` for `moved(node, names)`, and the whole line when
/// it is handed on itself.
fn given_at<'s>(source: &'s str, at: usize, name: &str) -> &'s str {
    let after = &source[at + name.len()..];
    if !after.starts_with('(') {
        return line_at(source, at);
    }
    let mut depth = 0;
    let end = after.char_indices().take(NEAR).find(|(_, sign)| {
        match sign {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    &after[1..end.map_or(1, |(at, _)| at)]
}

/// A function of a file.
struct Function<'s> {
    /// Where its line starts.
    start: usize,
    name: &'s str,
    /// What stands between its brackets.
    takes: &'s str,
}

impl Function<'_> {
    /// Whether one of its own parameters stands in `given`.
    fn takes(&self, given: &str) -> bool {
        let is_part = |c: char| c.is_alphanumeric() || "_$".contains(c);
        let mut words = given.split(|c| !is_part(c)).filter(|word| !word.is_empty());
        words.any(|word| self.takes.split(|c| !is_part(c)).any(|own| own == word))
    }
}

fn functions_of(source: &str) -> Vec<Function<'_>> {
    let is_part = |c: char| c.is_alphanumeric() || "_$".contains(c);
    let found = source.lines().filter_map(|line| {
        let text = line.trim_start();
        let made = ["def ", "function "]
            .iter()
            .find_map(|word| Some(&text[text.find(word)? + word.len()..]));
        let bound = || {
            let text = text.strip_prefix("export ").unwrap_or(text);
            let bound = text.strip_prefix("const ")?;
            (line.contains("=>") || line.contains("= (")).then_some(bound)
        };
        let name = made.or_else(bound)?;
        let end = name.find(|c| !is_part(c)).unwrap_or(name.len());
        let start = offset(source, name);
        let rest = &source[start + end..];
        // `const f = (a) =>` has its bracket behind the name, `const f = a =>` has none.
        let bracket = rest
            .char_indices()
            .take(NEAR)
            .find(|(_, sign)| *sign == '(');
        let bracket = bracket.map_or(start + end, |(at, _)| start + end + at);
        (end > 0).then(|| Function {
            start: offset(source, line),
            name: &name[..end],
            takes: given_at(source, bracket, ""),
        })
    });
    found.collect()
}

/// Where `part`, a piece of `source`, starts in it.
fn offset(source: &str, part: &str) -> usize {
    part.as_ptr() as usize - source.as_ptr() as usize
}
