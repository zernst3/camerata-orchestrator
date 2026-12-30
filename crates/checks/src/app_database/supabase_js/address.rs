//! Which project a client talks to. An app may have a second client for another project, and the
//! files of this one say nothing about the tables there.
//!
//! With one address in the whole app every client is the app's own, also one whose address the code
//! does not show. Two settings are two addresses only when their names say so: `SUPABASE_URL` and
//! `ANALYTICS_SUPABASE_URL`. With more, these are known to be the project the files describe: the one that the command line tool itself names
//! (`SUPABASE_URL`, with the prefix of any framework), the one on the developer's machine and a
//! host that the Supabase settings (`config.toml`, `config.jsonc` or `config.json`) name by their
//! `project_id`.
//!
//! A repository may hold more than one project, each in a `supabase` folder of its own. The host of
//! a client then says which one it asks, and without a host the folder does that its code stands in.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::app_database::{Asks, Name, Query, RepoDatabase, Shown};

use super::checked::behind_a_check;
use super::client::{is_maker, Client};
use crate::app_database::settings::{
    abouts, addresses, is_beside_the_app, is_doubtful, words_of, About,
};
use crate::client_server::syntax::module::{Binding, Module, Origin};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, At, FileId, Program, Value};
use crate::client_server::text::{plain, ParamRef, Piece, Reader};
use crate::supabase::config::{project_ids, settings_file};
use crate::supabase::replay_files::series;

mod helper;

use helper::Helped;

/// The variable that holds the address of the project of a repository.
const STANDARD: &str = "SUPABASE_URL";

/// What a framework puts before a variable that the browser may see.
const PREFIXES: &[&str] = &[
    "NEXT_PUBLIC_",
    "EXPO_PUBLIC_",
    "NUXT_PUBLIC_",
    "GATSBY_",
    "REACT_APP_",
    "VUE_APP_",
    "PUBLIC_",
    "NUXT_",
    "VITE_",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Address {
    /// A variable or a host.
    Named(String),
    /// The app's own project stands in reserve: `PARTNER_SUPABASE_URL ?? SUPABASE_URL`.
    OrOwn(String),
    /// The project on the developer's own machine, which the files make.
    Local,
    /// The code does not show it, and calls it so: `other` of `load().other`.
    NotShown(String),
}

/// The addresses of all clients of a repository.
pub(super) struct Addresses {
    of: HashMap<At, BTreeSet<Address>>,
    /// What the address of each client is about, with its file and whether that is one of the app
    /// itself.
    abouts: Vec<(FileId, bool, Option<About>)>,
    /// The project that the settings name is none of the hosts in the code.
    is_foreign: bool,
    /// The hosts that are known to be a project of the files, with the folders whose config names
    /// it.
    own: BTreeMap<String, BTreeSet<String>>,
    /// The folders of the projects whose migrations the repository holds.
    folders: BTreeSet<String>,
}

/// The project of the repository that a client asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Project {
    /// The repository holds one project at most.
    Only,
    /// The one of this folder.
    In(String),
    /// Nothing shows which one.
    NotShown,
}

impl Addresses {
    pub(super) fn read(program: &Program<'_>, files: &[(String, String)]) -> Self {
        let mut of = HashMap::new();
        for (file, module) in program.files() {
            let calls = module.calls.iter().copied();
            for node in calls.filter(|call| may_make(module, *call)) {
                let at = At { file, node };
                if let Some(argument) = address(program, module, at) {
                    of.insert(at, argument);
                }
            }
        }
        let of_all = || of.values().flatten();
        let named: BTreeSet<&String> = of_all()
            .filter_map(|address| match address {
                Address::Named(name) => Some(name),
                _ => None,
            })
            .collect();
        let projects = projects(files);
        let own: BTreeMap<String, BTreeSet<String>> = named
            .iter()
            .filter_map(|host| {
                let folders = projects.get(project_of(host)?)?;
                Some((host.to_string(), folders.clone()))
            })
            .collect();
        // A project that is linked and that no host of the code is.
        let names_another = own.is_empty() && projects.keys().any(|p| is_reference(p));
        let is_foreign = names_another && named.iter().any(|name| project_of(name).is_some());
        // Two names of the project of the files are one address.
        let of_one = |name: &String| (!is_own(&own, name)).then(|| of_the_same(name));
        let about = |address: &Address| match address {
            Address::Named(name) => Some(of_one(name)),
            Address::NotShown(name) => Some(Some(words_of(name)).filter(|about| !about.is_empty())),
            Address::OrOwn(_) => Some(None),
            Address::Local => None,
        };
        let all = of.iter().flat_map(|(at, all)| {
            let in_the_app = !is_beside_the_app(program.path(at.file));
            let all = all.iter().filter_map(about);
            all.map(move |about| (at.file, in_the_app, about))
        });
        let abouts: Vec<(FileId, bool, Option<About>)> = all.collect();
        Addresses {
            of,
            abouts,
            is_foreign,
            own,
            folders: folders(files),
        }
    }

    /// The project that a client asks, for a query in the file at `path`.
    pub(super) fn project(&self, program: &Program<'_>, client: &Client, path: &str) -> Project {
        let own = client.made_at.and_then(|at| self.of.get(&at));
        let mut own = own.into_iter().flatten();
        let host = match (own.next(), own.next()) {
            (Some(Address::Named(host)), None) => self.own.get(host),
            _ => None,
        };
        if let Some(named) = host.filter(|_| !self.folders.is_empty()) {
            // Without migrations in its own folder, those of another one say nothing of it.
            let mut there = named.intersection(&self.folders);
            return match (there.next(), there.next()) {
                (Some(_), None) if self.folders.len() == 1 => Project::Only,
                (Some(only), None) => Project::In(only.clone()),
                _ => Project::NotShown,
            };
        }
        if self.folders.len() < 2 {
            return Project::Only;
        }
        let made_in = client.made_at.map(|at| program.path(at.file));
        let paths = made_in.into_iter().chain([path]);
        let mut near = paths.filter_map(|path| self.nearest(path));
        near.next().map_or(Project::NotShown, Project::In)
    }

    /// The folder of the project that the code at `path` stands beside.
    fn nearest(&self, path: &str) -> Option<String> {
        let beside = |folder: &&String| {
            let app = folder.strip_suffix("supabase/");
            app.is_some_and(|app| path.starts_with(app))
        };
        let near = self.folders.iter().filter(beside);
        near.max_by_key(|folder| folder.len()).cloned()
    }

    /// Whether the clients that run in one program with `file` have more than one address. Another
    /// program has clients of its own.
    fn may_differ(&self, program: &Program<'_>, file: FileId, in_the_app: bool) -> bool {
        // What only a test or a script asks says nothing of a client in the app.
        let all = self
            .abouts
            .iter()
            .filter(|(_, is_in, _)| *is_in || !in_the_app);
        let all: BTreeSet<&Option<About>> = all.map(|(_, _, about)| about).collect();
        if all.len() < 2 || self.is_foreign {
            return self.is_foreign;
        }
        let beside = self
            .abouts
            .iter()
            .filter(|(at, is_in, _)| (*is_in || !in_the_app) && program.programs().meet(*at, file));
        beside
            .map(|(_, _, about)| about)
            .collect::<BTreeSet<_>>()
            .len()
            > 1
    }

    /// The address of a client that may be the one of the app's own project or of another one.
    pub(super) fn perhaps(&self, client: &Client) -> Option<String> {
        let own = client.made_at.and_then(|at| self.of.get(&at));
        let mut own = own.into_iter().flatten();
        match (own.next(), own.next()) {
            (Some(Address::OrOwn(name)), None) => Some(name.clone()),
            (Some(Address::Named(name)), None)
                if is_doubtful(name) && !self.own.contains_key(name) =>
            {
                let is_plain = |address: &Address| {
                    matches!(address, Address::Named(other)
                        if is_constant(other) && words_of(other).is_empty() && !is_doubtful(other))
                };
                let mut all = self.of.values().flatten();
                all.any(is_plain).then(|| name.clone())
            }
            _ => None,
        }
    }

    /// Whether another app of the repository asks the project of the files.
    fn has_its_own_elsewhere(&self, in_the_app: bool) -> bool {
        let mut all = self.abouts.iter();
        in_the_app && all.any(|(_, is_in, about)| *is_in && about.is_none())
    }

    /// Why the files may describe another database than the one this client asks.
    pub(super) fn elsewhere(
        &self,
        program: &Program<'_>,
        client: &Client,
        file: FileId,
    ) -> Option<String> {
        let own = client.made_at.and_then(|at| self.of.get(&at));
        // An app with a setting of its own name, beside one with the usual name.
        if let Some([Address::Named(name)]) =
            own.map(|own| own.iter().collect::<Vec<_>>()).as_deref()
        {
            let in_the_app = !is_beside_the_app(program.path(file));
            let is_its_own = is_constant(name) && !is_own(&self.own, name);
            if is_its_own && self.has_its_own_elsewhere(in_the_app) {
                return Some(another(name));
            }
        }
        if !self.may_differ(program, file, false) {
            return None;
        }
        let mut own = own.into_iter().flatten();
        let (Some(address), None) = (own.next(), own.next()) else {
            return self
                .may_differ(program, file, true)
                .then(|| NOT_SHOWN.to_string());
        };
        match address {
            Address::Local | Address::OrOwn(_) => None,
            Address::NotShown(_) => self
                .may_differ(program, file, true)
                .then(|| NOT_SHOWN.to_string()),
            Address::Named(name) if is_own(&self.own, name) => None,
            Address::Named(name) => Some(another(name)),
        }
    }
}

const OF_THE_ADDRESS: &str = "its client has the address `";

/// Whether the reason is the address of a client, which is one thing to look at for all of its
/// queries.
pub(in crate::app_database) fn is_of_the_address(reason: &str) -> bool {
    reason == NOT_SHOWN || reason.starts_with(OF_THE_ADDRESS)
}

fn another(name: &str) -> String {
    format!(
        "{OF_THE_ADDRESS}{name}`, which may be another project than the one the files \
         describe"
    )
}

/// What a client asks for whose address may be the one of another project: with most of its tables
/// in the files it is the own one, and a table that is missing stays open. With fewer, nothing that
/// it asks for is compared.
pub(in crate::app_database) fn settle(found: &mut RepoDatabase) {
    let made = |table: &Name| {
        let mut schemas = found.schemas.iter();
        schemas.any(|schema| {
            schema.tables.iter().any(|t| t.name == *table)
                || schema.views.iter().any(|v| v.name == *table)
        })
    };
    let mut asked: BTreeMap<&str, BTreeSet<&Name>> = BTreeMap::new();
    for query in &found.queries {
        if let (Some(address), Some(table)) = (&query.perhaps, table_of(query)) {
            asked.entry(address).or_default().insert(table);
        }
    }
    let known = asked.iter().map(|(address, tables)| {
        let there: BTreeSet<Name> = tables
            .iter()
            .filter(|t| made(t))
            .map(|t| (*t).clone())
            .collect();
        let is_own = there.len() == tables.len()
            || (there.len() >= 4 && there.len() * 4 >= tables.len() * 3);
        (address.to_string(), is_own.then_some(there))
    });
    let known: BTreeMap<String, Option<BTreeSet<Name>>> = known.collect();
    for query in &mut found.queries {
        let Some(address) = query.perhaps.clone() else {
            continue;
        };
        let there = known.get(&address).cloned().flatten();
        let is_open = match (table_of(query), &there) {
            (Some(table), Some(there)) => !there.contains(table),
            // A function: the tables say whose client it is.
            (None, Some(_)) => false,
            (_, None) => true,
        };
        if is_open {
            let not_shown = another(&address);
            query.instead_of = table_of(query).cloned().into_iter().collect();
            match &mut query.asks {
                Asks::Table { table, .. } => *table = Shown::NotShown { not_shown },
                Asks::Function { function, .. } => *function = Shown::NotShown { not_shown },
            }
            query.one_of.clear();
        }
    }
}

fn table_of(query: &Query) -> Option<&Name> {
    match &query.asks {
        Asks::Table {
            table: Shown::Shown(table),
            ..
        } => Some(table),
        _ => None,
    }
}

/// Whether an address is the project of the files: a setting that names no other one, or a host
/// that the config knows.
fn is_own(own: &BTreeMap<String, BTreeSet<String>>, name: &str) -> bool {
    own.contains_key(name) || (is_constant(name) && words_of(name).is_empty())
}

/// What two names of one address have in common.
fn of_the_same(name: &str) -> About {
    match is_constant(name) {
        true => words_of(name),
        false => About::from([name.to_string()]),
    }
}

/// The projects that the Supabase settings of each folder name, with the folder. Every settings
/// file of a folder counts: an old one beside a new one still names the app's own project.
fn projects(files: &[(String, String)]) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (path, text) in files {
        let Some((folder, name)) = settings_file(path) else {
            continue;
        };
        for project in project_ids(name, text) {
            found.entry(project).or_default().insert(folder.to_string());
        }
    }
    found
}

/// The `supabase` folders that hold migrations.
fn folders(files: &[(String, String)]) -> BTreeSet<String> {
    let all = files.iter().filter(|(path, _)| path.ends_with(".sql"));
    let all = all.filter_map(|(path, _)| series(path));
    all.filter(|folder| folder == "supabase/" || folder.ends_with("/supabase/"))
        .collect()
}

/// The project that a host names: `abcd` of `abcd.supabase.co`.
fn project_of(host: &str) -> Option<&str> {
    let (project, rest) = host.split_once('.')?;
    matches!(rest, "supabase.co" | "supabase.in").then_some(project)
}

/// Whether a `project_id` is the one of a hosted project. Without a link it is the name of a
/// folder.
fn is_reference(project: &str) -> bool {
    project.len() == 20 && project.chars().all(|c| c.is_ascii_lowercase())
}

const NOT_SHOWN: &str =
    "the app has clients with more than one address, and the code does not show the one of this \
     client";

/// Whether a call may make a client, by how it is written: most calls need no closer look.
fn may_make(module: &Module<'_>, call: NodeId) -> bool {
    let tree = &module.tree;
    let made = tree.child(call, "function");
    let Some(made) = made.or_else(|| tree.child(call, "constructor")) else {
        return false;
    };
    let is_import = |name| {
        let binding = module.binding(name, made);
        matches!(binding, Some(Binding::Import { origin: Origin::Named(n), .. }) if n.contains("Client"))
    };
    let written = tree.text(made);
    written.contains("Client") || (tree.is(made, "identifier") && is_import(written))
}

/// The addresses a call that makes a client gives it. `None` for any other call.
fn address(program: &Program<'_>, module: &Module<'_>, call: At) -> Option<BTreeSet<Address>> {
    let tree = &module.tree;
    let here = |node| At {
        file: call.file,
        node,
    };
    let made = tree.child(call.node, "function");
    let made = made.or_else(|| tree.child(call.node, "constructor"))?;
    let made = program.value(here(module.bare(made)));
    if !is_maker(&made) {
        return None;
    }
    let name = match &made {
        Value::Outside(outside) => outside.path.last().copied(),
        Value::Global(path) => path.last().copied(),
        _ => None,
    };
    let standard = BTreeSet::from([Address::Named(STANDARD.to_string())]);
    let arguments = module.arguments(call.node);
    // Every other way takes the address from the environment, unless an option gives it.
    let takes_it_first = matches!(
        name,
        Some(
            "createClient"
                | "createBrowserClient"
                | "createServerClient"
                | "SupabaseClient"
                | "PostgrestClient"
        )
    );
    let is_object = |node: NodeId| {
        let value = program.value(here(node));
        matches!(value, Value::Code(at) if program.kind(at) == "object")
    };
    let at = match arguments.first() {
        Some(first) if takes_it_first && !is_object(*first) => here(*first),
        _ => {
            let mut options = arguments.iter().map(|node| {
                let options = program.value(here(*node));
                match options {
                    Value::Code(at) if program.kind(at) == "object" => {
                        program.member_of(options, "supabaseUrl")
                    }
                    _ => Value::Absent,
                }
            });
            match options.find(|value| !matches!(value, Value::Absent)) {
                None => return Some(standard),
                Some(Value::Code(at)) => at,
                Some(_) => return Some(BTreeSet::from([Address::NotShown(String::new())])),
            }
        }
    };
    let mut found = BTreeSet::new();
    read(program, at, &mut found, 3);
    Some(settled(program, at, found))
}

/// One setting is one address, whatever stands beside it: a default for a missing one, or a step
/// that takes the spaces away.
fn settled(program: &Program<'_>, at: At, found: BTreeSet<Address>) -> BTreeSet<Address> {
    let found: BTreeSet<Address> = found.into_iter().map(of_a_place).collect();
    let is_setting =
        |address: &&Address| matches!(address, Address::Named(name) if is_constant(name));
    if found.len() == 1 && !found.iter().any(|one| matches!(one, Address::NotShown(_))) {
        return found;
    }
    let mut names: BTreeSet<String> = found
        .iter()
        .filter(is_setting)
        .filter_map(|address| match address {
            Address::Named(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    if names.is_empty() {
        let all = addresses(program, at);
        names.extend(all.iter().map(|name| variable(name)));
    }
    // `process.env.AUTH_SUPABASE_URL || process.env.SUPABASE_URL` may work with the app's own
    // project. The tables that it asks for say whether it does.
    if let Some(own) = with_own_in_reserve(program, at, 4) {
        let other = names.iter().find(|name| !words_of(name).is_empty());
        return BTreeSet::from([
            other.map_or(Address::Named(own), |other| Address::OrOwn(other.clone()))
        ]);
    }
    let is_a_choice = matches!(
        program.value(at),
        Value::Code(at) if program.kind(at) == "ternary_expression"
    );
    match names.first() {
        Some(name) if !is_a_choice && abouts(&names).len() == 1 => {
            BTreeSet::from([Address::Named(name.clone())])
        }
        Some(_) => found,
        None if found.is_empty() => BTreeSet::from([Address::NotShown(called(program, at))]),
        None => found,
    }
}

/// The setting of the app's own project where the code takes the first setting that is there.
fn with_own_in_reserve(program: &Program<'_>, at: At, left: usize) -> Option<String> {
    let left = left.checked_sub(1)?;
    let Value::Code(at) = program.value(at) else {
        return None;
    };
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let node = module.bare(at.node);
    match tree.kind(node) {
        "binary_expression" => {
            let sign = tree.child(node, "operator").map(|sign| tree.text(sign));
            if !matches!(sign, Some("||" | "??")) {
                return None;
            }
            let names = addresses(program, here(node));
            let mut names = names.iter().map(|name| variable(name));
            names.find(|name| is_constant(name) && words_of(name).is_empty())
        }
        "call_expression" => {
            // `explicit.replace(/\\/$/, "")`
            let called = module.bare(tree.child(node, "function")?);
            if let Some(function) = program.callee(here(node)) {
                let mut returns = program.returns(function).into_iter();
                return returns.find_map(|one| with_own_in_reserve(program, one, left));
            }
            let is_changed = tree.child(called, "property").map(|p| tree.text(p));
            let is_changed = matches!(is_changed, Some("replace" | "trim" | "toString"));
            let object = tree.child(called, "object").filter(|_| is_changed)?;
            with_own_in_reserve(program, here(object), left)
        }
        _ => None,
    }
}

fn last_of(name: &str) -> String {
    name.rsplit('.').next().unwrap_or_default().to_string()
}

/// `src/env.ts:url` is a value of the code that no text shows.
fn of_a_place(address: Address) -> Address {
    match &address {
        Address::Named(name) if !is_constant(name) => match name.rsplit_once(':') {
            Some((path, name)) if is_ecma(path) => Address::NotShown(last_of(name)),
            _ => address,
        },
        _ => address,
    }
}

/// The last name of an expression: `legacyUrl` of `load().legacyUrl`.
fn called(program: &Program<'_>, at: At) -> String {
    let last = program.text(at).rsplit('.').next().unwrap_or_default();
    let last = last.trim_end_matches(['!', '(', ')']);
    let is_a_name = last.chars().all(|c| c.is_alphanumeric() || c == '_');
    match is_a_name {
        true => last.to_string(),
        false => String::new(),
    }
}

/// Every address the expression at `at` may be.
fn read(program: &Program<'_>, at: At, found: &mut BTreeSet<Address>, left: usize) {
    if by_a_helper(program, at, found) {
        return;
    }
    for text in Reader::new(program).read(at) {
        match text.as_slice() {
            // `process.env.SUPABASE_URL ?? ""`
            [Piece::Nothing] | [] => {}
            [Piece::Setting { name, .. }] => {
                found.insert(Address::Named(variable(name)));
            }
            [Piece::Param(param)] => given(program, param, found, left),
            [Piece::Open] if behind_a_check(program, at).is_some() && left > 0 => {
                if let Some(at) = behind_a_check(program, at) {
                    read(program, at, found, left - 1);
                }
            }
            [Piece::Open] => {
                // `env.SUPABASE_URL`: the name of the variable is there.
                let last = program.text(at).rsplit('.').next().unwrap_or_default();
                let last = last.trim_end_matches('!');
                let is_named = program.text(at).contains('.') && is_constant(last);
                found.insert(match is_named {
                    true => Address::Named(variable(last)),
                    false => Address::NotShown(called(program, at)),
                });
            }
            pieces => {
                found.extend(written(pieces));
            }
        }
    }
}

/// `env("SUPABASE_URL")` of a function that reads one setting: the address is the one that the call
/// names, and never the name of the parameter. `false` when no part is such a call.
fn by_a_helper(program: &Program<'_>, at: At, found: &mut BTreeSet<Address>) -> bool {
    let at = match program.value(at) {
        Value::Code(value) => value,
        _ => at,
    };
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut left = vec![at.node];
    let mut parts = Vec::new();
    while let Some(node) = left.pop() {
        let node = module.bare(node);
        let sides = match tree.kind(node) {
            "binary_expression" => ["right", "left"],
            "ternary_expression" => ["alternative", "consequence"],
            _ => {
                parts.push(At { node, ..at });
                continue;
            }
        };
        left.extend(sides.iter().filter_map(|side| tree.child(node, side)));
    }
    let helped = parts.iter().map(|part| helper::helped(program, *part));
    let helped: Vec<Option<Helped>> = helped.collect();
    if helped.iter().all(Option::is_none) {
        return false;
    }
    for (part, helped) in parts.iter().zip(helped) {
        match helped {
            Some(Helped::Setting(name)) => {
                found.insert(Address::Named(variable(&name)));
            }
            // The whole call, so that two of them are two addresses.
            Some(Helped::Unknown) => {
                found.insert(Address::Named(program.text(*part).to_string()));
            }
            None => {
                let all = addresses(program, *part);
                found.extend(all.iter().map(|name| Address::Named(variable(name))));
            }
        }
    }
    true
}

/// A host that no project on the internet can have: `http://shop.local`, of a client whose requests
/// stay on the computer or in a test.
fn is_reserved(host: &str) -> bool {
    const ENDS: [&str; 5] = [".local", ".localhost", ".test", ".example", ".invalid"];
    // `api.shop.svc.cluster.local` is a service that runs somewhere.
    let is_a_service = host.ends_with(".cluster.local");
    !is_a_service && ENDS.iter().any(|end| host.ends_with(end))
}

/// An address that is put together from texts and variables. `None` for an empty one.
fn written(pieces: &[Piece<'_>]) -> Option<Address> {
    if let Some(text) = plain(pieces) {
        let host = text.split("://").last().unwrap_or_default();
        let host = host.split('/').next().unwrap_or_default();
        let name = host.split(':').next().unwrap_or_default();
        let is_local = matches!(
            name,
            "localhost" | "127.0.0.1" | "0.0.0.0" | "host.docker.internal" | "kong"
        ) || is_reserved(name);
        return match name {
            "" => None,
            _ if is_local => Some(Address::Local),
            _ => Some(Address::Named(host.to_string())),
        };
    }
    // `${SUPABASE_URL}/rest/v1`: a path of the same project.
    if let [Piece::Setting { name, .. }, Piece::Text(path)] = pieces {
        if path.starts_with('/') {
            return Some(Address::Named(variable(name)));
        }
    }
    let parts = pieces.iter().map(|piece| match piece {
        Piece::Text(text) => Some(text.clone()),
        Piece::Setting { name, .. } => Some(format!("{{{}}}", variable(name))),
        _ => None,
    });
    let whole: Option<String> = parts.collect();
    Some(match whole.as_deref() {
        None => Address::NotShown(String::new()),
        // The settings of a project hold its address and its name.
        Some("https://{SUPABASE_PROJECT_ID}.supabase.co") => Address::Named(STANDARD.to_string()),
        Some(whole) => Address::Named(whole.to_string()),
    })
}

/// A parameter: what the callers of its function give it. `env.SUPABASE_URL` says it by its name.
fn given(program: &Program<'_>, param: &ParamRef<'_>, found: &mut BTreeSet<Address>, left: usize) {
    if let Some(key) = param.path.last().filter(|key| is_constant(key)) {
        found.insert(Address::Named(variable(key)));
        return;
    }
    let before = found.len();
    if let (Some(left), true) = (left.checked_sub(1), param.path.is_empty()) {
        let calls = super::callers::Callers::of(program, param.function);
        for call in &calls.known {
            let module = program.module(call.file);
            let given = module.and_then(|m| m.arguments(call.node).get(param.index).copied());
            let given = given.map(|node| At {
                file: call.file,
                node,
            });
            match given.or(param.default) {
                Some(at) => read(program, at, found, left),
                None => {
                    found.insert(Address::NotShown(String::new()));
                }
            }
        }
        if calls.not_followed.is_empty() && found.len() > before {
            return;
        }
    }
    found.insert(Address::NotShown(String::new()));
}

fn is_constant(name: &str) -> bool {
    let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    !name.is_empty() && name.chars().all(is_part)
}

/// The name of a variable without the prefix of a framework and without the object it stands in.
fn variable(name: &str) -> String {
    let last = name
        .rsplit(['.', ':', '!', '?'])
        .find(|part| !part.is_empty());
    let last = last.unwrap_or(name);
    if !is_constant(last) {
        return name.to_string();
    }
    let bare = PREFIXES.iter().find_map(|p| last.strip_prefix(p));
    bare.unwrap_or(last).to_string()
}
