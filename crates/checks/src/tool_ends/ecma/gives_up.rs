//! Code that picks a tool by its name and gives up at one it does not know:
//! `default: throw new Error("Unknown tool")`. Whatever else gets the call on the way there does not
//! run the tool.

use std::collections::HashSet;

use super::flow::Flow;
use super::missing::leaves;
use super::uses::Use;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, Value};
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
    let serves = around.serves();
    let on_the_way = around.callers.iter().map(|(_, call)| *call);
    let on_the_way = std::iter::once(home)
        .chain(on_the_way)
        .map(|at| Place::of(flow.program, at).file);
    let apart = uses
        .iter()
        .filter(|one| serves.is_some() && around.lies_apart(one));
    let apart = apart.map(|one| (Place::of(flow.program, one.at), one.reason.clone()));
    Some(GivesUp {
        names,
        spared: spared.collect(),
        apart: apart.collect(),
        on_the_way: on_the_way.collect(),
        serves,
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
    let kept = kept(flow, home);
    let all = kept.iter().map(|one| &one.names);
    let mut refused = all.fold(Names::none(), |all, one| all.or(one));
    let mut answered = Names::none();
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
            // `result = "Unknown tool"` and then `return result`.
            let given = kept.iter().filter(|one| one.is_in(tree, at));
            let names = given.fold(flow.within(at).names.clone(), |names, one| {
                names.and(&one.names.not())
            });
            answered = answered.or(&names);
        }
    }
    let names = refused.and(&answered.not());
    // A name nobody wrote down has to be among them.
    names.is_rest().then_some(names)
}

/// A variable that holds a text that says no, for these names: `default: result = "Unknown tool"`.
struct Refusal<'s> {
    held_in: &'s str,
    from: usize,
    names: Names,
}

impl Refusal<'_> {
    /// Whether the code at `at` uses the variable once it holds the text.
    fn is_in(&self, tree: &Syntax<'_>, at: At) -> bool {
        let mut nodes = tree.subtree(at.node);
        tree.span(at.node).0 >= self.from
            && nodes.any(|n| tree.is(n, "identifier") && tree.text(n) == self.held_in)
    }
}

fn kept<'s>(flow: &Flow<'_, '_, 's>, home: At) -> Vec<Refusal<'s>> {
    let Some(module) = flow.program.module(home.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let here = |node| At { node, ..home };
    let writes = tree.subtree(home.node).filter_map(|node| {
        let (to, value) = match tree.kind(node) {
            "assignment_expression" | "augmented_assignment_expression" => ("left", "right"),
            "variable_declarator" => ("name", "value"),
            _ => return None,
        };
        let to = tree.child(node, to)?;
        let name = tree.is(to, "identifier").then(|| tree.text(to))?;
        Some((name, here(node), here(tree.child(node, value)?)))
    });
    let writes: Vec<(&str, At, At)> = writes.collect();
    let refusals = writes.iter().filter(|(_, at, value)| {
        says_unknown(&written(tree, value.node))
            && is_plain(flow, *value)
            && by_name_alone(flow, *at, home)
    });
    let refusals = refusals.map(|(name, at, _)| Refusal {
        held_in: name,
        from: tree.span(at.node).1,
        names: flow.within(*at).names.clone(),
    });
    // Nothing puts another answer in its place, `result = short(result)` aside.
    let stays = |one: &Refusal<'_>| {
        let mut later = writes.iter().filter(|(name, at, _)| {
            *name == one.held_in
                && tree.span(at.node).0 >= one.from
                && flow.within(*at).names.and(&one.names) != Names::none()
        });
        later.all(|(_, _, value)| {
            let mut nodes = tree.subtree(value.node).map(here);
            one.is_in(tree, *value)
                && !nodes.any(|at| flow.roles.of(at).is_some_and(|role| role.is_whole()))
        })
    };
    refusals.filter(stays).collect()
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
            // Before that there is no tool call that anything could answer.
            for call in flow.calls_with_a_role(function) {
                let from = flow.owner(call);
                callers.push((from, call));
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
            let function = self.flow.owner(at);
            if function == self.owner {
                // Another handler of the same file is not on the way.
                if !self.is_at_home(at) || self.is_a_way_out(at) {
                    return false;
                }
                is_met = true;
                continue;
            }
            let ways = self.callers.iter().filter(|(from, _)| *from == function);
            let mut is_around = false;
            // `counted(() => run(name, args))` has the call inside.
            let holds_one = ways.clone().any(|(_, call)| self.is_in(at, *call));
            for (_, call) in ways {
                is_around = true;
                if !holds_one && (!self.is_beside(at, *call) || self.are_apart(at, *call)) {
                    return false;
                }
            }
            if is_around && self.is_a_way_out(at) {
                return false;
            }
            is_met |= is_around;
            if is_around || !seen.insert(function) || seen.len() > MAX_FUNCTIONS {
                continue;
            }
            let mut from = self.flow.calls_with_a_role(function);
            let is_by_name = self.flow.is_run_by_name(function);
            if from.is_empty() && !is_by_name {
                from.extend(self.flow.roles.callers_of(function));
            }
            // The code of another tool. One that nobody is seen to call may run for any reason.
            match is_by_name {
                true => is_met = true,
                false if from.is_empty() => return false,
                false => {}
            }
            open.extend(from);
        }
        is_met
    }

    /// The list of tools of the server that gets here, when it is the only one that does.
    fn serves(&self) -> Option<Place> {
        let handlers = self.flow.roles.handlers();
        let program = self.flow.program;
        let asked = self.callers.iter().filter(|(_, call)| {
            let module = program.module(call.file);
            module.is_some_and(|module| handlers.is_in_a_call(&module.tree, *call))
        });
        let files: HashSet<_> = asked.map(|(_, call)| call.file).collect();
        let file = files.iter().next().filter(|_| files.len() == 1)?;
        let list = handlers.list_by_hand(*file)?;
        // `{ tools: TOOLS }`.
        let list = match program.value(list) {
            Value::Code(list) => list,
            _ => list,
        };
        Some(Place::of(program, list))
    }

    /// Whether no known way joins `one` with the code that gets here.
    fn lies_apart(&self, one: &Use) -> bool {
        let mut open = vec![one.at];
        let mut seen = HashSet::new();
        while let Some(at) = open.pop() {
            let function = self.flow.owner(at);
            let is_joined =
                function == self.owner || self.callers.iter().any(|(from, _)| *from == function);
            if is_joined || self.flow.is_run_by_name(function) || seen.len() > MAX_FUNCTIONS {
                return false;
            }
            if seen.insert(function) {
                open.extend(self.flow.roles.callers_of(function));
            }
        }
        true
    }

    fn is_at_home(&self, at: At) -> bool {
        self.is_in(self.home, at)
    }

    /// Whether one of `at` and `call` is written in the function of the other, or inside it.
    fn is_beside(&self, at: At, call: At) -> bool {
        let is_around = |one, other| match home_of(self.flow, one) {
            Some(around) => self.is_in(around, other),
            None => false,
        };
        let is_loose = home_of(self.flow, call).is_none() && at.file == call.file;
        is_loose || is_around(call, at) || is_around(at, call)
    }

    fn is_in(&self, around: At, at: At) -> bool {
        if at.file != around.file {
            return false;
        }
        let Some(module) = self.flow.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let ((from, to), (start, end)) = (tree.span(around.node), tree.span(at.node));
        from <= start && end <= to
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
            // What a server answers to another message is no answer to a call.
            let handlers = self.flow.roles.handlers();
            let is_of_a_call = handlers.is_in_a_call(tree, *call);
            for node in tree.subtree(node) {
                let at = At { node, ..*call };
                if is_of_a_call && !handlers.is_in_a_call(tree, at) {
                    continue;
                }
                if tree.is(node, "return_statement")
                    && tree.span(node).1 <= start
                    && home_of(self.flow, at) == around
                    && !only_refuses(self.flow, at)
                    // `return run(name, args)` in one arm, and the same in another.
                    && !self.callers.iter().any(|(_, way)| self.is_in(at, *way))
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
