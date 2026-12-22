//! The functions of the page that every request goes through, `fetch` and `XMLHttpRequest`, when
//! the app puts something of its own in their place.

use super::flow::{self, Reach, Start};
use super::hooks::{changes_of_request, keeps_the_request, results, Changes};
use super::request::is_fetch;
use crate::client_server::limits::MAX_USES;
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
    let is_page = |node| matches!(tree.text(node), "window" | "globalThis" | "global" | "self");
    let assigned = |node| {
        let up = tree.parent(node);
        let value = tree
            .child(up, "right")
            .filter(|_| tree.child(up, "left") == Some(node));
        value.is_some_and(|node| !stands_in(program, &program.value(At { file, node })))
    };
    let member = module
        .members_called(name)
        .iter()
        .filter(|node| tree.child(**node, "object").is_some_and(is_page))
        .any(|node| assigned(*node));
    // `XMLHttpRequest.prototype.open = ...`.
    let of_all = |node: &NodeId| {
        tree.child(*node, "object")
            .is_some_and(|o| tree.text(o).ends_with(name))
            && assigned(tree.parent(*node))
    };
    // `Object.defineProperty(window, "fetch", ...)` and `Object.assign(window, { fetch })`.
    let defined = |call: &NodeId| {
        let writes = tree
            .child(*call, "function")
            .is_some_and(|f| matches!(tree.text(f), "Object.defineProperty" | "Object.assign"));
        writes
            && module.arguments(*call).first().is_some_and(|a| is_page(*a))
            && tree.text(*call).contains(name)
    };
    member
        || module.members_called("prototype").iter().any(of_all)
        || module.undeclared(name).into_iter().any(assigned)
        || module.calls.iter().any(defined)
}

/// Whether requests go through `value` as they are: it is what it replaces, or a function that
/// calls that with everything it gets.
fn stands_in(program: &Program<'_>, value: &Value<'_>) -> bool {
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
        itself: false,
        steps: MAX_USES,
    };
    // `send.apply(this, arguments)`, and nothing else is done with them.
    let is_all = |node: &NodeId| tree.is(*node, "identifier") && tree.text(*node) == "arguments";
    let all_given = |call: &At| module.arguments(call.node).iter().any(is_all);
    let used = tree.subtree(function.node).filter(is_all).count();
    if used != calls.iter().filter(|call| all_given(call)).count() {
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

/// Whether the file is a service worker that sends another request than the page made:
/// `event.respondWith(fetch(new Request(...)))`.
pub(super) fn answers_for_the_page(program: &Program<'_>, file: FileId) -> bool {
    let Some(module) = program.module(file) else {
        return false;
    };
    let tree = &module.tree;
    let first = |call: &NodeId| module.arguments(*call).first().map(|a| tree.text(*a));
    let called = |call: &NodeId| tree.child(*call, "function").map_or("", |f| tree.text(f));
    let listens = module.calls.iter().any(|call| {
        called(call).ends_with("addEventListener")
            && first(call).is_some_and(|a| plain_key(a) == "fetch")
    });
    listens
        && module.calls.iter().any(|call| {
            called(call) == "fetch" && first(call).is_some_and(|a| a.starts_with("new Request("))
        })
}
