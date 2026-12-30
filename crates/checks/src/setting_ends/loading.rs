//! Which files are loaded each time the program starts, and which ones only when somebody wants
//! them: `from .stores.remote import Store` in a function loads one of several parts. A file that
//! stops without its setting then stops only for those who use the part.

use std::collections::{BTreeMap, BTreeSet};

use super::compare::is_folder_beside;
use crate::ends_files::may_name_something;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// Functions that run whenever the program starts.
const STARTS: [&str; 6] = [
    "bootstrap",
    "create_app",
    "lifespan",
    "main",
    "make_app",
    "ready",
];

pub(super) fn is_start(function: &str) -> bool {
    STARTS.contains(&function)
}

/// Who loads whom.
#[derive(Default)]
pub(super) struct Loads {
    /// The files that each file loads, and whether it does so in any case.
    of: BTreeMap<String, Vec<(String, bool)>>,
    loaded: BTreeSet<String>,
}

impl Loads {
    /// `from` loads `to`. What a test or a script beside the app loads says nothing about the app.
    pub(super) fn add(&mut self, from: &str, to: &str, in_any_case: bool) {
        if from == to || skipped(from) || is_folder_beside(directory_of(from)) {
            return;
        }
        self.loaded.insert(to.to_string());
        let all = self.of.entry(from.to_string()).or_default();
        all.push((to.to_string(), in_any_case));
    }

    /// Those of `wanted` that nothing loads in any case.
    pub(super) fn on_demand(
        &self,
        files: &[(String, String)],
        wanted: &BTreeSet<&str>,
    ) -> BTreeSet<String> {
        if wanted.is_empty() {
            return BTreeSet::new();
        }
        let named = Named::read(files, wanted);
        let roots = files.iter().map(|(path, _)| path.as_str());
        // What no file loads is where a program starts, or a part that somebody chooses in a way
        // that is not followed.
        let mut roots: Vec<&str> = roots.filter(|p| !self.loaded.contains(*p)).collect();
        roots.retain(|p| !named.when_wanted.contains(p) || named.at_start.contains(p));
        let starts: BTreeSet<&str> = files
            .iter()
            .filter(|(path, text)| looks_like_a_start(path, text))
            .map(|(path, _)| path.as_str())
            .collect();
        // In an app that shows no start at all, each of these files may be the one.
        if !starts.is_empty() || !named.at_start.is_empty() {
            roots.retain(|p| starts.contains(p));
        }
        roots.extend(named.at_start.iter().copied());
        let at_start = self.reached(roots);
        let found = wanted.iter().filter(|path| !at_start.contains(**path));
        found.map(|path| (*path).to_string()).collect()
    }

    /// The files that are loaded from `roots` by what runs in any case.
    fn reached<'a>(&'a self, roots: Vec<&'a str>) -> BTreeSet<&'a str> {
        let mut found: BTreeSet<&str> = BTreeSet::new();
        let mut open = roots;
        while let Some(path) = open.pop() {
            if found.insert(path) {
                let next = self.of.get(path).into_iter().flatten();
                let next = next.filter(|(_, in_any_case)| *in_any_case);
                open.extend(next.map(|(to, _)| to.as_str()));
            }
        }
        found
    }
}

/// Names of files that a program starts with, by custom or because a framework looks for them.
const FIRST_FILES: [&str; 22] = [
    "__main__",
    "app",
    "asgi",
    "bot",
    "cli",
    "error",
    "index",
    "instrumentation",
    "layout",
    "main",
    "manage",
    "middleware",
    "next",
    "page",
    "proxy",
    "route",
    "run",
    "server",
    "start",
    "vite",
    "worker",
    "wsgi",
];

/// Whether the file at `path` is one that a program starts with.
fn looks_like_a_start(path: &str, text: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let is_code = [".py", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx"]
        .iter()
        .any(|end| file.ends_with(end));
    let stem = file.split('.').next().unwrap_or(file);
    let is_page = path.starts_with("pages/") || path.contains("/pages/");
    is_code
        && !skipped(path)
        && !is_folder_beside(directory_of(path))
        && (FIRST_FILES.contains(&stem) || is_page || text.contains("if __name__ =="))
}

/// The files whose names stand in a text: `gunicorn app.main:app`, `"app.settings"`.
#[derive(Default)]
struct Named<'w> {
    at_start: BTreeSet<&'w str>,
    /// In a table that gives one of several parts, or in `import_module(..)`.
    when_wanted: BTreeSet<&'w str>,
}

impl<'w> Named<'w> {
    fn read(files: &[(String, String)], wanted: &BTreeSet<&'w str>) -> Self {
        let mut found = Named::default();
        let own = files
            .iter()
            .filter(|(path, _)| may_name_something(path) && !is_folder_beside(directory_of(path)));
        let last: BTreeMap<&str, Vec<&'w str>> =
            wanted.iter().fold(BTreeMap::new(), |mut all, path| {
                all.entry(last_part(path))
                    .or_insert_with(Vec::new)
                    .push(*path);
                all
            });
        for (path, text) in own {
            crate::ends_stop::look_now();
            let is_code = [".py", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx"]
                .iter()
                .any(|end| path.ends_with(end));
            for line in text.lines() {
                for (word, before) in words(line) {
                    // `app.main:app` and `src/main.js`.
                    let name = word.split(':').next().unwrap_or(word);
                    let Some(paths) = last.get(last_part(name)) else {
                        continue;
                    };
                    let is_quoted = before.ends_with(['"', '\'', '`']);
                    // The import itself says when it is done.
                    let call = before.trim_end_matches(['"', '\'', '`']);
                    let is_import = ["require(", "import(", "from ", "import "]
                        .iter()
                        .any(|word| call.ends_with(word));
                    if name.is_empty() || (is_code && (!is_quoted || is_import)) {
                        continue;
                    }
                    let is_choice = is_code
                        && (line.contains("import_module(")
                            || line.contains("import_string(")
                            || before
                                .trim_end_matches(['"', '\'', '`', ' '])
                                .ends_with(':'));
                    let paths = paths.iter().filter(|path| names(name, word, path));
                    match is_choice {
                        true => found.when_wanted.extend(paths),
                        false => found.at_start.extend(paths),
                    }
                }
            }
        }
        found
    }
}

/// `main` of `app.main`, `src/main.js` and `main.py`.
fn last_part(name: &str) -> &str {
    let name = name.rsplit('/').next().unwrap_or(name);
    let ends = [".py", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx"];
    let name = ends
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name);
    name.rsplit('.').next().unwrap_or(name)
}

/// Whether `name`, from the word `word`, is the file at `path`. One part alone needs something of
/// the file behind it: `main:app`.
fn names(name: &str, word: &str, path: &str) -> bool {
    let is_whole = |long: &str, short: &str, sign: char| {
        long == short
            || long
                .strip_suffix(short)
                .is_some_and(|rest| rest.ends_with(sign))
    };
    let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
    let of_file = word
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(':'))
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'));
    let name = name.trim_start_matches("./");
    if name.contains('/') {
        let name = name.trim_start_matches('/');
        return is_whole(path, name, '/') || is_whole(stem, name, '/');
    }
    (name.contains('.') || of_file) && is_whole(&stem.replace('/', "."), name, '.')
}

/// The words of a line that may name a file, each with what stands before it.
fn words(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | ':' | '-');
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + line[from..].find(is_part)?;
        let end = line[start..].find(|c| !is_part(c));
        from = end.map_or(line.len(), |i| start + i);
        Some((&line[start..from], &line[..start]))
    })
}
