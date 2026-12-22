//! `middleware.ts` and `proxy.ts` of Next.js: what stands in front of every route. A check of
//! the sign-in changes no address. A rewrite and an answer of its own do, so the app opens there.

mod next_auth;

use std::collections::BTreeSet;

use super::next::NextApp;
use super::pattern::{Dialect, Part, Pattern};
use super::reply::{made, refuses, Said};
use super::routers::known_start;
use super::{OpenReason, Opening};
use crate::client_server::app::flow::Act;
use crate::client_server::app::kept::uses_of_name;
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{plain, Piece, Reader};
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
        // `export { auth as middleware } from "./auth"`.
        Some(Value::Unknown) => next_auth::read(program, file, &mut does),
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
fn matched(program: &Program<'_>, file: FileId) -> Vec<(Pattern, Vec<String>)> {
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
            // `export default auth((request) => ...)` with the `auth` of NextAuth.
            let callee = module.tree.child(at.node, "function");
            if callee.is_some_and(|f| next_auth::is_guard(program, here(f), does)) {
                for argument in module.arguments(at.node) {
                    match program.value(here(argument)) {
                        Value::Code(f) if is_function(program.kind(f)) => {
                            of_function(program, f, does, left);
                        }
                        _ => does.anything = true,
                    }
                }
                return;
            }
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
            match made(program, here(node)) {
                Some(Said::Nothing | Said::Status(_)) => {}
                Some(Said::Answer(status, _)) if refuses(program, here(node), status) => {}
                Some(Said::Redirect(target)) => {
                    let target = target.filter(|t| is_one_page(program, *t));
                    match (target, asked_around(module, node)) {
                        // `if (pathname === "/old") return redirect("/new")`: `/old` works.
                        (_, Some((patterns, true))) => does.below.extend(patterns),
                        // To another address of the server, and the code does not show from where.
                        (Some(target), None) if is_server_address(program, target) => {
                            answers(module, node, does);
                        }
                        // The way to the sign-in or to a page, which gives no data.
                        (Some(_), _) => {}
                        (None, _) => answers(module, node, does),
                    }
                }
                Some(_) => answers(module, node, does),
                None if called == "NextResponse.rewrite" => answers(module, node, does),
                // A helper of the repository gives the answer.
                None => match program.callee(here(node)) {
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

/// Whether a redirect leads below `/api`, and not to the sign-in there.
fn is_server_address(program: &Program<'_>, target: At) -> bool {
    let Some(module) = program.module(target.file) else {
        return true;
    };
    let texts = module
        .tree
        .subtree(target.node)
        .filter(|n| {
            matches!(
                module.tree.kind(*n),
                "string_fragment" | "string" | "template_string"
            )
        })
        .map(|n| plain_key(module.tree.text(n)).to_ascii_lowercase());
    texts.into_iter().any(|text| {
        let mut segments = text.split(['/', '?', '#', '`']).filter(|s| !s.is_empty());
        segments.next() == Some("api")
            && !segments.any(|s| matches!(s, "auth" | "login" | "signin" | "sign-in" | "logout"))
    })
}

/// Whether a redirect leads to one written page: `new URL("/login", request.url)`, or a copy of
/// the address asked for whose path is written anew.
fn is_one_page(program: &Program<'_>, target: At) -> bool {
    let Some(module) = program.module(target.file) else {
        return false;
    };
    let tree = &module.tree;
    let node = module.bare(target.node);
    let is_written = |at: At| {
        let texts = Reader::new(program).read(at);
        texts.iter().all(|text| is_written_page(text))
    };
    if tree.is(node, "identifier") {
        let name = module.key_of(tree.text(node), node);
        let uses = name.map(|name| uses_of_name(program, target.file, name));
        let paths: Vec<Option<At>> = uses
            .iter()
            .flat_map(|found| &found.uses)
            .filter(|one| one.path == ["pathname"])
            .filter_map(|one| match one.act {
                Act::Written(value) => Some(value),
                _ => None,
            })
            .collect();
        if !paths.is_empty() {
            return paths.iter().all(|value| value.is_some_and(is_written));
        }
    }
    // `new URL("/login", request.url)`, by a name too.
    let made = match program.value(target) {
        Value::Code(made) if program.kind(made) == "new_expression" => Some(made),
        _ => None,
    };
    let page = made.and_then(|made| {
        let node = program
            .module(made.file)?
            .arguments(made.node)
            .first()
            .copied()?;
        Some(At {
            file: made.file,
            node,
        })
    });
    is_written(page.unwrap_or(target))
}

/// `/login?from=...`, with a setting in front or not: the page is written, whatever stands in
/// its query.
fn is_written_page(text: &[Piece<'_>]) -> bool {
    let rest = match text {
        [Piece::Setting { .. } | Piece::Origin, rest @ ..] => rest,
        all => all,
    };
    let mut written = String::new();
    for piece in rest {
        let Piece::Text(part) = piece else {
            return false;
        };
        written.push_str(part);
        if written.contains(['?', '#']) {
            return true;
        }
    }
    !written.is_empty()
}

/// An answer or a rewrite: below the addresses the branch around it asks for, or everywhere.
fn answers(module: &Module<'_>, answer: NodeId, does: &mut Does) {
    match asked_around(module, answer) {
        Some((patterns, _)) => does.below.extend(patterns),
        None => does.anything = true,
    }
}

/// The addresses the branches around an answer ask for, and whether it is those alone and not
/// all that start with one.
fn asked_around(module: &Module<'_>, answer: NodeId) -> Option<(Vec<Pattern>, bool)> {
    let tree = &module.tree;
    let mut node = answer;
    loop {
        let up = tree.parent(node);
        if up == node || is_function(tree.kind(up)) {
            return None;
        }
        let in_branch =
            tree.is(up, "if_statement") && tree.child(up, "consequence").is_some_and(|c| c == node);
        if in_branch {
            let found = tree
                .child(up, "condition")
                .and_then(|condition| asked(module, condition));
            if found.is_some() {
                return found;
            }
        }
        node = up;
    }
}

/// The addresses a condition asks for: `pathname === "/x"`, `pathname.startsWith("/x")` or
/// `["/x", "/y"].includes(pathname)`, alone or together with other conditions. The second part
/// says whether it is those alone.
fn asked(module: &Module<'_>, condition: NodeId) -> Option<(Vec<Pattern>, bool)> {
    let tree = &module.tree;
    let condition = module.bare(condition);
    let is_path = |node: NodeId| {
        let text = tree.text(module.bare(node));
        text == "pathname" || text.ends_with(".pathname")
    };
    let (literals, exact) = match tree.kind(condition) {
        "binary_expression" => {
            let operator = tree.text(tree.child(condition, "operator")?);
            let (left, right) = (
                tree.child(condition, "left")?,
                tree.child(condition, "right")?,
            );
            if operator == "&&" {
                return asked(module, left).or_else(|| asked(module, right));
            }
            if !matches!(operator, "===" | "==") || !is_path(left) {
                return None;
            }
            (vec![right], true)
        }
        "call_expression" => {
            let function = tree.child(condition, "function")?;
            let member = tree.text(tree.child(function, "property")?);
            let object = module.bare(tree.child(function, "object")?);
            let first = module.arguments(condition).first().copied()?;
            match member {
                "startsWith" if is_path(object) => (vec![first], false),
                "includes" if tree.is(object, "array") && is_path(first) => {
                    (tree.children(object).collect(), true)
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    if literals.is_empty() || !literals.iter().all(|l| tree.is(*l, "string")) {
        return None;
    }
    // `startsWith("/ping")` also takes `/pings`: an address nobody has beside the other one.
    // `startsWith("/api/v")` means `/api/v1`, so it opens what is above.
    let pattern = |literal: &NodeId| {
        let text = plain_key(tree.text(*literal));
        let last = text.rsplit('/').next().unwrap_or_default();
        let is_part = !exact
            && !last.is_empty()
            && (last.len() < 3 || !last.ends_with(|c: char| c.is_ascii_alphabetic()));
        let whole = if is_part {
            text.strip_suffix(last).unwrap_or(text)
        } else {
            text
        };
        let segments = whole.split('/');
        Pattern(
            segments
                .filter(|s| !s.is_empty())
                .map(|s| Part::Text(s.to_string()))
                .collect(),
        )
    };
    Some((literals.iter().map(pattern).collect(), exact))
}
