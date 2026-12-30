//! Every place where a tool call, its name or its arguments stand, and whether what is done with
//! it there is understood.
//!
//! The list of what is understood is short on purpose: a value gets a name, a key of it is read,
//! it goes into a function of the repository, it is written to a log, or it is told to the model
//! or to people. Anything else is a [`Use`] that leaves tools open.

mod given;
mod quiet;

use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use super::dicts::{bare, is_log, made_texts, members, outside};
use super::dispatch::called;
use super::flow::{operator, Flow};
use super::listed::listed;
use super::mended::asks_for_none;
use super::needs::named_by_callers;
use super::own_list::is_of_the_description;
use super::registered::store_of;
use super::roles::{copies, operands, Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{Bound, PythonProgram, Value};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{
    is_record, What, COMPARED, EVERY_OTHER, KEYS_READ, LOOKED_UP, TESTED,
};
use crate::tool_ends::words::{is_text_method, may_handle_calls};

/// Expressions and names followed from one place.
const MAX_STEPS: usize = 60;
/// Functions followed into one another to see whether they do anything.
const MAX_QUIET: usize = 3;

/// A use that was not understood.
pub(super) struct Use {
    pub(super) at: At,
    pub(super) reason: String,
    pub(super) names: Rc<Names>,
    /// The function it stands in, as [`Flow::owner`] says.
    pub(super) owner: At,
    /// Whether fields may be read or added there. Otherwise only a tool may run there.
    pub(super) hides_fields: bool,
    /// It only looks up or runs the code that tools hold beside their description.
    pub(super) spares_own: bool,
    /// The fields that are known to have their place where the value goes.
    pub(super) takes: BTreeSet<String>,
}

/// What becomes of a value at one place.
enum Fate {
    Understood,
    Loose(String),
    /// It goes to the code a tool holds beside its description.
    OwnCode(String),
    /// A callback is told of it and gives nothing back. It may run a tool that nothing else runs.
    Told(String),
}

use Fate::{Loose, Understood};

impl Fate {
    /// What becomes of a value that goes several ways: the first that is not understood, and one
    /// that is only told of it when there is none.
    fn of_all(ways: impl Iterator<Item = Fate>) -> Fate {
        let mut all = Understood;
        for way in ways {
            match way {
                Understood => {}
                Fate::Told(_) => all = way,
                _ => return way,
            }
        }
        all
    }
}

/// What the reader knows about the tables and the tools when it looks at the uses.
pub(super) struct Known<'k> {
    /// Calls that run what a table holds, with that table shown.
    pub(super) table_calls: &'k HashSet<At>,
    /// Where something is picked by the name, and the function that does.
    pub(super) picks: &'k HashSet<(At, At)>,
    /// The keys under which described tools hold their code.
    pub(super) own_keys: &'k BTreeSet<String>,
    /// The tables that functions put tools into, when each of them is read.
    pub(super) tables: &'k BTreeSet<String>,
}

pub(super) struct Uses<'f, 'a, 'p, 's> {
    pub(super) flow: &'f Flow<'a, 'p, 's>,
    pub(super) known: Known<'f>,
}

/// The files that handle tool calls: those with a word of a library, and those with a function
/// that gets a part of one.
pub(super) fn files(program: &PythonProgram<'_>, roles: &Roles<'_, '_>) -> BTreeSet<FileId> {
    let mut open: Vec<FileId> = program
        .files()
        .filter(|(_, tree)| {
            let source = tree.text(tree.root());
            may_handle_calls(source) || roles.may_carry(source)
        })
        .map(|(file, _)| file)
        .chain(roles.files_handed())
        .collect();
    let mut found = BTreeSet::new();
    while let Some(file) = open.pop() {
        let Some(tree) = program.tree(file).filter(|_| found.insert(file)) else {
            continue;
        };
        for node in tree.subtree(tree.root()).filter(|n| tree.is(*n, "call")) {
            let call = At { file, node };
            let gives = program.arguments(call).iter().any(|a| {
                let value = At {
                    file,
                    node: a.value,
                };
                roles.of(value).is_some()
            });
            if gives {
                open.extend(roles.callee(call).map(|function| function.file));
            }
        }
    }
    found
}

impl<'s> Uses<'_, '_, '_, 's> {
    fn program(&self) -> &PythonProgram<'s> {
        self.flow.program
    }

    /// The uses in one file that are not understood.
    pub(super) fn in_file(&self, file: FileId, found: &mut Vec<Use>) {
        let program = self.program();
        let Some(tree) = program.tree(file) else {
            return;
        };
        for node in tree.subtree(tree.root()) {
            let at = At { file, node };
            match tree.kind(node) {
                // The `key` of `args.key` and of `f(key=..)` is no name.
                "identifier" if program.name_at(at).is_none() => continue,
                "identifier" | "attribute" | "subscript" | "dictionary" => {}
                "call" => self.rest_call(tree, at, found),
                _ => continue,
            }
            let Some(role) = self.flow.roles.of(at) else {
                continue;
            };
            let what = match role {
                // Its class says which fields there are, and they are counted as read.
                Role::Checked(..) => continue,
                Role::Calls => What::Calls,
                Role::Name => What::Name,
                Role::Field(..) => What::Field,
                _ => What::Whole,
            };
            let mut is_told = false;
            let (reason, spares_own) = match self.fate(tree, at, what, false, MAX_STEPS) {
                Understood => continue,
                // Code for one tool may do what it likes with a field of it.
                Loose(_) if what == What::Field => (EVERY_OTHER.to_string(), false),
                Loose(reason) => {
                    let looks_up = reason == COMPARED || reason == LOOKED_UP;
                    (reason, looks_up)
                }
                Fate::OwnCode(reason) => (reason, true),
                Fate::Told(reason) => {
                    is_told = true;
                    (reason, false)
                }
            };
            let names = self.flow.names(at);
            if names.listed().is_some_and(BTreeSet::is_empty) {
                continue;
            }
            found.push(Use {
                at,
                reason,
                names,
                owner: self.flow.owner(at),
                // The name alone says nothing about the fields.
                hides_fields: !is_told && matches!(what, What::Whole | What::Calls),
                spares_own,
                takes: BTreeSet::new(),
            });
        }
    }

    /// A call that gets nothing of the tool call and runs only once other names were asked for:
    /// `else: refund()`.
    fn rest_call(&self, tree: &Syntax<'s>, call: At, found: &mut Vec<Use>) {
        let within = self.flow.within(call);
        let Some((start, end)) = within.rest.filter(|_| within.names.is_rest()) else {
            return;
        };
        let picks_again = self.known.picks.iter().any(|(pick, _)| {
            pick.file == call.file && {
                let (from, to) = tree.span(pick.node);
                start <= from && to <= end
            }
        });
        // A function that picks once more has a rest of its own.
        let picks_there = self.flow.roles.callee(call).is_some_and(|function| {
            let mut picks = self.known.picks.iter();
            picks.any(|(_, owner)| *owner == function)
        });
        if !picks_again && !picks_there && !self.is_quiet_call(tree, call, MAX_QUIET) {
            found.push(Use {
                at: call,
                reason: EVERY_OTHER.to_string(),
                names: self.flow.names(call),
                owner: self.flow.owner(call),
                hides_fields: false,
                spares_own: false,
                takes: BTreeSet::new(),
            });
        }
    }

    /// What is done with the value at `at`. `held`: it stands inside a list or a dict by now.
    fn fate(&self, tree: &Syntax<'s>, at: At, what: What, held: bool, left: usize) -> Fate {
        let program = self.program();
        let here = |node| At { node, ..at };
        if what == What::Whole && !held && listed(program, at).is_some() {
            return Understood;
        }
        let (mut node, mut what, mut held) = (at.node, what, held);
        for left in (0..left).rev() {
            let up = tree.parent(node);
            if up == node {
                return Understood;
            }
            let field = tree.field(node);
            let of_name = matches!(what, What::Name | What::OfName);
            node = match tree.kind(up) {
                "parenthesized_expression"
                | "await"
                | "concatenated_string"
                | "string"
                | "type_conversion"
                | "format_expression" => up,
                "named_expression" if field == "value" => {
                    if let Some(name) = tree.child(up, "name") {
                        match self.named(tree, here(name), what, held, left) {
                            Understood => {}
                            fate => return fate,
                        }
                    }
                    up
                }
                "conditional_expression" => {
                    let parts: Vec<NodeId> = tree.children(up).collect();
                    let [then, condition, other] = parts.as_slice() else {
                        return Loose(what.is_used());
                    };
                    if node == *condition {
                        return self.tested(at, what, &[*then, *other]);
                    }
                    let other = if node == *then { *other } else { *then };
                    if self.is_mixed(what, here(other)) {
                        return Loose(what.is_used());
                    }
                    up
                }
                "if_statement" | "elif_clause" => {
                    let around = if tree.is(up, "elif_clause") {
                        tree.parent(up)
                    } else {
                        up
                    };
                    let parts: Vec<NodeId> = tree
                        .children(around)
                        .filter(|n| tree.field(*n) != "condition")
                        .collect();
                    return self.tested(at, what, &parts);
                }
                "while_statement" | "if_clause" => {
                    return match what {
                        What::OfName => Loose(TESTED.to_string()),
                        _ => Understood,
                    };
                }
                "not_operator" => up,
                "boolean_operator" => {
                    let is_and = tree.child(up, "operator").map(|o| tree.text(o)) == Some("and");
                    if is_and && field == "left" && !is_in_condition(tree, up) {
                        let right = tree.child(up, "right");
                        return self.tested(at, what, &right.into_iter().collect::<Vec<_>>());
                    }
                    let other = if field == "left" { "right" } else { "left" };
                    let other = tree.child(up, other).filter(|_| !is_and);
                    if other.is_some_and(|other| self.is_mixed(what, here(other))) {
                        return Loose(what.is_used());
                    }
                    up
                }
                "comparison_operator" => {
                    if !of_name {
                        return Understood;
                    }
                    match self.compared(tree, here(up), node, what) {
                        Some(Understood) => return Understood,
                        Some(fate) => return fate,
                        None => {
                            what = What::OfName;
                            up
                        }
                    }
                }
                "match_statement" => {
                    return match what {
                        What::OfName => Loose(TESTED.to_string()),
                        What::Name if !self.shows_labels(tree, here(up)) => {
                            Loose(COMPARED.to_string())
                        }
                        _ => Understood,
                    };
                }
                "binary_operator" => {
                    if of_name {
                        what = What::OfName;
                    } else if what == What::Whole && self.flow.roles.of(here(up)).is_some() {
                        return Understood;
                    }
                    up
                }
                "attribute" => match self.member(tree, here(up), what, held) {
                    Ok(next) => {
                        (node, what) = next;
                        node
                    }
                    Err(fate) => return fate,
                },
                "subscript" if field == "value" => match what {
                    What::Whole if held && self.flow.roles.of(here(up)).is_some() => {
                        return Understood;
                    }
                    What::Whole if held => up,
                    What::Whole if self.is_a_cut(here(up), what) => {
                        what = What::Said;
                        up
                    }
                    What::Whole => return self.key(tree, here(up)),
                    What::Calls => return Understood,
                    What::Name | What::OfName => {
                        what = What::OfName;
                        up
                    }
                    What::Field | What::Said => up,
                },
                "subscript" => match what {
                    What::Name | What::OfName => return self.index(tree, here(up), what),
                    What::Field => up,
                    // `raw[raw.find("{"):]`.
                    _ if self.is_a_cut(here(up), what) => {
                        what = What::Said;
                        up
                    }
                    _ => return Loose(what.is_used()),
                },
                "slice" => return Understood,
                "assignment" | "augmented_assignment" => {
                    if field != "right" {
                        return Understood;
                    }
                    let target = tree.child(up, "left");
                    // `self.name = name` of a class that carries a tool call.
                    let is_kept = target.is_some_and(|t| tree.is(t, "attribute"))
                        && (program.function_of(at))
                            .is_some_and(|init| self.flow.roles.keeps_a_call(init));
                    if is_kept && !held {
                        return Understood;
                    }
                    // `args, error = parse(text)`: the name that gets them has its own places.
                    let is_apart = |t: &NodeId| {
                        let is_pattern = matches!(tree.kind(*t), "pattern_list" | "tuple_pattern");
                        let mut names = tree.children(*t);
                        is_pattern && names.any(|n| self.flow.roles.of(here(n)).is_some())
                    };
                    if held && target.as_ref().is_some_and(is_apart) {
                        return Understood;
                    }
                    return match target.filter(|t| tree.is(*t, "identifier")) {
                        Some(name) => self.named(tree, here(name), what, held, left),
                        // `shown["arguments"] = args`, on something of this function.
                        None if what == What::Whole => {
                            let on = target
                                .filter(|t| tree.is(*t, "subscript"))
                                .and_then(|t| tree.child(t, "value"))
                                .filter(|on| {
                                    let made = program.value(here(*on));
                                    matches!(made, Value::Code(made)
                                        if program.kind(made) == "dictionary")
                                })
                                .and_then(|on| program.name_at(here(on)));
                            on.map_or_else(
                                || Loose(what.is_used()),
                                |on| self.everywhere(tree, at.file, on, what, true, left),
                            )
                        }
                        None => Loose(what.is_used()),
                    };
                }
                "expression_list" | "list" | "tuple" | "set" => {
                    // `name, args = call.name, call.input`.
                    let around = tree.parent(up);
                    let target = tree
                        .child(around, "left")
                        .filter(|_| tree.is(around, "assignment") && tree.field(up) == "right");
                    if let Some(target) =
                        target.filter(|t| matches!(tree.kind(*t), "pattern_list" | "tuple_pattern"))
                    {
                        let index = tree.children(up).position(|n| n == node);
                        let name = index.and_then(|i| tree.children(target).nth(i));
                        return match name.filter(|n| tree.is(*n, "identifier")) {
                            Some(name) => self.named(tree, here(name), what, held, left),
                            None => Loose(what.is_used()),
                        };
                    }
                    held = true;
                    up
                }
                "dictionary_splat" => {
                    let around = tree.parent(up);
                    if tree.is(around, "dictionary") {
                        if self.flow.roles.of(here(around)).is_some() {
                            return Understood;
                        }
                        held = true;
                        around
                    } else {
                        return self.argument(tree, here(up), what, held);
                    }
                }
                "list_splat" if tree.is(tree.parent(up), "argument_list") => {
                    return self.argument(tree, here(up), what, true);
                }
                "list_splat" => up,
                "keyword_argument" | "argument_list" => {
                    let kept = given::keeps_it(program, tree, here(node));
                    let is_new = |call: &At| !self.flow.roles.is_kept_by(*call);
                    if let Some(call) = kept.filter(is_new).filter(|_| what == What::Whole) {
                        held = true;
                        node = call.node;
                        continue;
                    }
                    match self.passed(tree, here(node), what, held, left) {
                        Ok(next) => {
                            (node, what) = next;
                            node
                        }
                        Err(fate) => return fate,
                    }
                }
                "pair"
                    if what == What::Whole
                        && tree
                            .child(up, "key")
                            .and_then(|key| program.text(here(key)))
                            .is_some_and(|key| is_record(&key)) =>
                {
                    return Fate::Told(what.is_used());
                }
                "pair" => {
                    held = true;
                    up
                }
                "dictionary" => {
                    if self.is_message(&members(program, here(up))) {
                        return Understood;
                    }
                    up
                }
                "interpolation" => {
                    if of_name {
                        what = What::OfName;
                    } else if what == What::Whole && says_more(tree, tree.parent(up)) {
                        (what, held) = (What::Said, false);
                    } else if what != What::Said {
                        held = true;
                    }
                    up
                }
                "return_statement" => return self.returned(at, what, held, left),
                // `yield {"type": "tool_start", "name": name}` tells whoever listens.
                "yield" if held => return Fate::Told(what.is_used()),
                "lambda" if field == "body" => return self.returned(at, what, held, left),
                "list_comprehension"
                | "generator_expression"
                | "set_comprehension"
                | "dictionary_comprehension"
                    if field == "body" =>
                {
                    if self.flow.roles.of(here(up)).is_some() {
                        return Understood;
                    }
                    held = true;
                    up
                }
                "for_statement" | "for_in_clause" => {
                    return match what {
                        // `any("path" in key for key in args)`.
                        What::Whole if field == "right" && self.is_only_asked(tree, here(up)) => {
                            Understood
                        }
                        What::Whole if field == "right" && self.is_copied(here(up)) => Understood,
                        What::Whole if field == "right" && !self.is_told(tree, here(up)) => {
                            Loose(KEYS_READ.to_string())
                        }
                        What::Field if field == "right" => Loose(what.is_used()),
                        _ => Understood,
                    };
                }
                "expression_statement"
                | "raise_statement"
                | "delete_statement"
                | "assert_statement" => return Understood,
                // Where a name is declared or taken is no use of it, and a type does nothing.
                "parameters"
                | "lambda_parameters"
                | "default_parameter"
                | "typed_parameter"
                | "typed_default_parameter"
                | "type"
                | "pattern_list"
                | "tuple_pattern"
                | "as_pattern_target"
                | "dotted_name"
                | "keyword_pattern"
                | "case_pattern"
                | "global_statement"
                | "nonlocal_statement"
                | "list_splat_pattern"
                | "dictionary_splat_pattern"
                | "named_expression" => return Understood,
                _ => return Loose(what.is_used()),
            };
        }
        Loose(what.is_used())
    }

    /// Whether the code at `around` goes through the keys of the arguments, `for key, value in
    /// args.items()`, only to tell people: each key goes into a text or a log and nowhere else.
    fn is_told(&self, tree: &Syntax<'s>, around: At) -> bool {
        let here = |node| At { node, ..around };
        let Some(left) = tree.child(around.node, "left") else {
            return false;
        };
        let key = match tree.kind(left) {
            "identifier" => Some(left),
            _ => tree.children(left).next(),
        };
        let Some(name) = key.and_then(|key| self.program().name_at(here(key))) else {
            return false;
        };
        let mut places = self.program().places(around.file, name);
        places.all(|place| {
            Some(place) == key || {
                let up = tree.parent(place);
                let call = tree.parent(up);
                let callee = tree.child(call, "function").map_or("", |c| tree.text(c));
                tree.is(up, "interpolation") || (tree.is(up, "argument_list") && is_log(callee))
            }
        })
    }

    /// Whether the loop at `each` only makes a copy, which is followed.
    fn is_copied(&self, each: At) -> bool {
        copies::only_copies(self.program(), each, |at| {
            matches!(self.flow.roles.of(at), Some(Role::Args(_)))
        })
    }

    /// `any(.. for key in args)` and `all(..)`.
    fn is_only_asked(&self, tree: &Syntax<'s>, clause: At) -> bool {
        let generator = tree.parent(clause.node);
        let mut call = tree.parent(generator);
        if tree.is(call, "argument_list") {
            call = tree.parent(call);
        }
        let name = tree.is(call, "call").then(|| {
            outside(
                self.program(),
                At {
                    node: call,
                    ..clause
                },
            )
        });
        tree.is(clause.node, "for_in_clause")
            && matches!(
                name.flatten().as_deref(),
                Some("builtins.any" | "builtins.all")
            )
    }

    /// The value is what a branch asks for.
    fn tested(&self, at: At, what: What, parts: &[NodeId]) -> Fate {
        let quiet = |node: &NodeId| self.is_quiet(At { node: *node, ..at }, MAX_QUIET);
        // A test made from the name picks what runs, unless nothing runs there.
        if what != What::OfName || parts.iter().all(quiet) {
            Understood
        } else {
            Loose(TESTED.to_string())
        }
    }

    /// The name beside `==` or `in`. `None`: the answer is not known, and what is done with it
    /// says more.
    fn compared(
        &self,
        tree: &Syntax<'s>,
        comparison: At,
        node: NodeId,
        what: What,
    ) -> Option<Fate> {
        let program = self.program();
        let sides = operands(tree, comparison.node);
        let other = sides.iter().copied().find(|side| *side != node)?;
        let other = At {
            node: other,
            ..comparison
        };
        match operator(tree, comparison.node).as_str() {
            "in" | "not in" if sides.first() == Some(&node) => {
                let is_known = what == What::Name
                    && (self.flow.texts(other).is_some() || self.flow.made_texts(other).is_some());
                return is_known.then_some(Understood);
            }
            "==" | "!=" | "is" | "is not" => {}
            _ => return Some(Understood),
        }
        let is_known = || {
            // `next(t for t in TOOLS if t["name"] == name)` over a list that is shown.
            let mut generator = tree.parent(comparison.node);
            // `any(t["name"] == name for t in TOOLS)` has no condition of its own.
            if tree.is(generator, "if_clause") {
                generator = tree.parent(generator);
            }
            let mut call = tree.parent(generator);
            if tree.is(call, "argument_list") {
                call = tree.parent(call);
            }
            let found = self.flow.taken(At {
                node: call,
                ..other
            });
            found.flatten().is_some()
        };
        let is_shown = || program.text(other).is_some() || made_texts(program, other).is_some();
        let is_plain = what == What::Name && (is_shown() || is_known());
        Some(if program.source(other) == "None" || is_plain {
            Understood
        } else {
            Loose(COMPARED.to_string())
        })
    }

    /// Whether a `match` on the name writes out every name it asks for.
    fn shows_labels(&self, tree: &Syntax<'s>, statement: At) -> bool {
        let Some(body) = tree.child(statement.node, "body") else {
            return false;
        };
        let patterns = tree.subtree(body).filter(|n| tree.is(*n, "case_pattern"));
        patterns
            .filter(|n| !tree.is(tree.parent(*n), "case_pattern"))
            .filter_map(|n| tree.child_of_kind(n, "dotted_name"))
            // A single name takes whatever stands there; `Tool.GET` is a value.
            .filter(|n| tree.children(*n).count() > 1)
            .all(|node| self.program().text(At { node, ..statement }).is_some())
    }

    /// Something is read from it, or called on it. What goes on after that, or the end.
    fn member(
        &self,
        tree: &Syntax<'s>,
        member: At,
        what: What,
        held: bool,
    ) -> Result<(NodeId, What), Fate> {
        let program = self.program();
        let here = |node| At { node, ..member };
        let call = tree.parent(member.node);
        let is_called = tree.is(call, "call") && tree.field(member.node) == "function";
        let next = if is_called { call } else { member.node };
        let method = tree
            .child(member.node, "attribute")
            .map_or("", |m| tree.text(m));
        let text = tree.text(member.node);
        match what {
            What::Name | What::OfName => return Ok((next, What::OfName)),
            // `raw.replace("title", "name")` changes a field of the text.
            What::Said if is_called && self.asks_for_a_field(here(call)) => {
                return Err(Loose(KEYS_READ.to_string()));
            }
            What::Said => return Ok((next, what)),
            What::Field => return Ok((next, What::Field)),
            What::Whole if held => {
                // `job.args` is known by itself.
                let is_known = self.flow.roles.of(member).is_some();
                let arguments = program.arguments(At {
                    node: next,
                    ..member
                });
                let is_plain = |node| matches!(tree.kind(node), "string" | "integer");
                return if is_known {
                    Err(Understood)
                } else if is_called && !arguments.iter().all(|a| is_plain(a.value)) {
                    Err(Loose(what.goes_to(text)))
                } else {
                    Ok((next, what))
                };
            }
            _ if !is_called || held => return Err(Understood),
            // The call as a text.
            What::Whole if matches!(method, "model_dump_json" | "to_json") => {
                return Ok((next, What::Said));
            }
            // What is put into the list was looked at there.
            What::Calls if matches!(method, "append" | "extend" | "insert" | "clear" | "sort") => {
                return Err(Understood);
            }
            What::Calls | What::Whole => {}
        }
        let call = At {
            node: call,
            ..member
        };
        let first = program.arguments(call).first().map(|a| At {
            node: a.value,
            ..call
        });
        let shows_key = || first.is_some_and(|key| program.text(key).is_some());
        Err(match method {
            "get" | "pop" | "__getitem__" | "__contains__" if shows_key() => Understood,
            "get" if first.is_some_and(|key| is_of_the_description(program, key)) => Understood,
            "get" if named_by_callers(program, self.flow.roles, call).is_some() => Understood,
            "items" | "keys"
                if self.is_told(
                    tree,
                    At {
                        node: tree.parent(call.node),
                        ..call
                    },
                ) =>
            {
                Understood
            }
            "items" | "keys"
                if self.is_copied(At {
                    node: tree.parent(call.node),
                    ..call
                }) =>
            {
                Understood
            }
            "get" | "pop" | "items" | "keys" | "values" | "popitem" | "__iter__" => {
                Loose(KEYS_READ.to_string())
            }
            // The keys they add stand beside the arguments from then on.
            "update" | "setdefault" => Understood,
            _ if self.flow.roles.of(call).is_some() => Understood,
            "copy" => Understood,
            _ if self.is_of_a_text(call, method) => return Ok((call.node, What::Said)),
            _ => Loose(what.goes_to(text)),
        })
    }

    /// A method of a text is called on the arguments: see `ecma/uses.rs::of_text`.
    fn is_of_a_text(&self, call: At, method: &str) -> bool {
        let program = self.program();
        let on = program.child(call, "function");
        let on = on.and_then(|on| program.child(on, "object"));
        is_text_method(method)
            && matches!(
                on.and_then(|on| self.flow.roles.of(on)),
                Some(Role::Raw | Role::Args(_))
            )
            && !self.asks_for_a_field(call)
    }

    fn asks_for_a_field(&self, call: At) -> bool {
        let program = self.program();
        let mut arguments = program.arguments(call).into_iter();
        arguments.any(|a| {
            !asks_for_none(
                program,
                At {
                    node: a.value,
                    ..call
                },
            )
        })
    }

    /// `raw[raw.find("{"):]` of the arguments as the model wrote them, or `found[0]` of what was
    /// searched for in them.
    fn is_a_cut(&self, subscript: At, what: What) -> bool {
        let program = self.program();
        let index = program
            .child(subscript, "subscript")
            .map(|index| program.kind(index));
        let on = program.child(subscript, "value");
        matches!(index, Some("slice" | "integer"))
            && (what == What::Said || on.and_then(|on| self.flow.roles.of(on)) == Some(Role::Raw))
    }

    /// `args[key]`.
    fn key(&self, tree: &Syntax<'s>, subscript: At) -> Fate {
        let key = self.program().child(subscript, "subscript");
        if key.is_some_and(|key| self.program().text(key).is_some()) {
            return Understood;
        }
        if key.is_some_and(|key| is_of_the_description(self.program(), key)) {
            return Understood;
        }
        if named_by_callers(self.program(), self.flow.roles, subscript).is_some() {
            return Understood;
        }
        // `args[key]` for each key of `args`: what is done with the key says what this reads.
        let through = key.and_then(|key| copies::goes_through(self.program(), key));
        let on = self.program().child(subscript, "value");
        if let (Some(from), Some(on)) = (through, on) {
            if self.program().source(from) == self.program().source(on) {
                return Understood;
            }
        }
        let up = tree.parent(subscript.node);
        // `args[key] = value`: any key may be the code's own from then on.
        let is_written =
            tree.field(subscript.node) == "left" && tree.kind(up).ends_with("assignment");
        if is_written {
            Understood
        } else {
            Loose(KEYS_READ.to_string())
        }
    }

    /// `HANDLERS[name]`. A table that is shown speaks for itself, and one whose value is not
    /// called holds data.
    fn index(&self, tree: &Syntax<'s>, at: At, what: What) -> Fate {
        let is_shown =
            what == What::Name && matches!(self.flow.taken(at), Some(Some(taken)) if taken.whole);
        // A table that functions of the repository fill, one read call for each tool.
        let table = match tree.kind(at.node) {
            "call" => tree
                .child(at.node, "function")
                .and_then(|c| tree.child(c, "object")),
            _ => tree.child(at.node, "value"),
        };
        let table = table.and_then(|node| store_of(self.program(), At { node, ..at }));
        let is_read = what == What::Name && table.is_some_and(|t| self.known.tables.contains(&t));
        if is_shown || is_read || called(self.program(), tree, at).is_none() {
            Understood
        } else {
            Loose(LOOKED_UP.to_string())
        }
    }

    /// The value gets the name at `name`.
    fn named(&self, tree: &Syntax<'s>, name: At, what: What, held: bool, left: usize) -> Fate {
        let program = self.program();
        let Some(key) = program.name_at(name) else {
            return Loose(what.is_used());
        };
        let is_text = matches!(what, What::OfName | What::Said);
        if !is_text && !held && self.flow.roles.of(name).is_some() {
            let bound = program.bound(name.file, key);
            let gets_more = bound.iter().any(|bound| match bound {
                Bound::Value(node) => self.is_mixed(
                    what,
                    At {
                        node: *node,
                        ..name
                    },
                ),
                _ => false,
            });
            return if gets_more {
                Loose(what.is_used())
            } else {
                Understood
            };
        }
        if !held && what == What::Field {
            // It has several values, each for a tool of its own.
            return Understood;
        }
        if !held && !is_text {
            return Loose(what.is_used());
        }
        self.everywhere(tree, name.file, key, what, held, left)
    }

    /// What is done with a name everywhere it stands.
    fn everywhere(
        &self,
        tree: &Syntax<'s>,
        file: FileId,
        key: (NodeId, &'s str),
        what: What,
        held: bool,
        left: usize,
    ) -> Fate {
        let places = self.program().places(file, key).filter(|node| {
            let is_declared = tree.field(*node) == "left"
                || (tree.field(*node) == "name" && !tree.is(tree.parent(*node), "call"));
            !is_declared
        });
        Fate::of_all(places.map(|node| self.fate(tree, At { file, node }, what, held, left / 2)))
    }

    /// Whether the value may be another one instead, which has nothing to do with the tool call.
    fn is_mixed(&self, what: What, other: At) -> bool {
        if !matches!(what, What::Whole | What::Name) {
            return false;
        }
        let program = self.program();
        let other = bare(program, other);
        let says_nothing = match program.value(other) {
            Value::Code(code) => matches!(
                program.kind(code),
                "string" | "dictionary" | "list" | "none" | "integer" | "false" | "true" | "tuple"
            ),
            _ => program.source(other) == "None",
        };
        self.flow.roles.of(other).is_none() && !says_nothing
    }

    /// A function gives the value back.
    fn returned(&self, at: At, what: What, held: bool, left: usize) -> Fate {
        let program = self.program();
        let function = program.function_of(at);
        let callers = function.map_or(&[][..], |f| self.flow.roles.callers(f));
        match what {
            // Whoever calls it gets the name as such.
            What::Name if !held => Understood,
            What::Name | What::OfName | What::Said if held => Understood,
            What::Whole | What::Calls if !held && !callers.is_empty() => Understood,
            // The answer of the code that runs a tool.
            What::Whole if function.is_some_and(|f| self.flow.roles.is_handed(f)) => Understood,
            What::Whole if held && callers.is_empty() => Loose(what.is_used()),
            What::OfName | What::Said | What::Whole => Fate::of_all(callers.iter().map(|call| {
                // What a function gives back to itself goes on where it goes on.
                if what == What::Said && function == program.function_of(*call) {
                    return Understood;
                }
                let tree = program.tree(call.file);
                tree.map_or(Understood, |tree| {
                    self.fate(tree, *call, what, held, left / 2)
                })
            })),
            _ => Loose(what.is_used()),
        }
    }
}

/// Whether a text has words of its own beside what stands in it.
fn says_more(tree: &Syntax<'_>, text: NodeId) -> bool {
    let mut parts = tree
        .children(text)
        .filter(|n| tree.is(*n, "string_content"));
    parts.any(|part| tree.text(part).chars().any(char::is_alphabetic))
}

fn is_in_condition(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut node = node;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" | "boolean_operator" | "not_operator" => node = up,
            "if_clause" => return true,
            "conditional_expression" => return tree.children(up).nth(1) == Some(node),
            _ => return tree.field(node) == "condition",
        }
    }
}
