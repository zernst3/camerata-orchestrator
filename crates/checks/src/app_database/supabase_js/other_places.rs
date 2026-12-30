//! The places that ask the database for something and are not read as a query. Nothing of them is
//! compared, so each is said with its line.

use std::collections::BTreeSet;

use camerata_api_types::app_database::{Hides, NotRead, Place, RepoDatabase};

use super::chain::chain;
use super::clients::Clients;
use super::origin::{origin, package, From};
use super::prepared::Prepared;
use super::{client, reasons, STARTS};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, FileId, Program};
use crate::model_calls::skipped;

type Files = [(String, String)];

/// Files that hold code of another kind, with the calls a client has there.
const OTHER_CODE: &[(&[&str], &[&str])] = &[
    (
        &[".vue", ".svelte", ".astro", ".html"],
        &[".from(", ".rpc("],
    ),
    (&[".py"], &[".table(", ".from_(", ".rpc("]),
    (&[".dart", ".swift", ".rs"], &[".from(", ".rpc("]),
    (&[".kt", ".java"], &[".from(", ".rpc("]),
    (&[".go"], &[".From(", ".Rpc("]),
    (&[".cs"], &[".From<", ".Table<", ".Rpc("]),
    (
        &[".rb", ".ex", ".php"],
        &[".from(", "->from(", ".rpc(", "->rpc("],
    ),
];

/// Names before `.from(` that belong to the language or to a bucket for files.
const NO_CLIENT: &[&str] = &["Array", "Buffer", "Object", "List", "Set", "Map", "storage"];

/// What a call on a table does in the languages of [`OTHER_CODE`].
const DOES: &[&str] = &[
    ".select(",
    ".insert(",
    ".update(",
    ".upsert(",
    ".delete(",
    ".execute(",
    ".Select(",
    ".Insert(",
    ".Update(",
    ".Get(",
    "->select(",
    "->insert(",
];

/// Packages that build queries of their own with the same words.
const OTHER_BUILDERS: &[&str] = &[
    "knex",
    "kysely",
    "drizzle-orm",
    "objection",
    "sequelize",
    "squel",
    "typeorm",
    "mongoose",
    "@mikro-orm/",
    "@prisma/",
    "@databases/",
    "slonik",
    "rxjs",
];

/// Packages that keep, show or test a client and ask it nothing themselves.
const ONLY_KEEP_IT: &[&str] = &[
    "react", "preact", "vue", "svelte", "solid-js", "next", "vitest",
];

/// The parts of the address of a project that lead to its tables.
const API: &[&str] = &["rest/v1", "graphql/v1"];

/// How a repository shows that it has to do with Supabase.
pub(super) struct Signs {
    pub(super) any: bool,
}

impl Signs {
    pub(super) fn read(program: &Program<'_>, files: &Files) -> Self {
        let has_package = program
            .files()
            .any(|(_, m)| m.specifiers().iter().any(|s| client::is_supabase(s)));
        let shows = |(path, text): &(String, String)| {
            path.starts_with("supabase/")
                || path.contains("/supabase/")
                || (!skipped(path)
                    && (is_ecma(path) || calls_of(path).is_some())
                    && (text.contains("supabase.createClient(")
                        || API.iter().any(|a| text.contains(a)))
                    && text.to_lowercase().contains("supabase"))
        };
        let has_client = |(path, text): &(String, String)| {
            !is_ecma(path) && !skipped(path) && calls_of(path).is_some() && names_it(text)
        };
        Signs {
            any: has_package || files.iter().any(|f| shows(f) || has_client(f)),
        }
    }
}

fn names_it(text: &str) -> bool {
    text.to_lowercase().contains("supabase") || text.contains("postgrest")
}

fn calls_of(path: &str) -> Option<&'static [&'static str]> {
    let mut all = OTHER_CODE.iter();
    let (_, calls) = all.find(|(ends, _)| ends.iter().any(|end| path.ends_with(end)))?;
    Some(calls)
}

fn not_read(path: &str, line: usize, reason: &str) -> NotRead {
    NotRead {
        more: 0,
        place: Place {
            path: path.to_string(),
            line,
            end_line: line,
        },
        reason: reason.to_string(),
        hides: Hides::Nothing,
    }
}

/// The lines of all files that ask for something in a way that is known by its text.
/// `read` are the listeners that were read.
pub(super) fn by_text(
    files: &Files,
    prepared: &Prepared<'_>,
    read: &BTreeSet<(String, usize)>,
    found: &mut RepoDatabase,
) {
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let calls = calls_of(path);
        if calls.is_none() && !is_ecma(path) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        let beside: Vec<&str> = prepared.beside(path, text).lines().collect();
        let is_named = names_it(text);
        for (at, line) in lines.iter().enumerate() {
            let start = line.trim_start();
            if ["//", "*", "# ", "/*", "<!--"]
                .iter()
                .any(|c| start.starts_with(c))
            {
                continue;
            }
            let mut say = |why: &str| {
                found.queries_not_read.push(not_read(path, at + 1, why));
            };
            let is_listener =
                line.contains("postgres_changes") || line.contains("onPostgresChanges(");
            if is_listener && !read.contains(&(path.clone(), at + 1)) {
                say(reasons::LISTENER);
            }
            let Some(calls) = calls else { continue };
            let near = &beside[at.min(beside.len())..beside.len().min(at + 3)];
            let does = near.iter().any(|l| DOES.iter().any(|d| l.contains(d)));
            let asks = near
                .first()
                .is_some_and(|line| calls.iter().any(|call| is_called(line, call)));
            if asks && (is_named || does) {
                say(reasons::FILE);
            }
        }
    }
}

/// Whether the code of a file may ask a client for something, by its text alone.
pub(in crate::app_database) fn asks_in_text(text: &str) -> bool {
    let asks = |line: &str| [".from", ".rpc"].iter().any(|call| is_called(line, call));
    text.lines().any(asks) || API.iter().any(|a| text.contains(a))
}

/// Whether each line of the text that may ask a client for something is one that was read, although
/// a part of the file was not.
pub(super) fn has_every_ask(program: &Program<'_>, path: &str, text: &str) -> bool {
    let module = program.file_at(path).and_then(|file| program.module(file));
    let Some(module) = module else {
        return false;
    };
    let members = ["from", "rpc"].map(|name| module.members_called(name));
    // The name of the method stands at the end of what calls it.
    let read: Vec<usize> = members
        .into_iter()
        .flatten()
        // `"never closed\n.from('orders')`: what stands before it is no client that was read.
        .filter(|member| {
            let object = module.tree.child(**member, "object");
            object.is_some_and(|o| !module.tree.text(o).starts_with(['"', '\'', '`', '/', '<']))
        })
        .map(|member| module.tree.end_line(*member) as usize)
        .collect();
    let mut lines = text.lines().enumerate();
    !API.iter().any(|a| text.contains(a))
        && lines.all(|(at, line)| {
            let asks = [".from", ".rpc"].iter().any(|call| is_called(line, call));
            !asks || line.trim_start().starts_with(['*', '/']) || read.contains(&(at + 1))
        })
}

/// Whether the line holds the call on something that may be a client.
/// The same in code that a tool made short, where every list is made with `.from(a.b)`: a table is a
/// text there or one name.
pub(in crate::app_database) fn asks_in_a_bundle(text: &str) -> bool {
    let names_one = |call: &str| {
        text.match_indices(call).any(|(at, _)| {
            let next = text[at + call.len()..].trim_start();
            let end = next.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'));
            let is_text = next.starts_with(['"', '\'', '`']);
            let is_name = end.is_some_and(|end| end > 0 && next[end..].starts_with(')'));
            let from = (0..=at.min(80))
                .rev()
                .find(|n| text.is_char_boundary(at - n));
            let before = &text[at - from.unwrap_or_default()..at + call.len()];
            (is_text || is_name) && is_called(before, &call[..call.len() - 1])
        })
    };
    names_one(".from(") || names_one(".rpc(") || API.iter().any(|a| text.contains(a))
}

fn is_called(line: &str, call: &str) -> bool {
    line.match_indices(call).any(|(at, _)| {
        // `String.fromCharCode(65)`
        if line[at + call.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            return false;
        }
        let before = line[..at].trim_end_matches(['!', '?']);
        let name = before.rsplit(|c: char| !(c.is_alphanumeric() || c == '_'));
        !name.take(1).any(|name| NO_CLIENT.contains(&name))
    })
}

/// The method of a client taken away from it: `const { from } = supabase`, `const ask = db.from`.
pub(super) fn taken_out(program: &Clients<'_, '_>, at: At, method: &str) -> Vec<At> {
    let Some(module) = program.module(at.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node,
    };
    let name = tree.text(at.node);
    let is_client = match module.binding(name, at.node) {
        Some(Binding::Taken { from, path }) if path.as_slice() == [method] => {
            client::client(program, here(*from)).is_some()
        }
        _ => false,
    };
    let (uses, _) = module.uses_of(name, at.node, crate::client_server::limits::MAX_USES);
    let calls = uses.into_iter().filter(|u| tree.field(*u) == "function");
    let calls = calls.map(|u| tree.parent(u));
    let calls: Vec<At> = calls
        .filter(|call| tree.is(*call, "call_expression"))
        .map(here)
        .filter(|call| is_client || starts_like_one(program, *call))
        .collect();
    if calls.is_empty() && is_client {
        return vec![at];
    }
    calls
}

/// Whether the call goes on like a query on a table.
pub(super) fn starts_like_one(program: &Program<'_>, call: At) -> bool {
    let chain = chain(program, call);
    chain
        .links
        .first()
        .is_some_and(|l| STARTS.contains(&l.method))
}

/// Whether the object comes from a package that builds queries of its own.
pub(super) fn is_of_another_builder(program: &Program<'_>, object: At) -> bool {
    package(program, object).is_some_and(|p| OTHER_BUILDERS.iter().any(|o| p.starts_with(o)))
}

/// Whether the object comes from a package that is not known.
pub(super) fn is_of_a_package(program: &Program<'_>, object: At) -> bool {
    package(program, object).is_some()
}

/// Whether nothing is said of a client that goes into the package: it asks nothing itself, or it is
/// one of Supabase, whose calls are read.
pub(super) fn is_silent(package: &str) -> bool {
    client::is_supabase(package) || ONLY_KEEP_IT.contains(&bare(package))
}

/// The name of the package without its registry, its version and what it holds: `postgres` of
/// `npm:postgres@3`, `pg` of `https://esm.sh/pg@8`, `drizzle-orm` of `drizzle-orm/node-postgres`.
pub(in crate::app_database) fn bare(specifier: &str) -> &str {
    let inside = specifier.rsplit("://").next().unwrap_or(specifier);
    let inside = match inside.len() < specifier.len() {
        true => inside.split_once('/').map_or("", |(_, path)| path),
        false => ["npm:", "jsr:", "node:"]
            .iter()
            .find_map(|registry| specifier.strip_prefix(registry))
            .unwrap_or(specifier),
    };
    let inside = inside.strip_prefix("x/").unwrap_or(inside);
    let start = usize::from(inside.starts_with('@'));
    let end = inside[start..]
        .find('@')
        .map_or(inside.len(), |at| at + start);
    let name = &inside[..end];
    let mut slashes = name.match_indices('/').map(|(at, _)| at);
    let end = if start == 1 {
        slashes.nth(1)
    } else {
        slashes.next()
    };
    &name[..end.unwrap_or(name.len())]
}

/// A tag that a client may go into and whose code is not read.
pub(super) struct Part<'s> {
    pub(super) name: &'s str,
    pub(super) tag: NodeId,
    /// The values it gets.
    pub(super) given: Vec<NodeId>,
    /// Whether the code shows the package it comes from.
    pub(super) is_shown: bool,
}

/// The tags of a file that a package gives (`<Grid client={db} />`), and the ones that nothing
/// shows the origin of.
pub(super) fn parts_of_packages<'s>(program: &Program<'s>, file: FileId) -> Vec<Part<'s>> {
    let Some(module) = program.module(file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let of = |tag: &NodeId| {
        let name = tree.child(*tag, "name")?;
        let from = origin(program, At { file, node: name })?;
        let is_silent = matches!(from, From::Package(from) if is_silent(from));
        let attributes = tree.children(*tag).filter(|a| tree.is(*a, "jsx_attribute"));
        let values = attributes.filter_map(|a| tree.child_of_kind(a, "jsx_expression"));
        let values = values.flat_map(|v| tree.children(v));
        (!is_silent).then(|| Part {
            name: tree.text(name),
            tag: *tag,
            given: values.flat_map(|v| own_values(module, v)).collect(),
            is_shown: from != From::NotShown,
        })
    };
    module.tags.iter().filter_map(of).collect()
}

/// The function of a package that a call runs, as it is written. `None` for one that asks nothing
/// itself, and for the packages of Supabase, whose calls are read.
pub(super) fn package_called<'s>(program: &Program<'s>, call: At) -> Option<Called<'s>> {
    let tree = &program.module(call.file)?.tree;
    let called = tree.child(call.node, "function");
    let called = called.or_else(|| tree.child(call.node, "constructor"))?;
    let from = package(
        program,
        At {
            node: called,
            ..call
        },
    )?;
    // No package has such a name: the import leads to a file of the app.
    let is_own = ['.', '/', '#', '~']
        .iter()
        .any(|start| from.starts_with(*start));
    (!is_silent(from)).then(|| Called {
        name: tree.text(called),
        is_own: is_own || from.starts_with("@/"),
    })
}

/// A function whose code is in no file that was read.
pub(super) struct Called<'s> {
    pub(super) name: &'s str,
    /// The import leads to a file of the app, which is said by itself when it was not read.
    pub(super) is_own: bool,
}

/// An argument, or the values that stand in it when it is an object: `{ client: supabase }`.
pub(super) fn own_values(module: &Module<'_>, argument: NodeId) -> Vec<NodeId> {
    let tree = &module.tree;
    let argument = module.bare(argument);
    if !tree.is(argument, "object") {
        return vec![argument];
    }
    let of = |member: NodeId| match tree.kind(member) {
        "pair" => tree.child(member, "value"),
        "shorthand_property_identifier" => Some(member),
        _ => None,
    };
    tree.children(argument).filter_map(of).collect()
}
