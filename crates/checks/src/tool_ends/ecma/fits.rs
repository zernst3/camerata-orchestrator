//! What the code does with one field at one place, for the comparison with what the description
//! says about its value: a method it calls, a text it waits for.

use super::comes_by::comes_by;
use super::inside::{read_inside, Inner};
use super::insists::{insists, insists_on_key, is_filled, is_mended_later, refuses};
use super::keys::under_a_name;
use super::needs::need;
use super::objects::constant;
use super::refusals::refusals;
use super::roles::{Role, Roles};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::asked::is_asked;
use crate::tool_ends::form::{FieldUse, How, Insists, Need};
use crate::tool_ends::left_out::LeftOut;

/// Enclosing expressions and statements looked at.
const MAX_UP: usize = 80;
/// Names followed for what a condition asks.
const MAX_NAMES: usize = 3;

pub(super) struct Fits<'a, 'p, 's> {
    pub(super) program: &'a Program<'s>,
    pub(super) roles: &'a Roles<'p, 's>,
    /// Whether other tools run the function as well. What it does with a value may be meant for
    /// them, unless it comes by whatever the call holds.
    pub(super) is_shared: bool,
}

/// No field has this name.
pub(super) const NO_FIELD: &str = "";

/// Something is taken from the value by a pattern.
const APART: How = How::Takes {
    name: None,
    is_call: false,
    guarded: false,
};

impl<'s> Fits<'_, '_, 's> {
    /// What the code does with the field `key` that it reads at `at`, in the function `owner`.
    pub(super) fn uses(&self, module: &Module<'s>, at: At, key: &str, owner: At) -> Vec<FieldUse> {
        let place = Place::of(self.program, at);
        let uses = self.how(module, at).into_iter().map(|how| FieldUse {
            always: self.always(module, at, key, owner),
            place: place.clone(),
            how,
        });
        let insists = insists(self.program, at).filter(|_| !self.is_filled_before(at, MAX_NAMES));
        let insists = insists.map(|(mut insists, by)| {
            insists.at_times = self.is_at_times(module, by, owner);
            FieldUse {
                always: self.always(module, by, key, owner),
                place: place.clone(),
                how: How::Insists(insists),
            }
        });
        let wants = || {
            let is_asked = is_asked(&module.tree, at.node);
            (!is_asked && need(self.program, at, key) == Some(Need::Needed)).then(|| FieldUse {
                always: self.always(module, at, key, owner),
                place: place.clone(),
                how: How::Wants,
            })
        };
        let is_field = |at| match self.roles.of(at) {
            Some(Role::Field(other, _)) => other == key,
            _ => false,
        };
        let refuses =
            refusals(self.program, module, at, &is_field).map(|(texts, first)| FieldUse {
                // It has to come by whatever any field holds, this one included.
                always: self.always(module, first, NO_FIELD, owner)
                    && !self.is_at_times(module, first, owner),
                place: place.clone(),
                how: How::Refuses(texts),
            });
        let mut all: Vec<FieldUse> = uses.collect();
        if all.is_empty() {
            all.extend(wants());
        }
        all.extend(insists.into_iter().chain(refuses));
        all.extend(self.of_inner(read_inside(self.program, module, at)));
        all
    }

    /// What it does with the field `key` that the call at `at` takes out by its name:
    /// `const berth = text(args, "berth"); if (!berth) throw ..`.
    pub(super) fn taken_out(
        &self,
        module: &Module<'s>,
        at: At,
        key: &str,
        owner: At,
        left_out: LeftOut,
    ) -> Vec<FieldUse> {
        let place = Place::of(self.program, at);
        let one = |at: At, how| FieldUse {
            always: self.always(module, at, key, owner),
            place: place.clone(),
            how,
        };
        let without = |at_times| {
            How::Insists(Insists {
                kind: None,
                missing: true,
                no: false,
                at_times,
            })
        };
        match left_out {
            _ if is_mended_later(module, at.node) => return Vec::new(),
            LeftOut::Breaks => return vec![one(at, How::Wants)],
            LeftOut::Refuses => {
                return vec![one(at, without(self.is_at_times(module, at, owner)))];
            }
            LeftOut::Nothing | LeftOut::Empty => {}
        }
        let named = under_a_name(module, at).unwrap_or_default();
        let places = named.iter().map(|node| At { node: *node, ..at });
        let mut found = Vec::new();
        for at in std::iter::once(at).chain(places) {
            let insists = insists(self.program, at);
            // An empty text is no `undefined`.
            let insists =
                insists.filter(|(i, _)| i.missing && (i.no || left_out != LeftOut::Empty));
            if let Some((_, by)) = insists {
                found.push(one(by, without(self.is_at_times(module, by, owner))));
            } else if left_out == LeftOut::Nothing
                && need(self.program, at, key) == Some(Need::Needed)
                && !is_asked(&module.tree, at.node)
            {
                found.push(one(at, How::Wants));
            }
        }
        found
    }

    /// `{ query: { sort } }` takes the field `key` apart at `at`.
    pub(super) fn apart(&self, module: &Module<'s>, at: At, key: &str, owner: At) -> Vec<FieldUse> {
        let mut all = vec![FieldUse {
            always: self.always(module, at, key, owner),
            place: Place::of(self.program, at),
            how: APART,
        }];
        all.extend(self.of_inner(read_inside(self.program, module, at)));
        all
    }

    fn of_inner(&self, inner: Vec<Inner>) -> Vec<FieldUse> {
        let uses = inner.into_iter().map(|one| FieldUse {
            always: false,
            place: Place::of(self.program, one.at),
            how: How::Inside {
                name: one.name,
                of_items: one.of_items,
                need: one.need,
            },
        });
        uses.collect()
    }

    /// Whether a parameter always gets something: `placed(args.place ?? ".")`.
    fn is_filled_before(&self, at: At, left: usize) -> bool {
        let (Value::Param(file, param), Some(left)) = (self.program.value(at), left.checked_sub(1))
        else {
            return false;
        };
        let node = param.function;
        let calls = self.roles.callers_of(At { file, node });
        let is_filled = |call: &At| {
            let module = self.program.module(call.file);
            let given = module.and_then(|m| m.arguments(call.node).get(param.index).copied());
            given.is_some_and(|node| {
                let given = At { node, ..*call };
                is_filled(self.program, given) || self.is_filled_before(given, left)
            })
        };
        param.path.is_empty() && !calls.is_empty() && calls.iter().all(is_filled)
    }

    /// What it does where it asks for the key alone, at `at`: `if (!("tag" in args)) throw ..`.
    pub(super) fn asks_key(
        &self,
        module: &Module<'s>,
        at: At,
        key: &str,
        owner: At,
    ) -> Option<FieldUse> {
        let (mut insists, by) = insists_on_key(self.program, at)?;
        insists.at_times = self.is_at_times(module, by, owner);
        Some(FieldUse {
            always: self.always(module, by, key, owner),
            place: Place::of(self.program, at),
            how: How::Insists(insists),
        })
    }

    fn how(&self, module: &Module<'s>, at: At) -> Vec<How> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let node = dressed(module, at.node);
        let up = tree.parent(node);
        let field = tree.field(node);
        let texts = |nodes: Vec<NodeId>| {
            let texts = nodes
                .into_iter()
                .filter_map(|n| constant(self.program, here(n)));
            texts.map(How::Is).collect()
        };
        match tree.kind(up) {
            "member_expression" | "subscript_expression" if field == "object" => {
                let guarded = tree.child(up, "optional_chain").is_some();
                let name = tree.child(up, "property");
                let is_call = tree.field(up) == "function";
                vec![How::Takes {
                    name: name.map(|name| tree.text(name).to_string()),
                    is_call,
                    guarded,
                }]
            }
            // `const { sort } = args.query` fails like `args.query.sort`.
            "variable_declarator" if field == "value" => {
                let name = tree.child(up, "name");
                let is_apart = name.is_some_and(|name| tree.kind(name).ends_with("_pattern"));
                is_apart.then_some(APART).into_iter().collect()
            }
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "===" | "==" | "!==" | "!=" => {
                        let other = if field == "left" { "right" } else { "left" };
                        let found: Vec<How> = texts(tree.child(up, other).into_iter().collect());
                        let leaves_out =
                            operator.starts_with('!') && self.is_one_of_several(module, here(up));
                        let found = found.into_iter().map(|how| match how {
                            How::Is(text) if leaves_out => How::LeavesOut(text),
                            how => how,
                        });
                        found.collect()
                    }
                    "instanceof" => vec![How::AsksKind],
                    _ => Vec::new(),
                }
            }
            "unary_expression" => {
                let operator = tree.child(up, "operator").map(|o| tree.text(o));
                if operator == Some("typeof") {
                    vec![How::AsksKind]
                } else {
                    Vec::new()
                }
            }
            "switch_statement" if field == "value" => {
                let Some(body) = tree.child(up, "body") else {
                    return Vec::new();
                };
                texts(
                    tree.children(body)
                        .filter_map(|case| tree.child(case, "value"))
                        .collect(),
                )
            }
            "arguments" => {
                let call = tree.parent(up);
                let callee = tree.child(call, "function").map(|c| module.bare(c));
                let Some(callee) = callee else {
                    return Vec::new();
                };
                let method = tree.text(callee).rsplit('.').next().unwrap_or_default();
                if matches!(method, "isArray" | "isNaN" | "isInteger" | "isFinite") {
                    return vec![How::AsksKind];
                }
                // `["a", "b"].includes(args.kind)`.
                let list = tree
                    .child(callee, "object")
                    .map(|list| module.bare(list))
                    .filter(|list| method == "includes" && tree.is(*list, "array"));
                list.map_or_else(Vec::new, |list| texts(tree.children(list).collect()))
            }
            _ => Vec::new(),
        }
    }

    /// Whether the comparison at `at` stands beside another one of the same value:
    /// `kind !== "a" && kind !== "b"`.
    fn is_one_of_several(&self, module: &Module<'s>, at: At) -> bool {
        let tree = &module.tree;
        let sides = |node| [tree.child(node, "left"), tree.child(node, "right")];
        let mut top = at.node;
        loop {
            let up = tree.parent(top);
            let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("&&");
            if up == top || !(is_and || tree.is(up, "parenthesized_expression")) {
                break;
            }
            top = up;
        }
        let mut open = vec![top];
        while let Some(node) = open.pop() {
            let node = module.bare(node);
            match tree.child(node, "operator").map(|o| tree.text(o)) {
                Some("&&") => open.extend(sides(node).into_iter().flatten()),
                Some("!==" | "!=") if node != at.node => {
                    let own = sides(at.node).map(|n| n.map(|n| tree.text(n)));
                    let mut other = sides(node).into_iter().flatten();
                    let is_same = other.any(|n| {
                        own.contains(&Some(tree.text(n)))
                            && constant(self.program, At { node: n, ..at }).is_none()
                    });
                    if is_same {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Whether the place is only reached where something holds that has nothing to do with the
    /// tool call.
    fn is_at_times(&self, module: &Module<'s>, at: At, owner: At) -> bool {
        if self.is_shared && !comes_by(self.roles, module, at, owner, false) {
            return true;
        }
        let tree = &module.tree;
        let mut node = at.node;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            if up == node || node == owner.node {
                return false;
            }
            let is_branch = matches!(tree.field(node), "consequence" | "alternative");
            let condition = tree.child(up, "condition").filter(|_| is_branch);
            let is_beside = condition.is_some_and(|condition| {
                let mut parts = tree.subtree(condition);
                !parts.any(|node| self.roles.of(At { node, ..at }).is_some())
                    && !self.asks_a_field(module, at, condition, MAX_NAMES)
            });
            if is_beside {
                return true;
            }
            node = up;
        }
        false
    }

    /// Whether the place is reached whatever the other fields hold, so that nothing says the
    /// field is there.
    pub(super) fn always(&self, module: &Module<'s>, at: At, key: &str, owner: At) -> bool {
        let tree = &module.tree;
        let mut node = at.node;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            if up == node || node == owner.node {
                return true;
            }
            let field = tree.field(node);
            let is_branch = matches!(field, "consequence" | "alternative");
            match tree.kind(up) {
                "if_statement" | "ternary_expression" if is_branch => {
                    let other = if field == "consequence" {
                        "alternative"
                    } else {
                        "consequence"
                    };
                    let is_asked = tree
                        .child(up, "condition")
                        .is_some_and(|c| self.asks_a_field(module, at, c, MAX_NAMES));
                    let fails_too = tree
                        .child(up, other)
                        .is_some_and(|other| self.takes(module, at, other, key));
                    if is_asked && !fails_too {
                        return false;
                    }
                }
                "binary_expression" if field == "right" => {
                    let left = tree.child(up, "left");
                    if left.is_some_and(|l| self.asks_a_field(module, at, l, MAX_NAMES)) {
                        return false;
                    }
                }
                "switch_case" | "switch_default" => {
                    let switch = tree.parent(tree.parent(up));
                    let value = tree.child(switch, "value");
                    if value.is_some_and(|v| self.asks_a_field(module, at, v, MAX_NAMES)) {
                        return false;
                    }
                }
                "catch_clause" => return false,
                "statement_block" => {
                    let before = tree.children(up).take_while(|n| *n != node);
                    let mut leaves = before.filter(|n| {
                        tree.is(*n, "if_statement")
                            && tree
                                .child(*n, "consequence")
                                .is_some_and(|then| self.leaves(module, then))
                            && !self.refuses_another(module, at, *n, key)
                    });
                    let is_asked = leaves.any(|n| {
                        tree.child(n, "condition")
                            .is_some_and(|c| self.asks_a_field(module, at, c, MAX_NAMES))
                    });
                    if is_asked {
                        return false;
                    }
                }
                _ => {}
            }
            node = up;
        }
        false
    }

    /// Whether the place is only reached for one value of the field that the code writes out:
    /// `if (args.kind === "ship") ..`.
    pub(super) fn is_for_one_value(&self, module: &Module<'s>, at: At, key: &str) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let is_field = |node| match self.roles.of(here(module.bare(node))) {
            Some(Role::Field(other, _)) => other == key,
            _ => false,
        };
        let is_value = |node| constant(self.program, here(node)).is_some();
        let asks = |condition: NodeId| {
            // `a && args.kind === "ship"`.
            let mut open = vec![module.bare(condition)];
            while let Some(node) = open.pop() {
                let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
                let (left, right) = (tree.child(node, "left"), tree.child(node, "right"));
                let (Some(left), Some(right)) = (left, right) else {
                    continue;
                };
                match operator {
                    "&&" => open.extend([module.bare(left), module.bare(right)]),
                    "===" | "==" if is_field(left) && is_value(right) => return true,
                    "===" | "==" if is_field(right) && is_value(left) => return true,
                    _ => {}
                }
            }
            false
        };
        let mut node = at.node;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            if up == node {
                return false;
            }
            let condition = match tree.kind(up) {
                "if_statement" | "ternary_expression" if tree.field(node) == "consequence" => {
                    tree.child(up, "condition")
                }
                "binary_expression" if tree.field(node) == "right" => tree.child(up, "left"),
                "switch_case" => {
                    let switch = tree.parent(tree.parent(up));
                    if tree.child(switch, "value").is_some_and(is_field) {
                        return true;
                    }
                    None
                }
                _ => None,
            };
            if condition.is_some_and(asks) {
                return true;
            }
            node = up;
        }
        false
    }

    /// `if (!args.other) throw ..`: whatever comes after it has nothing to do with the other field.
    fn refuses_another(&self, module: &Module<'s>, at: At, branch: NodeId, key: &str) -> bool {
        let tree = &module.tree;
        let condition = tree.child(branch, "condition");
        let has_it = condition.is_some_and(|condition| {
            let mut parts = tree.subtree(condition);
            parts.any(|node| match self.roles.of(At { node, ..at }) {
                Some(Role::Field(other, _)) => other == key,
                // All of them at once may be asked for any, unless they are only asked for: `!args`.
                Some(role) => {
                    role.is_whole()
                        && !matches!(
                            tree.kind(tree.parent(node)),
                            "member_expression" | "unary_expression"
                        )
                }
                None => false,
            })
        });
        let then = tree.child(branch, "consequence");
        !has_it && then.is_some_and(|then| refuses(module, then))
    }

    /// Whether a branch ends the function or the round of the loop.
    fn leaves(&self, module: &Module<'s>, then: NodeId) -> bool {
        let tree = &module.tree;
        let last = if tree.is(then, "statement_block") {
            tree.children(then).last()
        } else {
            Some(then)
        };
        last.is_some_and(|n| {
            matches!(
                tree.kind(n),
                "return_statement" | "throw_statement" | "continue_statement" | "break_statement"
            )
        })
    }

    /// Whether the code in `node` takes something from the same field.
    fn takes(&self, module: &Module<'s>, at: At, node: NodeId, key: &str) -> bool {
        module.tree.subtree(node).any(|n| {
            let n = At { node: n, ..at };
            matches!(self.roles.of(n), Some(Role::Field(other, _)) if other == key)
                && self
                    .how(module, n)
                    .iter()
                    .any(|how| matches!(how, How::Takes { guarded: false, .. }))
        })
    }

    /// Whether a condition asks for the value of a field itself: `args.edit`,
    /// `args.kind === "page"`. What it asks of something else says nothing about other fields.
    fn asks_a_field(&self, module: &Module<'s>, at: At, node: NodeId, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return true;
        };
        let tree = &module.tree;
        let node = module.bare(node);
        let asks = |node| self.asks_a_field(module, at, node, left + 1);
        match self.roles.of(At { node, ..at }) {
            Some(Role::Name | Role::Calls) => return false,
            // `if (!args) throw ..` asks for all of them, and they come without one field as well.
            Some(Role::Args(_) | Role::Raw | Role::Call | Role::Asked) => return false,
            Some(_) => return true,
            None => {}
        }
        match tree.kind(node) {
            "unary_expression" => tree.children(node).any(asks),
            "binary_expression" => ["left", "right"]
                .iter()
                .filter_map(|field| tree.child(node, field))
                .any(asks),
            // `check(args)` and `KINDS.includes(args.kind)`: it may ask for anything.
            "call_expression" => {
                let callee = tree.child(node, "function").map(|c| module.bare(c));
                let on_field = callee.and_then(|c| tree.child(c, "object")).is_some_and(|o| {
                    matches!(self.roles.of(At { node: o, ..at }), Some(role) if role.is_whole())
                });
                on_field
                    || module.arguments(node).into_iter().any(|argument| {
                        let role = self.roles.of(At {
                            node: argument,
                            ..at
                        });
                        role.is_some_and(|role| role.is_whole())
                    })
            }
            "identifier" => {
                let binding = module
                    .key_of(tree.text(node), node)
                    .and_then(|key| module.binding_at(key));
                match binding {
                    Some(Binding::Value(value)) => self.asks_a_field(module, at, *value, left),
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

/// The expression with the wrappers around it that change nothing: `(value as string)!`.
pub(super) fn dressed(module: &Module<'_>, node: NodeId) -> NodeId {
    let tree = &module.tree;
    let mut node = node;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        let is_plain = matches!(
            tree.kind(up),
            "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
        );
        if !is_plain || up == node {
            break;
        }
        node = up;
    }
    node
}
