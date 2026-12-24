//! One small reader for each library. It says what the library sends and receives, and what it
//! could not read. It compares nothing.

mod inngest;
mod socket_io;
mod supabase;

use std::collections::HashSet;

use super::code::Code;
use super::form::{Gap, Lists, Road, Side};
use super::pattern::Pattern;
use crate::client_server::syntax::{is_ecma, Program};
use crate::client_server::Place;
use crate::extract::paths::is_test_path;
use crate::model_calls::skipped;

/// One repository, as the caller holds it.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub spec: &'a str,
    /// Path and text.
    pub files: &'a [(String, String)],
    /// Files that exist and are not in `files`, each with the reason. Any end may stand there.
    pub not_given: &'a [(String, String)],
}

/// A file that no reader reads holds these words: an end of the road may stand there.
struct Trace {
    /// All of them stand in the file. The first one gives the line.
    words: &'static [&'static str],
    side: Option<Side>,
    road: Road,
    /// Whether JavaScript and TypeScript are looked at too: for a way around the library.
    also_in_code: bool,
}

struct Library {
    read: fn(&Code<'_, '_>, &mut Lists),
    /// Runs once, when all repositories are read.
    settle: fn(&mut Lists),
    traces: &'static [Trace],
}

const LIBRARIES: [Library; 3] = [supabase::LIBRARY, inngest::LIBRARY, socket_io::LIBRARY];

/// Read both sides of every library in all repositories.
pub fn read(sources: &[Source<'_>]) -> Lists {
    let mut lists = Lists::default();
    let own = own_packages(sources);
    for source in sources {
        // A test is no sender and no receiver of the app.
        let (program, unread) = Program::read(source.files, |path| !skipped(path));
        let code = Code::new(&program, source.spec, &own);
        for library in &LIBRARIES {
            (library.read)(&code, &mut lists);
        }
        for (path, text) in source.files {
            let why = match unread.get(path) {
                Some(why) => Some(*why),
                None if is_ecma(path) && !skipped(path) => None,
                None if may_hold_code(path) => Some("messages in this file are not read"),
                None => continue,
            };
            lists.gaps.extend(traces(source.spec, path, text, why));
        }
        for (path, why) in source.not_given {
            lists.gaps.push(Gap {
                repo: source.spec.to_string(),
                place: Place::top(path),
                why: why.clone(),
                side: None,
                road: None,
                channel: Pattern::any(),
                name: Pattern::any(),
            });
        }
    }
    for library in &LIBRARIES {
        (library.settle)(&mut lists);
    }
    lists
}

/// The names that the repositories give their own packages. One may use a package of another one.
fn own_packages(sources: &[Source<'_>]) -> HashSet<String> {
    let files = sources.iter().flat_map(|s| s.files);
    files
        .filter(|(path, _)| path == "package.json" || path.ends_with("/package.json"))
        .filter(|(path, _)| !is_a_copy(path))
        .filter_map(|(_, text)| {
            let package: serde_json::Value = serde_json::from_str(text).ok()?;
            Some(package.get("name")?.as_str()?.to_string())
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// Whether a file that isn't read may hold an end of the app. Text and data don't, and neither do
/// tests, copied packages and what a build made.
fn may_hold_code(path: &str) -> bool {
    const NO_CODE: &[&str] = &[
        ".md", ".mdx", ".txt", ".json", ".yaml", ".yml", ".toml", ".lock", ".css", ".scss", ".svg",
        ".map", ".csv", ".d.ts", ".min.js", ".snap",
    ];
    let is_own = !skipped(path) || (path.contains("src/") && !is_a_copy(path));
    is_own && !is_test_path(path) && !NO_CODE.iter().any(|end| path.ends_with(end))
}

fn is_a_copy(path: &str) -> bool {
    [
        "node_modules/",
        "site-packages/",
        "vendor/",
        "venv/",
        "__pycache__/",
        ".next/",
    ]
    .iter()
    .any(|folder| path.contains(folder))
}

/// `why` is `None` for a file that is read.
fn traces(repo: &str, path: &str, text: &str, why: Option<&str>) -> Vec<Gap> {
    let traces = LIBRARIES.iter().flat_map(|l| l.traces);
    traces
        .filter(|trace| why.is_some() || trace.also_in_code)
        .filter(|trace| trace.words.iter().all(|word| text.contains(word)))
        .map(|trace| {
            let at = text.find(trace.words[0]).unwrap_or_default();
            let before = text.get(..at).unwrap_or_default().matches('\n').count();
            let line = u32::try_from(before + 1).unwrap_or(u32::MAX);
            Gap {
                repo: repo.to_string(),
                place: Place {
                    file: path.to_string(),
                    line,
                    end_line: line,
                },
                why: why
                    .unwrap_or("a call around the library is not read")
                    .into(),
                side: trace.side,
                road: Some(trace.road.name),
                channel: Pattern::any(),
                name: Pattern::any(),
            }
        })
        .collect()
}
