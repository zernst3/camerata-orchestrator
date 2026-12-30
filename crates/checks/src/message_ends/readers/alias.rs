//! A library under a name of the app's own: `import { io } from "socketio"`, with an alias in the
//! settings of webpack, Vite or TypeScript. The readers get the file with the real name in it.

use std::collections::{BTreeMap, BTreeSet};

use super::{is_ecma, is_installed, Source};
use crate::extract::paths::is_test_path;

const LIBRARY: &str = "socket.io-client";
/// Folders and settings that lead to a file of the app.
const OF_THE_APP: &[char] = &['.', '/', '@', '~', '#', '$'];

/// The names that stand for the library in this repository.
#[derive(Debug, Default)]
pub(super) struct Aliases {
    all: BTreeSet<String>,
}

impl Aliases {
    pub(super) fn of(source: &Source<'_>) -> Self {
        let is_ours = |path: &str| !is_installed(path) && !is_test_path(path);
        let files = source.files.iter().filter(|(path, _)| is_ours(path));
        let mut all = BTreeSet::new();
        let mut asked: BTreeMap<&str, bool> = BTreeMap::new();
        for (path, text) in files {
            if is_settings(path) && text.contains(LIBRARY) {
                all.extend(text.lines().flat_map(named_in_settings));
            }
            if is_ecma(path) || path.ends_with(".vue") || path.ends_with(".svelte") {
                for name in text.lines().filter_map(gives_io) {
                    *asked.entry(name).or_default() |= is_used_like_it(text);
                }
            }
        }
        asked.retain(|name, is_used| *is_used && !is_known(source, name));
        all.extend(asked.into_keys().map(ToString::to_string));
        Aliases { all }
    }

    /// The text with the name of the library, when it asks for one of these.
    pub(super) fn put_right(&self, path: &str, text: &str) -> Option<String> {
        let is_code = is_ecma(path) || path.ends_with(".vue") || path.ends_with(".svelte");
        let mut found: Option<String> = None;
        for name in self.all.iter().filter(|_| is_code) {
            for quote in ['"', '\''] {
                let (own, real) = (
                    format!("{quote}{name}{quote}"),
                    format!("{quote}{LIBRARY}{quote}"),
                );
                let now = found.as_deref().unwrap_or(text);
                if !now.contains(&own) {
                    continue;
                }
                let lines = now.split_inclusive('\n').map(|line| match asks_for(line) {
                    true => line.replace(&own, &real),
                    false => line.to_string(),
                });
                found = Some(lines.collect());
            }
        }
        found
    }
}

/// `import ... from "x"`, `require("x")`, `import("x")`
fn asks_for(line: &str) -> bool {
    ["from ", "from\"", "from'", "require(", "import(", "import "]
        .iter()
        .any(|word| line.contains(word))
}

fn is_settings(path: &str) -> bool {
    const TOOLS: &[&str] = &[
        "webpack", "vite", "rollup", "rspack", "rsbuild", "next", "nuxt", "vue", "babel", "metro",
        "craco", "svelte", "astro", "tsup", "esbuild", "parcel",
    ];
    let file = path.rsplit('/').next().unwrap_or(path);
    let is_json = |start: &str| file.starts_with(start) && file.ends_with(".json");
    file == "package.json"
        || is_json("tsconfig")
        || is_json("jsconfig")
        || (is_ecma(file) && TOOLS.iter().any(|tool| file.starts_with(tool)))
}

/// `live: path.resolve("node_modules/socket.io-client")`, `{ find: "live", replacement: ... }`
fn named_in_settings(line: &str) -> impl Iterator<Item = String> + '_ {
    let all = line.match_indices(LIBRARY);
    all.filter_map(|(at, _)| named_before(&line[..at]))
}

/// Whether what stands between a key and the library belongs to that key: a quote, a path or a
/// call. In `"socket.io": "4", "` another key follows.
fn is_one_value(between: &str) -> bool {
    let mut depth = 0usize;
    let mut is_one = true;
    for sign in between.chars() {
        match sign {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' | '{' | '}' if depth == 0 => is_one = false,
            _ => {}
        }
    }
    is_one
}

fn named_before(before: &str) -> Option<String> {
    let key = match before.rfind("find") {
        Some(find) => before[find..].split_once(':')?.1,
        // The key that stands last before the library.
        None => {
            let (keys, rest) = before.rsplit_once(':').map(|(keys, rest)| match rest {
                // `npm:socket.io-client`
                _ if keys.ends_with("npm") => keys.rsplit_once(':').unwrap_or((keys, rest)),
                _ => (keys, rest),
            })?;
            is_one_value(rest).then_some(())?;
            keys.rsplit(['{', ',']).next()?
        }
    };
    let key = key.split(',').next()?.trim();
    let key = key.trim_matches(['"', '\'', '`']).trim_end_matches('$');
    let is_name = |c: char| c.is_alphanumeric() || "-_./@".contains(c);
    // The library's other package is itself.
    let is_other = !key.is_empty() && key != "socket.io" && !key.contains(LIBRARY);
    (is_other && key.chars().all(is_name)).then(|| key.to_string())
}

/// The package that `import { io } from "x"` names.
fn gives_io(line: &str) -> Option<&str> {
    let (names, from) = line
        .trim_start()
        .strip_prefix("import")?
        .split_once("from")?;
    let names = names.trim().strip_prefix('{')?.strip_suffix('}')?;
    let mut names = names.split(',');
    names.find(|name| name.split_whitespace().next() == Some("io"))?;
    let from = from.trim().trim_end_matches(';').trim();
    let name = from.trim_matches(['"', '\'']);
    (name.len() + 2 == from.len() && !name.starts_with(OF_THE_APP)).then_some(name)
}

/// `io("/x")`, and `.on("...")` or `.emit("...")` in the same file.
fn is_used_like_it(text: &str) -> bool {
    let calls = |word: &str| {
        text.match_indices(word)
            .any(|(at, _)| text[at + word.len()..].starts_with(['"', '\'', '`']))
    };
    let is_called = text.match_indices("io(").any(|(at, _)| {
        let before = text[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
    });
    is_called && (calls(".on(") || calls(".emit("))
}

/// A package that the repository asks for, or a file or folder of its own.
fn is_known(source: &Source<'_>, name: &str) -> bool {
    let last = name.rsplit('/').next().unwrap_or(name);
    let asked = [format!("\"{name}\""), format!("'{name}'")];
    source.files.iter().any(|(path, text)| {
        let file = path.rsplit('/').next().unwrap_or(path);
        let stem = file.split('.').next().unwrap_or(file);
        let is_own = stem == last || path.split('/').any(|folder| folder == last);
        let is_asked = file == "package.json" && asked.iter().any(|asked| text.contains(asked));
        let is_set = is_settings(path) && asked.iter().any(|asked| text.contains(asked));
        is_own || is_asked || is_set
    })
}
