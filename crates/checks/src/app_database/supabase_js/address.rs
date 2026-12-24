//! Which project a client talks to. An app may have a second client for another project, and the
//! files of this one say nothing about the tables there.
//!
//! With one address in the whole app every client is the app's own. With more, these are known to
//! be the project the files describe: the one that the command line tool itself names
//! (`SUPABASE_URL`, with the prefix of any framework), the one on the developer's machine, a host
//! that `supabase/config.toml` names by its `project_id`, and the one fixed address of an app
//! beside its edge functions, which get `SUPABASE_URL` from the project they run in.

use std::collections::{BTreeSet, HashMap};

use super::client::{is_maker, Client};
use crate::client_server::syntax::module::{Binding, Module, Origin};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::text::{plain, ParamRef, Piece, Reader};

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
    /// The project on the developer's own machine, which the files make.
    Local,
    NotShown,
}

/// The addresses of all clients of a repository.
pub(super) struct Addresses {
    of: HashMap<At, BTreeSet<Address>>,
    /// Whether a client may ask another project than the one of the files.
    may_differ: bool,
    /// The hosts that are known to be the project of the files.
    own: BTreeSet<String>,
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
        let is_open = |all: &&BTreeSet<Address>| all.contains(&Address::NotShown);
        let not_shown = of.values().filter(is_open).count();
        let projects = projects(files);
        let is_known = |host: &&&String| project_of(host).is_some_and(|p| projects.contains(p));
        let mut own: BTreeSet<String> = named
            .iter()
            .filter(is_known)
            .map(|h| h.to_string())
            .collect();
        // A project that is linked and that no host of the code is.
        let names_another = own.is_empty() && projects.iter().any(|p| is_reference(p));
        let is_beside_functions = || {
            let mut hosts = named.iter().filter(|name| name.as_str() != STANDARD);
            let (Some(host), None) = (hosts.next(), hosts.next()) else {
                return None;
            };
            let has = |all: &BTreeSet<Address>, name: &str| {
                all.contains(&Address::Named(name.to_string()))
            };
            let is_function = |at: &At| program.path(at.file).contains("supabase/functions/");
            let mut clients = of.iter();
            let fits = clients.all(|(at, all)| !has(all, STANDARD) || is_function(at));
            let is_of_the_app = of
                .iter()
                .any(|(at, all)| has(all, host) && !is_function(at));
            (is_fixed(host) && fits && is_of_the_app).then(|| host.to_string())
        };
        if !names_another && not_shown == 0 {
            own.extend(is_beside_functions());
        }
        let is_foreign = names_another && named.iter().any(|name| project_of(name).is_some());
        let may_differ = named.len() + not_shown > 1 || is_foreign;
        Addresses {
            of,
            may_differ,
            own,
        }
    }

    /// Why the files may describe another database than the one this client asks.
    pub(super) fn elsewhere(&self, client: &Client) -> Option<String> {
        if !self.may_differ {
            return None;
        }
        let own = client.made_at.and_then(|at| self.of.get(&at));
        let mut own = own.into_iter().flatten();
        let (Some(address), None) = (own.next(), own.next()) else {
            return Some(NOT_SHOWN.to_string());
        };
        match address {
            Address::Local => None,
            Address::NotShown => Some(NOT_SHOWN.to_string()),
            Address::Named(name) if name == STANDARD || self.own.contains(name) => None,
            Address::Named(name) => Some(format!(
                "its client has the address `{name}`, which may be another project than the one \
                 the files describe"
            )),
        }
    }
}

/// The projects that `supabase/config.toml` names.
fn projects(files: &[(String, String)]) -> BTreeSet<&str> {
    let configs = files.iter().filter(|(path, _)| {
        path == "supabase/config.toml" || path.ends_with("/supabase/config.toml")
    });
    let lines = configs.flat_map(|(_, text)| text.lines());
    let values = lines.filter_map(|line| {
        let value = line.trim().strip_prefix("project_id")?.trim_start();
        let value = value.strip_prefix('=')?.trim_start();
        value.strip_prefix('"')?.split('"').next()
    });
    values.filter(|value| !value.is_empty()).collect()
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

/// Whether the code has the address itself, and not a variable for it.
fn is_fixed(address: &str) -> bool {
    address.contains('.') && !address.contains('{')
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
                Some(_) => return Some(BTreeSet::from([Address::NotShown])),
            }
        }
    };
    let mut found = BTreeSet::new();
    read(program, at, &mut found, 3);
    if found.is_empty() {
        found.insert(Address::NotShown);
    }
    Some(found)
}

/// Every address the expression at `at` may be.
fn read(program: &Program<'_>, at: At, found: &mut BTreeSet<Address>, left: usize) {
    for text in Reader::new(program).read(at) {
        match text.as_slice() {
            // `process.env.SUPABASE_URL ?? ""`
            [Piece::Nothing] | [] => {}
            [Piece::Setting { name, .. }] => {
                found.insert(Address::Named(variable(name)));
            }
            [Piece::Param(param)] => given(program, param, found, left),
            [Piece::Open] => {
                // `env.SUPABASE_URL`: the name of the variable is there.
                let last = program.text(at).rsplit('.').next().unwrap_or_default();
                let last = last.trim_end_matches('!');
                let is_named = program.text(at).contains('.') && is_constant(last);
                found.insert(match is_named {
                    true => Address::Named(variable(last)),
                    false => Address::NotShown,
                });
            }
            pieces => {
                found.extend(written(pieces));
            }
        }
    }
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
        );
        return match name {
            "" => None,
            _ if is_local => Some(Address::Local),
            _ => Some(Address::Named(host.to_string())),
        };
    }
    let parts = pieces.iter().map(|piece| match piece {
        Piece::Text(text) => Some(text.clone()),
        Piece::Setting { name, .. } => Some(format!("{{{}}}", variable(name))),
        _ => None,
    });
    let whole: Option<String> = parts.collect();
    Some(match whole.as_deref() {
        None => Address::NotShown,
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
                    found.insert(Address::NotShown);
                }
            }
        }
        if calls.not_followed.is_empty() && found.len() > before {
            return;
        }
    }
    found.insert(Address::NotShown);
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
