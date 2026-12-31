//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.
//!
//! In Python the way a field is read says it: `args["id"]` and a parameter without a default fail
//! without it, `args.get("id")` does not.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::acts::Acts;
use super::answers::answers_all;
use super::fits::{Fits, NO_FIELD};
use super::flow::Flow;
use super::insists::insists_on_key;
use super::listed::listed;
use super::makers::filled_by_the_model;
use super::missing::{instead_of, leaves};
use super::needs::{asked_for, named_by_callers, need, MAX_NAMES};
use super::passed::{first_given, given};
use super::refused::Refused;
use super::registered::held_as;
use super::roles::{Role, Roles};
use super::schema::{checked_by, refuses};
use super::uses::Use;
use super::whose::whose;
use super::wrappers::only_passes_on;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::extract::python_program::{Bound, Parameter, PythonProgram, Star};
use crate::tool_ends::added::By;
use crate::tool_ends::arms::are_apart;
use crate::tool_ends::asked::is_asked;
use crate::tool_ends::entered::{Entered, Only};
use crate::tool_ends::form::{
    About, Checks, FieldUse, FieldsOf, How, Need, Read, Run, Unsure, With,
};
use crate::tool_ends::names::Names;
use crate::tool_ends::order::{Before, Reached};
use crate::tool_ends::reasons::{
    is_handed_out, What, AT_TIMES, CHECKED, DAMAGED, DECORATED, GOES_ON, KEYS_READ, TOO_DEEP,
};
use crate::tool_ends::spoken::Spoken;

/// Functions followed into one another from the code that runs a tool.
const MAX_FUNCTIONS: usize = 12;
/// Functions that call one another, up from the code that picks a tool.
const MAX_CALLERS: usize = 16;

/// Decorators that give the function what its caller gives.
const PLAIN_DECORATORS: &[&str] = &[
    "staticmethod",
    "classmethod",
    "abstractmethod",
    "override",
    "cache",
    "lru_cache",
    "beta_tool",
    "beta_async_tool",
    "function_tool",
    "tool",
];

/// Where the code of one tool begins.
pub(super) struct Start<'n> {
    pub(super) name: &'n str,
    pub(super) place: Place,
    /// The code that picks it. What its callers do to the arguments counts as well.
    pub(super) picked_in: Vec<At>,
    /// The functions that are run for it, each with the call that does.
    pub(super) runs: Vec<(At, Option<At>)>,
    /// What is known not to be shown.
    pub(super) lost: Option<Unsure>,
    /// The expression that is its code, when the tool holds that itself.
    pub(super) within: Option<At>,
}

/// Works out what the code reads for one tool.
pub(super) struct Runner<'f, 'a, 'p, 's> {
    pub(super) flow: &'f Flow<'a, 'p, 's>,
    pub(super) uses: &'f [Use],
    /// Files with a part that could not be read.
    pub(super) damaged: &'f HashSet<FileId>,
    pub(super) described: &'f FieldsOf,
    /// The names each function asks for one by one.
    pub(super) asks: &'f HashMap<At, BTreeSet<String>>,
    /// The calls that may run several functions of a table.
    pub(super) acts: &'f Acts,
    /// The places of each function that say something about a tool call.
    pub(super) nodes: RefCell<HashMap<FileId, Rc<Nodes>>>,
}

/// The places of a file by the function they belong to.
type Nodes = HashMap<At, Vec<At>>;

/// What is known about one tool so far.
struct Found<'n> {
    start: Start<'n>,
    reads: BTreeMap<String, Read>,
    uses: BTreeMap<String, Vec<FieldUse>>,
    /// The fields that code for every tool reads. This one may do without them.
    shared: BTreeMap<String, Read>,
    seen: Entered<At>,
    checked: HashSet<At>,
    spoken: Spoken,
    /// The calls that were followed, each with the function it runs.
    entered: Vec<(At, At)>,
    /// The functions that are given the tool call on the way down.
    below: HashSet<At>,
    /// Whether code that runs for this tool and not for every one uses the arguments.
    uses_arguments: bool,
    /// Whether code that does not run for most tools does.
    uses_them_itself: bool,
    /// The calls that lead to the code of the tool, by the function they stand in.
    ways: HashMap<At, Vec<At>>,
    /// Functions that only run where none of these calls does, see [`are_apart`].
    aside: HashSet<At>,
    /// What was not understood there.
    other_way: Option<Unsure>,
}

impl Found<'_> {
    /// Code that runs for other tools as well can do without the field.
    fn read(&mut self, key: &str, need: Need, place: Place, is_for_it: bool) {
        self.add(key, Read::new(need, place), is_for_it);
    }

    fn add(&mut self, key: &str, mut read: Read, is_for_it: bool) {
        if is_for_it || read.need == Need::Copes {
            add(&mut self.reads, key, read);
        } else {
            read.need = Need::Copes;
            add(&mut self.shared, key, read);
        }
    }
}

impl<'s> Runner<'_, '_, '_, 's> {
    fn program(&self) -> &PythonProgram<'s> {
        self.flow.program
    }

    /// The code that runs a tool, and whether it does something with the arguments.
    pub(super) fn run(&self, start: Start<'_>) -> (Run, With) {
        let mut found = Found {
            reads: BTreeMap::new(),
            uses: BTreeMap::new(),
            shared: BTreeMap::new(),
            seen: Entered::default(),
            checked: HashSet::new(),
            spoken: Spoken::default(),
            entered: Vec::new(),
            below: HashSet::new(),
            uses_arguments: false,
            uses_them_itself: false,
            ways: HashMap::new(),
            aside: HashSet::new(),
            other_way: None,
            start,
        };
        for (function, call) in found.start.runs.clone() {
            if let Some(call) = call {
                self.parameters(call, function, true, &mut found);
            }
            found.below.insert(function);
            self.enter(function, MAX_FUNCTIONS, &mut found);
        }
        for owner in found.start.picked_in.clone() {
            self.up(owner, MAX_CALLERS, &mut found);
        }
        let own: Vec<(At, Option<At>)> = found.start.runs.clone();
        let picked = found.start.picked_in.iter().map(|at| (*at, None));
        let known: HashSet<At> = own
            .iter()
            .map(|(at, _)| *at)
            .chain(picked.clone().map(|(at, _)| at))
            .collect();
        // A function that is called for this tool alone is its own as well.
        let is_alone = |function: &At| {
            let body = self.program().child(*function, "body");
            body.is_some_and(|body| {
                let names = self.flow.names(body);
                names.listed().is_some_and(|names| names.len() == 1)
            })
        };
        let named = self.named_in_it(&found);
        let entered = std::mem::take(&mut found.entered).into_iter();
        let mut below: Vec<(At, Option<At>)> = entered
            .filter(|(function, _)| {
                !known.contains(function) && (named.contains(function) || is_alone(function))
            })
            .map(|(function, call)| (function, Some(call)))
            .collect();
        below.sort_unstable();
        below.dedup_by_key(|(function, _)| *function);
        for (function, call) in own
            .into_iter()
            .chain(picked.collect::<Vec<_>>())
            .chain(below)
        {
            let fields = call.map_or_else(Vec::new, |call| self.fields_of(call, function));
            let mut uses = BTreeMap::new();
            self.fits(function, &fields, found.start.name, &mut uses);
            for (key, mut uses) in uses {
                if !known.contains(&function)
                    && !self.is_always_run(function, &key, &found, MAX_FUNCTIONS)
                {
                    uses.iter_mut()
                        .for_each(|one: &mut FieldUse| one.always = false);
                }
                for one in &mut uses {
                    one.always = one.always
                        && (!matches!(one.how, How::Refuses(_))
                            || known.contains(&function)
                            || self.is_always_run(function, NO_FIELD, &found, MAX_FUNCTIONS));
                }
                found.uses.entry(key).or_default().extend(uses);
            }
        }
        found.spoken.settle(&mut found.reads, &mut found.uses);
        for (key, read) in std::mem::take(&mut found.shared) {
            found.reads.entry(key).or_insert(read);
        }
        let name = found.start.name;
        let is_own = found.start.within.is_some();
        let described = self.described.get(name);
        // Code for every tool notes something down, and that of this one takes no arguments.
        let is_bare = described.is_some_and(BTreeSet::is_empty) && !found.uses_them_itself;
        let described = described.filter(|all| !all.is_empty());
        // The other end of a field with a wrong name is one that no code is seen to take. When
        // each has its place, what goes on out of sight hides nothing of that kind.
        let is_explained = |one: &Use| {
            (is_bare && one.names.are_most_of(self.described.len()))
                || described.is_some_and(|fields| {
                    let mut fields = fields.iter();
                    fields.all(|key| found.reads.contains_key(key) || one.takes.contains(key))
                })
        };
        let hiding = self.uses.iter().filter(|one| {
            one.hides_fields
                && !is_explained(one)
                && found.seen.has(one.owner)
                && one.names.has(name)
                && !(is_own && one.spares_own)
        });
        let hiding: Vec<&Use> = hiding.collect();
        let (aside, lost): (Vec<&Use>, Vec<&Use>) = hiding
            .into_iter()
            .partition(|one| self.is_aside(one.owner, one.at, &found));
        let unsure = |one: &Use| Unsure {
            place: self.program().place(one.at),
            reason: one.reason.clone(),
        };
        let is_all = found.start.lost.is_none();
        let handed = self.handed(&lost).filter(|_| is_all);
        let mut runs = found.below.iter();
        let answers_all =
            runs.any(|function| answers_all(self.program(), self.flow.roles, *function));
        let run = Run {
            answers_all,
            handed,
            name: name.to_string(),
            reads: found.reads,
            uses: found.uses,
            other_way: found
                .other_way
                .or_else(|| aside.first().map(|one| unsure(one))),
            lost: found
                .start
                .lost
                .or_else(|| lost.first().map(|one| unsure(one))),
            place: found.start.place,
        };
        // It goes on into code that asks for other names and does nothing for this one.
        let runs_nothing = run.lost.is_none()
            && run.reads.is_empty()
            && found.below.iter().any(|function| {
                let asks = self.asks.get(function);
                asks.is_some_and(|names| !names.contains(name))
            });
        let with = if runs_nothing {
            With::Others
        } else if found.uses_arguments {
            With::Arguments
        } else {
            With::Nothing
        };
        (run, with)
    }

    /// Whether the code of the tool runs `function` whatever the other fields hold. One that is
    /// picked out of a table by a field is not.
    fn is_always_run(&self, function: At, key: &str, found: &Found<'_>, left: usize) -> bool {
        let start = &found.start;
        let is_run = start.runs.iter().any(|(run, _)| *run == function);
        if is_run || start.picked_in.contains(&function) {
            return true;
        }
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let program = self.program();
        let calls = self.flow.roles.callers(function).iter();
        let mut calls = calls.filter(|call| self.flow.names(**call).has(start.name));
        calls.any(|call| {
            let around = self.flow.owner(*call);
            let fits = Fits {
                program,
                roles: self.flow.roles,
                function: around,
                fields: BTreeSet::new(),
            };
            let tree = program.tree(call.file);
            tree.is_some_and(|tree| fits.always(tree, *call, key))
                && self.is_always_run(around, key, found, left)
        })
    }

    /// The lines of the function that hands the arguments out, up to the statement that does.
    fn handed(&self, lost: &[&Use]) -> Option<Place> {
        let first = *lost.iter().min_by_key(|one| one.at.node)?;
        if !lost
            .iter()
            .all(|one| is_handed_out(&one.reason) && one.owner == first.owner)
        {
            return None;
        }
        let tree = self.program().tree(first.at.file)?;
        let mut node = first.at.node;
        while !matches!(tree.kind(tree.parent(node)), "block" | "module")
            && node != first.owner.node
            && tree.parent(node) != node
        {
            node = tree.parent(node);
        }
        // Lines are too rough to tell it from a statement that stands beside it.
        let end_line = tree.end_line(node);
        let mut others = tree
            .children(tree.parent(node))
            .filter(|other| *other > node);
        if others.any(|other| tree.line(other) == end_line) {
            return None;
        }
        Some(Place {
            end_line,
            ..self.program().place(first.owner)
        })
    }

    fn lose(&self, found: &mut Found<'_>, at: At, reason: &str) {
        let is_aside = self.is_aside(self.flow.owner(at), at, found) || found.aside.contains(&at);
        let lost = match is_aside {
            true => &mut found.other_way,
            false => &mut found.start.lost,
        };
        lost.get_or_insert_with(|| Unsure {
            place: self.program().place(at),
            reason: reason.to_string(),
        });
    }

    /// Whether the code at `at` in the function `owner` only runs where the code of the tool does
    /// not.
    fn is_aside(&self, owner: At, at: At, found: &Found<'_>) -> bool {
        let mut ways = found.ways.get(&owner).into_iter().flatten();
        found.aside.contains(&owner) || ways.any(|way| self.are_apart(at, *way))
    }

    fn are_apart(&self, at: At, way: At) -> bool {
        self.program().tree(at.file).is_some_and(|tree| {
            let leaves = |then| leaves(tree, then);
            at.file == way.file && are_apart(tree, at.node, way.node, leaves)
        })
    }

    /// The code that picks the tool, and the code that calls it.
    fn up(&self, owner: At, left: usize, found: &mut Found<'_>) {
        if found.seen.has(owner) {
            return;
        }
        self.down(owner, MAX_FUNCTIONS, found);
        let Some(left) = left.checked_sub(1) else {
            self.lose(found, owner, TOO_DEEP);
            return;
        };
        let callers = self.flow.roles.callers(owner).iter().copied();
        let callers = callers.filter(|call| self.gives(*call) || self.flow.is_inner(owner));
        let mut calls: Vec<At> = callers.collect();
        calls.retain(|call| self.flow.names(*call).has(found.start.name));
        if !calls.is_empty() && is_wrapped(self.program(), owner) {
            self.lose(found, owner, DECORATED);
        }
        for call in &calls {
            let ways = found.ways.entry(self.flow.owner(*call)).or_default();
            ways.push(*call);
        }
        for call in calls {
            self.up(self.flow.owner(call), left, found);
        }
    }

    /// Whether a call gives a part of a tool call.
    fn gives(&self, call: At) -> bool {
        let arguments = self.program().arguments(call);
        arguments.iter().any(|a| {
            let at = At {
                node: a.value,
                ..call
            };
            self.flow.roles.of(at).is_some()
        })
    }

    /// Whether a call in a function that gets single fields gives on one of those, and not only
    /// what another tool gives there.
    fn gives_for_it(&self, call: At, found: &Found<'_>) -> bool {
        found.seen.only.is_none() || {
            let arguments = self.program().arguments(call);
            !arguments.iter().any(|a| {
                let at = At {
                    node: a.value,
                    ..call
                };
                let role = self.flow.roles.of(at);
                matches!(role, Some(Role::Args(_) | Role::Checked(..)))
            })
        }
    }

    /// Whether it gives more of a tool call than its name and the values of fields.
    fn gives_more_than_a_field(&self, call: At) -> bool {
        let arguments = self.program().arguments(call);
        arguments.iter().any(|a| {
            let at = At {
                node: a.value,
                ..call
            };
            let role = self.flow.roles.of(at);
            role.is_some_and(|role| !matches!(role, Role::Name | Role::Field(..)))
        })
    }

    /// Go into a function that gets the arguments.
    fn enter(&self, function: At, left: usize, found: &mut Found<'_>) {
        if is_wrapped(self.program(), function) {
            self.lose(found, function, DECORATED);
        }
        self.down(function, left, found);
    }

    /// Whether the code at `at` runs for few of the tools.
    fn is_for_few(&self, at: At) -> bool {
        !self.flow.names(at).are_most_of(self.described.len())
    }

    /// Note whether `function` only runs aside. One that runs both ways does not.
    fn goes_into(&self, function: At, is_aside: bool, found: &mut Found<'_>) {
        if is_aside && !found.seen.has(function) {
            found.aside.insert(function);
        } else if !is_aside && found.aside.contains(&function) {
            // What it runs in turn is not known any more.
            found.aside.clear();
        }
    }

    /// What a function reads, and the functions it gives the tool call to.
    fn down(&self, owner: At, left: usize, found: &mut Found<'_>) {
        if !found.seen.enter(owner) {
            return;
        }
        let program = self.program();
        if self.damaged.contains(&owner.file) {
            self.lose(found, owner, DAMAGED);
        }
        let Some(tree) = program.tree(owner.file) else {
            return;
        };
        let nodes = self.nodes_of(owner.file);
        for at in nodes.get(&owner).into_iter().flatten() {
            let names = self.flow.names(*at);
            if !names.has(found.start.name) {
                continue;
            }
            let is_aside = self.is_aside(owner, *at, found);
            let is_for_it = names.listed().is_some() && !is_aside;
            if !self.is_given(tree, *at, found) {
                continue;
            }
            self.place(tree, *at, is_for_it, found);
            if !tree.is(at.node, "call") {
                continue;
            }
            let gives = self.gives(*at) && self.gives_for_it(*at, found);
            let function = self.flow.roles.callee(*at);
            let function = function.filter(|function| gives || self.flow.is_inner(*function));
            let choices = self.flow.roles.choices(*at);
            let function = match function {
                None if gives && !choices.is_empty() && !self.acts.contains_key(at) => {
                    let own = self.chosen(choices, found);
                    // What gets single fields hides no other.
                    if own.is_none() && self.gives_more_than_a_field(*at) {
                        let callee = program.child(*at, "function");
                        let callee = callee.map_or("", |callee| program.source(callee));
                        self.lose(found, *at, &What::Whole.goes_to(callee));
                    }
                    own
                }
                function => function,
            };
            let functions = function.into_iter();
            let functions = functions.chain(self.acts.get(at).into_iter().flatten().copied());
            for function in functions {
                if !is_aside {
                    found.entered.push((function, *at));
                }
                self.goes_into(function, is_aside, found);
                self.parameters(*at, function, is_for_it, found);
                found.below.insert(function);
                // One inside this function sees all that this one sees.
                let is_whole = self.gives_more_than_a_field(*at) || self.flow.is_inner(function);
                match left.checked_sub(1) {
                    Some(left) if is_whole => {
                        let before = found.seen.only.take();
                        self.enter(function, left, found);
                        found.seen.only = before;
                    }
                    Some(left) => {
                        let only = self.only(tree, *at, found);
                        let before = std::mem::replace(&mut found.seen.only, only);
                        self.down(function, left, found);
                        found.seen.only = before;
                    }
                    // Deep down only the value of a field, which hides no other field.
                    None if found.seen.has(function) || !is_whole => {}
                    None => self.lose(found, *at, TOO_DEEP),
                }
            }
        }
    }

    /// The function that a tool's own code gives to a helper, when that calls one of several:
    /// `handler=guarded(save)`.
    fn chosen(&self, choices: &[At], found: &Found<'_>) -> Option<At> {
        let mut own = self.named_in_it(found);
        own.retain(|one| choices.contains(one));
        match own.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }

    /// The functions that are named where the tool says what runs it.
    fn named_in_it(&self, found: &Found<'_>) -> Vec<At> {
        let within = found.start.within;
        let tree = within.and_then(|within| self.program().tree(within.file));
        let Some((within, tree)) = within.zip(tree) else {
            return Vec::new();
        };
        let named = tree
            .subtree(within.node)
            .filter_map(|node| super::dicts::function(self.program(), At { node, ..within }));
        let mut own: Vec<At> = named.collect();
        own.sort_unstable();
        own.dedup();
        own
    }

    /// The fields a call gives one by one. A name that only holds a field when another tool runs
    /// gives none.
    fn only(&self, tree: &Syntax<'s>, call: At, found: &Found<'_>) -> Only {
        let here = |node| At { node, ..call };
        let arguments = self.program().arguments(call).into_iter();
        let keys = arguments.filter_map(|a| match self.flow.roles.of(here(a.value))? {
            Role::Field(key, _) => {
                let mut inside = tree.subtree(a.value);
                let is_given = inside.all(|node| self.is_given(tree, here(node), found));
                is_given.then_some(key)
            }
            _ => None,
        });
        Some(keys.collect())
    }

    /// Whether the place has to do with this tool. In a function that gets single fields, the name
    /// of one that only another tool gives has not.
    fn is_given(&self, tree: &Syntax<'s>, at: At, found: &Found<'_>) -> bool {
        let key = match self.flow.roles.of(at) {
            Some(Role::Field(key, _)) => key,
            // All of the arguments are what another tool gives here.
            Some(Role::Args(_) | Role::Checked(..)) => return found.seen.only.is_none(),
            _ => return true,
        };
        // `offset or 1` holds the field that `offset` does.
        found.seen.gets(&key)
            || {
                let mut inside = tree.subtree(at.node);
                !inside.any(|node| {
                tree.is(node, "identifier")
                    && matches!(self.flow.roles.of(At { node, ..at }), Some(Role::Field(k, _)) if k == key)
            })
            }
    }

    /// `f(user=user, **args)`: every parameter that nothing else fills is a field.
    fn parameters(&self, call: At, function: At, is_for_it: bool, found: &mut Found<'_>) {
        let program = self.program();
        let Some(Role::Args(added)) = self.flow.roles.spread_into(call) else {
            return;
        };
        let given = given(program, call, function);
        let given: HashSet<usize> = given.into_iter().map(|(index, _)| index).collect();
        let bound = first_given(program, call, function);
        for (index, parameter) in program.parameters(function).iter().enumerate() {
            let is_field = parameter.star == Star::None
                && index >= bound
                && !given.contains(&index)
                && added.by(parameter.name).is_some();
            if is_field {
                let mut read = by_parameter(program, function, parameter);
                read.need = given_by(added.by(parameter.name), read.need);
                found.add(parameter.name, read, is_for_it);
            }
        }
        found.uses_arguments |= is_for_it;
        found.uses_them_itself |= is_for_it && self.is_for_few(call);
    }

    /// What one place says.
    fn place(&self, tree: &Syntax<'s>, at: At, is_for_it: bool, found: &mut Found<'_>) {
        let program = self.program();
        if let Some((_, keys)) = asked_for(self.flow, tree, at) {
            // `if "key" not in args: raise ..` cannot do without it.
            let need = match insists_on_key(program, at) {
                Some(_) => Need::Needed,
                None => Need::Copes,
            };
            // Asked for in a loop, what comes of it is said by the code that reads it.
            let is_told = keys.len() == 1 || need == Need::Needed;
            for key in keys.into_iter().filter(|_| is_told) {
                found.read(&key, need, program.place(at), is_for_it);
            }
        }
        for (key, call, need) in named_by_callers(program, self.flow.roles, at)
            .into_iter()
            .flatten()
        {
            let names = self.flow.names(call);
            if names.has(found.start.name) {
                let is_for_it = names.listed().is_some();
                found.read(&key, need, program.place(at), is_for_it);
            }
        }
        let Some(role) = self.flow.roles.of(at) else {
            return;
        };
        if role.is_whole() && !role.is_a_call() {
            for key in listed(program, at).into_iter().flatten() {
                found.read(&key, Need::Copes, program.place(at), is_for_it);
            }
        }
        match role {
            // `args.pop("note", None)` by itself takes it out and reads nothing.
            Role::Field(..) if is_taken_out(program, at) => {}
            Role::Field(key, by) => {
                let by = match by {
                    By::Others => whose(self.flow, at, &key, found.start.name),
                    by => Some(by),
                };
                let Some(by) = by else {
                    return;
                };
                let place = program.place(at);
                found.spoken.stands(&key, program.source(at), &place);
                if let Some(need) = need(program, self.flow.roles, at, &key, MAX_NAMES) {
                    let mut read = Read::new(given_by(Some(by), need), program.place(at));
                    read.instead_of = instead_of(self.flow, at, &key);
                    read.leaves_nothing = leaves_nothing(program, at);
                    read.is_asked = is_asked(tree, at.node);
                    found.add(&key, read, is_for_it);
                }
            }
            // `action` after `action = Click(**args)`: the check is where the class is called.
            Role::Checked(..) if is_given_a_value(program, at) => {}
            Role::Checked(class, added) if found.checked.insert(class) => {
                // A check that every tool goes through fails for this one as well.
                let is_for_it = is_for_it || *self.flow.names(at) == Names::all();
                let Some(fields) = checked_by(program, class) else {
                    self.lose(found, at, CHECKED);
                    return;
                };
                let is_model = refuses(program, class);
                let (flow, tool) = (self.flow, found.start.name);
                let goes_on = Refused { flow, tool }.goes_on(at);
                let owner = self.flow.owner(at);
                let fits = Fits {
                    program,
                    roles: self.flow.roles,
                    function: owner,
                    fields: BTreeSet::new(),
                };
                let Some(tree) = program.tree(at.file) else {
                    return;
                };
                for (key, needed) in fields.needed {
                    let by = added.by(&key);
                    let is_at_times = || {
                        !fits.always(tree, at, &key)
                            || !self.is_always_run(owner, &key, found, MAX_FUNCTIONS)
                    };
                    // `Ship(**args) if args["kind"] == "ship" else ..`
                    let is_only_its_own = fits.is_for_one_value(tree, at, &key);
                    let goes_on = goes_on.then_some(GOES_ON);
                    let goes_on = goes_on.or_else(|| is_at_times().then_some(AT_TIMES));
                    let about = fields.about.get(&key).map(|about| match is_model {
                        true => about.clone(),
                        false => About::default(),
                    });
                    if let Some(about) =
                        about.filter(|_| is_for_it && by == Some(By::Model) && !is_only_its_own)
                    {
                        let checks = Checks {
                            needed,
                            converts: true,
                            goes_on,
                        };
                        let one = FieldUse::checked(&about, checks, program.place(at));
                        found.uses.entry(key.clone()).or_default().push(one);
                    }
                    if by.is_some() {
                        let need = match (needed, goes_on) {
                            (false, _) => Need::Copes,
                            (_, Some(_)) => Need::HandedOn,
                            _ => Need::Needed,
                        };
                        let need = given_by(by, need);
                        found.read(&key, need, program.place(at), is_for_it);
                    }
                }
            }
            Role::Name | Role::Calls | Role::Call | Role::Asked => return,
            _ => {}
        }
        found.uses_arguments |= is_for_it;
        found.uses_them_itself |= is_for_it && self.is_for_few(at);
    }

    /// The parameters of `function` that `call` fills with fields.
    fn fields_of(&self, call: At, function: At) -> Vec<Parameter<'s>> {
        let program = self.program();
        let Some(Role::Args(added)) = self.flow.roles.spread_into(call) else {
            return Vec::new();
        };
        let given = given(program, call, function);
        let bound = first_given(program, call, function);
        let parameters = program.parameters(function).into_iter().enumerate();
        parameters
            .filter(|(index, p)| {
                p.star == Star::None
                    && *index >= bound
                    && !given.iter().any(|(i, _)| i == index)
                    && added.by(p.name) == Some(By::Model)
            })
            .map(|(_, parameter)| parameter)
            .collect()
    }

    /// What the tool's own code does with the values of the fields. `fields`: the parameters that
    /// are one each.
    fn fits(
        &self,
        function: At,
        fields: &[Parameter<'s>],
        name: &str,
        uses: &mut BTreeMap<String, Vec<FieldUse>>,
    ) {
        let program = self.program();
        let Some(tree) = program.tree(function.file) else {
            return;
        };
        let fits = Fits {
            program,
            roles: self.flow.roles,
            function,
            fields: fields.iter().map(|p| p.name).collect(),
        };
        let mut places: Vec<(String, At)> = Vec::new();
        for parameter in fields {
            let key = parameter.name.to_string();
            let at = program.place(At {
                node: parameter.node,
                ..function
            });
            if parameter.default.is_none() {
                uses.entry(key.clone()).or_default().push(FieldUse {
                    how: How::Takes {
                        name: None,
                        is_call: false,
                        guarded: false,
                    },
                    always: true,
                    place: at,
                });
            }
            let all = program.places(function.file, (function.node, parameter.name));
            let all = all.filter(|node| *node != parameter.node);
            places.extend(all.map(|node| (key.clone(), At { node, ..function })));
        }
        let nodes = self.nodes_of(function.file);
        for at in nodes.get(&function).into_iter().flatten() {
            let is_for_it = {
                let names = self.flow.names(*at);
                names.has(name) && (names.listed().is_some() || !fields.is_empty())
            };
            if let Some(Role::Field(key, By::Model)) = self.flow.roles.of(*at).filter(|_| is_for_it)
            {
                if need(program, self.flow.roles, *at, &key, MAX_NAMES) == Some(Need::Needed)
                    && tree.is(at.node, "subscript")
                {
                    uses.entry(key.clone())
                        .or_default()
                        .push(fits.fails(tree, *at, &key));
                }
                places.push((key, *at));
            }
            let asked = asked_for(self.flow, tree, *at).filter(|_| is_for_it);
            if let Some((Role::Args(added), keys)) = asked {
                for key in keys
                    .into_iter()
                    .filter(|key| added.by(key) == Some(By::Model))
                {
                    let found = fits.asks_key(tree, *at, &key);
                    uses.entry(key).or_default().extend(found);
                }
            }
            if is_for_it {
                let is_of_the_model = |key: &str| match self.flow.roles.of(*at) {
                    Some(Role::Args(added)) => added.by(key) == Some(By::Model),
                    _ => false,
                };
                for (key, one) in fits.asks_all(tree, *at) {
                    if is_of_the_model(&key) {
                        uses.entry(key).or_default().push(one);
                    }
                }
            }
            // `if not args.get(key): raise ..` in a loop over the names.
            let named = named_by_callers(program, self.flow.roles, *at).filter(|_| is_for_it);
            for (key, by, _) in named.into_iter().flatten().filter(|(_, by, _)| by == at) {
                let mut found = fits.uses(tree, by, &key, true);
                found.retain(|one| matches!(one.how, How::Insists(_)));
                uses.entry(key).or_default().extend(found);
            }
        }
        let mut asked: HashMap<String, Vec<NodeId>> = HashMap::new();
        for (key, at) in &places {
            if fits.is_asked(tree, *at) {
                asked.entry(key.clone()).or_default().push(at.node);
            }
        }
        for (key, at) in places {
            // What is asked only after it is used comes too late.
            let reached = Reached::new(tree, at.node, function.node);
            let in_time = |ask: &NodeId| {
                // `berth = berth.strip()` gives it the new value last.
                let up = tree.parent(*ask);
                let gives = tree.is(up, "assignment") && tree.field(*ask) == "left";
                let ask = if gives { up } else { *ask };
                ask == at.node
                    || (!gives && reached.is_in_one_statement(ask))
                    || reached.after(ask, &[]) != Before::Never
            };
            let is_asked = asked.get(&key).is_some_and(|all| all.iter().any(in_time));
            let found = fits.uses(tree, at, &key, is_asked);
            if !found.is_empty() {
                uses.entry(key).or_default().extend(found);
            }
        }
    }

    /// The parameters of a function that a library runs, as the fields it reads.
    pub(super) fn of_parameters(&self, function: At, name: &str) -> Run {
        let program = self.program();
        let mut run = Run {
            name: name.to_string(),
            reads: BTreeMap::new(),
            uses: BTreeMap::new(),
            lost: None,
            handed: None,
            other_way: None,
            answers_all: false,
            place: program.place(program.child(function, "name").unwrap_or(function)),
        };
        let mut lost = is_wrapped(program, function).then_some(DECORATED);
        let mut fields = Vec::new();
        for (_, parameter) in filled_by_the_model(program, function) {
            match parameter.star {
                Star::None => {
                    let read = by_parameter(program, function, &parameter);
                    run.reads.insert(parameter.name.to_string(), read);
                    fields.push(parameter);
                }
                // `**_` only lets them pass.
                Star::Two => {
                    let name = (function.node, parameter.name);
                    let mut places = program.places(function.file, name);
                    if places.any(|node| node != parameter.node) {
                        lost = Some(KEYS_READ);
                    }
                }
                Star::One => {}
            }
        }
        if self.damaged.contains(&function.file) {
            lost = Some(DAMAGED);
        }
        run.lost = lost.map(|reason| Unsure {
            place: run.place.clone(),
            reason: reason.to_string(),
        });
        self.fits(function, &fields, name, &mut run.uses);
        run
    }

    fn nodes_of(&self, file: FileId) -> Rc<Nodes> {
        if let Some(known) = self.nodes.borrow().get(&file) {
            return Rc::clone(known);
        }
        let program = self.program();
        let mut found = Nodes::new();
        if let Some(tree) = program.tree(file) {
            for node in tree.subtree(tree.root()) {
                let at = At { file, node };
                let says = match tree.kind(node) {
                    "call" | "comparison_operator" => true,
                    // The `key` of `args.key` and of `f(key=..)` is no name.
                    "identifier" if program.name_at(at).is_none() => false,
                    "identifier" | "attribute" | "dictionary" | "binary_operator" => {
                        self.flow.roles.of(at).is_some()
                    }
                    "subscript" => {
                        self.flow.roles.of(at).is_some()
                            || named_by_callers(program, self.flow.roles, at).is_some()
                    }
                    _ => false,
                };
                if says {
                    found.entry(self.flow.owner(at)).or_default().push(at);
                }
            }
        }
        let found = Rc::new(found);
        self.nodes.borrow_mut().insert(file, Rc::clone(&found));
        found
    }
}

/// Whether the code gives the name at `at` its value, so what it holds is met there as well.
fn is_given_a_value(program: &PythonProgram<'_>, at: At) -> bool {
    let name = program.name_at(at);
    let mut bound = name
        .into_iter()
        .flat_map(|name| program.bound(at.file, name));
    bound.any(|bound| matches!(bound, Bound::Value(node) if *node != at.node))
}

/// Whether a decorator stands above a function that may give it more than its caller does, such as
/// the user.
fn is_wrapped(program: &PythonProgram<'_>, function: At) -> bool {
    program.decorators(function).iter().any(|decorator| {
        let text = program.source(*decorator);
        let name = text.split('(').next().unwrap_or_default();
        let name = name.rsplit('.').next().unwrap_or_default();
        !PLAIN_DECORATORS.contains(&name) && !only_passes_on(program, *decorator)
    })
}

/// Whether `args.pop("note", None)` at `at` is a line of its own.
fn is_taken_out(program: &PythonProgram<'_>, at: At) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return false;
    };
    let callee = tree.child(at.node, "function");
    let method = callee.and_then(|callee| tree.child(callee, "attribute"));
    tree.is(tree.parent(at.node), "expression_statement")
        && method.is_some_and(|method| tree.text(method) == "pop")
        && program.arguments(at).len() == 2
}

/// The need of a field that the code may have set itself.
fn given_by(by: Option<By>, need: Need) -> Need {
    match by {
        Some(By::Either) if need != Need::Copes => Need::SetAtTimes,
        Some(By::Others) if need != Need::Copes => Need::OfOthers,
        _ => need,
    }
}

/// The field a parameter takes.
fn by_parameter(program: &PythonProgram<'_>, function: At, parameter: &Parameter<'_>) -> Read {
    let here = |node| At { node, ..function };
    let need = match parameter.default {
        Some(_) => Need::Copes,
        None => Need::Needed,
    };
    let default = parameter.default.map(|node| program.source(here(node)));
    let mut read = Read::new(need, program.place(here(parameter.node)));
    read.leaves_nothing = default == Some("None");
    read.is_parameter = true;
    read
}

/// Whether `args.get("id")` stands at `at`, with nothing else to give.
fn leaves_nothing(program: &PythonProgram<'_>, at: At) -> bool {
    let method = program
        .child(at, "function")
        .and_then(|f| program.child(f, "attribute"));
    let arguments = program.arguments(at);
    let is_none = |node| program.source(At { node, ..at }) == "None";
    method.is_some_and(|method| program.source(method) == "get")
        && arguments.get(1).is_none_or(|a| is_none(a.value))
}

/// The names of the methods and keys that some call gives the arguments of a tool call to. Each is
/// worked out when it is asked for: a repository has many calls, and few of these names are keys of
/// a tool.
pub(super) struct RunAs<'a, 'p, 's> {
    program: &'a PythonProgram<'s>,
    roles: &'a Roles<'p, 's>,
    calls: HashMap<String, Vec<At>>,
    known: RefCell<HashMap<String, bool>>,
}

impl<'a, 'p, 's> RunAs<'a, 'p, 's> {
    pub(super) fn new(program: &'a PythonProgram<'s>, roles: &'a Roles<'p, 's>) -> Self {
        let mut calls: HashMap<String, Vec<At>> = HashMap::new();
        for call in program.all("call") {
            if let Some(name) = called_by(program, call) {
                calls.entry(name).or_default().push(call);
            }
        }
        RunAs {
            program,
            roles,
            calls,
            known: RefCell::default(),
        }
    }

    pub(super) fn contains(&self, name: &str) -> bool {
        if let Some(known) = self.known.borrow().get(name) {
            return *known;
        }
        let mut calls = self.calls.get(name).into_iter().flatten();
        let is_it = calls.any(|call| gives_arguments(self.program, self.roles, *call));
        self.known.borrow_mut().insert(name.to_string(), is_it);
        is_it
    }
}

/// The last word of what is called: `run` in `tool["run"](..)` and in `tool.run(..)`.
fn called_by(program: &PythonProgram<'_>, call: At) -> Option<String> {
    held_as(program, program.child(call, "function")?)
}

pub(super) fn gives_arguments(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    call: At,
) -> bool {
    let is_whole = |node| {
        let role = roles.of(At { node, ..call });
        role.is_some_and(|role| role.is_whole() && !role.is_a_call())
    };
    program.arguments(call).iter().any(|a| is_whole(a.value))
}

/// The calls of what tools hold under `key`: `tool["run"](block.input)`.
pub(super) fn calls_of_own(program: &PythonProgram<'_>, key: &str) -> Vec<At> {
    let calls = program.all("call");
    calls
        .filter(|call| called_by(program, *call).as_deref() == Some(key))
        .collect()
}

/// One read more of a field. Code that checks it once can do without it.
fn add(reads: &mut BTreeMap<String, Read>, key: &str, read: Read) {
    match reads.get_mut(key) {
        None => {
            reads.insert(key.to_string(), read);
        }
        Some(known) => {
            // Read once whatever other fields there are, it is needed.
            if known.instead_of != read.instead_of {
                known.instead_of = None;
            }
            known.is_asked |= read.is_asked;
            let is_new = read.need == Need::Copes || read.need > known.need;
            if known.need != Need::Copes && is_new {
                known.need = read.need;
                known.place = read.place;
            }
        }
    }
}
