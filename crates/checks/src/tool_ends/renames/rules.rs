//! What a step makes of a name, and whether the code shows the list it goes by. Where another field
//! keeps its name, that says nothing about this one: a list may not have the other, and a function
//! may leave it as it is.

use std::collections::BTreeMap;

use crate::client_server::Place;

/// Names followed to where a list is written.
const MAX_HOPS: usize = 4;
/// Lines of a function that are looked at for the file it loads.
const MAX_LINES: usize = 40;
/// The endings of files that hold data.
pub(in crate::tool_ends) const DATA: &[&str] =
    &[".json", ".yaml", ".yml", ".toml", ".csv", ".tsv", ".txt"];

/// A step that renames, with what it does to each name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renaming {
    pub(in crate::tool_ends) place: Place,
    pub(in crate::tool_ends) rule: Rule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::tool_ends) enum Rule {
    /// The new name has the old one inside: `"p_" + key`.
    Holds,
    /// `key.replace("our", "or")`
    Swaps(String, String),
    /// The names stand side by side in a list that is shown, or one is a part of the other
    /// ([`crate::tool_ends::together`]).
    Shown,
    /// By this list, which is looked for in the files.
    By(String),
    /// A function that is not read, or a list that the code does not show.
    Hidden,
}

impl Rule {
    /// Whether the step may give a field called `name` the name `new`, as far as it says so itself.
    pub(in crate::tool_ends) fn may_make(&self, name: &str, new: &str) -> bool {
        match self {
            Rule::Holds => name != new && new.contains(name),
            Rule::Swaps(old, by) => {
                name.replace(old, by) == new || name.replacen(old, by, 1) == new
            }
            Rule::Shown => false,
            Rule::By(_) | Rule::Hidden => true,
        }
    }

    /// The same with the list looked for.
    pub(super) fn looked_for(self, file: &str, files: &Files<'_>) -> Self {
        match self {
            Rule::By(list) if files.show(&list, file, MAX_HOPS) => Rule::Shown,
            Rule::By(_) => Rule::Hidden,
            other => other,
        }
    }
}

/// The files of a repository by their path.
pub(super) struct Files<'s>(BTreeMap<&'s str, &'s str>);

impl<'s> Files<'s> {
    pub(super) fn new(files: &'s [(String, String)]) -> Self {
        Files(
            files
                .iter()
                .map(|(p, s)| (p.as_str(), s.as_str()))
                .collect(),
        )
    }

    /// Whether `list`, an expression in `file`, is written out in the code or in a data file.
    fn show(&self, list: &str, file: &str, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let list = bare(list);
        if list.starts_with(['{', '[']) || self.names_data(list) {
            return true;
        }
        let Some(source) = self.0.get(file) else {
            return false;
        };
        // `load().items()` and `NAMES.items()`: what is called, or read.
        let name = list.split(|c: char| !is_part(c)).next().unwrap_or_default();
        if name.is_empty() {
            return false;
        }
        for (at, line) in source.lines().enumerate() {
            let text = line.trim_start();
            if let Some(given) = given_to(text, name) {
                let rest = || source.lines().skip(at + 1);
                let is_function = given.contains("=>") || given.starts_with("function");
                return match given {
                    "" | "(" => rest()
                        .next()
                        .is_some_and(|next| self.show(next, file, left)),
                    _ if is_function => self.function_shows(line, rest(), file, left),
                    given => self.show(given, file, left),
                };
            }
            if makes(text, name) {
                let body = source.lines().skip(at + 1);
                return self.function_shows(line, body, file, left);
            }
            if text.contains("import") && text.split(|c| !is_part(c)).any(|word| word == name) {
                let mut from = self.imported_from(text).into_iter();
                return from
                    .any(|other| is_data(other) || other != file && self.show(name, other, left));
            }
        }
        false
    }

    /// Whether a function gives back a list that is shown.
    fn function_shows<'l>(
        &self,
        head: &'l str,
        body: impl Iterator<Item = &'l str>,
        file: &str,
        left: usize,
    ) -> bool {
        let depth = |line: &str| line.len() - line.trim_start().len();
        let body = body
            .take(MAX_LINES)
            .take_while(|line| line.trim().is_empty() || depth(line) > depth(head));
        std::iter::once(head).chain(body).any(|line| {
            let given = line.trim_start().strip_prefix("return ");
            self.names_data(line) || given.is_some_and(|given| self.show(given, file, left))
        })
    }

    /// Whether a text of `code` names a data file that is there.
    fn names_data(&self, code: &str) -> bool {
        code.split(['"', '\'', '`']).skip(1).step_by(2).any(|text| {
            let name = text.rsplit('/').next().unwrap_or(text);
            is_data(name)
                && self
                    .0
                    .keys()
                    .any(|path| path.rsplit('/').next() == Some(name))
        })
    }

    /// The files that an import may mean, by the last part of what it names.
    fn imported_from(&self, line: &str) -> Vec<&'s str> {
        let quoted = line.split(['"', '\'']).nth(1);
        let of_python = || {
            let mut words = line.split_whitespace().skip_while(|word| *word != "from");
            words.nth(1)
        };
        let from = quoted.or_else(of_python).unwrap_or_default();
        let is_module = |c: char| c == '/' || quoted.is_none() && c == '.';
        let last = from.rsplit(is_module).next().unwrap_or_default();
        let stem = last.split('.').next().unwrap_or_default();
        let is_it = |path: &&str| {
            let name = path.rsplit('/').next().unwrap_or(path);
            // `from .names import NAMES` is no `names.json`.
            let is_named = !stem.is_empty() && name.split('.').next() == Some(stem);
            is_named && is_data(path) == is_data(last)
        };
        self.0.keys().copied().filter(is_it).collect()
    }
}

fn is_part(c: char) -> bool {
    c.is_alphanumeric() || "_$".contains(c)
}

fn is_data(path: &str) -> bool {
    DATA.iter().any(|end| path.ends_with(end))
}

/// `NAMES` in `list(NAMES.items())` and `Object.entries(NAMES)`.
fn bare(list: &str) -> &str {
    let mut list = list.trim();
    let around = [
        "list(",
        "dict(",
        "sorted(",
        "Object.entries(",
        "Object.freeze(",
        "new Map(",
    ];
    while let Some(inner) = around.iter().find_map(|call| list.strip_prefix(call)) {
        list = inner.trim_start();
    }
    list
}

/// What `name` is given in `const name: Type = given`.
fn given_to<'l>(line: &'l str, name: &str) -> Option<&'l str> {
    let mut rest = line;
    for word in ["export ", "const ", "let ", "var "] {
        rest = rest.strip_prefix(word).unwrap_or(rest);
    }
    let rest = rest.strip_prefix(name)?.trim_start();
    let rest = match rest.strip_prefix(':') {
        Some(typed) => &typed[typed.find('=')?..],
        None => rest,
    };
    let given = rest.strip_prefix('=')?;
    (!given.starts_with('=')).then(|| given.trim())
}

/// Whether the line starts the function `name`.
fn makes(line: &str, name: &str) -> bool {
    ["def ", "function "].iter().any(|word| {
        let after = line.find(word).map(|at| &line[at + word.len()..]);
        let after = after.and_then(|after| after.strip_prefix(name));
        after.is_some_and(|after| after.starts_with('('))
    })
}
