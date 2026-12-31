//! What Python code does with one field at one place, for the comparison with what the
//! description says about its value.

use std::collections::BTreeSet;

use super::about::texts;
use super::collected::all_at_once;
use super::comes_by::comes_by;
use super::dicts::bare;
use super::flow::operator;
use super::given_anew::{holds, Holds};
use super::inside::read_inside;
use super::insists::{
    insists, insists_on_all, insists_on_key, is_filled, is_mended_later, refuses,
};
use super::refusals::refusals;
use super::roles::{operands, Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram, Value};
use crate::tool_ends::form::{FieldUse, How, Insists};
use crate::tool_ends::left_out::LeftOut;

/// Enclosing expressions and statements looked at.
const MAX_UP: usize = 80;
/// Names followed for what a condition asks.
const MAX_NAMES: usize = 3;

/// No field has this name.
pub(super) const NO_FIELD: &str = "";

pub(super) struct Fits<'a, 'p, 's> {
    pub(super) program: &'a PythonProgram<'s>,
    pub(super) roles: &'a Roles<'p, 's>,
    /// Whether other tools run the function as well. What it does with a value may be meant for
    /// them, unless it comes by whatever the call holds.
    pub(super) is_shared: bool,
    /// The function that is looked at, and those of its parameters that are fields.
    pub(super) function: At,
    pub(super) fields: BTreeSet<&'s str>,
}

impl<'s> Fits<'_, '_, 's> {
    /// The field that stands at `at`.
    pub(super) fn field(&self, at: At) -> Option<String> {
        if let Some(Role::Field(key, _)) = self.roles.of(at) {
            return Some(key);
        }
        let name = self.program.name_at(at)?;
        let is_field = name.0 == self.function.node && self.fields.contains(name.1);
        (is_field && holds(self.program, at) != Holds::Another).then(|| name.1.to_string())
    }

    /// What the code does with the field `key` that stands at `at`. Once the function asks
    /// whether it is there, nothing says that it is taken for granted.
    pub(super) fn uses(&self, tree: &Syntax<'s>, at: At, key: &str, asked: bool) -> Vec<FieldUse> {
        let mut found = self.how(tree, at);
        for how in &mut found {
            if let How::Takes { guarded, .. } = how {
                *guarded = asked;
            }
        }
        let place = self.program.place(at);
        let uses = found.into_iter().map(|how| FieldUse {
            always: self.always(tree, at, key),
            place: place.clone(),
            how,
        });
        let insists = insists(self.program, at).filter(|_| !self.is_filled_before(at, MAX_NAMES));
        let insists = insists.map(|(mut insists, by)| {
            insists.at_times = self.is_at_times(tree, by);
            FieldUse {
                always: self.always(tree, by, key),
                place: place.clone(),
                how: How::Insists(insists),
            }
        });
        let is_field = |at| self.field(at).is_some_and(|other| other == key);
        let refuses = refusals(self.program, at, &is_field).map(|(texts, first)| FieldUse {
            // It has to come by whatever any field holds, this one included.
            always: self.always(tree, first, NO_FIELD) && !self.is_at_times(tree, first),
            place: place.clone(),
            how: How::Refuses(texts),
        });
        let inside = read_inside(self.program, tree, at)
            .into_iter()
            .map(|one| FieldUse {
                always: false,
                place: self.program.place(one.at),
                how: How::Inside {
                    name: one.name,
                    of_items: one.of_items,
                    need: one.need,
                },
            });
        uses.chain(insists).chain(refuses).chain(inside).collect()
    }

    /// What it does with the field `key` that the call at `at` takes out by its name:
    /// `berth = text(args, "berth")`, `if not berth: raise ..`.
    pub(super) fn taken_out(
        &self,
        tree: &Syntax<'s>,
        at: At,
        key: &str,
        left_out: LeftOut,
    ) -> Vec<FieldUse> {
        let place = self.program.place(at);
        let one = |at: At, how| FieldUse {
            always: self.always(tree, at, key),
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
            _ if is_mended_later(tree, at.node) => return Vec::new(),
            LeftOut::Breaks => return vec![one(at, How::Wants)],
            LeftOut::Refuses => return vec![one(at, without(self.is_at_times(tree, at)))],
            LeftOut::Nothing | LeftOut::Empty => {}
        }
        let mut places = vec![at];
        let up = tree.parent(at.node);
        let name = tree.child(up, "left").filter(|_| tree.is(up, "assignment"));
        let name = name.and_then(|node| self.program.name_at(At { node, ..at }));
        if let Some(name) = name {
            // Once it holds something else, what is done with it says nothing.
            if self.program.bound(at.file, name).len() == 1 {
                let all = self.program.places(at.file, name);
                let all = all.filter(|node| tree.parent(*node) != up);
                places.extend(all.map(|node| At { node, ..at }));
            }
        }
        let is_asked = places.iter().any(|at| self.is_asked(tree, *at));
        let mut found = Vec::new();
        for at in places {
            let insists = insists(self.program, at);
            // An empty text is no `None`.
            let insists =
                insists.filter(|(i, _)| i.missing && (i.no || left_out != LeftOut::Empty));
            if let Some((_, by)) = insists {
                found.push(one(by, without(self.is_at_times(tree, by))));
            } else if left_out == LeftOut::Nothing && !is_asked {
                let mut how = self.how(tree, at).into_iter();
                if how.any(|how| matches!(how, How::Takes { .. })) {
                    found.push(one(at, How::Wants));
                }
            }
        }
        found
    }

    /// Whether a parameter always gets something: `placed(args.get("place", "."))`.
    fn is_filled_before(&self, at: At, left: usize) -> bool {
        let (Value::Param { function, index }, Some(left)) =
            (self.program.value(at), left.checked_sub(1))
        else {
            return false;
        };
        let calls = self.roles.callers(function);
        let is_filled = |call: &At| {
            let given = self.program.given(*call, function).into_iter();
            let mut given = given.filter(|(own, _)| *own == index);
            given.next().is_some_and(|(_, given)| {
                is_filled(self.program, given) || self.is_filled_before(given, left)
            })
        };
        !calls.is_empty() && calls.iter().all(is_filled)
    }

    /// What it does where it asks for the key alone, at `at`: `if "tag" not in args: raise ..`.
    pub(super) fn asks_key(&self, tree: &Syntax<'s>, at: At, key: &str) -> Option<FieldUse> {
        let (mut insists, by) = insists_on_key(self.program, at)?;
        insists.at_times = self.is_at_times(tree, by);
        Some(FieldUse {
            always: self.always(tree, by, key),
            place: self.program.place(at),
            how: How::Insists(insists),
        })
    }

    /// What it does where it asks for several fields at once at `at`: `REQUIRED - args.keys()`.
    pub(super) fn asks_all(&self, tree: &Syntax<'s>, at: At) -> Vec<(String, FieldUse)> {
        let Some((keys, said)) = all_at_once(self.program, self.roles, at) else {
            return Vec::new();
        };
        let mut found = said
            .into_iter()
            .filter_map(|(node, truth)| insists_on_all(self.program, At { node, ..at }, truth));
        let Some((mut insists, by)) = found.next() else {
            return Vec::new();
        };
        insists.at_times = self.is_at_times(tree, by);
        let uses = keys.into_iter().map(|key| {
            let one = FieldUse {
                always: self.always(tree, by, &key),
                place: self.program.place(at),
                how: How::Insists(insists.clone()),
            };
            (key, one)
        });
        uses.collect()
    }

    /// Whether the comparison `node` of `value` stands beside another one of the same value:
    /// `kind != "a" and kind != "b"`.
    fn is_one_of_several(&self, tree: &Syntax<'s>, node: NodeId, value: NodeId) -> bool {
        let is_and = |node| {
            let operator = tree.child(node, "operator").map(|o| tree.text(o));
            operator == Some("and")
        };
        let mut top = node;
        loop {
            let up = tree.parent(top);
            if up == top || !(is_and(up) || tree.is(up, "parenthesized_expression")) {
                break;
            }
            top = up;
        }
        tree.subtree(top).any(|other| {
            other != node
                && tree.is(other, "comparison_operator")
                && operator(tree, other) == "!="
                && operands(tree, other)
                    .iter()
                    .any(|side| tree.text(*side) == tree.text(value))
        })
    }

    /// Whether the place is only reached where something holds that has nothing to do with the
    /// tool call.
    fn is_at_times(&self, tree: &Syntax<'s>, at: At) -> bool {
        if self.is_shared && !comes_by(self.roles, tree, at, self.function, false) {
            return true;
        }
        let mut node = at.node;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            if up == node || node == self.function.node {
                return false;
            }
            let is_branch = tree.field(node) == "consequence"
                || matches!(tree.kind(node), "elif_clause" | "else_clause");
            let condition = tree.child(up, "condition").filter(|_| is_branch);
            let is_beside = condition.is_some_and(|condition| {
                let mut parts = tree.subtree(condition);
                !parts.any(|node| self.roles.of(At { node, ..at }).is_some())
                    && !self.asks_a_field(tree, at, condition, MAX_NAMES)
            });
            if is_beside {
                return true;
            }
            node = up;
        }
        false
    }

    /// `args["id"]` itself, which fails without the field.
    pub(super) fn fails(&self, tree: &Syntax<'s>, at: At, key: &str) -> FieldUse {
        FieldUse {
            how: takes(None, false),
            always: self.always(tree, at, key),
            place: self.program.place(at),
        }
    }

    fn how(&self, tree: &Syntax<'s>, at: At) -> Vec<How> {
        let here = |node| At { node, ..at };
        let node = dressed(tree, at.node);
        let up = tree.parent(node);
        let field = tree.field(node);
        let texts_of = |nodes: Vec<NodeId>| {
            let found = nodes.into_iter();
            let found = found.filter_map(|node| self.program.text(here(node)));
            found.map(How::Is).collect::<Vec<_>>()
        };
        match tree.kind(up) {
            "attribute" if field == "object" => {
                let name = tree
                    .child(up, "attribute")
                    .map(|n| tree.text(n).to_string());
                let is_call = tree.is(tree.parent(up), "call") && tree.field(up) == "function";
                // `kind.value == "ship"` holds one of an `Enum` against a text.
                let is_value = name.as_deref() == Some("value") && !is_call;
                let mut found = vec![takes(name, is_call)];
                if is_value && tree.is(tree.parent(up), "comparison_operator") {
                    found.extend(self.compared(tree, here(up)));
                }
                found
            }
            "subscript" if field == "value" => vec![takes(None, false)],
            "comparison_operator" => self.compared(tree, here(node)),
            "match_statement" if field == "subject" => {
                let cases = tree.child(up, "body").into_iter();
                let cases = cases.flat_map(|body| tree.children(body));
                let patterns = cases.flat_map(|case| {
                    let patterns = tree.children(case).filter(|n| tree.is(*n, "case_pattern"));
                    patterns.collect::<Vec<_>>()
                });
                let strings = patterns.flat_map(|pattern| {
                    let all = tree.subtree(pattern).filter(|n| tree.is(*n, "string"));
                    all.collect::<Vec<_>>()
                });
                texts_of(strings.collect())
            }
            "argument_list" => {
                let callee = tree.child(tree.parent(up), "function").map(here);
                match callee.map(|callee| self.program.value(callee)) {
                    Some(Value::Outside(name)) => match name.as_str() {
                        "builtins.isinstance" | "builtins.type" => vec![How::AsksKind],
                        "builtins.len" => vec![takes(None, false)],
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    /// The texts that the value at `at` is held against in a comparison.
    fn compared(&self, tree: &Syntax<'s>, at: At) -> Vec<How> {
        let here = |node| At { node, ..at };
        let (node, up) = (at.node, tree.parent(at.node));
        let sides = operands(tree, up);
        let [left, right] = sides.as_slice() else {
            return Vec::new();
        };
        let other = if *left == node { *right } else { *left };
        match operator(tree, up).as_str() {
            "!=" if self.is_one_of_several(tree, up, node) => {
                let found = self.program.text(here(other));
                found.map(How::LeavesOut).into_iter().collect()
            }
            "==" | "!=" => {
                let found = self.program.text(here(other));
                found.map(How::Is).into_iter().collect()
            }
            "in" | "not in" if *left == node => {
                let list = bare(self.program, here(*right));
                let is_written = matches!(tree.kind(list.node), "list" | "tuple" | "set");
                let found = texts(self.program, list).filter(|_| is_written);
                found.into_iter().flatten().map(How::Is).collect()
            }
            "in" | "not in" => vec![takes(None, false)],
            _ => Vec::new(),
        }
    }

    /// Whether the code at `at` asks for the value of the field as such, so it knows that there
    /// may be none: `if text`, `text or ""`, `text is None`, or it gives it another value.
    pub(super) fn is_asked(&self, tree: &Syntax<'s>, at: At) -> bool {
        let node = dressed(tree, at.node);
        let up = tree.parent(node);
        match tree.kind(up) {
            "boolean_operator" | "not_operator" | "assert_statement" | "if_clause" => true,
            "if_statement" | "elif_clause" | "while_statement" => tree.field(node) == "condition",
            "conditional_expression" => tree.children(up).nth(1) == Some(node),
            "comparison_operator" => operands(tree, up)
                .into_iter()
                .any(|side| tree.is(side, "none")),
            "assignment" | "augmented_assignment" | "named_expression" => {
                matches!(tree.field(node), "left" | "name")
            }
            "argument_list" => {
                let callee = tree.child(tree.parent(up), "function");
                callee.is_some_and(|c| matches!(tree.text(c), "bool" | "isinstance"))
            }
            _ => false,
        }
    }

    /// Whether the place is reached whatever the other fields hold.
    pub(super) fn always(&self, tree: &Syntax<'s>, at: At, key: &str) -> bool {
        let asks = |node: Option<NodeId>| {
            node.is_some_and(|node| self.asks_a_field(tree, at, node, MAX_NAMES))
        };
        let fails_too = |node: Option<NodeId>| node.is_some_and(|n| self.takes(tree, at, n, key));
        let mut node = at.node;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            if up == node || node == self.function.node {
                return true;
            }
            let field = tree.field(node);
            let is_clause = matches!(tree.kind(node), "elif_clause" | "else_clause");
            match tree.kind(up) {
                "if_statement" | "elif_clause" if field == "consequence" => {
                    let around = if tree.is(up, "elif_clause") {
                        tree.parent(up)
                    } else {
                        up
                    };
                    let clauses = tree.children(around);
                    let other = clauses.filter(|n| tree.is(*n, "else_clause")).last();
                    if asks(tree.child(up, "condition")) && !fails_too(other) {
                        return false;
                    }
                }
                "if_statement" if is_clause => {
                    let then = tree.child(up, "consequence");
                    let own = tree.child(node, "condition");
                    let first = tree.child(up, "condition");
                    if (asks(first) || asks(own)) && !fails_too(then) {
                        return false;
                    }
                }
                "conditional_expression" => {
                    let parts: Vec<NodeId> = tree.children(up).collect();
                    let index = parts.iter().position(|n| *n == node);
                    let other = match index {
                        Some(0) => parts.get(2),
                        Some(2) => parts.first(),
                        _ => None,
                    };
                    if index != Some(1) && asks(parts.get(1).copied()) && !fails_too(other.copied())
                    {
                        return false;
                    }
                }
                "boolean_operator" if field == "right" && asks(tree.child(up, "left")) => {
                    return false;
                }
                "match_statement" if field == "body" && asks(tree.child(up, "subject")) => {
                    return false;
                }
                "except_clause" => return false,
                "block" => {
                    let mut before = tree.children(up).take_while(|n| *n != node);
                    let is_left = before.any(|n| {
                        let then = tree.child(n, "consequence");
                        let last = then.and_then(|then| tree.children(then).last());
                        let leaves = last.is_some_and(|n| {
                            matches!(
                                tree.kind(n),
                                "return_statement"
                                    | "raise_statement"
                                    | "continue_statement"
                                    | "break_statement"
                            )
                        });
                        tree.is(n, "if_statement")
                            && leaves
                            && asks(tree.child(n, "condition"))
                            && !self.refuses_another(tree, at, n, key)
                    });
                    if is_left {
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
    /// `if args["kind"] == "ship": ..`.
    pub(super) fn is_for_one_value(&self, tree: &Syntax<'s>, at: At, key: &str) -> bool {
        let here = |node| At { node, ..at };
        let is_field = |node| self.field(here(node)).as_deref() == Some(key);
        let is_value = |node| self.program.text(here(node)).is_some();
        let asks = |condition: NodeId| {
            // `known and args["kind"] == "ship"`.
            let mut open = vec![condition];
            while let Some(node) = open.pop() {
                match tree.kind(node) {
                    "parenthesized_expression" => open.extend(tree.children(node)),
                    "boolean_operator" if operator(tree, node) == "and" => {
                        open.extend(operands(tree, node));
                    }
                    "comparison_operator" if operator(tree, node) == "==" => {
                        if let [one, other] = operands(tree, node)[..] {
                            if is_field(one) && is_value(other) || is_field(other) && is_value(one)
                            {
                                return true;
                            }
                        }
                    }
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
                "if_statement" | "elif_clause" if tree.field(node) == "consequence" => {
                    tree.child(up, "condition")
                }
                "conditional_expression" => {
                    let parts: Vec<NodeId> = tree.children(up).collect();
                    parts
                        .get(1)
                        .copied()
                        .filter(|_| parts.first() == Some(&node))
                }
                "case_clause" => {
                    let subject = tree.child(tree.parent(tree.parent(up)), "subject");
                    if subject.is_some_and(is_field) {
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

    /// `if not args.get("other"): raise ..`: whatever comes after it has nothing to do with the
    /// other field.
    fn refuses_another(&self, tree: &Syntax<'s>, at: At, branch: NodeId, key: &str) -> bool {
        let condition = tree.child(branch, "condition");
        let has_it = condition.is_some_and(|condition| {
            tree.subtree(condition).any(|node| {
                let one = At { node, ..at };
                let is_read = matches!(tree.kind(tree.parent(node)), "attribute" | "subscript");
                let role = self.roles.of(one);
                self.field(one).as_deref() == Some(key)
                    || (!is_read && role.is_some_and(|role| role.is_whole()))
            })
        });
        let then = tree.child(branch, "consequence");
        !has_it && then.is_some_and(|then| refuses(tree, then))
    }

    /// Whether the code in `node` takes something from the same field.
    fn takes(&self, tree: &Syntax<'s>, at: At, node: NodeId, key: &str) -> bool {
        tree.subtree(node).any(|n| {
            let n = At { node: n, ..at };
            let is_name = matches!(tree.kind(n.node), "identifier" | "subscript" | "call");
            is_name
                && self.field(n).as_deref() == Some(key)
                && (self.how(tree, n))
                    .iter()
                    .any(|how| matches!(how, How::Takes { .. }))
        })
    }

    /// Whether a condition asks for the value of a field itself.
    fn asks_a_field(&self, tree: &Syntax<'s>, at: At, node: NodeId, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return true;
        };
        let here = |node| At { node, ..at };
        let node = bare(self.program, here(node)).node;
        if self.field(here(node)).is_some() {
            return true;
        }
        let asks = |node| self.asks_a_field(tree, at, node, left + 1);
        match tree.kind(node) {
            "not_operator" | "boolean_operator" => tree.children(node).any(asks),
            "comparison_operator" => operands(tree, node).into_iter().any(asks),
            // A function that gets all of them, or `isinstance(kind, str)`.
            "call" => self.program.arguments(here(node)).iter().any(|a| {
                let role = self.roles.of(here(a.value));
                role.is_some_and(|role| role.is_whole())
                    || (self.field(here(a.value)).is_some()
                        && self.program.callee(here(node)).is_some())
            }),
            "identifier" => {
                let name = self.program.name_at(here(node));
                let bound = name.map_or(&[][..], |name| self.program.bound(at.file, name));
                bound.iter().any(|bound| match bound {
                    Bound::Value(value) => self.asks_a_field(tree, at, *value, left),
                    _ => false,
                })
            }
            _ => false,
        }
    }
}

fn takes(name: Option<String>, is_call: bool) -> How {
    How::Takes {
        name,
        is_call,
        guarded: false,
    }
}

/// The expression with the parentheses around it.
fn dressed(tree: &Syntax<'_>, node: NodeId) -> NodeId {
    let mut node = node;
    while tree.is(tree.parent(node), "parenthesized_expression") && node != tree.root() {
        node = tree.parent(node);
    }
    node
}
