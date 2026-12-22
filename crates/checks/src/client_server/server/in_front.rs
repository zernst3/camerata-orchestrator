//! `middleware.ts` and `proxy.ts` of Next.js: what stands in front of every route. A check of
//! the sign-in changes no address. A rewrite and an answer of its own do, so the app opens there.

use std::collections::BTreeSet;

use super::next::NextApp;
use super::pattern::{Dialect, Part, Pattern};
use super::routers::known_start;
use super::{OpenReason, Opening};
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;

/// Packages whose middleware only checks who is signed in.
const SIGN_IN: [&str; 4] = [
    "next-auth",
    "@clerk/nextjs",
    "@auth0/nextjs-auth0",
    "@supabase/ssr",
];

/// What the function does to the addresses.
#[derive(Debug, Default)]
struct Does {
    /// It may answer any address it gets.
    anything: bool,
    /// It answers these and what is below them.
    below: BTreeSet<Pattern>,
}

/// Add what the file does to `app`.
pub(super) fn read(program: &Program<'_>, file: FileId, app: &mut NextApp) {
    let Some(module) = program.module(file) else {
        return;
    };
    let function = ["middleware", "proxy", "default"]
        .iter()
        .find(|n| module.exports.contains_key(**n))
        .map(|n| program.exported(file, n));
    let mut does = Does::default();
    match function {
        Some(value) => of_value(program, value, &mut does, MAX_FOLLOW),
        None => does.anything = true,
    }
    let below: Vec<(Pattern, Vec<String>)> = if does.anything {
        matched(program, file)
    } else {
        does.below.into_iter().map(|b| (b, Vec::new())).collect()
    };
    for (below, except) in below {
        app.opens.push(Opening {
            except,
            ..Opening::new(
                below,
                OpenReason::Rewrites,
                Some(Place::top(program.path(file))),
            )
        });
    }
}

/// The addresses `export const config = { matcher }` lets through to the function, each with the
/// first segments it leaves out.
pub(crate) fn matched(program: &Program<'_>, file: FileId) -> Vec<(Pattern, Vec<String>)> {
    let everything = vec![(Pattern::default(), Vec::new())];
    let Value::Code(config) = program.exported(file, "config") else {
        return everything;
    };
    let Slot::Code(matcher) = slot(program, config, "matcher") else {
        return everything;
    };
    let texts: Vec<At> = match program.value(matcher) {
        Value::Code(list) if program.kind(list) == "array" => {
            let Some(module) = program.module(list.file) else {
                return everything;
            };
            module
                .tree
                .children(list.node)
                .map(|node| At {
                    file: list.file,
                    node,
                })
                .collect()
        }
        _ => vec![matcher],
    };
    let mut below = Vec::new();
    for at in texts {
        for text in Reader::new(program).read(at) {
            if let Some(except) = plain(&text).and_then(|t| left_out(&t)) {
                below.push((Pattern::default(), except));
                continue;
            }
            let mut start = known_start(&text, Dialect::Express);
            // `/api/:path*` means the folder.
            while matches!(start.0.last(), Some(p) if !matches!(p, Part::Text(_))) {
                start.0.pop();
            }
            // One matcher that takes everything makes the others say nothing.
            if start.0.is_empty() {
                return everything;
            }
            below.push((start, Vec::new()));
        }
    }
    if below.is_empty() {
        everything
    } else {
        below
    }
}

/// The first segments that `/((?!api|_next/static|.*\\..*).*)` leaves out.
fn left_out(matcher: &str) -> Option<Vec<String>> {
    let inner = matcher.strip_prefix("/((?!")?;
    let (names, rest) = inner.split_once(')')?;
    // Anything else behind the group would leave out more or less.
    if rest != ".*)" {
        return None;
    }
    Some(
        names
            .split('|')
            .filter(|n| {
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            })
            .map(str::to_string)
            .collect(),
    )
}

fn of_value(program: &Program<'_>, value: Value<'_>, does: &mut Does, left: usize) {
    let Some(left) = left.checked_sub(1) else {
        does.anything = true;
        return;
    };
    match value {
        Value::Outside(outside) => does.anything |= !checks_sign_in(outside.specifier),
        Value::Code(at) if is_function(program.kind(at)) => of_function(program, at, does, left),
        // `auth((request) => ...)` and `clerkMiddleware(...)`.
        Value::Code(at) if program.kind(at) == "call_expression" => {
            let Some(module) = program.module(at.file) else {
                does.anything = true;
                return;
            };
            let here = |node| At {
                file: at.file,
                node,
            };
            let made_by = module
                .tree
                .child(at.node, "function")
                .map(|f| program.value(here(f)));
            match made_by {
                Some(Value::Outside(o)) if checks_sign_in(o.specifier) => {}
                _ => {
                    does.anything = true;
                    return;
                }
            }
            for argument in module.arguments(at.node) {
                if let Value::Code(f) = program.value(here(argument)) {
                    if is_function(program.kind(f)) {
                        of_function(program, f, does, left);
                    }
                }
            }
        }
        _ => does.anything = true,
    }
}

fn checks_sign_in(specifier: &str) -> bool {
    SIGN_IN.iter().any(|k| {
        specifier
            .strip_prefix(k)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

fn of_function(program: &Program<'_>, function: At, does: &mut Does, left: usize) {
    for returned in program.returns(function) {
        of_answer(program, function, returned, does, left);
    }
}

/// One value the function gives back.
fn of_answer(program: &Program<'_>, function: At, returned: At, does: &mut Does, left: usize) {
    let (Some(left), Some(module)) = (left.checked_sub(1), program.module(returned.file)) else {
        does.anything = true;
        return;
    };
    let tree = &module.tree;
    let here = |node| At {
        file: returned.file,
        node,
    };
    let node = module.bare(returned.node);
    match tree.kind(node) {
        "null" | "undefined" => {}
        "ternary_expression" => {
            for part in ["consequence", "alternative"] {
                match tree.child(node, part) {
                    Some(part) => of_answer(program, function, here(part), does, left),
                    None => does.anything = true,
                }
            }
        }
        "call_expression" | "new_expression" => {
            let field = if tree.is(node, "new_expression") {
                "constructor"
            } else {
                "function"
            };
            let called = tree.child(node, field).map_or("", |f| tree.text(f));
            match called {
                "NextResponse.next" | "NextResponse.redirect" | "Response.redirect" => {}
                "NextResponse.json" | "Response.json" | "Response" | "NextResponse" => {
                    if !refuses(module, node) {
                        answers(module, node, does);
                    }
                }
                "NextResponse.rewrite" => answers(module, node, does),
                // A helper of the repository gives the answer.
                _ => match program.callee(here(node)) {
                    Some(helper) => of_function(program, helper, does, left),
                    None => does.anything = true,
                },
            }
        }
        // `let response = NextResponse.next()`, set again further down: every value counts.
        "identifier" => {
            let name = tree.text(node);
            if name == "undefined" {
                return;
            }
            if let Value::Code(value) = program.value(returned) {
                if value != returned {
                    of_answer(program, function, value, does, left);
                    return;
                }
            }
            let mut given = Vec::new();
            for one in tree.subtree(function.node) {
                let (target, value) = match tree.kind(one) {
                    "variable_declarator" => ("name", "value"),
                    "assignment_expression" => ("left", "right"),
                    _ => continue,
                };
                let is_it = tree
                    .child(one, target)
                    .is_some_and(|t| tree.is(t, "identifier") && tree.text(t) == name);
                if is_it {
                    given.extend(tree.child(one, value));
                }
            }
            if given.is_empty() || function.file != returned.file {
                does.anything = true;
            }
            for value in given {
                of_answer(program, function, here(value), does, left);
            }
        }
        _ => does.anything = true,
    }
}

/// Whether an answer only refuses the request.
fn refuses(module: &Module<'_>, answer: NodeId) -> bool {
    let tree = &module.tree;
    module.arguments(answer).get(1).is_some_and(|options| {
        tree.subtree(*options).any(|n| {
            tree.is(n, "number")
                && matches!(
                    tree.text(n),
                    "204" | "401" | "403" | "404" | "405" | "429" | "503"
                )
        })
    })
}

/// An answer or a rewrite: below the address the branch around it asks for, or everywhere.
fn answers(module: &Module<'_>, answer: NodeId, does: &mut Does) {
    let tree = &module.tree;
    let mut node = answer;
    loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            does.anything = true;
            return;
        }
        let in_branch =
            tree.is(up, "if_statement") && tree.child(up, "consequence").is_some_and(|c| c == node);
        if in_branch {
            if let Some(pattern) = tree.child(up, "condition").and_then(|c| asked(module, c)) {
                does.below.insert(pattern);
                return;
            }
        }
        node = up;
    }
}

/// The address in `pathname === "/x"` or `pathname.startsWith("/x")` when that is the whole
/// condition.
fn asked(module: &Module<'_>, condition: NodeId) -> Option<Pattern> {
    let tree = &module.tree;
    let condition = module.bare(condition);
    let is_path = |node: NodeId| {
        let text = tree.text(module.bare(node));
        text == "pathname" || text.ends_with(".pathname")
    };
    let literal = match tree.kind(condition) {
        "binary_expression" => {
            let operator = tree.text(tree.child(condition, "operator")?);
            let (left, right) = (
                tree.child(condition, "left")?,
                tree.child(condition, "right")?,
            );
            (matches!(operator, "===" | "==") && is_path(left)).then_some(right)?
        }
        "call_expression" => {
            let function = tree.child(condition, "function")?;
            let member = tree.text(tree.child(function, "property")?);
            let object = tree.child(function, "object")?;
            (member == "startsWith" && is_path(object))
                .then(|| module.arguments(condition).first().copied())??
        }
        _ => return None,
    };
    if !tree.is(literal, "string") {
        return None;
    }
    // `startsWith("/ping")` also takes `/pings`: an address nobody has beside the other one.
    let segments = plain_key(tree.text(literal)).split('/');
    Some(Pattern(
        segments
            .filter(|s| !s.is_empty())
            .map(|s| Part::Text(s.to_string()))
            .collect(),
    ))
}
