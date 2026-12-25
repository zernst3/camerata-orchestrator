//! What a handler needs from a request and what it gives back, as far as its code shows it.

mod answers;
mod needs;
mod schema;

use self::answers::given_back;
use self::needs::needed;
use self::schema::declared;
use super::middleware::front::{calls_of_given, front, hands_same_request};
use super::middleware::known::package_behind;
use super::middleware::Changes;
use super::reply::Style;
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Program, Value};

/// The fields a handler needs and the fields it gives back. `arguments` are the ones it was
/// registered with: validators and schemas stand there.
pub(crate) fn fields(
    program: &Program<'_>,
    handler: At,
    style: Style,
    arguments: &[At],
) -> (Fields, Fields) {
    let schema = declared(program, style, arguments);
    let Some((function, changes)) = function_behind(program, handler, style, MAX_FOLLOW) else {
        return (
            schema.needs.unwrap_or_else(Fields::not_shown),
            schema.gives.unwrap_or_else(Fields::not_shown),
        );
    };
    let (mut needs, mut gives) = (
        needed(program, function, style),
        given_back(program, function, style),
    );
    changes.apply_to_fields(&mut needs, &mut gives);
    (schema.needs.unwrap_or(needs), schema.gives.unwrap_or(gives))
}

/// The function itself, or the one a helper like `asyncHandler(function)` wraps, and what the
/// helper changes about the request and the answer.
fn function_behind(
    program: &Program<'_>,
    at: At,
    style: Style,
    left: usize,
) -> Option<(At, Changes)> {
    let left = left.checked_sub(1)?;
    let Value::Code(found) = program.value(at) else {
        return None;
    };
    if is_function(program.kind(found)) {
        return Some((found, Changes::default()));
    }
    if program.kind(found) != "call_expression" {
        return None;
    }
    let module = program.module(found.file)?;
    let arguments = module.arguments(found.node);
    let inner = |node| At {
        file: found.file,
        node,
    };
    // `orders.show.bind(orders)` is the function itself.
    let tree = &module.tree;
    let called = tree.child(found.node, "function")?;
    if tree.child(called, "property").map(|p| tree.text(p)) == Some("bind") {
        let of = tree.child(called, "object")?;
        return function_behind(program, inner(of), style, left);
    }
    arguments.iter().enumerate().find_map(|(index, node)| {
        let (function, changes) = function_behind(program, inner(*node), style, left)?;
        Some((
            function,
            changes.and(changes_of_wrapper(program, found, index, style)),
        ))
    })
}

/// What `wrapper(handler)` changes. It changes nothing when it is shown to call the handler with
/// the request as it came and to give back what the handler gave.
fn changes_of_wrapper(program: &Program<'_>, call: At, index: usize, style: Style) -> Changes {
    let Some(wrapper) = program.callee(call) else {
        // Packages that only catch what a handler throws.
        let known = package_behind(program, call).is_some_and(|o| {
            matches!(
                o.specifier,
                "express-async-handler"
                    | "express-async-wrap"
                    | "express-asyncify"
                    | "@sentry/nextjs"
            )
        });
        return if known {
            Changes::default()
        } else {
            Changes::ALL
        };
    };
    let returns = program.returns(wrapper);
    let [only] = returns.as_slice() else {
        return Changes::ALL;
    };
    let Value::Code(inner) = program.value(*only) else {
        return Changes::ALL;
    };
    if !is_function(program.kind(inner)) {
        return Changes::ALL;
    }
    let calls: Vec<At> = calls_of_given(program, wrapper, inner)
        .into_iter()
        .filter_map(|(call, at)| (at == index).then_some(call))
        .collect();
    // `Promise.resolve(handler(req, res)).catch(next)` gives back what the handler gave.
    let hands_on = |call: At| {
        calls.contains(&call)
            || program.module(call.file).is_some_and(|m| {
                let text = m
                    .tree
                    .child(call.node, "function")
                    .map_or("", |f| m.tree.text(f));
                let is_promise = text == "Promise.resolve" || text.ends_with(".catch");
                is_promise
                    && m.tree.subtree(call.node).any(|n| {
                        calls.contains(&At {
                            file: call.file,
                            node: n,
                        })
                    })
            })
    };
    let same_request = !calls.is_empty()
        && calls
            .iter()
            .all(|call| hands_same_request(program, inner, *call));
    let front = front(program, inner, style, &hands_on);
    if !same_request || front.hidden.is_some() {
        return Changes::ALL;
    }
    Changes {
        gives: front.changes.gives || front.answers,
        ..front.changes
    }
}
