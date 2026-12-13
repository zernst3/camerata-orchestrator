//! The vector stores of a repository: every file walked ([`super::store_walk`]), its events
//! merged into one entry per store, pgvector read from migrations, and a not-determined entry
//! for a store module a file imports but makes no client of the table reads.
//!
//! # One entry per store
//!
//! A store the code names is one entry per library and name, wherever it is opened: an ingest
//! job that writes `docs` and a chat route that reads `docs` give one `docs` entry with access
//! "read and write", located where it is first opened (by file, line and column). A store whose
//! name the code does not settle is one entry per client (or per construction), located there.
//!
//! # Access
//!
//! "read", "write" or "read and write", from the methods called on it (the table in
//! [`super::store_table`]). Not determined when any use was not followed (a handle passed on,
//! a method the table does not list, a client exported), or when no read or write was found.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::ecma_syntax::Ecma;
use super::names::Bound;
use super::py_syntax::Py;
use super::store_table::{self, Access};
use super::store_walk::{because, Walk};
use super::syntax::{position, Syntax};
use crate::ai_app::inventory::{
    Fact, Location, RepoPath, Scope, StoreAccess, UnreadFile, VectorStore,
};
use crate::arch_checker::RepoView;
use crate::extract::ecma_walk::descendants;
use crate::model_calls::table::SdkLang;
use crate::model_calls::{skipped, source_language};

/// Where an event happened.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub scope: Scope,
}

/// Which entry an event belongs to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    /// A store the code names: one entry per library and name.
    Named { library: &'static str, name: String },
    /// A store whose name the code does not settle: one entry per place.
    At {
        file: String,
        line: u32,
        column: u32,
        library: &'static str,
    },
}

/// A read, for linking a store to the model calls of the same function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadAt {
    pub file: String,
    /// The byte range of the function around the read, or `None` at the top level.
    pub function: Option<Range<usize>>,
}

#[derive(Debug, Clone)]
pub(super) enum What {
    Open,
    Access(Access, Option<ReadAt>),
    Unfollowed(String),
}

/// One thing the walker saw about one store.
#[derive(Debug, Clone)]
pub(super) struct Event {
    pub key: Key,
    pub library: &'static str,
    pub name: Fact<String>,
    pub at: Place,
    pub what: What,
}

/// The stores of a repository, before the map assigns their ids.
#[derive(Debug, Clone, Default)]
pub struct StoreScan {
    /// One entry per store, in no particular order (the map's build orders them).
    pub entries: Vec<VectorStore>,
    /// Files that may hold a store but could not be read, with the reason.
    pub unread: Vec<UnreadFile>,
    /// Each read, with the entry it reads (by its index in `entries`).
    pub(crate) reads: Vec<(ReadAt, usize)>,
}

/// Find every vector store in `repo`.
pub(super) fn scan(repo: &RepoView<'_>) -> StoreScan {
    let mut events = Vec::new();
    let mut unread = Vec::new();
    let migrations = pgvector_migrations(repo.files);
    let pgvector_found = !migrations.is_empty();
    events.extend(migrations);
    for (path, source) in repo.files {
        if skipped(path) {
            continue;
        }
        let found = match source_language(path) {
            Some(crate::ai_app::inventory::Language::Python) => {
                file_events::<Py>(path, source, repo.files, pgvector_found)
            }
            Some(_) => file_events::<Ecma>(path, source, repo.files, pgvector_found),
            None => continue,
        };
        match found {
            Ok(file) => events.extend(file),
            Err(reason) => unread.push(UnreadFile {
                file: path.clone(),
                reason,
            }),
        }
    }
    merge(events, unread)
}

/// The events of one file, or the reason it could not be read.
fn file_events<S: Syntax>(
    path: &str,
    source: &str,
    files: &[(String, String)],
    pgvector_found: bool,
) -> Result<Vec<Event>, crate::ai_app::inventory::Reason> {
    if !store_table::hints(S::LANG)
        .iter()
        .any(|hint| source.contains(hint))
    {
        return Ok(Vec::new());
    }
    let Some(tree) = S::parse(path, source) else {
        return Err(because(format!(
            "the file is nested more than {} levels deep, too deep to read safely, so its \
             vector stores were not extracted",
            crate::extract::nesting::MAX_TREE_NESTING
        )));
    };
    let names = S::names(&tree, source);
    let calls: Vec<_> = descendants(tree.root_node())
        .into_iter()
        .filter(|n| S::is_call(*n))
        .collect();
    let mut walk = Walk::<S>::new(path, source, &names, files);
    walk.run(&calls);
    let made = walk.made.clone();
    let mut events = std::mem::take(&mut walk.events);
    // A store module imported with no client or store made from it: an entry, not determined.
    let mut flagged = BTreeSet::new();
    for (_, decl) in names.all() {
        let Bound::Import { module, .. } = &decl.bound else {
            continue;
        };
        let module = match S::LANG {
            SdkLang::Ecma => super::store_walk::normalize_specifier(module),
            SdkLang::Python => module.clone(),
        };
        let Some(shown) = store_table::store_module(S::LANG, &module) else {
            continue;
        };
        if made.contains(shown) || (shown == "pgvector" && pgvector_found) {
            continue;
        }
        if !flagged.insert(shown) {
            continue;
        }
        let (line, column) = position(decl.at);
        let reason = format!(
            "the file imports {shown}, but makes no store client the inventory reads, so the \
             store is not determined"
        );
        events.push(Event {
            key: Key::At {
                file: path.to_string(),
                line,
                column,
                library: shown,
            },
            library: shown,
            name: Fact::not_determined(because(reason.clone())),
            at: Place {
                file: path.to_string(),
                line,
                column,
                scope: Scope::Module,
            },
            what: What::Unfollowed(reason),
        });
    }
    Ok(events)
}

/// pgvector, from `CREATE EXTENSION ... vector` in a migration or SQL file: listed as pgvector
/// with its access not determined, since the code reaches it through SQL.
fn pgvector_migrations(files: &[(String, String)]) -> Vec<Event> {
    let mut out = Vec::new();
    for (path, source) in files {
        let lower_path = path.to_lowercase();
        // A migration in any language (SQL, an Alembic or Knex file): its path says so.
        let migration = lower_path.contains("migrat") || lower_path.contains("alembic/versions/");
        if !migration || skipped(path) {
            continue;
        }
        for (index, text) in source.lines().enumerate() {
            let trimmed = text.trim_start();
            if trimmed.starts_with("--") || trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }
            let Some(column) = creates_vector_extension(text) else {
                continue;
            };
            let line = u32::try_from(index + 1).unwrap_or(u32::MAX);
            let column = u32::try_from(column + 1).unwrap_or(u32::MAX);
            let reason = "pgvector is reached through SQL, which the inventory does not follow, \
                          so access is not determined";
            out.push(Event {
                key: Key::At {
                    file: path.clone(),
                    line,
                    column,
                    library: "pgvector",
                },
                library: "pgvector",
                name: Fact::not_determined(because(
                    "pgvector tables are named in SQL, which the inventory does not read",
                )),
                at: Place {
                    file: path.clone(),
                    line,
                    column,
                    scope: Scope::Module,
                },
                what: What::Unfollowed(reason.to_string()),
            });
            // One entry per file is enough: a migration that repeats the statement is one store.
            break;
        }
    }
    out
}

/// The byte column of a `create extension [if not exists] vector` statement on a line.
fn creates_vector_extension(line: &str) -> Option<usize> {
    let lower = line.to_ascii_lowercase();
    let start = lower.find("create extension")?;
    let rest = lower[start + "create extension".len()..].trim_start();
    let rest = rest
        .strip_prefix("if not exists")
        .unwrap_or(rest)
        .trim_start();
    let name = rest.trim_start_matches(['"', '\'', '`']);
    let after = name.strip_prefix("vector")?;
    after
        .chars()
        .next()
        .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
        .then_some(start)
}

/// Everything known about one store, gathered from its events.
#[derive(Default)]
struct Gathered {
    library: &'static str,
    name: Option<Fact<String>>,
    name_reasons: BTreeSet<String>,
    first_open: Option<Place>,
    first_any: Option<Place>,
    access: BTreeSet<Access>,
    unfollowed: BTreeSet<String>,
    reads: Vec<ReadAt>,
}

fn merge(events: Vec<Event>, mut unread: Vec<UnreadFile>) -> StoreScan {
    let mut by_key: BTreeMap<Key, Gathered> = BTreeMap::new();
    for event in events {
        let g = by_key.entry(event.key.clone()).or_default();
        g.library = event.library;
        match &event.name {
            Fact::Determined { .. } => g.name = Some(event.name.clone()),
            Fact::NotDetermined { reason } => {
                g.name_reasons.insert(reason.as_str().to_string());
            }
        }
        if g.first_any.as_ref().is_none_or(|p| event.at < *p) {
            g.first_any = Some(event.at.clone());
        }
        match event.what {
            What::Open => {
                if g.first_open.as_ref().is_none_or(|p| event.at < *p) {
                    g.first_open = Some(event.at.clone());
                }
            }
            What::Access(access, read_at) => {
                g.access.insert(access);
                g.reads.extend(read_at);
            }
            What::Unfollowed(reason) => {
                g.unfollowed.insert(reason);
            }
        }
    }
    let mut entries = Vec::new();
    let mut reads = Vec::new();
    for (_, g) in by_key {
        let Some(place) = g.first_open.or(g.first_any) else {
            continue;
        };
        let file = match RepoPath::new(&place.file) {
            Ok(file) => file,
            Err(e) => {
                unread.push(UnreadFile {
                    file: place.file.clone(),
                    reason: because(format!(
                        "the path cannot be used as a repo path ({e}), so its vector stores \
                         were not extracted"
                    )),
                });
                continue;
            }
        };
        let location = Location {
            file,
            line: place.line,
            column: place.column,
            scope: place.scope,
        };
        let mut store = VectorStore::new(location, g.library);
        store.name = match g.name {
            Some(name) => name,
            None => Fact::not_determined(because(joined(&g.name_reasons))),
        };
        store.access = if !g.unfollowed.is_empty() {
            Fact::not_determined(because(joined(&g.unfollowed)))
        } else {
            match (
                g.access.contains(&Access::Read),
                g.access.contains(&Access::Write),
            ) {
                (true, true) => Fact::determined(StoreAccess::ReadWrite),
                (true, false) => Fact::determined(StoreAccess::Read),
                (false, true) => Fact::determined(StoreAccess::Write),
                (false, false) => Fact::not_determined(because(
                    "no read or write on the store was found in the code",
                )),
            }
        };
        let index = entries.len();
        reads.extend(g.reads.into_iter().map(|r| (r, index)));
        entries.push(store);
    }
    unread.sort();
    unread.dedup();
    StoreScan {
        entries,
        unread,
        reads,
    }
}

/// Reasons joined into one sentence list: the first three, then how many more.
fn joined(reasons: &BTreeSet<String>) -> String {
    const SHOWN: usize = 3;
    let mut parts: Vec<&str> = reasons.iter().take(SHOWN).map(String::as_str).collect();
    let more = reasons.len().saturating_sub(SHOWN);
    let extra;
    if more > 0 {
        extra = format!("and {more} more");
        parts.push(&extra);
    }
    if parts.is_empty() {
        return "the code does not settle it".to_string();
    }
    parts.join("; ")
}
