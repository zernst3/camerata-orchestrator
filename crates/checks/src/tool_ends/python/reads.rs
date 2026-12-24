//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.
//!
//! In Python the way a field is read says it: `args["id"]` and a parameter without a default fail
//! without it, `args.get("id")` does not.

use std::collections::{BTreeMap, HashSet};

use super::dicts::{bare, is_log, outside};
use super::roles::{operands, Role, Roles, ANY};
use super::schema::of_model;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram, Star};
use crate::tool_ends::form::{Need, Read};

/// Functions followed into one another from the code that runs a tool.
const MAX_FUNCTIONS: usize = 4;
/// Names followed back to the place a field is read.
const MAX_NAMES: usize = 8;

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

    /// One read more of a field. Code that checks it once can do without it.
    fn add(&mut self, program: &PythonProgram<'_>, key: &str, need: Need, at: At) {
        let place = program.place(at);
        match self.fields.get_mut(key) {
            None => {
                self.fields.insert(key.to_string(), Read { need, place });
            }
            Some(known)
                if known.need != Need::Copes && (need == Need::Copes || need > known.need) =>
            {
                *known = Read { need, place };
            }
            Some(_) => {}
        }
    }
}

/// What `function` reads from the arguments that `call` gives it.
pub(super) fn of_call<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    call: At,
    function: At,
) -> Reads {
    if is_wrapped(program, function) {
        return Reads::not_shown();
    }
    let mut reads = Reads::none();
    parameters(program, roles, call, function, &mut reads);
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

/// Whether a decorator stands above a function that may give it more than its caller does, such as
/// the user.
fn is_wrapped(program: &PythonProgram<'_>, function: At) -> bool {
    program.decorators(function).iter().any(|decorator| {
        !matches!(
            program.source(*decorator),
            "staticmethod" | "classmethod" | "beta_tool" | "beta_async_tool"
        )
    })
}

/// The parameters of a function, as the fields it reads.
pub(super) fn of_parameters(program: &PythonProgram<'_>, function: At) -> Reads {
    let mut reads = Reads::none();
    for parameter in program.parameters(function) {
        add_parameter(program, function, &parameter, &mut reads);
    }
    reads
}

/// What the code at `nodes` reads.
pub(super) fn of_code<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    nodes: &[At],
) -> Reads {
    let mut reads = Reads::none();
    let mut seen = HashSet::new();
    for node in nodes {
        collect(program, roles, *node, &mut reads, &mut seen, MAX_FUNCTIONS);
    }
    reads
}

/// `f(user=user, **args)`: every parameter that nothing else fills is a field.
fn parameters(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    call: At,
    function: At,
    reads: &mut Reads,
) {
    let Some(Role::Args(added)) = roles.spread_into(call) else {
        return;
    };
    if added.contains(ANY) {
        reads.all = false;
        return;
    }
    let given: HashSet<usize> = program
        .given(call, function)
        .into_iter()
        .map(|(index, _)| index)
        .collect();
    let bound = program.first_given(call, function);
    for (index, parameter) in program.parameters(function).iter().enumerate() {
        if index >= bound && !given.contains(&index) && !added.contains(parameter.name) {
            add_parameter(program, function, parameter, reads);
        }
    }
}

fn add_parameter(
    program: &PythonProgram<'_>,
    function: At,
    parameter: &crate::extract::python_program::Parameter<'_>,
    reads: &mut Reads,
) {
    if parameter.star != Star::None {
        return;
    }
    let need = match parameter.default {
        Some(_) => Need::Copes,
        None => Need::Needed,
    };
    let at = At {
        node: parameter.node,
        ..function
    };
    reads.add(program, parameter.name, need, at);
}

fn collect<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    root: At,
    reads: &mut Reads,
    seen: &mut HashSet<At>,
    left: usize,
) {
    let Some(tree) = program.tree(root.file) else {
        return;
    };
    for node in tree.subtree(root.node) {
        let at = At { node, ..root };
        if !matches!(
            tree.kind(node),
            "identifier" | "attribute" | "subscript" | "call" | "dictionary" | "binary_operator"
        ) {
            continue;
        }
        // The `key` of `args.key` and of `f(key=..)` is no name.
        if tree.is(node, "identifier") && program.name_at(at).is_none() {
            continue;
        }
        match roles.of(at) {
            Some(Role::Field(key)) => {
                if let Some(need) = need(program, roles, at, &key, MAX_NAMES) {
                    reads.add(program, &key, need, at);
                }
            }
            Some(Role::Checked(class)) if seen.insert(class) => {
                for (key, needed) in of_model(program, class).needed {
                    let need = if needed { Need::Needed } else { Need::Copes };
                    reads.add(program, &key, need, at);
                }
            }
            Some(role) if role.is_whole() && leaves(program, roles, at) => reads.all = false,
            _ => {}
        }
        if tree.is(node, "call") {
            follow(program, roles, at, reads, seen, left);
        }
    }
}

/// Go on into the function a call gives the arguments to.
fn follow<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    call: At,
    reads: &mut Reads,
    seen: &mut HashSet<At>,
    left: usize,
) {
    let given: Vec<Role> = program
        .arguments(call)
        .iter()
        .filter_map(|a| {
            roles.of(At {
                node: a.value,
                ..call
            })
        })
        .collect();
    // A function that gets the name as well picks by it, and runs other tools too.
    let hands_on = given.iter().any(Role::is_whole) && !given.contains(&Role::Name);
    let Some(left) = left.checked_sub(1).filter(|_| hands_on) else {
        return;
    };
    if let Some(function) = program.callee(call) {
        if is_wrapped(program, function) {
            reads.all = false;
            return;
        }
        parameters(program, roles, call, function, reads);
        if seen.insert(function) {
            collect(program, roles, function, reads, seen, left);
        }
    }
}

/// Whether the arguments as a whole, which `at` stands for, go somewhere this reader does not
/// follow them.
fn leaves(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return true;
    };
    let here = |node| At { node, ..at };
    let mut node = at.node;
    loop {
        let up = tree.parent(node);
        if up == node {
            return true;
        }
        match tree.kind(up) {
            "parenthesized_expression"
            | "await"
            | "boolean_operator"
            | "conditional_expression"
            | "named_expression"
            | "keyword_argument"
            | "list_splat" => node = up,
            "dictionary_splat" if tree.is(tree.parent(up), "dictionary") => {
                return roles.of(here(tree.parent(up))).is_none();
            }
            "dictionary_splat" => node = up,
            "binary_operator" => return roles.of(here(up)).is_none(),
            "attribute" => {
                let method = tree.child(up, "attribute").map_or("", |m| tree.text(m));
                // Every key of it, or something not known.
                return tree.is(tree.parent(up), "call")
                    && tree.field(up) == "function"
                    && matches!(method, "items" | "keys" | "values");
            }
            "subscript" => {
                let key = tree.child(up, "subscript");
                return tree.field(node) == "value"
                    && key.is_none_or(|key| program.text(here(key)).is_none());
            }
            "assignment" => {
                return tree.field(node) == "right"
                    && !tree
                        .child(up, "left")
                        .is_some_and(|l| matches!(tree.kind(l), "identifier" | "pattern_list"));
            }
            "expression_list" => node = up,
            "argument_list" => {
                let call = here(tree.parent(up));
                let callee = program.child(call, "function");
                let is_harmless = outside(program, call)
                    .is_some_and(|name| name.starts_with("builtins.") || name.ends_with(".dumps"));
                return roles.of(call).is_none()
                    && program.callee(call).is_none()
                    && !is_harmless
                    && !callee.is_some_and(|c| is_log(program.source(c)));
            }
            "return_statement" | "pair" | "list" | "tuple" | "set" | "for_statement"
            | "for_in_clause" | "yield" => return tree.field(node) != "left",
            _ => return false,
        }
    }
}

/// How much the code at `at` needs the field `key` it reads there. `None` when it writes it.
fn need(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    at: At,
    key: &str,
    left: usize,
) -> Option<Need> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let asked = || is_asked_for(program, at, key);
    match tree.kind(at.node) {
        "subscript" => {
            let up = tree.parent(at.node);
            if tree.field(at.node) == "left" || tree.is(up, "delete_statement") {
                return None;
            }
            let on = tree.child(at.node, "value").map(here);
            let is_field = on.is_some_and(|on| roles.of(on).is_some_and(|r| r.is_whole()));
            if !is_field {
                return None;
            }
            Some(if asked() { Need::Copes } else { Need::Needed })
        }
        "call" => {
            let method = tree.child(at.node, "function")?;
            let is_pop = tree
                .child(method, "attribute")
                .is_some_and(|m| tree.text(m) == "pop");
            let is_needed = is_pop && program.arguments(at).len() == 1 && !asked();
            Some(if is_needed { Need::Needed } else { Need::Copes })
        }
        "attribute" => {
            // The fields of a checked object are those of its class.
            let on = roles.of(here(tree.child(at.node, "object")?))?;
            matches!(on, Role::Args(_)).then_some(Need::HandedOn)
        }
        // The place the value comes from says it.
        "identifier" => {
            let left = left.checked_sub(1)?;
            let name = program.name_at(at)?;
            let bound = program.bound(at.file, name).iter();
            bound
                .filter_map(|bound| match bound {
                    Bound::Value(node) => {
                        let from = bare(program, here(*node));
                        match roles.of(from) {
                            Some(Role::Field(of)) if of == key => {
                                need(program, roles, from, key, left)
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .max()
        }
        _ => Some(Need::Copes),
    }
}

/// Whether the function around `at` asks if the field is there: `"key" in args`, or it catches the
/// `KeyError`.
fn is_asked_for(program: &PythonProgram<'_>, at: At, key: &str) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return false;
    };
    let mut node = at.node;
    while node != tree.root() {
        let up = tree.parent(node);
        if tree.is(up, "try_statement") && tree.field(node) == "body" {
            let catches = tree.children(up).any(|clause| {
                tree.is(clause, "except_clause")
                    && tree
                        .children(clause)
                        .filter(|n| !tree.is(*n, "block"))
                        .any(|n| tree.text(n).contains("KeyError"))
            });
            if catches {
                return true;
            }
        }
        node = up;
    }
    let around = program.function_of(at).map_or(tree.root(), |f| f.node);
    tree.subtree(around).any(|n| {
        let asks = |n: NodeId| {
            tree.children(n)
                .any(|o| tree.field(o) == "operators" && tree.text(o).ends_with("in"))
        };
        tree.is(n, "comparison_operator")
            && asks(n)
            && operands(tree, n).first().is_some_and(|first| {
                program.text(At { node: *first, ..at }).as_deref() == Some(key)
            })
    })
}
