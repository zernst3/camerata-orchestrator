//! Whether the code can do without a field it reads, from what is done with the value.

use super::reads::MAX_FUNCTIONS;
use super::roles::parameter_name;
use super::too_late::{is_one_or_other, is_too_late};
use super::types;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::tool_ends::form::Need;

/// Enclosing expressions looked at for what is done with one value.
const MAX_UP: usize = 60;

/// What a missing value has become on its way through the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Converted {
    /// `Number(value)`: not a number, so `||` puts a default in its place and `??` does not.
    Number,
    /// `String(value)`: the text "undefined", which no default replaces.
    Text,
}

/// How much the code at `at` needs the field `key` it reads there. `None` when the value only
/// gets a name, whose uses speak for themselves, or is only written to a log.
pub(super) fn need(program: &Program<'_>, at: At, key: &str) -> Option<Need> {
    if may_be_missing(program, at, key, MAX_FUNCTIONS) {
        return Some(Need::Copes);
    }
    let found = by_use(program, at, None, MAX_FUNCTIONS)?;
    let is_late = || program.module(at.file).is_some_and(|m| is_too_late(m, at));
    Some(match found {
        Need::Copes if is_late() => Need::HandedOn,
        found => found,
    })
}

/// Whether a default or a type at the place the value comes in says that it may be missing.
fn may_be_missing(program: &Program<'_>, at: At, key: &str, left: usize) -> bool {
    let (Some(module), Some(left)) = (program.module(at.file), left.checked_sub(1)) else {
        return false;
    };
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node: module.bare(node),
    };
    match tree.kind(at.node) {
        "member_expression" | "subscript_expression" => tree
            .child(at.node, "object")
            .is_some_and(|object| may_be_missing(program, here(object), key, left)),
        "identifier" | "shorthand_property_identifier" => {
            if types::may_be_missing(program, at, key) {
                return true;
            }
            let name = tree.text(at.node);
            let binding = module
                .key_of(name, at.node)
                .and_then(|name| module.binding_at(name));
            match binding {
                Some(Binding::Param(param)) => param.default.is_some(),
                Some(Binding::Value(value)) => {
                    matches!(
                        tree.kind(module.bare(*value)),
                        "member_expression" | "subscript_expression" | "identifier"
                    ) && may_be_missing(program, here(*value), key, left)
                }
                Some(Binding::Taken { from, .. }) => {
                    has_default(program, at.file, *from, name)
                        || (tree.is(module.bare(*from), "identifier")
                            && may_be_missing(program, here(*from), key, left))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// `const { name = 1 } = from`.
pub(super) fn has_default(program: &Program<'_>, file: FileId, from: NodeId, name: &str) -> bool {
    let Some(tree) = program.module(file).map(|m| &m.tree) else {
        return false;
    };
    let Some(pattern) = tree.child(tree.parent(from), "name") else {
        return false;
    };
    tree.subtree(pattern).any(|n| {
        matches!(
            tree.kind(n),
            "object_assignment_pattern" | "assignment_pattern"
        ) && tree.child(n, "left").is_some_and(|l| tree.text(l) == name)
    })
}

/// How much the code needs a value, from what is done with it at one place. `converted`: what it
/// has become before.
fn by_use(
    program: &Program<'_>,
    at: At,
    converted: Option<Converted>,
    left: usize,
) -> Option<Need> {
    let found = goes_on(program, at, converted, left)?;
    if found == Need::Copes {
        return Some(found);
    }
    let behind = behind_comparison(program, program.module(at.file)?, at);
    Some(behind.map_or(found, |behind| behind.min(found)))
}

fn goes_on(
    program: &Program<'_>,
    at: At,
    mut converted: Option<Converted>,
    left: usize,
) -> Option<Need> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let mut node = at.node;
    // Whether the value itself is asked for, and whether the answer is turned round.
    let mut is_tested = false;
    let mut is_missing = false;
    // Whether it was held against another value: a missing one is not larger and not smaller.
    let mut is_compared = false;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node {
            break;
        }
        let field = tree.field(node);
        // The code asks whether it is there. A converted text always is.
        let asked = match converted {
            // Without another way nothing is done, and nobody can tell whether that is right.
            _ if is_compared => Need::HandedOn,
            Some(Converted::Text) => Need::HandedOn,
            _ => Need::Copes,
        };
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression" => {}
            "unary_expression" => match tree.child(up, "operator").map(|o| tree.text(o)) {
                Some("!") => {
                    is_tested = true;
                    is_missing = !is_missing;
                }
                Some("typeof") => is_tested = true,
                // Taken away, or thrown away.
                Some("delete" | "void") => return None,
                Some("+" | "-") => converted = Some(Converted::Number),
                _ => return Some(Need::Needed),
            },
            "if_statement" if field == "condition" => {
                let throws = |field| {
                    tree.child(up, field)
                        .is_some_and(|then| always_throws(program, at.file, then))
                };
                let fails = (is_missing && throws("consequence"))
                    || (is_compared && !is_missing && throws("alternative"));
                let has_other = is_compared && tree.child(up, "alternative").is_some();
                return Some(match (fails, has_other) {
                    (true, _) => Need::Needed,
                    (_, true) => Need::Compared,
                    _ => asked,
                });
            }
            "while_statement" | "do_statement" => return Some(asked),
            "ternary_expression" if field == "condition" => {
                return Some(if is_compared { Need::Compared } else { asked });
            }
            "ternary_expression" => {}
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "&&" | "||" if is_missing || is_compared => {}
                    "??" if field == "left" && converted.is_some() => return Some(Need::HandedOn),
                    "??" | "||" | "&&" if field == "left" => return Some(asked),
                    "??" | "||" | "&&" => {}
                    _ if is_compared => return Some(asked),
                    "===" | "==" | "!==" | "!=" => {
                        let other = if field == "left" { "right" } else { "left" };
                        let nothing = tree
                            .child(up, other)
                            .is_some_and(|o| matches!(tree.text(o), "undefined" | "null"));
                        if nothing && converted.is_none() {
                            is_tested = true;
                            is_missing = operator.starts_with('=');
                        } else if is_tested {
                            is_missing = operator.starts_with('!');
                        } else {
                            return Some(Need::HandedOn);
                        }
                    }
                    "<" | ">" | "<=" | ">=" => {
                        is_tested = true;
                        is_compared = true;
                    }
                    "-" | "*" | "/" | "%" | "**" => converted = Some(Converted::Number),
                    "+" => converted = Some(Converted::Text),
                    "in" | "instanceof" => return Some(Need::Copes),
                    _ => return Some(Need::Needed),
                }
            }
            _ if is_tested => return Some(asked),
            "member_expression" | "subscript_expression" if field == "object" => {
                let is_asked = tree.child(up, "optional_chain").is_some();
                return Some(if is_asked { Need::Copes } else { Need::Needed });
            }
            "template_substitution" => return Some(Need::Taken),
            "call_expression" | "new_expression" => return Some(Need::Needed),
            "for_in_statement" if field == "right" => return Some(Need::Needed),
            // `args.limit ??= 10`.
            "augmented_assignment_expression" if field == "left" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                let copes = matches!(operator, "||=" | "??=" | "&&=");
                return Some(if copes { Need::Copes } else { Need::HandedOn });
            }
            "variable_declarator" => {
                let name = tree.child(up, "name")?;
                if !tree.is(name, "identifier") {
                    return Some(Need::Needed);
                }
                if converted.is_some() && field == "value" {
                    return Some(by_name(program, here(name), None, converted, left));
                }
                // `let id = args.id; if (!id) id = args.code`: no use says which one it is.
                let key = module.key_of(tree.text(name), name);
                let is_open =
                    field == "value" && key.is_some_and(|key| is_one_or_other(module, key));
                return is_open.then_some(Need::Copes);
            }
            "arguments" => {
                let index = tree.children(up).position(|a| a == node)?;
                let call = here(tree.parent(up));
                match as_argument(program, call, index, converted, left) {
                    Goes::On(now) => {
                        converted = Some(now);
                        node = call.node;
                        continue;
                    }
                    Goes::Into(need) => return need,
                }
            }
            _ => return Some(ends(converted)),
        }
        node = up;
    }
    Some(match (is_tested, is_compared) {
        (_, true) => Need::HandedOn,
        (true, _) => Need::Copes,
        _ => ends(converted),
    })
}

/// A value that goes where nothing more is known of it. A number made from nothing is a fault
/// wherever it goes.
fn ends(converted: Option<Converted>) -> Need {
    match converted {
        Some(Converted::Number) => Need::Needed,
        Some(Converted::Text) => Need::Taken,
        None => Need::HandedOn,
    }
}

/// How much the uses of the name at `name` need its value. The name of a parameter stands outside
/// the scope its function opens.
fn by_name(
    program: &Program<'_>,
    name: At,
    parameter_of: Option<NodeId>,
    converted: Option<Converted>,
    left: usize,
) -> Need {
    let (Some(module), Some(left)) = (program.module(name.file), left.checked_sub(1)) else {
        return ends(converted);
    };
    let text = module.tree.text(name.node);
    let key = module
        .key_of(text, name.node)
        .or(parameter_of.map(|function| (function, text)));
    let uses = key.map_or(&[][..], |key| module.places_of(key)).iter();
    let needs: Vec<Need> = uses
        .filter(|node| **node != name.node)
        .filter_map(|node| {
            by_use(
                program,
                At {
                    node: *node,
                    ..name
                },
                converted,
                left,
            )
        })
        .collect();
    if needs.is_empty() || needs.contains(&Need::Copes) {
        return Need::Copes;
    }
    needs.into_iter().max().unwrap_or(Need::HandedOn)
}

/// The need of a value at a place that runs only when a comparison of the same value holds.
/// `limit > 0 ? limit : 10` takes the other way without it. With no other way nothing is done, and
/// nobody can tell whether that is right.
fn behind_comparison(program: &Program<'_>, module: &Module<'_>, at: At) -> Option<Need> {
    let tree = &module.tree;
    let value = tree.text(at.node);
    let mut node = at.node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        let field = tree.field(node);
        let (condition, need) = match tree.kind(up) {
            "if_statement" | "ternary_expression" if field == "consequence" => {
                let need = match tree.child(up, "alternative") {
                    Some(other) if always_throws(program, at.file, other) => Need::Needed,
                    Some(_) => Need::Compared,
                    None => Need::HandedOn,
                };
                (tree.child(up, "condition"), need)
            }
            "binary_expression" if field == "right" => {
                let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("&&");
                (tree.child(up, "left").filter(|_| is_and), Need::HandedOn)
            }
            _ => (None, Need::HandedOn),
        };
        if condition.is_some_and(|c| compares(module, c, value, MAX_FUNCTIONS)) {
            return Some(need);
        }
        if up == node || is_function(tree.kind(up)) {
            return None;
        }
        node = up;
    }
    None
}

/// Whether the condition holds only when `value` is larger or smaller than something.
fn compares(module: &Module<'_>, condition: NodeId, value: &str, left: usize) -> bool {
    let tree = &module.tree;
    let condition = module.bare(condition);
    let Some(left) = left
        .checked_sub(1)
        .filter(|_| tree.is(condition, "binary_expression"))
    else {
        return false;
    };
    let mut sides = ["left", "right"]
        .into_iter()
        .filter_map(|field| tree.child(condition, field));
    match tree
        .child(condition, "operator")
        .map_or("", |o| tree.text(o))
    {
        "&&" => sides.any(|side| compares(module, side, value, left)),
        "<" | ">" | "<=" | ">=" => sides.any(|side| {
            let side = module.bare(side);
            let inner = conversion(tree.child(side, "function").map_or("", |f| tree.text(f)), 0)
                .and_then(|_| module.arguments(side).first().copied());
            tree.text(module.bare(inner.unwrap_or(side))) == value
        }),
        _ => false,
    }
}

fn always_throws(program: &Program<'_>, file: FileId, then: NodeId) -> bool {
    let Some(tree) = program.module(file).map(|m| &m.tree) else {
        return false;
    };
    let then = match tree.is(then, "else_clause") {
        true => tree.children(then).next().unwrap_or(then),
        false => then,
    };
    let last = if tree.is(then, "statement_block") {
        tree.children(then).last()
    } else {
        Some(then)
    };
    last.is_some_and(|n| tree.is(n, "throw_statement"))
}

/// Where a value goes as an argument.
enum Goes {
    /// Out of the call again, as this.
    On(Converted),
    /// Into the function, which needs it so much.
    Into(Option<Need>),
}

/// What a function of the language makes of its argument `index`.
fn conversion(callee: &str, index: usize) -> Option<Converted> {
    match callee {
        "Number" | "parseInt" | "parseFloat" | "Number.parseInt" | "Number.parseFloat"
            if index == 0 =>
        {
            Some(Converted::Number)
        }
        "String" if index == 0 => Some(Converted::Text),
        _ => callee.starts_with("Math.").then_some(Converted::Number),
    }
}

/// The need of a value that is argument `index` of a call.
fn as_argument(
    program: &Program<'_>,
    call: At,
    index: usize,
    converted: Option<Converted>,
    left: usize,
) -> Goes {
    let Some(module) = program.module(call.file) else {
        return Goes::Into(None);
    };
    let tree = &module.tree;
    if let Some(function) = program.callee(call) {
        let need = by_parameter(program, function, index, converted, left);
        // A default stands in for nothing, not for what was made of it.
        let is_open = need == Need::Copes && converted.is_some();
        return Goes::Into(Some(if is_open { Need::HandedOn } else { need }));
    }
    let callee = tree
        .child(call.node, "function")
        .or_else(|| tree.child(call.node, "constructor"));
    let Some(callee) = callee.map(|callee| tree.text(callee)) else {
        return Goes::Into(None);
    };
    let last = callee.rsplit('.').next().unwrap_or_default();
    if is_log(callee) {
        return Goes::Into(None);
    }
    if let Some(now) = conversion(callee, index) {
        return Goes::On(now);
    }
    Goes::Into(Some(match last {
        "Boolean" | "isArray" | "isNaN" | "isInteger" | "isSafeInteger" | "isFinite" => Need::Copes,
        "push" | "stringify" | "unshift" => ends(converted),
        // `["web", "own"].includes(args.kind)` is `===` for several. In a text, `undefined` would
        // be looked for as a word.
        "has" => Need::HandedOn,
        "includes" | "indexOf" if is_of_a_list(program, module, call) => Need::HandedOn,
        _ if index == 0 && converted.is_none() => Need::Taken,
        _ => ends(converted),
    }))
}

/// Whether the method that is called at `call` is one of a list that the code shows.
fn is_of_a_list(program: &Program<'_>, module: &Module<'_>, call: At) -> bool {
    let callee = module.tree.child(call.node, "function");
    let on = callee.and_then(|callee| module.tree.child(module.bare(callee), "object"));
    let list = on.map(|on| {
        program.value(At {
            node: module.bare(on),
            ..call
        })
    });
    matches!(list, Some(Value::Code(list)) if program.kind(list) == "array")
}

/// Whether a callee, as written, only writes something down.
pub(super) fn is_log(callee: &str) -> bool {
    let mut parts = callee.rsplit('.');
    let last = parts.next().unwrap_or_default();
    parts.next().is_some() && matches!(last, "log" | "info" | "debug" | "warn" | "error" | "trace")
}

/// Whether a callee, as written, makes a sum of what it gets: `createHash("sha256").update`. No
/// field can be taken out of that again.
pub(super) fn is_hash(callee: &str) -> bool {
    let on = callee.strip_suffix(".update").unwrap_or_default();
    let maker = on.rsplit_once('(').map_or("", |(maker, _)| maker);
    let maker = maker.rsplit('.').next().unwrap_or_default();
    matches!(maker, "createHash" | "createHmac")
}

/// How much a function of the repository needs what its parameter `index` gets.
fn by_parameter(
    program: &Program<'_>,
    function: At,
    index: usize,
    converted: Option<Converted>,
    left: usize,
) -> Need {
    let Some(module) = program.module(function.file) else {
        return Need::HandedOn;
    };
    let tree = &module.tree;
    let Some((written, name)) = parameter_name(module, function.node, index) else {
        // The function takes no such argument.
        return Need::Copes;
    };
    if matches!(
        tree.kind(written),
        "optional_parameter" | "assignment_pattern"
    ) || tree.child(written, "value").is_some()
    {
        return Need::Copes;
    }
    if let Some(said) = tree.child(written, "type") {
        let may_be_nothing = tree
            .text(said)
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| matches!(word, "undefined" | "null" | "any" | "unknown"));
        if !may_be_nothing {
            return Need::Needed;
        }
    }
    match tree.kind(name) {
        "identifier" if left > 1 => {}
        "object_pattern" | "array_pattern" => return Need::Needed,
        _ => return Need::HandedOn,
    }
    let name = At {
        node: name,
        ..function
    };
    by_name(program, name, Some(function.node), converted, left)
}
