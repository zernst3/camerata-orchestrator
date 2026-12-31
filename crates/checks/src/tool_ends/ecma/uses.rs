//! Every place where a tool call, its name or its arguments stand, and whether what is done with
//! it there is understood.
//!
//! The list of what is understood is short on purpose: a value gets a name, a key of it is read,
//! it goes into a function of the repository, it is written to a log, or it is told to the model
//! or to people. Anything else is a [`Use`] that leaves tools open.

mod given;
mod outside;
pub(super) mod quiet;
mod takes;

use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use super::dispatch::called;
use super::flow::{is_inline, Flow};
use super::keys::named_elsewhere;
use super::listed::listed;
use super::mended::asks_for_none;
use super::objects::{constant, members, says_nothing};
use super::own_list::is_of_the_description;
use super::roles::{copies, Role, Roles};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::plain_key;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId, Program};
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
    /// It is a use of a tool call or its name. Code that a library runs gets the arguments alone.
    pub(super) of_call: bool,
    /// The fields that are known to have their place where the value goes.
    pub(super) takes: BTreeSet<String>,
}

/// What becomes of a value at one place.
enum Fate {
    Understood,
    Loose(String),
    /// It goes to a package, or to what the language brings.
    Outside(String),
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
}

pub(super) struct Uses<'f, 'a, 'p, 's> {
    pub(super) flow: &'f Flow<'a, 'p, 's>,
    pub(super) known: Known<'f>,
}

/// The files that handle tool calls: those with a word of a library, and those with a function
/// that gets a part of one. `own`: those with the code of a tool that a library runs.
pub(super) fn files(
    program: &Program<'_>,
    roles: &Roles<'_, '_>,
    own: &[FileId],
) -> BTreeSet<FileId> {
    let has_words = |module: &Module<'_>| may_handle_calls(module.tree.text(module.tree.root()));
    let carrying = program
        .files()
        .filter(|(file, module)| roles.may_carry(*file, module));
    let carrying = carrying.map(|(file, _)| file);
    let mut open: Vec<FileId> = program
        .files()
        .filter(|(_, module)| has_words(module))
        .map(|(file, _)| file)
        .chain(own.iter().copied())
        .chain(carrying)
        .collect();
    let mut found = BTreeSet::new();
    while let Some(file) = open.pop() {
        let Some(module) = program.module(file).filter(|_| found.insert(file)) else {
            continue;
        };
        for call in &module.calls {
            let has_role = |node: &NodeId| roles.of(At { file, node: *node }).is_some();
            // `make({ given: args })` gives it as well.
            let gives = module.arguments(*call).into_iter().any(|node| {
                let is_put_together = matches!(module.tree.kind(node), "object" | "array");
                has_role(&node)
                    || (is_put_together && module.tree.subtree(node).any(|node| has_role(&node)))
            });
            if gives {
                let call = At { file, node: *call };
                let functions = roles.callee(call).into_iter();
                let functions = functions.chain(roles.choices(call).iter().copied());
                open.extend(functions.map(|function| function.file));
            }
        }
    }
    found
}

impl<'s> Uses<'_, '_, '_, 's> {
    fn program(&self) -> &Program<'s> {
        self.flow.program
    }

    /// The uses in one file that are not understood.
    pub(super) fn in_file(&self, file: FileId, found: &mut Vec<Use>) {
        let Some(module) = self.program().module(file) else {
            return;
        };
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            let at = At { file, node };
            match tree.kind(node) {
                "identifier" | "shorthand_property_identifier" | "member_expression" | "object" => {
                }
                "subscript_expression" => self.lost_names(module, at, found),
                "call_expression" => self.rest_call(module, at, found),
                _ => continue,
            }
            // Wrappers around it are walked over from the inside.
            let Some(role) = self.flow.roles.of(at) else {
                continue;
            };
            let is_call = role.is_a_call() || matches!(role, Role::Name | Role::Raw);
            let what = match role {
                Role::Calls => What::Calls,
                Role::Name => What::Name,
                Role::Field(..) => What::Field,
                _ => What::Whole,
            };
            let mut is_told = false;
            let (reason, spares_own) = match self.fate(module, at, what, false, MAX_STEPS) {
                Understood => continue,
                // Code for one tool may do what it likes with a field of it.
                Loose(_) | Fate::Outside(_) if what == What::Field => {
                    (EVERY_OTHER.to_string(), false)
                }
                // Only the fields a schema of the code names are left, and those are compared.
                Fate::Outside(_) if role.is_sifted() => continue,
                Loose(reason) | Fate::Outside(reason) => {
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
                of_call: is_call,
                takes: match what {
                    What::Whole => self.takes(module, at),
                    _ => BTreeSet::new(),
                },
            });
        }
    }

    /// `text(args, KEYS[id])`, where `text` reads `args[key]`: the tools that go through this call
    /// may have any field read.
    fn lost_names(&self, module: &Module<'s>, subscript: At, found: &mut Vec<Use>) {
        let elsewhere = named_elsewhere(self.program(), self.flow.roles, module, subscript);
        for call in elsewhere.into_iter().flat_map(|elsewhere| elsewhere.lost) {
            found.push(Use {
                at: call,
                reason: KEYS_READ.to_string(),
                names: self.flow.names(call),
                owner: self.flow.owner(call),
                hides_fields: true,
                spares_own: false,
                of_call: false,
                takes: BTreeSet::new(),
            });
        }
    }

    /// A call that gets nothing of the tool call and runs only once other names were asked for:
    /// `else refund()`.
    fn rest_call(&self, module: &Module<'s>, call: At, found: &mut Vec<Use>) {
        let within = self.flow.within(call);
        let Some((start, end)) = within.rest.filter(|_| within.names.is_rest()) else {
            return;
        };
        let tree = &module.tree;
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
        if !picks_again && !picks_there && !self.is_quiet_call(module, call, MAX_QUIET) {
            found.push(Use {
                at: call,
                reason: EVERY_OTHER.to_string(),
                names: self.flow.names(call),
                owner: self.flow.owner(call),
                hides_fields: false,
                spares_own: false,
                of_call: true,
                takes: BTreeSet::new(),
            });
        }
    }

    /// What is done with the value at `at`. `held`: it stands inside a list or an object by now.
    fn fate(&self, module: &Module<'s>, at: At, what: What, held: bool, left: usize) -> Fate {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        if what == What::Whole && !held && listed(self.program(), at).is_some() {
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
            match tree.kind(up) {
                "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "await_expression"
                | "sequence_expression" => {}
                "ternary_expression" if field == "condition" => return self.tested(up, at, what),
                "ternary_expression" => {
                    let other = ["consequence", "alternative"].into_iter().find(|f| *f != field);
                    let other = other.and_then(|field| tree.child(up, field));
                    if !self.is_kept(here(up)) && self.is_mixed(what, other.map(here)) {
                        return Loose(what.is_used());
                    }
                }
                "if_statement" => return self.tested(up, at, what),
                "while_statement" | "do_statement" | "for_statement" => {
                    return match what {
                        What::OfName => Loose(TESTED.to_string()),
                        _ => Understood,
                    };
                }
                "unary_expression" => {
                    let is_asked = tree.text(up).starts_with("typeof");
                    if is_asked || what != What::OfName {
                        return Understood;
                    }
                }
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    match operator {
                        "&&" if field == "left" && what != What::OfName => return Understood,
                        "&&" if field == "left" => return self.tested(up, at, what),
                        "&&" => {}
                        "??" | "||" => {
                            let other = if field == "left" { "right" } else { "left" };
                            let other = tree.child(up, other).map(here);
                            if !self.is_kept(here(up)) && self.is_mixed(what, other) {
                                return Loose(what.is_used());
                            }
                        }
                        "+" if of_name => what = What::OfName,
                        "===" | "==" | "!==" | "!=" if of_name => {
                            return self.compared(module, here(up), node, what);
                        }
                        "in" if of_name && field == "left" => {
                            if self.flow.decides(here(up)).holds.listed().is_some() {
                                return Understood;
                            }
                            what = What::OfName;
                        }
                        "===" | "==" | "!==" | "!=" | "in" | "instanceof" => return Understood,
                        _ if of_name => return Understood,
                        _ => {}
                    }
                }
                "switch_statement" => {
                    let labels = tree.child(up, "body").into_iter().flat_map(|b| tree.children(b));
                    let mut labels = labels.filter_map(|case| tree.child(case, "value"));
                    return match what {
                        What::OfName => Loose(TESTED.to_string()),
                        What::Name if !labels.all(|l| constant(self.program(), here(l)).is_some()) => {
                            Loose(COMPARED.to_string())
                        }
                        _ => Understood,
                    };
                }
                "member_expression" => match self.member(module, here(up), what, held) {
                    Ok(next) => (node, what) = next,
                    Err(fate) => return fate,
                },
                "subscript_expression" if field == "object" => match what {
                    What::Whole if held && self.flow.roles.of(here(up)).is_some() => {
                        return Understood;
                    }
                    What::Whole if held => {}
                    What::Whole => return self.key(module, here(up)),
                    What::Calls => return Understood,
                    What::Name | What::OfName => what = What::OfName,
                    What::Field | What::Said => {}
                },
                "subscript_expression" => match what {
                    What::Name | What::OfName => return self.index(module, here(up), what),
                    What::Field => {}
                    // `raw.match(/\{.*\}/)[0]`.
                    What::Said if tree.child(up, "index").is_some_and(|i| tree.is(i, "number")) => {}
                    _ => return Loose(what.is_used()),
                },
                "variable_declarator" => {
                    let Some(name) = tree.child(up, "name") else {
                        return Loose(what.is_used());
                    };
                    return self.named(module, here(name), what, held, left);
                }
                "assignment_expression" | "augmented_assignment_expression" => {
                    if field == "left" {
                        return Understood;
                    }
                    return match tree.child(up, "left") {
                        Some(name) if tree.is(name, "identifier") => {
                            self.named(module, here(name), what, held, left)
                        }
                        // `args.rows = args.rows.map(..)`.
                        Some(part) if what == What::Field && self.is_field(module, here(part)) => {
                            Understood
                        }
                        // `shown.arguments = args`, on something of this function.
                        Some(part) if what == What::Whole => match tree.child(part, "object") {
                            Some(on) if self.is_made_here(module, here(on)) => {
                                self.everywhere(module, here(on), what, true, left)
                            }
                            _ => Loose(what.is_used()),
                        },
                        _ => Loose(what.is_used()),
                    };
                }
                "spread_element" => {
                    let around = tree.parent(up);
                    if self.flow.roles.of(here(around)).is_some() {
                        return Understood;
                    }
                    if tree.is(around, "arguments") {
                        return self.argument(module, here(up), what, true);
                    }
                    // `{ role, content, ...(calls && { tool_calls: calls }) }`.
                    if held && self.is_message(&members(self.program(), here(around))) {
                        return Understood;
                    }
                    held = true;
                    node = around;
                    continue;
                }
                "arguments" => match self.passed(module, here(node), what, held, left) {
                    Ok(next) => (node, what) = next,
                    Err(fate) => return fate,
                },
                "pair"
                    if what == What::Whole
                        && tree
                            .child(up, "key")
                            .is_some_and(|key| is_record(plain_key(tree.text(key)))) =>
                {
                    return Fate::Told(what.is_used());
                }
                "pair" => {
                    held = true;
                    node = up;
                    continue;
                }
                "computed_property_name" if of_name => return Understood,
                "object" => {
                    // It is taken out again where the object is read.
                    if matches!(what, What::Whole | What::Name) && self.flow.roles.is_kept_by(here(up)) {
                        return Understood;
                    }
                    held = true;
                    if self.is_message(&members(self.program(), here(up))) {
                        return Understood;
                    }
                }
                "array" => held = true,
                "template_substitution" if of_name => what = What::OfName,
                "template_substitution"
                    if what == What::Whole && says_more(tree, tree.parent(up)) =>
                {
                    (what, held) = (What::Said, false);
                }
                "template_substitution" if what == What::Said => {}
                "template_substitution" => held = true,
                "template_string" => {}
                "return_statement" => return self.returned(module, at, what, held, left),
                "arrow_function" if field == "body" => {
                    return self.returned(module, at, what, held, left);
                }
                "expression_statement" | "throw_statement" => return Understood,
                // `yield { type: "tool_start", name, input }` tells whoever listens.
                "yield_expression" if held => return Fate::Told(what.is_used()),
                "for_in_statement" => {
                    return match what {
                        What::Whole if field == "right" && !self.is_copied(module, here(node)) => {
                            Loose(KEYS_READ.to_string())
                        }
                        What::Field if field == "right" => Loose(what.is_used()),
                        _ => Understood,
                    };
                }
                "jsx_expression" if of_name => return Understood,
                // Where a name is declared or taken is no use of it.
                "formal_parameters"
                | "required_parameter"
                | "optional_parameter"
                | "arrow_function"
                | "object_pattern"
                | "array_pattern"
                | "rest_pattern"
                | "pair_pattern"
                | "assignment_pattern"
                | "object_assignment_pattern"
                // A type says what a value is and does nothing.
                | "type_predicate"
                | "type_query"
                | "import_specifier"
                | "export_specifier" => return Understood,
                _ => return Loose(what.is_used()),
            }
            if !matches!(tree.kind(up), "member_expression" | "arguments") {
                node = up;
            }
        }
        Loose(what.is_used())
    }

    /// The value is what a branch asks for.
    fn tested(&self, branch: NodeId, at: At, what: What) -> Fate {
        if what != What::OfName {
            return Understood;
        }
        // A test made from the name picks what runs, unless nothing runs there.
        let Some(module) = self.program().module(at.file) else {
            return Loose(TESTED.to_string());
        };
        let parts = ["consequence", "alternative", "right"];
        let is_quiet = parts
            .iter()
            .filter_map(|field| module.tree.child(branch, field))
            .all(|node| self.is_quiet(At { node, ..at }, MAX_QUIET));
        if is_quiet {
            Understood
        } else {
            Loose(TESTED.to_string())
        }
    }

    /// The name beside `===`.
    fn compared(&self, module: &Module<'s>, comparison: At, node: NodeId, what: What) -> Fate {
        let tree = &module.tree;
        let sides = ["left", "right"].map(|field| tree.child(comparison.node, field));
        let Some(other) = sides.into_iter().flatten().find(|side| *side != node) else {
            return Understood;
        };
        let other = At {
            node: other,
            ..comparison
        };
        // `tools.find((t) => t.name === name)` over a list that is shown.
        let is_known_list = || {
            let callback = tree.parent(comparison.node);
            let call = tree.parent(tree.parent(callback));
            let found = self.flow.taken(At {
                node: call,
                ..other
            });
            found.flatten().is_some()
        };
        if what == What::Name && is_known_list() {
            return Understood;
        }
        let is_nothing = matches!(self.program().text(other), "undefined" | "null");
        if is_nothing || (what == What::Name && constant(self.program(), other).is_some()) {
            Understood
        } else {
            Loose(COMPARED.to_string())
        }
    }

    /// Something is read from it, or called on it. What goes on after that, or the end.
    fn member(
        &self,
        module: &Module<'s>,
        At { file, node: member }: At,
        what: What,
        held: bool,
    ) -> Result<(NodeId, What), Fate> {
        let tree = &module.tree;
        let call = tree.parent(member);
        let is_called = tree.is(call, "call_expression") && tree.field(member) == "function";
        let method = tree.child(member, "property").map_or("", |p| tree.text(p));
        match what {
            What::Name | What::OfName => Ok((if is_called { call } else { member }, What::OfName)),
            What::Field => Ok((if is_called { call } else { member }, what)),
            // `raw.match(/"title": "(.*)"/)` takes a field out of the text.
            What::Said if is_called && self.asks_for_a_field(module, At { file, node: call }) => {
                Err(Loose(KEYS_READ.to_string()))
            }
            What::Said => Ok((if is_called { call } else { member }, what)),
            What::Whole if held => {
                // `job.args` is known by itself. `[args].map(run)` may do anything.
                let next = if is_called { call } else { member };
                let arguments = module.arguments(next);
                let is_plain = |n: &NodeId| matches!(tree.kind(*n), "string" | "number" | "regex");
                if self.flow.roles.of(At { file, node: member }).is_some() {
                    Err(Understood)
                } else if is_called && !arguments.iter().all(is_plain) {
                    Err(Loose(what.goes_to(tree.text(member))))
                } else {
                    Ok((next, what))
                }
            }
            _ if !is_called || held => Err(Understood),
            What::Calls => {
                let runs_here = module
                    .arguments(call)
                    .first()
                    .is_some_and(|a| is_inline(tree, *a) && tree.child(*a, "body").is_some());
                let at = At { file, node: call };
                let is_followed = self.flow.roles.of(at).is_some()
                    || self.flow.roles.gets_each(at).is_some()
                    // What is put into it was looked at there.
                    || matches!(method, "push" | "unshift" | "splice" | "reverse");
                Err(if runs_here || is_followed {
                    Understood
                } else {
                    Loose(what.goes_to(tree.text(member)))
                })
            }
            What::Whole => {
                let asks = method == "hasOwnProperty"
                    && module.arguments(call).first().is_some_and(|node| {
                        constant(self.program(), At { file, node: *node }).is_some()
                    });
                if asks {
                    Err(Understood)
                } else {
                    self.of_text(module, At { file, node: member }, method)
                }
            }
        }
    }

    /// A method of a text is called on the arguments. While they are a text as the model wrote it,
    /// this looks for where they begin or mends them, unless it asks for a field by its name. An
    /// object has no such method: it is one of its values, in code that walks over all of them.
    fn of_text(
        &self,
        module: &Module<'s>,
        member: At,
        method: &str,
    ) -> Result<(NodeId, What), Fate> {
        let tree = &module.tree;
        let call = tree.parent(member.node);
        let on = tree.child(member.node, "object");
        let on = on.and_then(|node| self.flow.roles.of(At { node, ..member }));
        // `if (Array.isArray(value)) return value.map(clean)`: a list among the values.
        let of_a_list = ["map", "forEach", "some", "every"];
        if matches!(on, Some(Role::Args(_))) && of_a_list.contains(&method) {
            return Err(Understood);
        }
        let is_text = match on {
            Some(Role::Raw) => is_text_method(method),
            Some(Role::Args(_)) => is_text_method(method) && method != "slice",
            _ => false,
        };
        if is_text
            && !self.asks_for_a_field(
                module,
                At {
                    node: call,
                    ..member
                },
            )
        {
            Ok((call, What::Said))
        } else {
            Err(Loose(What::Whole.goes_to(tree.text(member.node))))
        }
    }

    fn asks_for_a_field(&self, module: &Module<'s>, call: At) -> bool {
        let mut arguments = module.arguments(call.node).into_iter();
        arguments.any(|node| !asks_for_none(self.program(), At { node, ..call }))
    }

    /// `args[key]`.
    fn key(&self, module: &Module<'s>, subscript: At) -> Fate {
        if named_elsewhere(self.program(), self.flow.roles, module, subscript).is_some() {
            return Understood;
        }
        let place = subscript;
        let subscript = subscript.node;
        let tree = &module.tree;
        let index = tree.child(subscript, "index");
        // `args[key]` for each key of `args`: what is done with the key says what this reads.
        let own = tree.child(subscript, "object").map(|on| tree.text(on));
        let through = index.and_then(|key| copies::goes_through(module, key));
        if through.is_some_and(|from| Some(tree.text(from)) == own) {
            return Understood;
        }
        let is_constant = |node| {
            let at = At { node, ..place };
            matches!(tree.kind(node), "string" | "number") || constant(self.program(), at).is_some()
        };
        if index.is_some_and(is_constant) {
            return Understood;
        }
        let is_described = |node| is_of_the_description(self.program(), At { node, ..place });
        if index.is_some_and(is_described) {
            return Understood;
        }
        // `args[key] = value`: any key may be the code's own from then on.
        let up = tree.parent(subscript);
        // `args[key] !== undefined` asks which are there.
        let is_asked = tree.is(up, "binary_expression")
            && ["left", "right"].iter().any(|side| {
                let side = tree.child(up, side).map(|side| tree.text(side));
                matches!(side, Some("undefined" | "null"))
            });
        let is_written = tree.field(subscript) == "left" && tree.kind(up).contains("assignment");
        if is_asked || is_written {
            Understood
        } else {
            Loose(KEYS_READ.to_string())
        }
    }

    /// `handlers[name]`. A table that is shown speaks for itself, and one whose value is not
    /// called holds data.
    fn index(&self, module: &Module<'s>, at: At, what: What) -> Fate {
        let is_shown = what == What::Name && self.flow.decides(at).holds.listed().is_some();
        if is_shown || called(module, at).is_none() {
            Understood
        } else {
            Loose(LOOKED_UP.to_string())
        }
    }

    /// The value gets the name at `name`, or a pattern takes it apart.
    fn named(&self, module: &Module<'s>, name: At, what: What, held: bool, left: usize) -> Fate {
        let tree = &module.tree;
        if tree.is(name.node, "object_pattern") {
            return match what {
                What::Whole if !self.flow.roles.shows_rest(module, name) => {
                    Loose(KEYS_READ.to_string())
                }
                What::Calls => Loose(what.is_used()),
                _ => Understood,
            };
        }
        if !tree.is(name.node, "identifier") {
            return Loose(what.is_used());
        }
        let is_text = matches!(what, What::OfName | What::Said);
        if !is_text && !held && self.flow.roles.of(name).is_some() {
            let is_used_outside = what == What::Whole && self.is_used_outside(module, name);
            return if is_used_outside || self.gets_more(module, name, what) {
                Loose(what.is_used())
            } else {
                Understood
            };
        }
        if !held && !is_text {
            return Loose(what.is_used());
        }
        self.everywhere(module, name, what, held, left)
    }

    /// Whether `args.rows` stands at `part`, where it may get a value.
    fn is_field(&self, module: &Module<'s>, part: At) -> bool {
        let on = module.tree.child(part.node, "object");
        let on = on.and_then(|node| self.flow.roles.of(At { node, ..part }));
        matches!(on, Some(Role::Args(_)))
    }

    /// Whether the name at `on` holds an object that is written there: `const shown = {};`.
    fn is_made_here(&self, module: &Module<'s>, on: At) -> bool {
        let key = module.key_of(module.tree.text(on.node), on.node);
        let made = key.and_then(|key| match module.binding_at(key) {
            Some(Binding::Value(value)) => Some(*value),
            _ => None,
        });
        module.tree.is(on.node, "identifier")
            && made.is_some_and(|made| module.tree.is(made, "object"))
    }

    /// Whether `earlier ?? args` is known as the arguments with keys of the code's own.
    fn is_kept(&self, choice: At) -> bool {
        matches!(self.flow.roles.of(choice), Some(Role::Args(_)))
    }

    /// Whether the value may be another one instead, which has nothing to do with the tool call.
    fn is_mixed(&self, what: What, other: Option<At>) -> bool {
        let Some(other) = other.filter(|_| matches!(what, What::Whole | What::Name)) else {
            return false;
        };
        self.flow.roles.of(other).is_none() && !says_nothing(self.program(), other)
    }

    /// Whether the name at `name` is given something else as well.
    fn gets_more(&self, module: &Module<'s>, name: At, what: What) -> bool {
        let tree = &module.tree;
        let here = |node| At { node, ..name };
        let Some(key) = module.key_of(tree.text(name.node), name.node) else {
            return true;
        };
        let declared = match module.binding_at(key) {
            Some(Binding::Value(value)) => Some(*value),
            _ => None,
        };
        let given = module.places_of(key).iter().filter_map(|place| {
            let up = tree.parent(*place);
            let is_given = tree.field(*place) == "left" && tree.kind(up).contains("assignment");
            tree.child(up, "right").filter(|_| is_given)
        });
        given
            .chain(declared)
            .any(|value| self.is_mixed(what, Some(here(value))))
    }

    /// What is done with a name everywhere it stands.
    fn everywhere(
        &self,
        module: &Module<'s>,
        name: At,
        what: What,
        held: bool,
        left: usize,
    ) -> Fate {
        let tree = &module.tree;
        let key = module.key_of(tree.text(name.node), name.node);
        let places = key.map_or(&[][..], |key| module.places_of(key)).iter();
        let places = places.filter(|place| **place != name.node);
        Fate::of_all(places.map(|place| {
            let at = At {
                node: *place,
                ..name
            };
            self.fate(module, at, what, held, left / 2)
        }))
    }

    fn is_within(&self, at: At, function: At) -> bool {
        let module = self.program().module(at.file);
        at.file == function.file
            && module.is_some_and(|module| {
                let (from, to) = module.tree.span(function.node);
                let (start, end) = module.tree.span(at.node);
                from <= start && end <= to
            })
    }

    /// Whether what a function gives back is the answer to a tool call.
    fn answers_the_model(&self, function: At) -> bool {
        let roles = self.flow.roles;
        roles.is_handed(function) || roles.handlers().takes_a_call(function)
    }

    /// A function gives the value back.
    fn returned(&self, module: &Module<'s>, at: At, what: What, held: bool, left: usize) -> Fate {
        let function = module.function_of(at.node).map(|node| At { node, ..at });
        let callers = function.map_or(&[][..], |f| self.flow.roles.callers_of(f));
        match what {
            // Whoever calls it gets the name as such.
            What::Name if !held => Understood,
            What::Name | What::OfName | What::Said if held => Understood,
            What::Whole | What::Calls if !held && !callers.is_empty() => Understood,
            // The answer of the code that runs a tool.
            What::Whole if function.is_some_and(|f| self.answers_the_model(f)) => Understood,
            What::Whole if held && callers.is_empty() => Loose(what.is_used()),
            What::OfName | What::Said | What::Whole => Fate::of_all(callers.iter().map(|call| {
                // What a function gives back to itself goes on where it goes on.
                if what == What::Said && function.is_some_and(|f| self.is_within(*call, f)) {
                    return Understood;
                }
                let module = self.program().module(call.file);
                module.map_or(Understood, |module| {
                    self.fate(module, *call, what, held, left / 2)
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
        .filter(|n| tree.is(*n, "string_fragment"));
    parts.any(|part| tree.text(part).chars().any(char::is_alphabetic))
}
