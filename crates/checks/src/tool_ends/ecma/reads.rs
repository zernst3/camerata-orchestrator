//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.

use std::collections::{BTreeMap, HashSet};

use super::objects::function;
use super::roles::{Role, Roles};
use super::schema::zod;
use super::types;
use crate::client_server::syntax::module::Binding;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program};
use crate::client_server::Place;
use crate::tool_ends::form::{Need, Read};

/// Functions followed into one another from the code that runs a tool.
const MAX_FUNCTIONS: usize = 4;
/// Enclosing expressions looked at for what is done with one value.
const MAX_UP: usize = 60;

/// Parameters of a tool's own code that hold the arguments and do not name one.
const HOLDERS: &[&str] = &[
    "args",
    "arguments",
    "input",
    "params",
    "parameters",
    "context",
    "ctx",
    "toolCall",
];

/// What some code reads.
pub(super) struct Reads {
    pub(super) fields: BTreeMap<String, Read>,
    /// False when code that is not read gets the arguments as a whole.
    pub(super) all: bool,
}

impl Reads {
    /// The code is not shown.
    pub(super) fn not_shown() -> Self {
        Reads {
            fields: BTreeMap::new(),
            all: false,
        }
    }

    fn none() -> Self {
        Reads {
            fields: BTreeMap::new(),
            all: true,
        }
    }
}

/// What the code an object holds beside its description reads. `key` is where it stands.
pub(super) fn by_itself<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    key: &str,
    at: At,
) -> Reads {
    let Some(code) = function(program, at) else {
        return Reads::not_shown();
    };
    if !handed_by_calls_of(program, roles, key, code) {
        let parameters =
            program
                .module(code.file)
                .map_or(0, |m| match m.tree.child(code.node, "parameters") {
                    Some(list) => m.tree.children(list).count(),
                    None => usize::from(m.tree.child(code.node, "parameter").is_some()),
                });
        // With more than one parameter the arguments may be any of them.
        if parameters != 1 {
            return Reads::not_shown();
        }
        roles.hand(code, 0, Role::Args(Vec::new()));
    }
    let reads = of_function(program, roles, code);
    if reads.fields.keys().any(|k| HOLDERS.contains(&k.as_str())) {
        return Reads::not_shown();
    }
    reads
}

/// `tool.handler(block.input, context)` anywhere says which parameter gets the arguments.
fn handed_by_calls_of<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    key: &str,
    code: At,
) -> bool {
    let mut found = Vec::new();
    for (file, module) in program.files() {
        for member in module.members_called(key) {
            let call = module.tree.parent(*member);
            if !module.tree.is(call, "call_expression")
                || module.tree.child(call, "function") != Some(*member)
            {
                continue;
            }
            for (index, node) in module.arguments(call).into_iter().enumerate() {
                match roles.of(At { file, node }) {
                    Some(role) if role.is_whole() => found.push((index, role)),
                    _ => {}
                }
            }
        }
    }
    let any = !found.is_empty();
    for (index, role) in found {
        roles.hand(code, index, role);
    }
    any
}

/// What a function reads from the arguments its parameters are known to get.
pub(super) fn of_function<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, function: At) -> Reads {
    let mut reads = Reads::none();
    let mut seen = HashSet::from([function]);
    collect(
        program,
        roles,
        function,
        &mut reads,
        &mut seen,
        MAX_FUNCTIONS,
    );
    reads
}

/// What the code at `nodes` reads.
pub(super) fn of_code<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, nodes: &[At]) -> Reads {
    let mut reads = Reads::none();
    let mut seen = HashSet::new();
    for node in nodes {
        collect(program, roles, *node, &mut reads, &mut seen, MAX_FUNCTIONS);
    }
    reads
}

fn collect<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    root: At,
    reads: &mut Reads,
    seen: &mut HashSet<At>,
    left: usize,
) {
    let Some(module) = program.module(root.file) else {
        return;
    };
    let tree = &module.tree;
    for node in tree.subtree(root.node) {
        let at = At {
            file: root.file,
            node,
        };
        match tree.kind(node) {
            "identifier"
            | "shorthand_property_identifier"
            | "member_expression"
            | "subscript_expression"
            | "call_expression"
            | "object" => {}
            _ => continue,
        }
        match roles.of(at) {
            Some(Role::Field(key)) => {
                if let Some(need) = need(program, at, key) {
                    add(reads, key, need, Place::of(program, at));
                }
            }
            Some(Role::Checked(schema) | Role::Result(schema)) if seen.insert(schema) => {
                let fields = zod(program, schema).map(|f| f.needed).unwrap_or_default();
                for (key, needed) in fields {
                    let need = if needed { Need::Needed } else { Need::Copes };
                    add(reads, &key, need, Place::of(program, at));
                }
            }
            Some(role) if role.is_whole() && leaves(program, roles, at) => reads.all = false,
            _ => {}
        }
        if !tree.is(node, "call_expression") {
            continue;
        }
        let given: Vec<Option<Role<'_>>> = module
            .arguments(node)
            .into_iter()
            .map(|node| {
                roles.of(At {
                    file: root.file,
                    node,
                })
            })
            .collect();
        // A function that gets the name as well picks by it, and runs other tools too.
        let hands_on = given.iter().flatten().any(Role::is_whole)
            && !given.iter().flatten().any(|r| *r == Role::Name);
        let Some(left) = left.checked_sub(1).filter(|_| hands_on) else {
            continue;
        };
        if let Some(function) = program.callee(at).filter(|f| seen.insert(*f)) {
            collect(program, roles, function, reads, seen, left);
        }
    }
}

/// Whether the arguments as a whole, which `at` stands for, go somewhere this reader does not
/// follow them.
fn leaves(program: &Program<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return true;
    };
    let tree = &module.tree;
    let mut node = at.node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        let here = At {
            file: at.file,
            node: up,
        };
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "ternary_expression"
            | "binary_expression" => node = up,
            // A key of it is read, and a call or an object made of it speaks for itself.
            "member_expression" | "subscript_expression" => return false,
            "variable_declarator" | "unary_expression" => return false,
            "assignment_expression" => {
                return !tree
                    .child(up, "left")
                    .is_some_and(|l| tree.is(l, "identifier"));
            }
            "spread_element" => {
                return roles
                    .of(At {
                        file: at.file,
                        node: tree.parent(up),
                    })
                    .is_none();
            }
            "arguments" => {
                let call = At {
                    file: at.file,
                    node: tree.parent(up),
                };
                let callee = tree.child(call.node, "function");
                return roles.of(call).is_none()
                    && program.callee(call).is_none()
                    && !callee.is_some_and(|c| is_log(tree.text(c)));
            }
            "if_statement" | "expression_statement" => return false,
            _ => {
                // The place a name is declared is no use of it.
                return !matches!(
                    tree.kind(here.node),
                    "for_in_statement" | "switch_statement"
                );
            }
        }
    }
    true
}

/// One read more of a field. Code that checks it once can do without it.
fn add(reads: &mut Reads, key: &str, need: Need, place: Place) {
    match reads.fields.get_mut(key) {
        None => {
            reads.fields.insert(key.to_string(), Read { need, place });
        }
        Some(known) if known.need != Need::Copes && (need == Need::Copes || need > known.need) => {
            *known = Read { need, place };
        }
        Some(_) => {}
    }
}

/// How much the code at `at` needs the field `key` it reads there. `None` when the value only
/// gets a name, whose uses speak for themselves, or is only written to a log.
fn need(program: &Program<'_>, at: At, key: &str) -> Option<Need> {
    if may_be_missing(program, at, key, MAX_FUNCTIONS) {
        return Some(Need::Copes);
    }
    by_use(program, at, MAX_FUNCTIONS)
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
fn has_default(program: &Program<'_>, file: FileId, from: NodeId, name: &str) -> bool {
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

/// How much the code needs a value, from what is done with it at one place.
fn by_use(program: &Program<'_>, at: At, left: usize) -> Option<Need> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut node = at.node;
    // Whether the value itself is asked for, and whether the answer is turned round.
    let mut is_tested = false;
    let mut is_missing = false;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node {
            break;
        }
        let field = tree.field(node);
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
                _ => return Some(Need::Needed),
            },
            "if_statement" if field == "condition" => {
                let throws = is_missing
                    && tree
                        .child(up, "consequence")
                        .is_some_and(|then| always_throws(program, at.file, then));
                return Some(if throws { Need::Needed } else { Need::Copes });
            }
            "while_statement" | "do_statement" => return Some(Need::Copes),
            "ternary_expression" if field == "condition" => return Some(Need::Copes),
            "ternary_expression" => {}
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "&&" | "||" if is_missing => {}
                    "??" | "||" | "&&" if field == "left" => return Some(Need::Copes),
                    "??" | "||" | "&&" => {}
                    "===" | "==" | "!==" | "!=" => {
                        let other = if field == "left" { "right" } else { "left" };
                        let nothing = tree
                            .child(up, other)
                            .is_some_and(|o| matches!(tree.text(o), "undefined" | "null"));
                        if nothing {
                            is_tested = true;
                            is_missing = operator.starts_with('=');
                        } else if is_tested {
                            is_missing = operator.starts_with('!');
                        } else {
                            return Some(Need::HandedOn);
                        }
                    }
                    "in" | "instanceof" => return Some(Need::Copes),
                    _ => return Some(Need::Needed),
                }
            }
            _ if is_tested => return Some(Need::Copes),
            "member_expression" | "subscript_expression" if field == "object" => {
                let is_asked = tree.child(up, "optional_chain").is_some();
                return Some(if is_asked { Need::Copes } else { Need::Needed });
            }
            "call_expression" | "new_expression" | "template_substitution" => {
                return Some(Need::Needed);
            }
            "for_in_statement" if field == "right" => return Some(Need::Needed),
            "variable_declarator" => {
                let is_name = tree
                    .child(up, "name")
                    .is_some_and(|n| tree.is(n, "identifier"));
                return (!is_name).then_some(Need::Needed);
            }
            "arguments" => {
                let index = tree.children(up).position(|a| a == node)?;
                let call = At {
                    file: at.file,
                    node: tree.parent(up),
                };
                return as_argument(program, call, index, left);
            }
            _ => return Some(Need::HandedOn),
        }
        node = up;
    }
    Some(if is_tested {
        Need::Copes
    } else {
        Need::HandedOn
    })
}

fn always_throws(program: &Program<'_>, file: FileId, then: NodeId) -> bool {
    let Some(tree) = program.module(file).map(|m| &m.tree) else {
        return false;
    };
    let last = if tree.is(then, "statement_block") {
        tree.children(then).last()
    } else {
        Some(then)
    };
    last.is_some_and(|n| tree.is(n, "throw_statement"))
}

/// The need of a value that is argument `index` of a call.
fn as_argument(program: &Program<'_>, call: At, index: usize, left: usize) -> Option<Need> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    if let Some(function) = program.callee(call) {
        return Some(by_parameter(program, function, index, left));
    }
    let callee = tree
        .child(call.node, "function")
        .or_else(|| tree.child(call.node, "constructor"))?;
    let last = tree.text(callee).rsplit('.').next().unwrap_or_default();
    if is_log(tree.text(callee)) {
        return None;
    }
    if matches!(last, "Boolean" | "isArray" | "isNaN" | "isInteger") {
        return Some(Need::Copes);
    }
    if index == 0 && !matches!(last, "push" | "stringify" | "unshift") {
        return Some(Need::Needed);
    }
    Some(Need::HandedOn)
}

/// Whether a callee, as written, only writes something down.
pub(super) fn is_log(callee: &str) -> bool {
    let mut parts = callee.rsplit('.');
    let last = parts.next().unwrap_or_default();
    parts.next().is_some() && matches!(last, "log" | "info" | "debug" | "warn" | "error" | "trace")
}

/// How much a function of the repository needs what its parameter `index` gets.
fn by_parameter(program: &Program<'_>, function: At, index: usize, left: usize) -> Need {
    let (Some(module), Some(left)) = (program.module(function.file), left.checked_sub(1)) else {
        return Need::HandedOn;
    };
    let tree = &module.tree;
    let written = match tree.child(function.node, "parameters") {
        Some(list) => tree.children(list).nth(index),
        None => tree
            .child(function.node, "parameter")
            .filter(|_| index == 0),
    };
    let Some(written) = written else {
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
    let name = tree.child(written, "pattern").unwrap_or(written);
    match tree.kind(name) {
        "identifier" => {}
        "object_pattern" | "array_pattern" => return Need::Needed,
        _ => return Need::HandedOn,
    }
    let Some(key) = module.key_of(tree.text(name), name).or_else(|| {
        // The name of a parameter stands outside the scope it opens.
        Some((function.node, tree.text(name)))
    }) else {
        return Need::HandedOn;
    };
    let uses = module.places_of(key).iter().filter(|n| **n != name);
    let needs: Vec<Need> = uses
        .filter_map(|node| {
            by_use(
                program,
                At {
                    file: function.file,
                    node: *node,
                },
                left,
            )
        })
        .collect();
    if needs.is_empty() || needs.contains(&Need::Copes) {
        return Need::Copes;
    }
    needs.into_iter().max().unwrap_or(Need::HandedOn)
}
