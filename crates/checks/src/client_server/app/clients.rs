//! What a repository writes about its request clients apart from the calls on them: the base
//! address of an instance, `defaults.baseURL` and interceptors that write the address.

use std::collections::{HashMap, HashSet};

use super::library::{Joins, Library};
use super::request::{callee, client_behind, settled, slot_text, split};
use super::slot::{slot, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{Piece, Reader, Text};

/// A client: the library itself, or the instance one call made.
type ClientKey = (Library, Option<At>);

/// The keys of a request's settings that hold its address.
const ADDRESS_KEYS: [&str; 5] = ["url", "baseURL", "baseUrl", "prefixUrl", "prefix"];

/// The settings of every client of the repository.
#[derive(Debug, Default)]
pub(crate) struct ClientSettings {
    /// `api.defaults.baseURL = x`.
    defaults: HashMap<ClientKey, Vec<At>>,
    /// Clients whose requests are rewritten on the way.
    rewritten: HashSet<ClientKey>,
}

impl ClientSettings {
    /// Read what one file writes about clients.
    pub(crate) fn read(program: &Program<'_>, file: FileId) -> Self {
        let mut found = ClientSettings::default();
        let Some(module) = program.module(file) else {
            return found;
        };
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if !tree.is(node, "assignment_expression") {
                continue;
            }
            let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
            else {
                continue;
            };
            let base = Some(At { file, node: left })
                .and_then(|at| split(program, at))
                .filter(|(_, m)| *m == "baseURL")
                .and_then(|(o, _)| split(program, o))
                .filter(|(_, m)| *m == "defaults");
            if let Some((owner, _)) = base {
                if let Some(key) = client_behind(program, &program.value(owner)) {
                    let value = At { file, node: right };
                    found.defaults.entry(key).or_default().push(value);
                }
            }
        }
        for call in &module.calls {
            let owner = callee(program, At { file, node: *call })
                .and_then(|at| split(program, at))
                .filter(|(_, m)| *m == "use")
                .and_then(|(o, _)| split(program, o))
                .filter(|(_, m)| *m == "request")
                .and_then(|(o, _)| split(program, o))
                .filter(|(_, m)| *m == "interceptors");
            let client = owner.and_then(|(o, _)| client_behind(program, &program.value(o)));
            let (Some(client), Some(handler)) = (client, module.arguments(*call).first().copied())
            else {
                continue;
            };
            if writes_address(
                program,
                At {
                    file,
                    node: handler,
                },
            ) {
                found.rewritten.insert(client);
            }
        }
        found
    }

    pub(crate) fn merge(&mut self, other: ClientSettings) {
        for (key, values) in other.defaults {
            self.defaults.entry(key).or_default().extend(values);
        }
        self.rewritten.extend(other.rewritten);
    }

    /// Whether an interceptor writes the address of this client's requests. An instance does not
    /// take over the interceptors of its library.
    pub(crate) fn rewrites(&self, library: Library, made: Option<At>) -> bool {
        self.rewritten.contains(&(library, made))
    }

    /// The base address a client adds.
    pub(crate) fn base_of<'s>(
        &self,
        program: &Program<'s>,
        library: Library,
        made: Option<At>,
        reader: &Reader<'_, 's>,
    ) -> Option<(Vec<Text<'s>>, Joins)> {
        if let Some(values) = self.defaults.get(&(library, made)) {
            let base = match values.as_slice() {
                [only] => reader.read(*only),
                _ => vec![vec![Piece::Open]],
            };
            return Some((base, Joins::With));
        }
        let made = made?;
        instance_base(program, library, made, reader).or_else(|| {
            // An instance starts with the library's defaults of that moment, and the moment is
            // not shown.
            self.defaults
                .contains_key(&(library, None))
                .then(|| (vec![vec![Piece::Open]], Joins::With))
        })
    }
}

/// The base address in the options of the call that made a client.
fn instance_base<'s>(
    program: &Program<'s>,
    library: Library,
    made: At,
    reader: &Reader<'_, 's>,
) -> Option<(Vec<Text<'s>>, Joins)> {
    let mut made = made;
    // `base.extend({ ... })` keeps the base of the client it extends.
    for _ in 0..MAX_FOLLOW {
        let module = program.module(made.file)?;
        let options = module.arguments(made.node).into_iter().next();
        let found = options.and_then(|node| {
            let at = At {
                file: made.file,
                node,
            };
            library.bases().iter().find_map(|(key, joins)| {
                let slot = settled(program, slot(program, at, key));
                (!matches!(slot, Slot::Absent)).then(|| (slot_text(reader, &slot), *joins))
            })
        });
        if found.is_some() {
            return found;
        }
        let (object, _) = split(program, callee(program, made)?)?;
        match program.value(object) {
            Value::Code(inner) if inner != made && program.kind(inner) == "call_expression" => {
                made = inner;
            }
            _ => return None,
        }
    }
    None
}

/// Whether an interceptor may write the address: it assigns `config.url`, gives back
/// `{ ...config, url }` or hands its settings to a function that does or that is not shown.
fn writes_address(program: &Program<'_>, handler: At) -> bool {
    let mut open = vec![handler];
    let mut seen: HashSet<At> = HashSet::new();
    while let Some(at) = open.pop() {
        if !seen.insert(at) {
            continue;
        }
        let Value::Code(function) = program.value(at) else {
            return true;
        };
        if !is_function(program.kind(function)) || seen.len() > MAX_FOLLOW {
            return true;
        }
        let Some(module) = program.module(function.file) else {
            return true;
        };
        let tree = &module.tree;
        let is_address = |node| ADDRESS_KEYS.contains(&plain_key(tree.text(node)));
        let first = tree.child(function.node, "parameter").or_else(|| {
            let list = tree.child(function.node, "parameters")?;
            let first = tree.children(list).next()?;
            Some(tree.child(first, "pattern").unwrap_or(first))
        });
        let config = first.map_or("", |n| tree.text(n));
        for node in tree.subtree(function.node) {
            match tree.kind(node) {
                "assignment_expression" | "augmented_assignment_expression" => {
                    let key = tree
                        .child(node, "left")
                        .and_then(|l| tree.child(l, "property").or_else(|| tree.child(l, "index")));
                    if key.is_some_and(is_address) {
                        return true;
                    }
                }
                "object" => {
                    let members: Vec<_> = tree.children(node).collect();
                    let spreads = members.iter().any(|m| tree.is(*m, "spread_element"));
                    let assigned = tree.is(tree.parent(node), "arguments")
                        && tree
                            .text(tree.parent(tree.parent(node)))
                            .starts_with("Object.assign");
                    let names = members
                        .iter()
                        .any(|m| is_address(tree.child(*m, "key").unwrap_or(*m)));
                    if names && (spreads || assigned) {
                        return true;
                    }
                }
                "call_expression" => {
                    let hands_on = module
                        .arguments(node)
                        .iter()
                        .any(|a| tree.is(*a, "identifier") && tree.text(*a) == config);
                    let settles = tree.child(node, "function").is_some_and(|f| {
                        matches!(
                            tree.text(f),
                            "Promise.resolve" | "resolve" | "Object.assign"
                        ) || tree.text(f).starts_with("console.")
                    });
                    if hands_on && !settles {
                        let called = program.callee(At {
                            file: function.file,
                            node,
                        });
                        match called {
                            Some(next) => open.push(next),
                            None => return true,
                        }
                    }
                }
                _ => {}
            }
        }
    }
    false
}
