//! What Python code does when a setting is missing, as far as the place that reads it shows it.

use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::ends_shared::holds_word;
use crate::extract::python_program::{is_function, PythonProgram, Star};
use crate::setting_ends::form::Need;
use crate::setting_ends::loading::is_start;

/// What the value `node` says that is taken when the setting is missing: nothing, or a value to go
/// on with.
pub(super) fn need_of_value(tree: &Syntax<'_>, node: NodeId) -> Need {
    let is_nothing = tree.is(node, "none") || matches!(tree.text(node), "\"\"" | "''" | "b\"\"");
    match is_nothing {
        true => Need::Needed,
        false => Need::CanDoWithout,
    }
}

/// What the default of `call` says: `default=..`, or the argument at `position`.
pub(super) fn default_of(program: &PythonProgram<'_>, call: At, position: usize) -> Option<Need> {
    let given = program.arguments(call);
    let is_plain = |star| star == Star::None;
    let named = given.iter().find(|a| a.name == Some("default"));
    let by_place = given
        .iter()
        .filter(|a| a.name.is_none() && is_plain(a.star))
        .nth(position);
    let node = named.or(by_place)?.value;
    Some(need_of_value(program.tree(call.file)?, node))
}

/// Whether `node` ends the program or the function with an error.
fn stops(tree: &Syntax<'_>, node: NodeId) -> bool {
    match tree.kind(node) {
        "raise_statement" => true,
        "call" => tree.child(node, "function").is_some_and(|f| {
            matches!(
                tree.text(f),
                "exit" | "quit" | "sys.exit" | "os._exit" | "os.abort"
            )
        }),
        _ => false,
    }
}

/// Whether anything in a function ends it with an error.
pub(super) fn stops_in(program: &PythonProgram<'_>, function: At) -> bool {
    program.tree(function.file).is_some_and(|tree| {
        let mut inside = tree.subtree_without(function.node, is_function);
        inside.any(|node| stops(tree, node))
    })
}

/// Whether the code at `at` runs in any case when its file is loaded: it stands in no function, no
/// `if`, no loop and no `try`.
pub(super) fn at_start(program: &PythonProgram<'_>, at: At) -> bool {
    let tree = program.tree(at.file);
    tree.is_some_and(|tree| always_runs(tree, at.node))
}

/// Whether the `import` at `at` runs each time the program starts. An `except ImportError` around it
/// only looks for the module in another place, and `main` is the start.
pub(super) fn is_loaded_at_start(program: &PythonProgram<'_>, at: At) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return false;
    };
    let mut node = at.node;
    let mut up = tree.parent(node);
    while up != node {
        let is_left_out = match tree.kind(up) {
            "if_statement" => {
                let condition = tree.child(up, "condition").map_or("", |c| tree.text(c));
                !condition.contains("__name__") && tree.child(up, "condition") != Some(node)
            }
            "try_statement" => {
                let mut handlers = tree
                    .children(up)
                    .filter(|n| tree.is(*n, "except_clause") && takes_missing(tree, *n));
                tree.child(up, "body") == Some(node) && handlers.next().is_some()
            }
            "for_statement" | "while_statement" | "match_statement" => true,
            kind if is_function(kind) => {
                let name = tree.child(up, "name").map_or("", |n| tree.text(n));
                !is_start(name)
            }
            _ => false,
        };
        if is_left_out {
            return false;
        }
        node = up;
        up = tree.parent(node);
    }
    true
}

fn always_runs(tree: &Syntax<'_>, from: NodeId) -> bool {
    let mut node = from;
    let mut up = tree.parent(node);
    while up != node {
        // The first question of an `if` is always asked.
        let is_asked = tree.is(up, "if_statement") && tree.child(up, "condition") == Some(node);
        let may_be_left_out = matches!(
            tree.kind(up),
            "if_statement"
                | "elif_clause"
                | "else_clause"
                | "for_statement"
                | "while_statement"
                | "try_statement"
                | "conditional_expression"
                | "match_statement"
        );
        if is_function(tree.kind(up)) || (may_be_left_out && !is_asked) {
            return false;
        }
        node = up;
        up = tree.parent(node);
    }
    true
}

/// What happens without the setting that is read at `at`. `known` is what the read itself says.
pub(super) fn need_at(program: &PythonProgram<'_>, at: At, known: Option<Need>) -> Need {
    let known = known.unwrap_or(Need::Needed);
    let Some(tree) = program.tree(at.file) else {
        return known;
    };
    match need_in(tree, at.node, known) {
        (Need::Must, node) if always_runs(tree, node) => Need::ToStart,
        (need, _) => need,
    }
}

/// The same, and the code that stops.
fn need_in(tree: &Syntax<'_>, from: NodeId, known: Need) -> (Need, NodeId) {
    if known == Need::CanDoWithout {
        return (known, from);
    }
    let mut node = from;
    let mut up = tree.parent(node);
    // Whether the code asks for what is missing, and whether something else can take its place.
    let (mut is_not, mut has_other) = (false, false);
    while up != node {
        match tree.kind(up) {
            // `.strip()`, `int(..)` and the like go on with the same value.
            "attribute" | "call" | "argument_list" | "parenthesized_expression" => {}
            "boolean_operator" => {
                let is = |field| tree.child(up, field).map(|n| (n, tree.text(n)));
                let is_or = is("operator").is_some_and(|(_, sign)| sign == "or");
                let is_left = is("left").is_some_and(|(left, _)| left == node);
                let other = is("right").map_or(Need::Needed, |(r, _)| need_of_value(tree, r));
                // `not a or not b` stops for each of them.
                let is_either = is_or && !is_not && other == Need::CanDoWithout;
                if is_either && is_left && !is_asked(tree, up) {
                    return (other, from);
                }
                has_other |= is_either;
            }
            "not_operator" => is_not = !is_not,
            "comparison_operator" => {
                let asks = [" is None", " == ''", " == \"\""];
                is_not ^= asks.iter().any(|sign| tree.text(up).ends_with(sign));
            }
            // One of two is enough.
            "if_statement" | "elif_clause" | "assert_statement" | "assignment"
                if has_other && known < Need::Must =>
            {
                return (known, from);
            }
            "if_statement" | "elif_clause" if tree.child(up, "condition") == Some(node) => {
                return (if_without(tree, up), up);
            }
            "conditional_expression" | "while_statement" => return (Need::CanDoWithout, from),
            "assert_statement" => return (Need::Must, up),
            "assignment" if tree.child(up, "right") == Some(node) => {
                let name = tree.child(up, "left").map_or("", |n| tree.text(n));
                return match (known, checked_later(tree, up, name)) {
                    (Need::Must, _) | (_, None) => (tried(tree, up, known), from),
                    (_, Some(check)) => (Need::Must, check),
                };
            }
            _ => return (tried(tree, up, known), from),
        }
        node = up;
        up = tree.parent(node);
    }
    (known, from)
}

/// Whether the expression at `node` is what an `assert` or an `if` asks for.
fn is_asked(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut node = node;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" | "not_operator" | "boolean_operator" if up != node => {
                node = up;
            }
            "assert_statement" => return true,
            "if_statement" | "elif_clause" => return tree.child(up, "condition") == Some(node),
            _ => return false,
        }
    }
}

/// What an `if` that looks at the setting says: it stops the program, or something is switched.
fn if_without(tree: &Syntax<'_>, statement: NodeId) -> Need {
    let condition = tree.child(statement, "condition");
    // `if in_production and not KEY` asks for more than the setting, and with `not (KEY or TOKEN)`
    // one of two is enough.
    if condition.is_some_and(|c| {
        let text = tree.text(c);
        let is_either = text.contains("not (") && text.contains(" or ");
        text.contains(" and ") || is_either || text.contains("any(")
    }) {
        return Need::Needed;
    }
    let body = tree.child(statement, "consequence");
    let ends = body.is_some_and(|body| tree.subtree(body).any(|n| stops(tree, n)));
    match ends {
        true => Need::Must,
        false => Need::CanDoWithout,
    }
}

/// Whether an `except` takes the error of a missing setting, and not only that of a missing module.
fn takes_missing(tree: &Syntax<'_>, clause: NodeId) -> bool {
    let head = tree.text(clause).split(':').next().unwrap_or_default();
    !(head.contains("ImportError") || head.contains("ModuleNotFoundError")) || head.contains(',')
}

/// Whether the code goes on when the read fails: it stands in a `try`, or in an `if` that asks for
/// the setting first.
fn tried(tree: &Syntax<'_>, from: NodeId, known: Need) -> Need {
    if known != Need::Must {
        return known;
    }
    let mut node = from;
    let mut up = tree.parent(node);
    while up != node && !is_function(tree.kind(up)) {
        let is_guarded = match tree.kind(up) {
            "try_statement" => {
                let mut handlers = tree
                    .children(up)
                    .filter(|n| tree.is(*n, "except_clause") && takes_missing(tree, *n));
                tree.child(up, "body") == Some(node)
                    && handlers.any(|h| !tree.subtree(h).any(|n| stops(tree, n)))
            }
            "if_statement" => {
                let condition = tree.child(up, "condition");
                condition.is_some_and(|c| {
                    c != node
                        && ["environ", "getenv"]
                            .iter()
                            .any(|e| tree.text(c).contains(e))
                })
            }
            _ => false,
        };
        if is_guarded {
            return Need::CanDoWithout;
        }
        node = up;
        up = tree.parent(node);
    }
    known
}

/// The code beside `assignment` that stops when `name` is empty: `if not name: raise ..`.
fn checked_later(tree: &Syntax<'_>, assignment: NodeId, name: &str) -> Option<NodeId> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let scope = tree.scope(assignment);
    let is_stop = |node: &NodeId| match tree.kind(*node) {
        "if_statement" => {
            let condition = tree.child(*node, "condition").map_or("", |c| tree.text(c));
            let asks = ["not ", " is None", "== \"\"", "== ''"];
            asks.iter().any(|sign| condition.contains(sign))
                && holds_word(condition, name, &['_'])
                && if_without(tree, *node) == Need::Must
        }
        "assert_statement" => tree.children(*node).next().is_some_and(|c| {
            let text = tree.text(c);
            let is_either = text.contains(" or ") || text.contains("any(");
            holds_word(text, name, &['_']) && !is_either
        }),
        _ => false,
    };
    let (start, _) = tree.span(assignment);
    let mut after = tree
        .subtree_without(scope, is_function)
        .filter(|n| tree.span(*n).0 > start);
    after.find(is_stop)
}
