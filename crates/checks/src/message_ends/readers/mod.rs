//! One small reader for each library. It says what the library sends and receives, and what it
//! could not read. It compares nothing.

mod alias;
pub(super) mod apart;
mod bullmq;
mod by_type;
mod components;
mod inngest;
mod nest;
pub(super) mod newer;
mod page_events;
mod python;
mod socket_io;
pub(super) mod supabase;
mod unfollowed;
pub(super) mod web_socket;

use std::collections::HashSet;

use super::code::{Code, Package};
use super::form::{Gap, Lists, Road};
use super::mentions::{self, own_functions};
use super::nameless;
use super::pattern::Pattern;
use super::reach::{Elsewhere, Unread};
use super::sent_on;
use crate::client_server::syntax::{is_ecma, At, Program};
use crate::client_server::Place;
use crate::extract::paths::is_test_path;
use crate::model_calls::{normalize_specifier, skipped};
use unfollowed::Use;

/// One repository, as the caller holds it.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub spec: &'a str,
    /// Path and text.
    pub files: &'a [(String, String)],
    /// Files that exist and are not in `files`, each with the reason. Any end may stand there.
    pub not_given: &'a [(String, String)],
}

struct Library {
    read: fn(&Code<'_, '_>, &mut Lists),
    /// Runs once, when all repositories are read.
    settle: fn(&mut Lists),
    roads: &'static [Road],
    /// What the names of the library's packages and of additions to it have in common. Empty when
    /// the reader knows its ends by their shape alone.
    family: &'static str,
    /// What the reader makes of a name that one of those packages gives.
    follows: fn(package: &str, name: &str) -> Use,
}

const LIBRARIES: [Library; 6] = [
    supabase::LIBRARY,
    inngest::LIBRARY,
    socket_io::LIBRARY,
    bullmq::LIBRARY,
    web_socket::LIBRARY,
    page_events::LIBRARY,
];

/// Tools without a reader, by package or by what a browser has. They only give a note that they
/// are not read. No difference depends on this list.
const NOT_READ: &[(&str, &str)] = &[
    ("pusher", "Pusher events"),
    ("pusher-js", "Pusher events"),
    ("bull", "Bull jobs"),
    ("EventSource", "Server-sent events"),
    ("BroadcastChannel", BETWEEN_WINDOWS),
    ("events", IN_ONE_PROCESS),
    ("node:events", IN_ONE_PROCESS),
    ("eventemitter3", IN_ONE_PROCESS),
    ("mitt", IN_ONE_PROCESS),
    ("tiny-emitter", IN_ONE_PROCESS),
    ("nanoevents", IN_ONE_PROCESS),
];
const BETWEEN_WINDOWS: &str = "messages between windows, frames and workers";
const IN_ONE_PROCESS: &str = "events of an emitter inside one process";
const OF_ANGULAR: &str = "Angular outputs";

/// The same for Python, by the package that is imported.
const NOT_READ_IN_PYTHON: &[(&str, &str)] = &[
    ("rq", "RQ jobs"),
    ("django_rq", "RQ jobs"),
    ("dramatiq", "Dramatiq jobs"),
    ("huey", "Huey jobs"),
    ("arq", "arq jobs"),
    ("procrastinate", "Procrastinate jobs"),
    ("django_q", "Django Q jobs"),
    ("faust", "Kafka messages"),
    ("aiokafka", "Kafka messages"),
    ("confluent_kafka", "Kafka messages"),
    ("kafka", "Kafka messages"),
    ("pika", "RabbitMQ messages"),
    ("aio_pika", "RabbitMQ messages"),
];

/// Whether a reader fills both sides of this road.
pub(super) fn is_compared(road: &str) -> bool {
    let mut roads = LIBRARIES.iter().flat_map(|library| library.roads);
    [components::ROAD.name, own_functions::ROAD.name].contains(&road)
        || roads.any(|known| known.name == road)
}

/// Read both sides of every library in all repositories.
pub fn read(sources: &[Source<'_>]) -> Lists {
    let files: Vec<_> = sources.iter().map(apart::apart).collect();
    let apart = sources.iter().zip(&files);
    let apart: Vec<Source<'_>> = apart.map(|(s, files)| Source { files, ..*s }).collect();
    let mut lists = read_apart(&apart);
    components::read(sources, &mut lists);
    apart::together(&mut lists);
    lists
}

fn read_apart(sources: &[Source<'_>]) -> Lists {
    let mut lists = Lists::default();
    let own = own_packages(sources);
    let packages: Vec<Vec<Package>> = sources.iter().map(packages_of).collect();
    let mut others = Vec::new();
    let mut names = own_functions::Names::default();
    for (source, packages) in sources.iter().zip(&packages) {
        // A test is no sender and no receiver of the app.
        let (program, unread) = Program::read(source.files, |path| !skipped(path));
        let elsewhere = elsewhere(source, sources, |path| unread.contains_key(path));
        let code = Code::new(&program, source.spec, &own, elsewhere, packages);
        for library in &LIBRARIES {
            (library.read)(&code, &mut lists);
            lists.gaps.extend(unfollowed::gaps(&code, library));
        }
        lists.gaps.extend(not_read(&code));
        lists.gaps.extend(not_read_in_python(source));
        let mut read_in_python = python::read(source, &mut lists);
        let is_followed_in_python = python::follows_sockets(source);
        mentions::of_code(&code, source.spec, &mut others);
        own_functions::asked(&code, source.spec, &lists, sources.len() == 1, &mut names);
        for (path, text) in source.files {
            let is_read = is_ecma(path) && !skipped(path) && !unread.contains_key(path);
            if !is_read && may_tell(path) {
                let read = read_in_python.remove(path).unwrap_or_default();
                let is_followed = is_followed_in_python && path.ends_with(".py");
                let texts = mentions::of_file(source.spec, path, text, read);
                others.extend(texts.into_iter().map(|text| text.followed(is_followed)));
            }
        }
        for (path, why) in source.not_given.iter().filter(|(p, w)| !is_data(p, w)) {
            lists.gaps.push(Gap {
                repo: source.spec.to_string(),
                place: Place::top(path),
                why: why.clone(),
                side: None,
                road: None,
                channel: Pattern::any(),
                name: Pattern::any(),
                is_channel_in_text: false,
                is_built: apart::is_not_written_by_hand(path, why),
            });
        }
    }
    by_type::add(&mut lists);
    own_functions::add(&mut lists, &mut others, &names);
    lists.add_on_the_way();
    mentions::add(&mut lists, &others);
    sent_on::add_kinds(&mut lists);
    nameless::add(&mut lists);
    for library in &LIBRARIES {
        (library.settle)(&mut lists);
    }
    sent_on::add(&mut lists);
    lists
}

/// Whether a file only holds texts in the languages of the people who use the app. It neither sends
/// nor receives, however large it is, and there may be hundreds of them.
fn is_translation(path: &str) -> bool {
    const FOLDERS: &[&str] = &[
        "i18n",
        "l10n",
        "lang",
        "langs",
        "languages",
        "locale",
        "locales",
        "translations",
    ];
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    match name.rsplit_once('.').map_or("", |(_, end)| end) {
        "po" | "pot" | "mo" | "xlf" | "xliff" | "arb" | "ftl" => true,
        "json" | "yml" | "yaml" => folders.split('/').any(|f| FOLDERS.contains(&f)),
        _ => false,
    }
}

/// Whether a file that wasn't given holds no code: a translation, a picture, an archive.
fn is_data(path: &str, why: &str) -> bool {
    const OF_CODE: &[&str] = &[
        "js", "mjs", "cjs", "ts", "mts", "cts", "tsx", "jsx", "vue", "svelte", "astro", "mdx",
        "html", "htm", "py", "rb", "erb", "php", "java", "kt", "scala", "swift", "go", "rs", "cs",
        "dart", "ex", "exs", "erl", "pl", "lua", "sh", "sql", "ejs", "hbs", "pug",
    ];
    // A table, a map, a style sheet or a list of packages holds no code, however large it is.
    // Settings (`.json`, `.yml`) may name a message, and a picture (`.svg`) may hold a script.
    const NO_CODE: &[&str] = &[
        "arrow", "avro", "csv", "tsv", "feather", "geojson", "orc", "parquet", "topojson", "css",
        "less", "sass", "scss", "lock",
    ];
    const PACKAGES: &[&str] = &["npm-shrinkwrap.json", "package-lock.json", "pnpm-lock.yaml"];
    let name = path.rsplit('/').next().unwrap_or(path);
    let end = name.rsplit_once('.').map(|(_, end)| end);
    is_translation(path)
        || PACKAGES.contains(&name)
        || end.is_some_and(|end| NO_CODE.contains(&end))
        || why.contains("read as text") && end.is_some_and(|end| !OF_CODE.contains(&end))
}

/// The names that the repositories give their own packages. One may use a package of another one.
fn own_packages(sources: &[Source<'_>]) -> HashSet<String> {
    let packages = sources.iter().flat_map(packages_of);
    packages
        .filter_map(|p| Some(p.content.get("name")?.as_str()?.to_string()))
        .filter(|name| !name.is_empty())
        .collect()
}

fn packages_of(source: &Source<'_>) -> Vec<Package> {
    let files = source.files.iter();
    files
        .filter(|(path, _)| !is_installed(path))
        .filter_map(|(path, text)| {
            let folder = path.strip_suffix("package.json")?;
            (folder.is_empty() || folder.ends_with('/')).then_some(())?;
            Some(Package {
                folder: folder.to_string(),
                content: serde_json::from_str(text).ok()?,
            })
        })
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

/// Text, data and settings hold no code of JavaScript. A folder that builds write to may hold code
/// of the app's own. A test is no part of the app, and a package of somebody else neither.
fn may_be_code(path: &str) -> bool {
    const NO_CODE: &[&str] = &[
        ".md",
        ".txt",
        ".json",
        ".geojson",
        ".bat",
        ".cmd",
        ".ps1",
        ".yaml",
        ".yml",
        ".toml",
        ".lock",
        ".css",
        ".scss",
        ".svg",
        ".map",
        ".csv",
        ".d.ts",
        ".min.js",
        ".snap",
        ".tf",
        ".prisma",
        ".graphql",
        ".ini",
        ".conf",
        ".env",
        "Dockerfile",
        "PKG-INFO",
        "ignore",
    ];
    !is_installed(path)
        && !is_test_path(path)
        && !is_translation(path)
        && !mentions::only_tells(path)
        && !NO_CODE.iter().any(|end| path.ends_with(end))
}

/// Whether a file that isn't read may name a message on purpose. A type, a picture and what a
/// package manager writes never do, and a test is no part of the app.
fn may_tell(path: &str) -> bool {
    const NOTHING: &[&str] = &[
        ".lock",
        "-lock.json",
        "-lock.yaml",
        ".css",
        ".scss",
        ".svg",
        ".map",
        ".d.ts",
        ".min.js",
        ".snap",
        // It only says which tables there are.
        ".prisma",
        "LICENSE",
        "LICENSE.md",
        "LICENSE.txt",
        "COPYING",
        "NOTICE",
        "ignore",
    ];
    !is_installed(path)
        && !is_test_path(path)
        && !is_translation(path)
        && !NOTHING.iter().any(|end| path.ends_with(end))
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

/// The first use of each tool without a reader in each file.
fn not_read(code: &Code<'_, '_>) -> Vec<Gap> {
    let mut found = Vec::new();
    for (file, module) in code.program.files() {
        let packages = module.specifiers().into_iter().map(normalize_specifier);
        let packages: HashSet<String> = packages.collect();
        let mut roads = HashSet::new();
        for (name, road) in NOT_READ {
            let is_new = |call: &At| {
                let of = code.called_from(*call);
                code.program.kind(*call) == "new_expression"
                    && of.is_some_and(|(package, path)| package.is_empty() && path == [*name])
            };
            let mut calls = module.calls.iter().map(|node| At { file, node: *node });
            let at = match packages.contains(*name) {
                true => Some(At {
                    file,
                    node: module.tree.root(),
                }),
                false => calls.find(is_new),
            };
            if let Some(at) = at.filter(|_| roads.insert(*road)) {
                found.push(of_no_reader(code.repo, code.place(at), road));
            }
        }
        // `frame.contentWindow.postMessage(...)`, `@Output() saved = new EventEmitter()`
        let is_angular = packages.contains("@angular/core");
        for node in &module.calls {
            let call = At { file, node: *node };
            let road = match code.method(call) {
                Some((_, "postMessage")) => BETWEEN_WINDOWS,
                _ if is_angular && module.tree.text(*node).starts_with("new EventEmitter") => {
                    OF_ANGULAR
                }
                _ => continue,
            };
            if roads.insert(road) {
                found.push(of_no_reader(code.repo, code.place(call), road));
            }
        }
    }
    found
}

/// One gap for each tool and file.
fn not_read_in_python(source: &Source<'_>) -> Vec<Gap> {
    let files = source.files.iter();
    let files = files.filter(|(path, _)| path.ends_with(".py") && !is_test_path(path));
    let mut found = Vec::new();
    for (path, text) in files {
        let mut roads = HashSet::new();
        for (at, line) in text.lines().enumerate() {
            let line = line.trim_start();
            let module = line.strip_prefix("import ").or(line.strip_prefix("from "));
            let package = module.and_then(|m| m.split([' ', '.', ',']).next());
            let mut known = NOT_READ_IN_PYTHON.iter();
            let road = known.find(|(name, _)| Some(*name) == package);
            if let Some((_, road)) = road.filter(|(_, road)| roads.insert(*road)) {
                let line = u32::try_from(at + 1).unwrap_or(u32::MAX);
                let place = Place {
                    file: path.clone(),
                    line,
                    end_line: line,
                };
                found.push(of_no_reader(source.spec, place, road));
            }
        }
    }
    found
}

fn of_no_reader(repo: &str, place: Place, road: &'static str) -> Gap {
    Gap {
        repo: repo.to_string(),
        place,
        why: "messages of this kind are not read".to_string(),
        side: None,
        road: Some(road),
        channel: Pattern::any(),
        name: Pattern::any(),
        is_channel_in_text: false,
        is_built: false,
    }
}
