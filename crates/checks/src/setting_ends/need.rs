//! Whether the code can do without a setting, from what it does with the value.

use super::form::Need;
use crate::client_server::limits::{MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::{is_function, Export, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program};

/// Options that a library can do without: it then uses its own value or switches itself off.
const MAY_BE_LEFT_OUT: [&str; 16] = [
    "baseURL",
    "baseUrl",
    "debug",
    "dsn",
    "enabled",
    "environment",
    "level",
    "logLevel",
    "org",
    "organization",
    "project",
    "proxy",
    "region",
    "release",
    "timeout",
    "version",
];

/// Calls that hand on what they get in another form.
const CONVERTS: [&str; 7] = [
    "BigInt",
    "JSON.parse",
    "Number",
    "Number.parseInt",
    "String",
    "parseFloat",
    "parseInt",
];

/// What the code does with the value at `node`. `names` is how many names may still be followed.
pub(super) fn need(program: &Program<'_>, file: FileId, node: NodeId, names: usize) -> Need {
    let Some(module) = program.module(file) else {
        return Need::NotShown;
    };
    let tree = &module.tree;
    let mut at = node;
    let mut tested = false;
    // The key of an options object the value was put under.
    let mut key = tree
        .is(node, "shorthand_property_identifier")
        .then(|| tree.text(node));
    let open = |tested| {
        if tested {
            Need::Optional
        } else {
            Need::NotShown
        }
    };
    for _ in 0..MAX_SCOPES {
        let up = tree.parent(at);
        if up == at {
            return open(tested);
        }
        let is = |field| tree.child(up, field) == Some(at);
        match tree.kind(up) {
            "non_null_expression" => return Need::Needed,
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "type_assertion"
            | "await_expression" => {}
            "unary_expression" => match operator(module, up) {
                "!" => tested = true,
                "+" | "-" => return Need::Needed,
                _ => return Need::Optional,
            },
            "binary_expression" => match operator(module, up) {
                "||" | "&&" | "??" if tested => {}
                "||" | "??" => {
                    let stops =
                        is("left") && tree.child(up, "right").is_some_and(|r| stops(module, r));
                    return if stops { Need::Needed } else { Need::Optional };
                }
                "&&" if is("left") => return Need::Optional,
                "&&" => {}
                "+" => return Need::Needed,
                _ => tested = true,
            },
            "if_statement" if is("condition") => {
                let guards = ["consequence", "alternative"]
                    .iter()
                    .filter_map(|f| tree.child(up, f))
                    .any(|branch| stops(module, branch));
                return if guards { Need::Needed } else { Need::Optional };
            }
            "ternary_expression" if is("condition") => return Need::Optional,
            "ternary_expression" => {}
            "while_statement" | "do_statement" | "switch_statement" => return Need::Optional,
            "member_expression" | "subscript_expression" if is("object") => {
                let end = tree.span(at).1;
                let is_optional = tree
                    .between(end, tree.span(up).1)
                    .trim_start()
                    .starts_with("?.");
                return if is_optional || tested {
                    Need::Optional
                } else {
                    Need::Needed
                };
            }
            "template_substitution" if !tested => return Need::Needed,
            "pair" if is("value") => key = tree.child(up, "key").map(|k| plain_key(tree.text(k))),
            "object" => {}
            "arguments" => {
                let call = tree.parent(up);
                let name = tree.child(call, "function").map_or("", |f| tree.text(f));
                if name == "Boolean" {
                    return Need::Optional;
                }
                if !CONVERTS.contains(&name) {
                    return if tested {
                        Need::Optional
                    } else {
                        handed_on(program, At { file, node: call }, name, key)
                    };
                }
                at = call;
                continue;
            }
            "variable_declarator" if is("value") => {
                let name = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
                return match name {
                    Some(name) if !tested => named(program, file, name, names),
                    _ => open(tested),
                };
            }
            // Code that writes a setting does not wait for a file to do so.
            "assignment_expression" if is("left") => return Need::Optional,
            _ => return open(tested),
        }
        at = up;
    }
    open(tested)
}

/// What the code does with the name declared at `at`.
pub(super) fn named(program: &Program<'_>, file: FileId, at: NodeId, names: usize) -> Need {
    let (Some(left), Some(module)) = (names.checked_sub(1), program.module(file)) else {
        return Need::NotShown;
    };
    let name = module.tree.text(at);
    let (uses, whole) = module.uses_of(name, at, MAX_USES);
    let found: Vec<Need> = uses
        .into_iter()
        .map(|place| need(program, file, place, left))
        .collect();
    if found.contains(&Need::Optional) {
        return Need::Optional;
    }
    // Another file may test what this one gives out, unless this one stops without it.
    let is_exported = module.is_top_level(name, at)
        && module
            .exports
            .values()
            .any(|e| matches!(e, Export::Local(local) if *local == name));
    let is_guarded = || {
        let (uses, _) = module.uses_of(name, at, MAX_USES);
        uses.into_iter().any(|place| is_guard(module, place))
    };
    if !whole || !found.contains(&Need::Needed) || (is_exported && !is_guarded()) {
        return Need::NotShown;
    }
    Need::Needed
}

/// Whether the name at `place` stands in a condition that stops the code.
fn is_guard(module: &Module<'_>, place: NodeId) -> bool {
    let tree = &module.tree;
    let mut at = place;
    for _ in 0..MAX_SCOPES {
        let up = tree.parent(at);
        match tree.kind(up) {
            "unary_expression" | "binary_expression" | "parenthesized_expression" => at = up,
            "if_statement" => {
                return tree.child(up, "condition") == Some(at)
                    && tree
                        .child(up, "consequence")
                        .is_some_and(|branch| stops(module, branch));
            }
            _ => return false,
        }
    }
    false
}

/// The value goes into a call.
fn handed_on(program: &Program<'_>, call: At, name: &str, key: Option<&str>) -> Need {
    let last = name.rsplit('.').next().unwrap_or(name);
    // A schema or a function of the repository decides, and a log line needs nothing.
    let decides_itself = matches!(
        last,
        "parse" | "safeParse" | "parseAsync" | "safeParseAsync" | "createEnv" | "cleanEnv"
    );
    if decides_itself
        || is_log(name)
        || key.is_some_and(|k| MAY_BE_LEFT_OUT.contains(&k))
        || program.callee(call).is_some()
    {
        return Need::NotShown;
    }
    Need::Needed
}

/// Whether the function called `name` writes a log line: `console.log`, `this.logger.info`, `log`.
fn is_log(name: &str) -> bool {
    name.split('.')
        .any(|part| matches!(part, "console" | "log" | "logger" | "Logger"))
}

fn operator<'s>(module: &Module<'s>, node: NodeId) -> &'s str {
    module
        .tree
        .child(node, "operator")
        .map_or("", |o| module.tree.text(o))
}

/// Whether running `node` ends in an error or ends the program. A function that is only written
/// there and called on the spot counts.
pub(super) fn stops(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    tree.subtree(node).any(|n| match tree.kind(n) {
        "throw_statement" => true,
        "call_expression" => tree
            .child(n, "function")
            .is_some_and(|f| matches!(tree.text(f), "process.exit" | "Deno.exit")),
        _ => false,
    })
}

/// Whether the function at `node` stops by itself.
pub(super) fn function_stops(module: &Module<'_>, node: NodeId) -> bool {
    is_function(module.tree.kind(node)) && stops(module, node)
}
