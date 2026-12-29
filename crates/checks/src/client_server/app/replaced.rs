//! The functions of the page that every request goes through, `fetch` and `XMLHttpRequest`, when
//! the app puts something of its own in their place.

use super::flow::{self, Reach, Start};
use super::hooks::{changes_of_request, keeps_the_request, results, Changes};
use super::request::{callee, is_fetch, split};
use super::slot::{setting, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_USES};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};

/// Whether the file puts something of its own in the place of the page's `fetch` or
/// `XMLHttpRequest`, or changes the latter for every request, that may send another request. A
/// function that hands on what it gets and gives back what it got changes nothing.
pub(super) fn replaces(program: &Program<'_>, file: FileId, name: &str) -> bool {
    let Some(module) = program.module(file) else {
        return false;
    };
    let tree = &module.tree;
    let here = |node| At { file, node };
    // `window`, `(window as any)` and `const page = window; page`.
    let is_page = |node| {
        matches!(program.value(here(node)), Value::Global(path)
            if matches!(path.as_slice(), ["window" | "globalThis" | "global" | "self"]))
    };
    let assigned = |node| {
        let mut node = node;
        while module.bare(tree.parent(node)) == module.bare(node) && tree.parent(node) != node {
            node = tree.parent(node);
        }
        let up = tree.parent(node);
        // `window.fetch === mine` has two sides too.
        let is_assignment = matches!(
            tree.kind(up),
            "assignment_expression" | "augmented_assignment_expression"
        );
        let value = tree
            .child(up, "right")
            .filter(|_| is_assignment && tree.child(up, "left") == Some(node));
        value.is_some_and(|node| !stands_in(program, &program.value(here(node)), name))
    };
    let member = module
        .members_called(name)
        .iter()
        .filter(|node| tree.child(**node, "object").is_some_and(is_page))
        .any(|node| assigned(*node));
    // `XMLHttpRequest.prototype.open = ...`.
    let of_all = |node: &NodeId| {
        tree.child(*node, "object").is_some_and(
            |o| matches!(program.value(here(o)), Value::Global(path) if path.last() == Some(&name)),
        ) && {
            let mut outer = tree.parent(*node);
            while module.bare(outer) == *node && tree.parent(outer) != outer {
                outer = tree.parent(outer);
            }
            assigned(outer)
        }
    };
    // `Object.defineProperty(window, "fetch", ...)`, `Object.assign(window, { fetch })` and
    // whatever else gets the page and the name.
    let defined = |call: &NodeId| {
        let on = tree
            .child(*call, "function")
            .map_or("", |f| tree.text(f))
            .split('.')
            .next();
        let arguments = module.arguments(*call);
        matches!(on, Some("Object" | "Reflect"))
            && arguments.first().is_some_and(|a| is_page(*a))
            && arguments.iter().skip(1).any(|a| {
                tree.subtree(*a).any(|n| {
                    matches!(
                        tree.kind(n),
                        "string" | "property_identifier" | "shorthand_property_identifier"
                    ) && plain_key(tree.text(n)) == name
                })
            })
    };
    member
        || module.members_called("prototype").iter().any(of_all)
        || module.undeclared(name).into_iter().any(assigned)
        || module.calls.iter().any(defined)
}

/// Whether requests go through `value` as they are: it is what it replaces, or a function that
/// calls that with everything it gets.
fn stands_in(program: &Program<'_>, value: &Value<'_>, name: &str) -> bool {
    if is_original(program, value) {
        return true;
    }
    let Value::Code(function) = value else {
        return false;
    };
    let Some(module) = program.module(function.file) else {
        return false;
    };
    let tree = &module.tree;
    if !is_function(tree.kind(function.node)) {
        return false;
    }
    let here = |node| At {
        file: function.file,
        node,
    };
    let inside = tree.span(function.node);
    let calls: Vec<At> = module
        .calls
        .iter()
        .map(|call| here(*call))
        .filter(|call| {
            let (from, to) = tree.span(call.node);
            inside.0 <= from && to <= inside.1 && calls_original(program, *call)
        })
        .collect();
    let list = tree
        .child(function.node, "parameters")
        .into_iter()
        .flat_map(|list| tree.children(list));
    let names: Vec<&str> = list
        .map(|p| {
            let pattern = tree.child(p, "pattern").unwrap_or(p);
            let name = tree.child(pattern, "left").unwrap_or(pattern);
            tree.text(name)
        })
        .collect();
    if calls.is_empty() || !calls.iter().all(|call| hands_on(program, *call, &names)) {
        return false;
    }
    let reach = Reach {
        everywhere: false,
        copies: true,
        steps: MAX_USES,
    };
    // `send.apply(this, arguments)`, and nothing else is done with them.
    let is_all = |node: &NodeId| tree.is(*node, "identifier") && tree.text(*node) == "arguments";
    let all_given = |call: &At| module.arguments(call.node).iter().any(is_all);
    let used = tree.subtree(function.node).filter(is_all).count();
    if used != calls.iter().filter(|call| all_given(call)).count() {
        return false;
    }
    // `(url) => old(url)` loses the options, and with them the method.
    let takes_all = names.len() > 1 || names.iter().any(|name| name.starts_with("..."));
    if name == "fetch" && !takes_all && !calls.iter().all(all_given) {
        return false;
    }
    let kept = (0..names.len()).all(|index| {
        let mut found = flow::uses(program, &[Start::Param(*function, index)], reach);
        found.uses.retain(
            |one| !matches!(one.act, flow::Act::Leaves(Some(call)) if calls.contains(&call)),
        );
        keeps_the_request(program, &found) && changes_of_request(&found) == Changes::default()
    });
    if !kept {
        return false;
    }
    let answers = flow::uses(
        program,
        &calls.iter().map(|c| Start::Made(*c)).collect::<Vec<_>>(),
        reach,
    );
    results(program, *function)
        .iter()
        .all(|at| calls.contains(at) || answers.places.get(at).is_some_and(Vec::is_empty))
}

/// The page's own function, under whatever name: `window.fetch`, `window.fetch.bind(window)`,
/// `XMLHttpRequest.prototype.open`.
fn is_original(program: &Program<'_>, value: &Value<'_>) -> bool {
    match value {
        Value::Global(path) => is_fetch(value) || path.contains(&"XMLHttpRequest"),
        Value::Code(call) => {
            let Some(module) = program.module(call.file) else {
                return false;
            };
            let tree = &module.tree;
            let bound = tree
                .child(call.node, "function")
                .filter(|f| {
                    tree.child(*f, "property")
                        .is_some_and(|p| tree.text(p) == "bind")
                })
                .and_then(|f| tree.child(f, "object"));
            bound.is_some_and(|node| {
                let value = program.value(At { node, ..*call });
                matches!(value, Value::Global(_)) && is_original(program, &value)
            })
        }
        _ => is_fetch(value),
    }
}

/// The expression a call calls, without `.call` and `.apply`, and which of the two it was.
fn called<'s>(program: &Program<'s>, call: At) -> Option<(At, &'s str)> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let callee = module.bare(tree.child(call.node, "function")?);
    let way = tree
        .child(callee, "property")
        .map(|p| tree.text(p))
        .filter(|p| matches!(*p, "call" | "apply"));
    let node = match way {
        Some(_) => module.bare(tree.child(callee, "object")?),
        None => callee,
    };
    Some((At { node, ..call }, way.unwrap_or_default()))
}

fn calls_original(program: &Program<'_>, call: At) -> bool {
    called(program, call).is_some_and(|(callee, _)| is_original(program, &program.value(callee)))
}

/// Whether a call gets exactly the parameters `names` of the function around it.
fn hands_on(program: &Program<'_>, call: At, names: &[&str]) -> bool {
    let (Some(module), Some((_, way))) = (program.module(call.file), called(program, call)) else {
        return false;
    };
    let tree = &module.tree;
    let given: Vec<&str> = module
        .arguments(call.node)
        .into_iter()
        .map(|a| tree.text(module.bare(a)))
        .collect();
    match (way, given.as_slice()) {
        ("apply", [_, "arguments"]) => true,
        ("apply", [_, all]) => {
            let listed = names.join(", ");
            names == [format!("...{all}")] || *all == format!("[{listed}]")
        }
        ("apply", _) => false,
        ("call", [_, rest @ ..]) => rest == names,
        (_, all) => all == names,
    }
}

/// Whether the file is a service worker that may send another request than the page made:
/// `event.respondWith(fetch(new Request(...)))`. One that only sends the request of the event,
/// or a file by its written name, changes nothing.
pub(super) fn answers_for_the_page(program: &Program<'_>, file: FileId) -> bool {
    let Some(module) = program.module(file) else {
        return false;
    };
    let tree = &module.tree;
    let first = |call: &NodeId| module.arguments(*call).first().map(|a| module.bare(*a));
    let called = |call: &NodeId| tree.child(*call, "function").map_or("", |f| tree.text(f));
    let listens = module.calls.iter().any(|call| {
        matches!(called(call), "addEventListener" | "self.addEventListener")
            && first(call).is_some_and(|a| plain_key(tree.text(a)) == "fetch")
    });
    // `self.onfetch = (event) => ...`.
    let is_set = |node: &NodeId| {
        let up = tree.parent(*node);
        tree.is(up, "assignment_expression") && tree.child(up, "left") == Some(*node)
    };
    let listens = listens
        || module.members_called("onfetch").iter().any(is_set)
        || module.undeclared("onfetch").iter().any(is_set);
    let sends_it = |call: &NodeId| {
        let keeps = |options: NodeId| {
            ["method", "body"].iter().all(|key| {
                let options = At {
                    file,
                    node: options,
                };
                matches!(setting(program, options, key), Slot::Absent)
            })
        };
        let options = module.arguments(*call).get(1).copied();
        first(call).is_some_and(|node| {
            tree.is(node, "string") || is_request_of_the_page(program, At { file, node })
        }) && options.is_none_or(keeps)
    };
    listens
        && module
            .calls
            .iter()
            .any(|call| called(call) == "fetch" && !sends_it(call))
}

/// `event.request`, a name for it, or a clone of it.
fn is_request_of_the_page(program: &Program<'_>, at: At) -> bool {
    let mut at = at;
    for _ in 0..MAX_FOLLOW {
        match program.value(at) {
            Value::Param(_, param) => {
                return param.path.last() == Some(&"request")
                    || (param.path.is_empty() && program.text(at) == "request");
            }
            Value::Code(made) => {
                let cloned = callee(program, made)
                    .and_then(|c| split(program, c))
                    .filter(|(_, method)| *method == "clone");
                match cloned {
                    Some((object, _)) => at = object,
                    None => return false,
                }
            }
            _ => return false,
        }
    }
    false
}
