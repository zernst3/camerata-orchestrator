//! The places that ask the database for something and are not read as a query. Nothing of them is
//! compared, so each is said with its line.

use camerata_api_types::app_database::{Hides, NotRead, Place, RepoDatabase};

use super::chain::chain;
use super::{client, reasons, STARTS};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, FileId, Outside, Program, Value};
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

/// Packages that send SQL or queries of their own to a database, under any registry.
const ASK_THEMSELVES: &[&str] = &[
    "postgres",
    "pg",
    "pg-promise",
    "slonik",
    "knex",
    "kysely",
    "drizzle-orm",
    "@prisma/client",
    "@neondatabase/serverless",
    "@vercel/postgres",
    "@db/postgres",
    "typeorm",
    "sequelize",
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
pub(super) fn by_text(files: &Files, found: &mut RepoDatabase) {
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let calls = calls_of(path);
        if calls.is_none() && !is_ecma(path) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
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
            if API.iter().any(|a| line.contains(a)) {
                say(reasons::ADDRESS);
            }
            if line.contains("postgres_changes") || line.contains("onPostgresChanges(") {
                say(reasons::LISTENER);
            }
            let Some(calls) = calls else { continue };
            let near = &lines[at..lines.len().min(at + 3)];
            let does = near.iter().any(|l| DOES.iter().any(|d| l.contains(d)));
            let asks = calls.iter().any(|call| is_called(line, call));
            if asks && (is_named || does) {
                say(reasons::FILE);
            }
        }
    }
}

/// Whether the line holds the call on something that may be a client.
fn is_called(line: &str, call: &str) -> bool {
    line.match_indices(call).any(|(at, _)| {
        let before = line[..at].trim_end_matches(['!', '?']);
        let name = before.rsplit(|c: char| !(c.is_alphanumeric() || c == '_'));
        !name.take(1).any(|name| NO_CLIENT.contains(&name))
    })
}

/// The method of a client taken away from it: `const { from } = supabase`, `const ask = db.from`.
pub(super) fn taken_out<'s>(program: &Program<'s>, at: At, method: &str) -> Vec<At> {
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

/// The name of the package without its registry, its version and what it holds: `postgres` of
/// `npm:postgres@3`, `pg` of `https://esm.sh/pg@8`, `drizzle-orm` of `drizzle-orm/node-postgres`.
fn bare(specifier: &str) -> &str {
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

/// Each file that asks a database through another package, once for each package.
pub(super) fn other_packages(program: &Program<'_>, found: &mut RepoDatabase) {
    for (file, module) in program.files() {
        let mut said = std::collections::BTreeSet::new();
        for (specifier, at) in module.imports() {
            let name = bare(specifier);
            if ASK_THEMSELVES.contains(&name) && said.insert(name) {
                let reason = format!("queries through `{name}` are not read");
                let line = module.tree.line(at) as usize;
                let place = not_read(program.path(file), line, &reason);
                found.queries_not_read.push(place);
            }
        }
    }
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
        let is_silent = matches!(from, From::Package(from)
            if client::is_supabase(from) || ONLY_KEEP_IT.contains(&bare(from)));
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
pub(super) fn package_called<'s>(program: &Program<'s>, call: At) -> Option<&'s str> {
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
    let is_silent = client::is_supabase(from) || ONLY_KEEP_IT.contains(&bare(from));
    (!is_silent).then(|| tree.text(called))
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

/// Where an object that is not made in the repository comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From<'s> {
    Package(&'s str),
    /// It is loaded or kept by a call, and the code does not show what.
    NotShown,
}

/// The package an object comes from, or the one of the call that makes it.
fn package<'s>(program: &Program<'s>, object: At) -> Option<&'s str> {
    match origin(program, object)? {
        From::Package(name) => Some(name),
        From::NotShown => None,
    }
}

/// `None` for an object of the repository, and for one that nothing is known of.
fn origin<'s>(program: &Program<'s>, object: At) -> Option<From<'s>> {
    let mut value = program.value(object);
    let mut is_wrapped = false;
    for _ in 0..6 {
        let at = match value {
            Value::Outside(outside) => return Some(From::Package(outside.specifier)),
            Value::Code(at) => at,
            _ => return is_wrapped.then_some(From::NotShown),
        };
        let module: &Module<'s> = program.module(at.file)?;
        let node: NodeId = module.bare(at.node);
        let here = |node| At {
            file: at.file,
            node,
        };
        let made = module.tree.child(node, "function");
        let made = made.or_else(|| module.tree.child(node, "constructor"));
        let Some(made) = made else {
            // `memo(parts[kind])`
            let is_open = is_wrapped && module.tree.is(node, "subscript_expression");
            return is_open.then_some(From::NotShown);
        };
        let made = program.value(here(made));
        value = match wrapped(&made) {
            None => made,
            Some(wraps) => {
                is_wrapped = true;
                let first = module.arguments(node).first().map(|a| here(*a));
                let inside = first.and_then(|first| match wraps {
                    Wraps::Value => Some(program.value(first)),
                    Wraps::Import => imported(program, first),
                });
                inside.unwrap_or(Value::Unknown)
            }
        };
    }
    None
}

/// What a call that only keeps or loads a component gets first.
enum Wraps {
    /// `memo(Grid)`
    Value,
    /// `lazy(() => import("./grid"))`
    Import,
}

fn wrapped(called: &Value<'_>) -> Option<Wraps> {
    let last = match called {
        Value::Outside(outside) if outside.specifier == "next/dynamic" => "dynamic",
        Value::Outside(outside)
            if matches!(bare(outside.specifier), "react" | "preact" | "solid-js") =>
        {
            outside.path.last()?
        }
        Value::Global(path) if path.first() == Some(&"React") => path.last()?,
        _ => return None,
    };
    match last {
        "memo" => Some(Wraps::Value),
        "lazy" | "dynamic" => Some(Wraps::Import),
        _ => None,
    }
}

/// What the first `import()` in `loader`, or in the function it names, gives as a component.
fn imported<'s>(program: &Program<'s>, loader: At) -> Option<Value<'s>> {
    let at = match program.value(loader) {
        Value::Code(at) => at,
        // `dynamic(import("./grid"))`
        _ => loader,
    };
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut inside = tree.subtree(at.node);
    let (specifier, call) = inside.find_map(|node| Some((module.required(node)?, node)))?;
    let Some(file) = program.import(at.file, specifier) else {
        let path = Vec::new();
        return Some(Value::Outside(Outside { specifier, path }));
    };
    // `.then((m) => m.Grid)`: any name the loader takes may be the component, the default one last.
    let is_name = |node: &NodeId| {
        matches!(
            tree.kind(*node),
            "property_identifier" | "shorthand_property_identifier_pattern"
        )
    };
    let after = tree.subtree(at.node).filter(|node| *node > call);
    let names = after.filter(is_name).map(|node| tree.text(node));
    // `({ default: m.Grid })` calls the component so for `lazy()`.
    let mut given = names
        .filter(|name| *name != "default")
        .chain(["default"])
        .map(|name| program.exported(file, name));
    given.find(|value| matches!(value, Value::Outside(_) | Value::Code(_)))
}
