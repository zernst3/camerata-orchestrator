//! Clients that a plugin of the app gives to every file: `provide: { supabase }` in
//! `defineNuxtPlugin`, and `const { $supabase } = useNuxtApp()` where it is used.

use super::client::{taken, trace, Client};
use super::clients::Clients;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};

const PLUGIN: &str = "defineNuxtPlugin";
const APP: &str = "useNuxtApp";
/// Calls that give back what they get.
const KEEP_THE_VALUE: &[&str] = &["markRaw", "reactive", "readonly", "shallowReactive"];

/// What `useNuxtApp()` gives under the path, `$supabase` first.
pub(super) fn given<'s>(
    program: &Clients<'_, 's>,
    from: At,
    path: &[&'s str],
    left: usize,
) -> Option<Client> {
    let left = left.checked_sub(1)?;
    let (first, rest) = path.split_first()?;
    let name = first.strip_prefix('$')?;
    if !is_the_app(program, from) {
        return None;
    }
    let all = program.provided().iter().filter(|(key, _)| *key == name);
    Client::one_of(all.filter_map(|(_, at)| {
        let at = kept(program, *at);
        match rest {
            [] => trace(program, at, left),
            _ => taken(program, at, rest, left),
        }
    }))
}

/// `$supabase.client`, where the name before the dot was taken from the app.
pub(super) fn member<'s>(
    program: &Clients<'_, 's>,
    object: At,
    key: &'s str,
    left: usize,
) -> Option<Client> {
    let module = program.module(object.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: object.file,
        node,
    };
    // `useNuxtApp().$supabase`
    if let Some(client) = given(program, object, &[key], left) {
        return Some(client);
    }
    if tree.is(object.node, "member_expression") {
        let first = tree.text(tree.child(object.node, "property")?);
        let app = module.bare(tree.child(object.node, "object")?);
        return given(program, here(app), &[first, key], left);
    }
    match module.binding(tree.text(object.node), object.node)? {
        Binding::Taken { from, path } => {
            let mut path = path.clone();
            path.push(key);
            given(program, here(*from), &path, left)
        }
        Binding::Value(value) => {
            let value = module.bare(*value);
            let first = tree.child(value, "property")?;
            let app = module.bare(tree.child(value, "object")?);
            given(program, here(app), &[tree.text(first), key], left)
        }
        _ => None,
    }
}

fn is_the_app(program: &Clients<'_, '_>, at: At) -> bool {
    let is_call = |module: &Module<'_>, node: NodeId| {
        let node = module.bare(node);
        let called = module.tree.child(node, "function");
        called.is_some_and(|function| module.tree.text(function) == APP)
    };
    program.module(at.file).is_some_and(|module| {
        let name = module.tree.text(at.node);
        is_call(module, at.node)
            || matches!(module.binding(name, at.node), Some(Binding::Value(v)) if is_call(module, *v))
    })
}

/// `const api = reactive({ client }); return { provide: { supabase: api } }`
fn kept(program: &Clients<'_, '_>, at: At) -> At {
    let value = match program.value(at) {
        Value::Code(value) => value,
        _ => at,
    };
    let inner = program.module(value.file).and_then(|module| {
        let node = module.bare(value.node);
        let function = module.tree.child(node, "function")?;
        let keeps = KEEP_THE_VALUE.contains(&module.tree.text(function));
        let first = *module.arguments(node).first()?;
        keeps.then_some(At {
            node: first,
            ..value
        })
    });
    inner.unwrap_or(value)
}

/// Every value that the plugins of the app provide, with its name.
pub(super) fn all<'s>(program: &Clients<'_, 's>) -> Vec<(&'s str, At)> {
    let mut found = Vec::new();
    for (file, module) in program.files() {
        let tree = &module.tree;
        if !tree.text(tree.root()).contains(PLUGIN) {
            continue;
        }
        for node in tree.subtree(tree.root()) {
            let is_provide = |key: Option<NodeId>| key.is_some_and(|k| tree.text(k) == "provide");
            match tree.kind(node) {
                // `provide: { supabase: client, other }`
                "pair" if is_provide(tree.child(node, "key")) => {
                    let given = tree.child(node, "value").into_iter();
                    for one in given.flat_map(|value| tree.children(value)) {
                        match (tree.child(one, "key"), tree.child(one, "value")) {
                            (Some(key), Some(node)) => {
                                found.push((tree.text(key), At { file, node }));
                            }
                            _ if tree.is(one, "shorthand_property_identifier") => {
                                found.push((tree.text(one), At { file, node: one }));
                            }
                            _ => {}
                        }
                    }
                }
                // `nuxtApp.provide("supabase", client)`
                "call_expression" => {
                    let function = tree.child(node, "function");
                    if !is_provide(function.and_then(|f| tree.child(f, "property"))) {
                        continue;
                    }
                    if let [name, value] = module.arguments(node).as_slice() {
                        let name = tree.text(*name).trim_matches(['"', '\'', '`']);
                        found.push((name, At { file, node: *value }));
                    }
                }
                _ => {}
            }
        }
    }
    found
}
