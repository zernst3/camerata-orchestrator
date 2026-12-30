//! Classes of settings: `class Settings(BaseSettings)` reads one setting for each field, in
//! capitals or not. <https://docs.pydantic.dev/latest/concepts/pydantic_settings/>

use std::collections::BTreeSet;

use super::need::{at_start, need_of_value};
use super::Reader;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::Value;
use crate::setting_ends::form::Need;

/// Classes that a class is made from, one after the other.
const MAX_BASES: usize = 200;

pub(super) fn read(reader: &mut Reader<'_, '_>) {
    let classes: Vec<At> = reader.program.all("class_definition").collect();
    let made = made_on_load(reader);
    for class in classes {
        let Some((all, is_new)) = with_bases(reader, class) else {
            continue;
        };
        let is_new = is_new || all.iter().any(|c| has_model_config(reader, *c));
        let of = |key| all.iter().find_map(|c| config(reader, *c, key));
        let prefix = of("env_prefix").and_then(|at| reader.program.text(at));
        let prefix = prefix.unwrap_or_default();
        // An `.env` with a name that no field has is taken without its start when that is allowed.
        // `"allow"` or `Extra.allow`.
        let extra = of("extra").and_then(|at| Some(reader.program.tree(at.file)?.text(at.node)));
        let is_open = extra.is_some_and(|e| e.contains("allow") || e.contains("ignore"));
        let takes_more = is_open && of("env_file").is_some() && !prefix.is_empty();
        // A vault or a file of its own may hold what no file here names.
        let most = if all.iter().any(|c| has_other_source(reader, *c)) {
            Need::Needed
        } else if made.contains(&class) {
            Need::ToStart
        } else {
            Need::Must
        };
        let mut seen = BTreeSet::new();
        for class in all {
            fields(
                reader,
                class,
                (&prefix, takes_more, most, is_new),
                &mut seen,
            );
        }
    }
}

/// The class and those of the repository it is made from when one of them reads settings, and
/// whether it comes from `pydantic_settings`. There a name in `Field(env="..")` counts for nothing,
/// as it did in `pydantic` before version 2.
fn with_bases(reader: &Reader<'_, '_>, class: At) -> Option<(Vec<At>, bool)> {
    let program = reader.program;
    let mut all = vec![class];
    let (mut reads, mut is_new) = (false, false);
    let mut next = 0;
    while let Some(class) = all.get(next).copied().filter(|_| all.len() < MAX_BASES) {
        next += 1;
        let (Some(bases), Some(tree)) = (
            program.child(class, "superclasses"),
            program.tree(class.file),
        ) else {
            continue;
        };
        let bases = tree.children(bases.node);
        for node in bases.filter(|n| !tree.is(*n, "keyword_argument")) {
            match program.value(At { node, ..class }) {
                Value::Code(base) if program.kind(base) == "class_definition" => {
                    if !all.contains(&base) {
                        all.push(base);
                    }
                }
                Value::Outside(name) => {
                    let is_it = name.ends_with("BaseSettings");
                    reads |= is_it;
                    is_new |= is_it && name.starts_with("pydantic_settings");
                }
                // `from .base import *` may hide where it comes from.
                _ => reads |= tree.text(node).ends_with("BaseSettings"),
            }
        }
    }
    reads.then_some((all, is_new))
}

/// Whether the class has the settings of the new form.
fn has_model_config(reader: &Reader<'_, '_>, class: At) -> bool {
    let Some(tree) = reader.program.tree(class.file) else {
        return false;
    };
    let mut left = body(reader, class)
        .into_iter()
        .filter_map(|n| tree.child(n, "left"));
    left.any(|name| tree.text(name) == "model_config")
}

/// The statements of a class.
fn body(reader: &Reader<'_, '_>, class: At) -> Vec<NodeId> {
    let Some(tree) = reader.program.tree(class.file) else {
        return Vec::new();
    };
    let body = tree.child(class.node, "body");
    let statements = body.into_iter().flat_map(|body| tree.children(body));
    // An assignment stands in a statement of its own.
    statements
        .map(|n| match tree.is(n, "expression_statement") {
            true => tree.children(n).next().unwrap_or(n),
            false => n,
        })
        .collect()
}

/// What `model_config` or `class Config` gives for `key`, such as `env_prefix`.
fn config(reader: &Reader<'_, '_>, class: At, key: &str) -> Option<At> {
    let tree = reader.program.tree(class.file)?;
    let here = |node| At { node, ..class };
    for node in body(reader, class) {
        if tree.is(node, "assignment") {
            let is_config = tree.child(node, "left").map(|n| tree.text(n)) == Some("model_config");
            let Some(value) = tree.child(node, "right").filter(|_| is_config) else {
                continue;
            };
            let given = reader.program.arguments(here(value));
            if let Some(argument) = given.iter().find(|a| a.name == Some(key)) {
                return Some(here(argument.value));
            }
            for pair in tree.children(value).filter(|n| tree.is(*n, "pair")) {
                let name = tree.child(pair, "key").map(here)?;
                if reader.program.text(name).as_deref() == Some(key) {
                    return tree.child(pair, "value").map(here);
                }
            }
        } else if tree.is(node, "class_definition")
            && tree.child(node, "name").map(|n| tree.text(n)) == Some("Config")
        {
            for inner in body(reader, here(node)) {
                if tree.child(inner, "left").map(|n| tree.text(n)) == Some(key) {
                    return tree.child(inner, "right").map(here);
                }
            }
        }
    }
    None
}

/// The classes that are made when a file is loaded, from nothing but the settings.
fn made_on_load(reader: &Reader<'_, '_>) -> BTreeSet<At> {
    let program = reader.program;
    let calls = program.all("call").filter(|call| at_start(program, *call));
    calls
        .filter(|call| program.arguments(*call).is_empty())
        .filter_map(
            |call| match program.value(program.child(call, "function")?) {
                Value::Code(made) if program.kind(made) == "class_definition" => Some(made),
                _ => None,
            },
        )
        .collect()
}

/// Whether the class says that settings come from more than the environment and `.env`.
fn has_other_source(reader: &Reader<'_, '_>, class: At) -> bool {
    let Some(tree) = reader.program.tree(class.file) else {
        return false;
    };
    let signs = [
        "settings_customise_sources",
        "secrets_dir",
        "yaml_file",
        "toml_file",
        "json_file",
    ];
    body(reader, class).into_iter().any(|node| {
        // What a field is called says nothing about the class.
        tree.child(node, "type").is_none() && {
            let text = tree.text(node);
            signs.iter().any(|sign| text.contains(sign))
        }
    })
}

fn fields(
    reader: &mut Reader<'_, '_>,
    class: At,
    (prefix, takes_more, most, is_new): (&str, bool, Need, bool),
    seen: &mut BTreeSet<String>,
) {
    let program = reader.program;
    let Some(tree) = program.tree(class.file) else {
        return;
    };
    for node in body(reader, class) {
        if !tree.is(node, "assignment") {
            continue;
        }
        let (Some(name), Some(kind)) = (tree.child(node, "left"), tree.child(node, "type")) else {
            continue;
        };
        let name = tree.text(name);
        if name.starts_with('_') || tree.text(kind).contains("ClassVar") {
            continue;
        }
        // A class says it first, before what it is made from.
        if !seen.insert(name.to_string()) {
            continue;
        }
        let value = tree.child(node, "right");
        let mut names = vec![format!("{prefix}{name}").to_ascii_uppercase()];
        let need = match value {
            None => Need::ToStart,
            Some(value) if is_field(tree.text(value)) => {
                let field = At {
                    node: value,
                    ..class
                };
                let own = own_names(reader, field, is_new);
                if !own.is_empty() {
                    for name in own.iter().filter(|_| takes_more) {
                        let longer = format!("{prefix}{name}").to_ascii_uppercase();
                        reader.also(name, &longer);
                    }
                    names = own;
                }
                of_field(reader, field)
            }
            Some(value) => need_of_value(tree, value),
        };
        // With several names each one will do.
        let need = if names.len() > 1 {
            need.min(Need::Needed)
        } else {
            need
        };
        for name in names {
            reader.found(&name, At { node, ..class }, need.min(most));
        }
    }
}

fn is_field(text: &str) -> bool {
    text.starts_with("Field(") || text.starts_with("pydantic.Field(")
}

/// The names that `Field(..)` gives in place of the field's own.
fn own_names(reader: &Reader<'_, '_>, field: At, is_new: bool) -> Vec<String> {
    let Some(tree) = reader.program.tree(field.file) else {
        return Vec::new();
    };
    let given = reader.program.arguments(field);
    let named = |name| given.iter().find(|a| a.name == Some(name));
    let old = (!is_new).then_some("env");
    let mut keys = ["validation_alias", "alias"].into_iter().chain(old);
    let Some(own) = keys.find_map(named) else {
        return Vec::new();
    };
    tree.subtree(own.value)
        .filter(|n| tree.is(*n, "string"))
        .filter_map(|node| reader.program.text(At { node, ..field }))
        .map(|name| name.to_ascii_uppercase())
        .collect()
}

/// What `Field(..)` says about a missing setting.
fn of_field(reader: &Reader<'_, '_>, field: At) -> Need {
    let Some(tree) = reader.program.tree(field.file) else {
        return Need::Needed;
    };
    let given = reader.program.arguments(field);
    if given.iter().any(|a| a.name == Some("default_factory")) {
        return Need::CanDoWithout;
    }
    let default = given
        .iter()
        .find(|a| matches!(a.name, None | Some("default")));
    match default {
        Some(default) if tree.text(default.value) != "..." => need_of_value(tree, default.value),
        _ => Need::ToStart,
    }
}
