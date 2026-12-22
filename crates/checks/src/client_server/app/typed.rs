//! Calls the compiler already checks against the server: a client generated from the server's
//! description, Hono's typed client, tRPC and server actions. They hold no address to compare and
//! are counted by kind.

use super::request::split;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

/// How the compiler checks a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Typed {
    /// A client generated from the server's own description.
    Generated,
    Hono,
    Trpc,
    /// A function that runs on the server and is called by name.
    ServerAction,
}

/// The kind of a typed call, or `None`.
pub(crate) fn typed(program: &Program<'_>, call: At) -> Option<Typed> {
    let module = program.module(call.file)?;
    let node = module.bare(module.tree.child(call.node, "function")?);
    let at = At {
        file: call.file,
        node,
    };
    if let Some((_, member)) = split(program, at) {
        let hono = matches!(
            member,
            "$get" | "$post" | "$put" | "$patch" | "$delete" | "$options"
        );
        let trpc = matches!(
            member,
            "useQuery"
                | "useMutation"
                | "useInfiniteQuery"
                | "useSuspenseQuery"
                | "useSubscription"
                | "query"
                | "mutate"
                | "queryOptions"
                | "mutationOptions"
        );
        let openapi = matches!(
            member,
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
        );
        if !(hono || trpc || openapi) {
            return None;
        }
        return match made_by(program, at)? {
            ("hono/client", "hc") if hono => Some(Typed::Hono),
            ("openapi-fetch", _) if openapi => Some(Typed::Generated),
            (specifier, _) if trpc && specifier.starts_with("@trpc/") => Some(Typed::Trpc),
            _ => None,
        };
    }
    let target = program.callee(call)?;
    let is_action = target.file != call.file && runs_on_server(program, target);
    is_action.then_some(Typed::ServerAction)
}

/// The package and the export whose call made the object a member chain starts from:
/// `hc<App>("/").api.orders.$get` was made by `hc` of `hono/client`.
fn made_by<'s>(program: &Program<'s>, at: At) -> Option<(&'s str, &'s str)> {
    let mut at = at;
    for _ in 0..crate::client_server::limits::MAX_SCOPES {
        let outer = split(program, at)
            .map(|(object, _)| object)
            .or_else(|| indexed(program, at));
        match outer {
            Some(object) => at = object,
            None => break,
        }
    }
    let made = match program.value(at) {
        Value::Code(made) => made,
        // `const trpc = useTRPC()` and `export const { useTRPC } = createTRPCContext()` come from
        // the package itself.
        Value::Outside(outside) => {
            return Some((outside.specifier, outside.path.first().copied()?));
        }
        _ => return None,
    };
    if program.kind(made) != "call_expression" {
        return None;
    }
    let module = program.module(made.file)?;
    let function = module.tree.child(made.node, "function")?;
    match program.value(At {
        file: made.file,
        node: function,
    }) {
        Value::Outside(outside) => Some((outside.specifier, outside.path.first().copied()?)),
        _ => None,
    }
}

/// The object of `object[key]`.
fn indexed(program: &Program<'_>, at: At) -> Option<At> {
    let module = program.module(at.file)?;
    let node = Some(at.node)
        .filter(|n| module.tree.is(*n, "subscript_expression"))
        .and_then(|n| module.tree.child(n, "object"))?;
    Some(At {
        file: at.file,
        node: module.bare(node),
    })
}

/// Whether the function starts with `"use server"`, or its file does.
fn runs_on_server(program: &Program<'_>, function: At) -> bool {
    let Some(module) = program.module(function.file) else {
        return false;
    };
    let tree = &module.tree;
    let directive = |holder| {
        tree.children(holder)
            .take_while(|n| tree.is(*n, "expression_statement"))
            .any(|n| tree.text(n).trim_end_matches(';').trim_matches(['"', '\'']) == "use server")
    };
    directive(tree.root())
        || (is_function(tree.kind(function.node))
            && tree.child(function.node, "body").is_some_and(directive))
}
