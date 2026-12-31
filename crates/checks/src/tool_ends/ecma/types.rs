//! What a type the code writes says about the fields of a value: which ones there are, and
//! whether one may be missing.

use std::collections::{BTreeMap, BTreeSet};

use super::roles::parameter;
use super::schema::zod;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program};

/// Names of types followed into one another.
const MAX_NAMES: usize = 6;

/// Whether the type of the value behind the name at `at` lets `key` be missing: the type of the
/// parameter, or the one the value is said to have (`block.input as Order`).
pub(super) fn may_be_missing(program: &Program<'_>, at: At, key: &str) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let Some(name) = module.key_of(tree.text(at.node), at.node) else {
        return false;
    };
    let written = match module.binding_at(name) {
        Some(Binding::Param(param)) => parameter(module, param).and_then(|p| tree.child(p, "type")),
        Some(Binding::Value(value) | Binding::Taken { from: value, .. }) => {
            said_type(module, *value).or_else(|| tree.child(tree.parent(*value), "type"))
        }
        _ => None,
    };
    written.is_some_and(|t| optional_in(program, module, at.file, t, key, MAX_NAMES))
}

/// The type in `value as T`, at any depth of wrappers.
fn said_type(module: &Module<'_>, value: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let bare = module.bare(value);
    let end = tree.span(bare).1;
    // The wrappers stand around the value and start where it does or before it.
    tree.subtree(value)
        .take_while(|n| *n != bare)
        .filter(|n| tree.is(*n, "as_expression") && tree.span(*n).1 > end)
        .find_map(|n| tree.children(n).nth(1))
}

fn optional_in(
    program: &Program<'_>,
    module: &Module<'_>,
    file: FileId,
    node: NodeId,
    key: &str,
    left: usize,
) -> bool {
    let Some(left) = left.checked_sub(1) else {
        return false;
    };
    let tree = &module.tree;
    match tree.kind(node) {
        "type_annotation" => tree
            .children(node)
            .next()
            .is_some_and(|t| optional_in(program, module, file, t, key, left)),
        "object_type" | "interface_body" => tree.children(node).any(|field| {
            tree.is(field, "property_signature")
                && tree.child(field, "name").is_some_and(|name| {
                    plain_key(tree.text(name)) == key
                        && tree
                            .between(tree.span(name).1, tree.span(field).1)
                            .trim_start()
                            .starts_with('?')
                })
        }),
        "intersection_type" => tree
            .children(node)
            .any(|t| optional_in(program, module, file, t, key, left)),
        // `z.infer<typeof Order>`.
        "generic_type" => tree
            .subtree(node)
            .find(|n| tree.is(*n, "type_query"))
            .and_then(|query| tree.children(query).next())
            .and_then(|name| zod(program, At { file, node: name }))
            .is_some_and(|fields| fields.needed.get(key) == Some(&false)),
        // `Partial<Order>` is a generic type too and says nothing here; the code then has to.
        "type_identifier" => named(program, module, file, tree.text(node), key, left),
        _ => false,
    }
}

/// [`optional_in`] for the type called `name`, declared in this file or imported.
fn named(
    program: &Program<'_>,
    module: &Module<'_>,
    file: FileId,
    name: &str,
    key: &str,
    left: usize,
) -> bool {
    let tree = &module.tree;
    if let Some(declared) = declared(module, name) {
        let body = tree
            .child(declared, "body")
            .or_else(|| tree.child(declared, "value"));
        return body.is_some_and(|b| optional_in(program, module, file, b, key, left));
    }
    let Some((_, Binding::Import { specifier, .. })) =
        module.bindings().find(|((_, known), _)| *known == name)
    else {
        return false;
    };
    let Some(from) = program.import(file, specifier) else {
        return false;
    };
    match (program.module(from), left.checked_sub(1)) {
        (Some(module), Some(left)) if from != file => named(program, module, from, name, key, left),
        _ => false,
    }
}

/// Where the type or the interface called `name` is written in a file.
fn declared(module: &Module<'_>, name: &str) -> Option<NodeId> {
    let tree = &module.tree;
    tree.subtree(tree.root()).find(|n| {
        matches!(
            tree.kind(*n),
            "interface_declaration" | "type_alias_declaration"
        ) && tree.child(*n, "name").is_some_and(|n| tree.text(n) == name)
    })
}

/// The keys that a value of the type at `at` has. `None`: not all of the type is shown.
pub(super) fn keys(program: &Program<'_>, at: At) -> Option<BTreeSet<String>> {
    fields(program, at).map(|fields| fields.into_keys().collect())
}

/// [`keys`], each with the place where its own type is written, when it is.
pub(super) fn fields(program: &Program<'_>, at: At) -> Option<Fields> {
    keys_in(program, at, MAX_NAMES)
}

type Fields = BTreeMap<String, Option<At>>;

fn keys_in(program: &Program<'_>, at: At, left: usize) -> Option<Fields> {
    let left = left.checked_sub(1)?;
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let of = |node| keys_in(program, At { node, ..at }, left);
    match tree.kind(at.node) {
        "type_annotation" | "parenthesized_type" => of(tree.children(at.node).next()?),
        "object_type" | "interface_body" => {
            let names = tree.children(at.node).map(|field| {
                let name = tree.child(field, "name")?;
                let own = tree.child(field, "type").map(|node| At { node, ..at });
                Some((plain_key(tree.text(name)).to_string(), own))
            });
            names.collect()
        }
        // `Order | null`.
        "union_type" => {
            let parts = tree.children(at.node);
            let mut parts = parts.filter(|n| !matches!(tree.text(*n), "null" | "undefined"));
            let only = parts.next()?;
            parts.next().is_none().then(|| of(only))?
        }
        "intersection_type" => {
            let mut all = Fields::new();
            for part in tree.children(at.node) {
                all.extend(of(part)?);
            }
            Some(all)
        }
        "generic_type" => {
            let name = tree.text(tree.child(at.node, "name")?);
            let given = tree.child(at.node, "type_arguments")?;
            let mut given = tree.children(given);
            let first = given.next()?;
            let mut named = || {
                let list = tree.subtree(given.next()?);
                let texts = list.filter(|n| tree.is(*n, "string_fragment"));
                Some(
                    texts
                        .map(|n| tree.text(n).to_string())
                        .collect::<BTreeSet<_>>(),
                )
            };
            match name {
                "Partial" | "Required" | "Readonly" => of(first),
                "Omit" => {
                    let without = named()?;
                    let mut fields = of(first)?;
                    fields.retain(|name, _| !without.contains(name));
                    Some(fields)
                }
                "Pick" => {
                    let known = of(first).unwrap_or_default();
                    let own = |name: String| {
                        let own = known.get(&name).copied().flatten();
                        (name, own)
                    };
                    Some(named()?.into_iter().map(own).collect())
                }
                // `z.infer<typeof Order>`.
                _ => {
                    let query = Some(first).filter(|n| tree.is(*n, "type_query"))?;
                    let schema = tree.children(query).next()?;
                    let fields = zod(program, At { node: schema, ..at })?;
                    let keys = fields.needed.into_keys().map(|name| (name, None));
                    fields.whole.then_some(keys.collect())
                }
            }
        }
        "type_identifier" => {
            let name = tree.text(at.node);
            let (file, node) = match declared(module, name) {
                Some(node) => (at.file, node),
                None => {
                    let (_, binding) = module.bindings().find(|((_, known), _)| *known == name)?;
                    let Binding::Import { specifier, .. } = binding else {
                        return None;
                    };
                    let from = program.import(at.file, specifier)?;
                    (from, declared(program.module(from)?, name)?)
                }
            };
            let tree = &program.module(file)?.tree;
            let mut parts = tree.children(node);
            // What it has from another one is not looked up.
            if parts.any(|n| tree.is(n, "extends_type_clause")) {
                return None;
            }
            let body = tree
                .child(node, "body")
                .or_else(|| tree.child(node, "value"))?;
            keys_in(program, At { file, node: body }, left)
        }
        _ => None,
    }
}
