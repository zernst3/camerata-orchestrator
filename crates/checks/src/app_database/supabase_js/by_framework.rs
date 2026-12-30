//! Clients that a framework hands from one file to another: `event.locals.supabase` of SvelteKit
//! and Astro, by the type `App.Locals`, `data.supabase` of a page, by what the `load` of its folder
//! or of one above gives, and `ctx.supabase` of tRPC, by the type `initTRPC.context<Context>()`.

use std::collections::BTreeSet;

use super::client::{of_type, trace, Client};
use super::clients::Clients;
use crate::client_server::syntax::module::Binding;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Value};

/// Names and fields that are followed back.
const MAX_STEPS: usize = 8;

/// The files that only hold types and say what `App.Locals` has.
pub(super) fn types(files: &[(String, String)]) -> BTreeSet<&str> {
    let says = |(path, text): &&(String, String)| {
        path.ends_with(".d.ts")
            && !path.contains("node_modules/")
            && text.contains("Locals")
            && text.contains("SupabaseClient")
    };
    files.iter().filter(says).map(|(p, _)| p.as_str()).collect()
}

pub(super) fn handed(program: &Clients<'_, '_>, at: At, left: usize) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let path = path(program, at.file, at.node)?;
    let locals = path.iter().position(|key| *key == "locals");
    if let Some((_, [key, rest @ ..])) = locals.map(|at| path.split_at(at + 1)) {
        return by_type(program, key, rest, left);
    }
    // A procedure of tRPC: `({ ctx }) => ctx.supabase.from(...)`
    let context = path.iter().rposition(|key| *key == "ctx");
    if let Some((_, [key, rest @ ..])) = context.map(|at| path.split_at(at + 1)) {
        let mut path = vec![*key];
        path.extend(rest);
        let typed = program.contexts().iter();
        return Client::one_of(typed.filter_map(|at| of_type(program, *at, &path, left)));
    }
    match path.as_slice() {
        ["$props()", "data", key] | ["data" | "parent()", key] => by_load(program, at, key, left),
        _ => None,
    }
}

/// The names that lead to the expression, from where the file gets the first one.
fn path<'s>(program: &Clients<'_, 's>, file: FileId, node: NodeId) -> Option<Vec<&'s str>> {
    let module = program.module(file)?;
    let tree = &module.tree;
    let mut path: Vec<&'s str> = Vec::new();
    let mut node = node;
    for _ in 0..MAX_STEPS {
        node = module.bare(node);
        match tree.kind(node) {
            "member_expression" => {
                path.insert(0, tree.text(tree.child(node, "property")?));
                node = tree.child(node, "object")?;
            }
            "await_expression" => node = tree.children(node).next()?,
            "call_expression" if tree.text(node).starts_with("$derived(") => {
                node = *module.arguments(node).first()?;
            }
            "call_expression" => {
                path.insert(0, tree.text(node));
                return Some(path);
            }
            "identifier" | "shorthand_property_identifier" => {
                let name = tree.text(node);
                match module.binding(name, node) {
                    Some(Binding::Value(value)) => node = *value,
                    Some(Binding::Taken { from, path: taken }) => {
                        path.splice(0..0, taken.iter().copied());
                        node = *from;
                    }
                    Some(Binding::Param(param)) => {
                        path.splice(0..0, param.path.iter().copied());
                        return Some(path);
                    }
                    None | Some(Binding::Other) => {
                        match program.names(file)?.taken.get(name).copied() {
                            Some(from) => {
                                path.insert(0, name);
                                node = from;
                            }
                            None => {
                                path.insert(0, name);
                                return Some(path);
                            }
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    None
}

/// `declare global { namespace App { interface Locals { supabase: SupabaseClient } } }`
fn by_type<'s>(
    program: &Clients<'_, 's>,
    key: &'s str,
    rest: &[&'s str],
    left: usize,
) -> Option<Client> {
    let mut files = program.files();
    files.find_map(|(file, _)| {
        if !program.path(file).ends_with(".d.ts") {
            return None;
        }
        let node = *program.names(file)?.types.get("Locals")?;
        let mut path = vec![key];
        path.extend(rest);
        of_type(program, At { file, node }, &path, left)
    })
}

/// What the nearest `load` that gives the key gives for it.
fn by_load<'s>(program: &Clients<'_, 's>, at: At, key: &'s str, left: usize) -> Option<Client> {
    let own = program.path(at.file);
    let (mut folder, name) = own.rsplit_once('/')?;
    if !name.starts_with('+') {
        return None;
    }
    loop {
        for load in ["+page.ts", "+page.js", "+layout.ts", "+layout.js"] {
            let Some(file) = program.file_at(&format!("{folder}/{load}")) else {
                continue;
            };
            let Value::Code(function) = program.exported(file, "load") else {
                continue;
            };
            let given = program.returns(function).into_iter().filter_map(|one| {
                let Value::Code(at) = program.member_of(program.value(one), key) else {
                    return None;
                };
                trace(program, at, left)
            });
            let found = Client::one_of(given);
            if found.is_some() {
                return found;
            }
        }
        folder = folder.rsplit_once('/')?.0;
    }
}
