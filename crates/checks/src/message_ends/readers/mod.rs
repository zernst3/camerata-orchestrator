//! One small reader for each library. It says what the library sends and receives, and what it
//! could not read. It compares nothing.

mod inngest;
mod socket_io;
mod supabase;

use std::collections::HashSet;

use super::code::Code;
use super::form::{Gap, Lists, Road, Side};
use super::pattern::Pattern;
use super::reach::{Elsewhere, Unread};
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

const LIBRARIES: [Library; 4] = [
    supabase::LIBRARY,
    inngest::LIBRARY,
    socket_io::LIBRARY,
    BULLMQ,
];

/// It has no reader yet, so what uses it is named as not read.
const BULLMQ: Library = Library {
    read: |_, _| {},
    settle: |_| {},
    traces: &[Trace {
        words: &["bullmq"],
        side: None,
        road: Road {
            name: "BullMQ jobs",
            back: None,
        },
        also_in_code: true,
    }],
};

/// Read both sides of every library in all repositories.
pub fn read(sources: &[Source<'_>]) -> Lists {
    let mut lists = Lists::default();
    let own = own_packages(sources);
    for source in sources {
        // A test is no sender and no receiver of the app.
        let (program, unread) = Program::read(source.files, |path| !skipped(path));
        let elsewhere = elsewhere(source, sources, |path| unread.contains_key(path));
        let code = Code::new(&program, source.spec, &own, elsewhere);
        for library in &LIBRARIES {
            (library.read)(&code, &mut lists);
        }
        for (path, text) in source.files {
            let why = match unread.get(path) {
                Some(why) => Some(*why),
                None if is_ecma(path) && !skipped(path) => None,
                None if may_be_code(path) => Some("messages in this file are not read"),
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
        .filter(|(path, _)| !is_installed(path))
        .filter_map(|(_, text)| {
            let package: serde_json::Value = serde_json::from_str(text).ok()?;
            Some(package.get("name")?.as_str()?.to_string())
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// The code that may use something of `source` and isn't followed: its own files that are not
/// read, and the repositories that use one of its packages.
fn elsewhere<'a>(
    source: &Source<'a>,
    sources: &[Source<'a>],
    failed: impl Fn(&str) -> bool,
) -> Elsewhere<'a> {
    let is_read = |path: &str| is_ecma(path) && !skipped(path);
    let unread = |of: Source<'a>, wanted: &dyn Fn(&str) -> bool| -> Vec<Unread<'a>> {
        let files = of.files.iter().filter(|(path, _)| wanted(path));
        files
            .map(|(path, text)| Unread {
                repo: of.spec,
                path,
                text,
            })
            .collect()
    };
    let mut found = unread(*source, &|path| {
        failed(path) || (!is_read(path) && may_be_code(path))
    });
    let own = own_packages(&[*source]);
    let uses_own = |text: &str| {
        own.iter().any(|name| {
            ['"', '\'']
                .iter()
                .any(|q| text.contains(&format!("{q}{name}")))
        })
    };
    for other in sources.iter().filter(|s| s.spec != source.spec) {
        if !own.is_empty() && other.files.iter().any(|(_, text)| uses_own(text)) {
            found.extend(unread(*other, &may_be_code));
        }
    }
    let read = source.files.iter().filter(|(path, _)| is_read(path));
    Elsewhere::new(found, read.map(|(_, text)| text.as_str()).collect())
}

/// Text and data hold no code. A folder that builds write to may hold code of the app's own. A test is no part of the app, and a package of somebody else
/// neither.
fn may_be_code(path: &str) -> bool {
    const NO_CODE: &[&str] = &[
        ".md", ".txt", ".json", ".yaml", ".yml", ".toml", ".lock", ".css", ".scss", ".svg", ".map",
        ".csv", ".d.ts", ".min.js", ".snap",
    ];
    !is_installed(path) && !is_test_path(path) && !NO_CODE.iter().any(|end| path.ends_with(end))
}

/// A folder that a package manager or a framework fills.
fn is_installed(path: &str) -> bool {
    [
        "node_modules/",
        "site-packages/",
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
                why: why.unwrap_or("what stands here is not read").into(),
                side: trace.side,
                road: Some(trace.road.name),
                channel: Pattern::any(),
                name: Pattern::any(),
            }
        })
        .collect()
}
