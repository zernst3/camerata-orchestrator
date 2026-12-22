//! `auth` of NextAuth in front of the pages. It asks `callbacks.authorized`, sends whoever is not
//! signed in to the page for that and hands every other request on. Read 2026-12-22 in
//! https://github.com/nextauthjs/next-auth/blob/main/packages/next-auth/src/lib/index.ts and
//! https://github.com/nextauthjs/next-auth/blob/main/docs/pages/getting-started/session-management/protecting.mdx.

use super::{is_function, of_answer, plain_key, At, Does, FileId, Program, Value, MAX_FOLLOW};
use crate::client_server::app::flow::{self, Act, Reach, Start};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::{Binding, Export, Origin};
use crate::client_server::syntax::tree::NodeId;

/// Where a name is looked for: as an export of a file, or as an expression.
enum Named<'s> {
    Export(FileId, &'s str),
    Code(At),
}

/// What the file does when it gives out the `auth` of NextAuth.
pub(super) fn read(program: &Program<'_>, file: FileId, does: &mut Does) {
    let given = program.module(file).and_then(|m| {
        ["middleware", "proxy", "default"]
            .into_iter()
            .find(|n| m.exports.contains_key(n))
    });
    match given.and_then(|name| settings_of(program, Named::Export(file, name))) {
        Some(settings) => asks(program, settings, does),
        None => does.anything = true,
    }
}

/// Whether `callee` is the `auth` of NextAuth. A function it is given runs in place of the
/// question who is signed in, but a `Response` of `authorized` comes first.
pub(super) fn is_guard(program: &Program<'_>, callee: At, does: &mut Does) -> bool {
    match settings_of(program, Named::Code(callee)) {
        Some(settings) => {
            asks(program, settings, does);
            true
        }
        None => false,
    }
}

/// The settings `NextAuth(settings)` was given, for `auth` of what it gives back.
fn settings_of(program: &Program<'_>, named: Named<'_>) -> Option<At> {
    let mut named = named;
    for _ in 0..MAX_FOLLOW {
        named = match named {
            Named::Export(file, name) => {
                let module = program.module(file)?;
                let here = |node| At { file, node };
                match module.exports.get(name)? {
                    Export::Local(name) => match step(program, here(module.tree.root()), name)? {
                        Ok(found) => return Some(found),
                        Err(next) => next,
                    },
                    Export::Node(node) => Named::Code(here(*node)),
                    Export::From {
                        specifier,
                        origin: Origin::Named(name),
                    } => Named::Export(program.import(file, specifier)?, name),
                    Export::From { .. } => return None,
                }
            }
            Named::Code(at) => {
                let module = program.module(at.file)?;
                let node = module.bare(at.node);
                let here = |node| At {
                    file: at.file,
                    node,
                };
                match module.tree.kind(node) {
                    "identifier" => match step(program, here(node), module.tree.text(node))? {
                        Ok(found) => return Some(found),
                        Err(next) => next,
                    },
                    // `NextAuth(settings).auth`.
                    "member_expression" => {
                        let member = module.tree.child(node, "property")?;
                        let object = module.tree.child(node, "object")?;
                        if module.tree.text(member) != "auth" {
                            return None;
                        }
                        return made_with(program, here(object));
                    }
                    _ => return None,
                }
            }
        };
    }
    None
}

/// One name: the settings when it is taken from `NextAuth(...)`, else where to look next.
fn step<'s>(program: &Program<'s>, at: At, name: &'s str) -> Option<Result<At, Named<'s>>> {
    let module = program.module(at.file)?;
    let here = |node: NodeId| At {
        file: at.file,
        node,
    };
    match module.binding(name, at.node)? {
        Binding::Taken { from, path } if path.as_slice() == ["auth"] => {
            made_with(program, here(*from)).map(Ok)
        }
        Binding::Value(node) => Some(Err(Named::Code(here(*node)))),
        Binding::Import {
            specifier,
            origin: Origin::Named(name),
        } => {
            let file = program.import(at.file, specifier)?;
            Some(Err(Named::Export(file, name)))
        }
        _ => None,
    }
}

fn made_with(program: &Program<'_>, call: At) -> Option<At> {
    let Value::Code(call) = program.value(call) else {
        return None;
    };
    let module = program.module(call.file)?;
    let here = |node| At {
        file: call.file,
        node,
    };
    let callee = module.tree.child(call.node, "function")?;
    let is_next_auth = module.tree.is(call.node, "call_expression")
        && matches!(program.value(here(callee)), Value::Outside(o)
            if o.specifier == "next-auth" && o.path == ["default"]);
    match module.arguments(call.node).as_slice() {
        [settings] if is_next_auth => Some(here(*settings)),
        _ => None,
    }
}

/// `setting` that follows `{ ...config, providers }` too, where `config` is only spread into the
/// settings of NextAuth: the form its documentation has for a file that runs in front.
fn given<'s>(program: &Program<'s>, settings: At, key: &'s str) -> Slot<'s> {
    let found = setting(program, settings, key);
    let object = match program.value(settings) {
        Value::Code(object) if program.kind(object) == "object" => object,
        _ => return found,
    };
    let (Slot::Unknown, Some(module)) = (&found, program.module(object.file)) else {
        return found;
    };
    let tree = &module.tree;
    let mut held = Slot::Absent;
    // The arguments stand between the object and `NextAuth(...)`.
    let call = At {
        file: object.file,
        node: tree.parent(tree.parent(object.node)),
    };
    for member in tree.children(object.node) {
        if !tree.is(member, "spread_element") {
            let name = tree.child(member, "key").or(tree.child(member, "name"));
            match name.map(|n| tree.text(n)) {
                Some(name) if !name.starts_with('[') && plain_key(name) != key => continue,
                _ => return found,
            }
        }
        let from = tree.children(member).next().map(|node| At {
            file: object.file,
            node,
        });
        let Some(Value::Code(config)) = from.map(|f| program.value(f)) else {
            return found;
        };
        let reach = Reach {
            everywhere: true,
            copies: false,
            steps: MAX_USES,
        };
        let only_spread = flow::uses(program, &[Start::Made(config)], reach)
            .uses
            .iter()
            .all(|one| one.act == Act::Copied || one.act == Act::Leaves(Some(call)));
        if program.kind(config) != "object" || !only_spread {
            return found;
        }
        match setting(program, config, key) {
            Slot::Absent => {}
            one => held = one,
        }
    }
    held
}

/// What `callbacks.authorized` answers by itself.
fn asks(program: &Program<'_>, settings: At, does: &mut Does) {
    let callbacks = match given(program, settings, "callbacks") {
        Slot::Code(at) => at,
        Slot::Absent => return,
        _ => {
            does.anything = true;
            return;
        }
    };
    match setting(program, callbacks, "authorized") {
        Slot::Absent => {}
        Slot::Code(at) => {
            let function = match program.value(at) {
                Value::Code(function) => function,
                // `authorized({ auth }) { ... }`.
                _ => at,
            };
            if !is_function(program.kind(function)) {
                does.anything = true;
                return;
            }
            for returned in program.returns(function) {
                if !is_yes_or_no(program, returned) {
                    of_answer(program, function, returned, does, MAX_FOLLOW);
                }
            }
        }
        _ => does.anything = true,
    }
}

/// `!!auth?.user` and `role === "admin"`: a value that can be no answer.
fn is_yes_or_no(program: &Program<'_>, at: At) -> bool {
    let value = match program.value(at) {
        Value::Code(value) => value,
        _ => at,
    };
    let Some(module) = program.module(value.file) else {
        return false;
    };
    let tree = &module.tree;
    let node = module.bare(value.node);
    match tree.kind(node) {
        "true" | "false" => true,
        "unary_expression" => tree.text(node).starts_with('!'),
        "binary_expression" => {
            let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
            matches!(
                operator,
                "==" | "===" | "!=" | "!==" | "<" | ">" | "<=" | ">="
            )
        }
        _ => false,
    }
}
