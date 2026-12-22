//! The forms a router and what is given to it are written in.

use super::{member_of, Key, Kind, VERBS};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::known::{is_quiet_plugin, package_behind};
use crate::client_server::server::packages::package_name;
use crate::client_server::syntax::{plain_key, At, Outside, Program, Value};

/// Whether a parameter is a router by its type or its name.
pub(super) fn is_router_parameter(program: &Program<'_>, key: &Key<'_>) -> bool {
    let Some((index, path)) = &key.param else {
        return false;
    };
    let Some(module) = program.module(key.at.file) else {
        return false;
    };
    let tree = &module.tree;
    let parameter = tree
        .child(key.at.node, "parameters")
        .and_then(|list| tree.children(list).nth(*index))
        .or_else(|| tree.child(key.at.node, "parameter"));
    let written = parameter.map_or("", |p| tree.text(p));
    let name = path
        .last()
        .copied()
        .unwrap_or_else(|| written.split([':', '?', ' ', '=']).next().unwrap_or(""));
    if !path.is_empty() {
        // The type of the parameter says nothing about one key of it.
        return matches!(name, "app" | "router" | "server" | "fastify");
    }
    matches!(
        name,
        "app" | "router" | "server" | "fastify" | "instance" | "api" | "hono"
    ) || ["Express", "Router", "Fastify", "Hono", "Application"]
        .iter()
        .any(|t| {
            written
                .split_once(':')
                .is_some_and(|(_, kind)| kind.contains(t))
        })
}

/// The name and the value in `fastify.decorate("authorize", check)`.
pub(super) fn decoration<'s>(program: &Program<'s>, call: At) -> Option<(&'s str, At)> {
    let module = program.module(call.file)?;
    let (_, "decorate") = member_of(program, call)? else {
        return None;
    };
    let [name, value, ..] = module.arguments(call.node)[..] else {
        return None;
    };
    module.tree.is(name, "string").then(|| {
        let at = At {
            file: call.file,
            node: value,
        };
        (plain_key(module.tree.text(name)), at)
    })
}

/// Whether a call reads an object of options and leaves it as it is: a registration on a router,
/// the call that makes one, a described route and a plugin of Next.js.
pub(crate) fn reads_options(program: &Program<'_>, call: At) -> bool {
    if created(program, call).is_some() {
        return true;
    }
    let Some((object, member)) = member_of(program, call) else {
        return package_behind(program, call).is_some_and(|o| {
            is_quiet_plugin(o.specifier)
                || matches!(
                    o.specifier,
                    "@hono/zod-openapi" | "@hono/zod-validator" | "fastify-plugin"
                )
        });
    };
    if !VERBS.contains(&member)
        && !matches!(member, "use" | "register" | "route" | "on" | "openapi")
    {
        return false;
    }
    if let Value::Param(file, param) = program.value(object) {
        let key = Key {
            at: At {
                file,
                node: param.function,
            },
            param: Some((param.index, param.path)),
        };
        return is_router_parameter(program, &key);
    }
    package_behind(program, call).is_some_and(|o| {
        matches!(
            o.specifier,
            "express" | "express-promise-router" | "fastify" | "hono" | "@hono/zod-openapi"
        ) || o.specifier.starts_with("hono/")
    })
}

/// The routers an argument hands on: itself, or the values of an object written on the spot.
pub(super) fn handed<'s>(program: &Program<'s>, argument: At) -> Vec<(Vec<&'s str>, At)> {
    let mut out = vec![(Vec::new(), argument)];
    let Some(module) = program.module(argument.file) else {
        return out;
    };
    let tree = &module.tree;
    if tree.is(argument.node, "object") {
        for member in tree.children(argument.node).take(MAX_FOLLOW) {
            let here = |node| At {
                file: argument.file,
                node,
            };
            match tree.kind(member) {
                "shorthand_property_identifier" => {
                    out.push((vec![tree.text(member)], here(member)));
                }
                "pair" => {
                    if let (Some(key), Some(value)) =
                        (tree.child(member, "key"), tree.child(member, "value"))
                    {
                        if tree.is(value, "identifier") {
                            out.push((
                                vec![crate::client_server::syntax::plain_key(tree.text(key))],
                                here(value),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The framework of the router a call makes, and whether it is an app of its own.
pub(super) fn created(program: &Program<'_>, call: At) -> Option<(Kind, bool)> {
    let module = program.module(call.file)?;
    let is_new = match module.tree.kind(call.node) {
        "call_expression" => false,
        "new_expression" => true,
        _ => return None,
    };
    let field = if is_new { "constructor" } else { "function" };
    let made_by = module.tree.child(call.node, field)?;
    let Value::Outside(Outside { specifier, path }) = program.value(At {
        file: call.file,
        node: made_by,
    }) else {
        return None;
    };
    let path = match path.as_slice() {
        ["default", rest @ ..] => rest,
        all => all,
    };
    match (&*package_name(specifier), path) {
        ("express", []) if !is_new => Some((Kind::Express, true)),
        ("express", ["Router"]) | ("express-promise-router", []) => Some((Kind::Express, false)),
        ("fastify", [] | ["fastify" | "Fastify"]) if !is_new => Some((Kind::Fastify, true)),
        ("hono" | "hono/quick" | "hono/tiny", ["Hono"])
        | ("@hono/zod-openapi", ["OpenAPIHono"]) => Some((Kind::Hono, false)),
        _ => None,
    }
}

/// Whether a file is `src/setupProxy.js`, which Create React App reads by its name.
pub(crate) fn is_dev_proxy(path: &str) -> bool {
    path == "src/setupProxy.js" || path.ends_with("/src/setupProxy.js")
}
