//! Code that picks a tool by its name and gives up at one it does not know:
//! `default: throw new Error("Unknown tool")`. Whatever else gets the call on the way there does not
//! run the tool.

use std::collections::{BTreeSet, HashSet};

use super::flow::Flow;
use super::missing::leaves;
use super::uses::Use;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::client_server::Place;
use crate::tool_ends::arms::are_apart;
use crate::tool_ends::form::GivesUp;
use crate::tool_ends::names::Names;
use crate::tool_ends::words::says_unknown;

/// Functions between the one that picks and another use of the call.
const MAX_FUNCTIONS: usize = 200;

/// The names at which the code around the places `picks` always gives up, and the uses of the call
/// that change nothing about it.
pub(super) fn of(flow: &Flow<'_, '_, '_>, picks: &[At], uses: &[Use]) -> Option<GivesUp> {
    let home = home_of(flow, *picks.first()?)?;
    if picks.iter().any(|at| home_of(flow, *at) != Some(home)) {
        return None;
    }
    let around = Around::of(flow, home, flow.owner(*picks.first()?));
    let names = names(flow, home)?.and(&around.answers_before()?.not());
    if !names.is_rest() {
        return None;
    }
    let spared = uses.iter().filter(|one| around.leads_past(one));
    let spared = spared.map(|one| (Place::of(flow.program, one.at), one.reason.clone()));
    Some(GivesUp {
        names,
        spared: spared.collect::<BTreeSet<_>>(),
    })
}

/// The function that is written around a place.
fn home_of(flow: &Flow<'_, '_, '_>, at: At) -> Option<At> {
    let module = flow.program.module(at.file)?;
    let node = module.function_of(at.node)?;
    Some(At { node, ..at })
}

fn names(flow: &Flow<'_, '_, '_>, home: At) -> Option<Names> {
    let module = flow.program.module(home.file)?;
    let tree = &module.tree;
    let (mut refused, mut answered) = (Names::none(), Names::none());
    for node in tree.subtree(home.node) {
        let at = At { node, ..home };
        let is_throw = tree.is(node, "throw_statement");
        if !(is_throw || tree.is(node, "return_statement")) || home_of(flow, at) != Some(home) {
            continue;
        }
        if is_throw || only_refuses(flow, at) {
            if by_name_alone(flow, at, home) {
                refused = refused.or(&flow.within(at).names);
            }
        } else if !is_told_of_an_error(flow, at, home) {
            answered = answered.or(&flow.within(at).names);
        }
    }
    let names = refused.and(&answered.not());
    // A name nobody wrote down has to be among them.
    names.is_rest().then_some(names)
}

/// Whether a `return` gives back nothing but a text that says no: `return "Unknown tool: " + name`.
fn only_refuses(flow: &Flow<'_, '_, '_>, at: At) -> bool {
    let Some(module) = flow.program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    says_unknown(&written(tree, at.node))
        && tree
            .children(at.node)
            .all(|n| is_plain(flow, At { node: n, ..at }))
}

/// The words of an answer, without the names of the functions that make it.
fn written(tree: &Syntax<'_>, at: NodeId) -> String {
    let made_by = match tree.kind(at) {
        "string" | "template_string" => return tree.text(at).to_string(),
        "call" | "call_expression" => tree.child(at, "function"),
        "new_expression" => tree.child(at, "constructor"),
        _ => None,
    };
    let mut parts = tree
        .children(at)
        .filter(|part| Some(*part) != made_by)
        .peekable();
    match parts.peek() {
        Some(_) => parts.map(|part| written(tree, part)).collect(),
        None => tree.text(at).to_string(),
    }
}

/// Whether a value is written out where it stands, but for the name of the tool and what the call
/// brings besides.
fn is_plain(flow: &Flow<'_, '_, '_>, at: At) -> bool {
    let Some(module) = flow.program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    if flow.is_name(at) {
        return true;
    }
    let plain = |node| is_plain(flow, At { node, ..at });
    let child = |field| tree.child(at.node, field);
    match tree.kind(at.node) {
        "identifier" | "shorthand_property_identifier" | "spread_element" | "await_expression" => {
            false
        }
        "call_expression" | "new_expression" => module.arguments(at.node).into_iter().all(plain),
        "member_expression" => child("object").is_some_and(|node| {
            // `call.id`.
            flow.roles.of(At { node, ..at }).is_some() || plain(node)
        }),
        "pair" => child("value").is_some_and(plain),
        "as_expression" | "satisfies_expression" => {
            tree.children(at.node).next().is_some_and(plain)
        }
        _ => tree.children(at.node).all(plain),
    }
}

/// Whether nothing but the name decides that the code gets to `at`.
fn by_name_alone(flow: &Flow<'_, '_, '_>, at: At, home: At) -> bool {
    let Some(module) = flow.program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut node = at.node;
    while node != home.node {
        let up = tree.parent(node);
        if up == node {
            break;
        }
        let field = tree.field(node);
        let is_known = match tree.kind(up) {
            "if_statement" if field != "condition" => {
                tree.child(up, "condition").is_some_and(|condition| {
                    let decides = flow.decides(At {
                        node: condition,
                        ..at
                    });
                    decides.fails == decides.holds.not() && decides.fails != Names::all()
                })
            }
            "switch_case" | "switch_default" => {
                let switch = tree.parent(tree.parent(up));
                let value = tree.child(switch, "value");
                value.is_some_and(|node| flow.is_name(At { node, ..at }))
            }
            "catch_clause" | "finally_clause" | "ternary_expression" => false,
            _ => true,
        };
        if !is_known {
            return false;
        }
        node = up;
    }
    true
}

/// Whether the answer is given where something went wrong before.
fn is_told_of_an_error(flow: &Flow<'_, '_, '_>, at: At, home: At) -> bool {
    let Some(module) = flow.program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut node = at.node;
    while node != home.node {
        let up = tree.parent(node);
        if tree.is(up, "catch_clause") {
            return true;
        }
        if up == node {
            break;
        }
        node = up;
    }
    false
}

/// The function that picks, and the ones that call it on the way.
struct Around<'f, 'a, 'p, 's> {
    flow: &'f Flow<'a, 'p, 's>,
    /// As it is written, and as [`Flow::owner`] says.
    home: At,
    owner: At,
    /// Each with the calls in it that lead to `owner`.
    callers: Vec<(At, At)>,
}

impl<'f, 'a, 'p, 's> Around<'f, 'a, 'p, 's> {
    fn of(flow: &'f Flow<'a, 'p, 's>, home: At, owner: At) -> Self {
        let mut callers = Vec::new();
        let mut open = vec![owner];
        let mut seen = HashSet::from([owner]);
        while let Some(function) = open.pop() {
            for call in flow.roles.callers_of(function) {
                let from = flow.owner(*call);
                callers.push((from, *call));
                if seen.len() < MAX_FUNCTIONS && seen.insert(from) {
                    open.push(from);
                }
            }
        }
        Around {
            flow,
            home,
            owner,
            callers,
        }
    }

    /// Whether the code at `one` is on the way to `owner`, or below it, and never runs in its
    /// place: `isMine(name) ? run(name, args) : remote(name, args)`.
    fn leads_past(&self, one: &Use) -> bool {
        let mut open = vec![one.at];
        let mut seen = HashSet::new();
        let mut is_met = false;
        while let Some(at) = open.pop() {
            if self.is_a_way_out(at) {
                return false;
            }
            let function = self.flow.owner(at);
            if function == self.owner {
                // Another handler of the same file is not on the way.
                if !self.is_at_home(at) {
                    return false;
                }
                is_met = true;
                continue;
            }
            let ways = self.callers.iter().filter(|(from, _)| *from == function);
            let mut is_around = false;
            for (_, call) in ways {
                is_around = true;
                if !self.is_beside(at, *call) || self.are_apart(at, *call) {
                    return false;
                }
            }
            is_met |= is_around;
            if is_around || !seen.insert(function) || seen.len() > MAX_FUNCTIONS {
                continue;
            }
            let from = self.flow.roles.callers_of(function);
            // Nobody is seen to call it: it may run for any reason.
            if from.is_empty() {
                return false;
            }
            open.extend(from);
        }
        is_met
    }

    fn is_at_home(&self, at: At) -> bool {
        self.is_in(self.home, at)
    }

    /// Whether `at` is written in the same function as `call`, or in one inside it.
    fn is_beside(&self, at: At, call: At) -> bool {
        match home_of(self.flow, call) {
            Some(around) => self.is_in(around, at),
            None => at.file == call.file,
        }
    }

    fn is_in(&self, function: At, at: At) -> bool {
        let Some(module) = self.flow.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let ((from, to), (start, end)) = (tree.span(function.node), tree.span(at.node));
        at.file == function.file && from <= start && end <= to
    }

    /// Whether something else is run once the code gave up: `catch { return remote(name, args) }`.
    fn is_a_way_out(&self, at: At) -> bool {
        let Some(module) = self.flow.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let (mut node, mut is_used) = (at.node, true);
        loop {
            let up = tree.parent(node);
            if up == node || is_function(tree.kind(node)) {
                return false;
            }
            match tree.kind(up) {
                "expression_statement" => is_used = false,
                "return_statement" => is_used = !only_refuses(self.flow, At { node: up, ..at }),
                "catch_clause" => return is_used,
                _ => {}
            }
            node = up;
        }
    }

    /// The names for which a function on the way gives an answer before it gets there.
    fn answers_before(&self) -> Option<Names> {
        let mut found = Names::none();
        for (_, call) in &self.callers {
            let module = self.flow.program.module(call.file)?;
            let tree = &module.tree;
            let around = home_of(self.flow, *call);
            let node = around.map_or(tree.root(), |around| around.node);
            let start = tree.span(call.node).0;
            for node in tree.subtree(node) {
                let at = At { node, ..*call };
                if tree.is(node, "return_statement")
                    && tree.span(node).1 <= start
                    && home_of(self.flow, at) == around
                    && !only_refuses(self.flow, at)
                {
                    found = found.or(&self.flow.within(at).names);
                }
            }
        }
        Some(found)
    }

    fn are_apart(&self, at: At, call: At) -> bool {
        let Some(module) = self.flow.program.module(at.file) else {
            return true;
        };
        at.file != call.file
            || are_apart(&module.tree, at.node, call.node, |then| {
                leaves(module, then)
            })
    }
}
