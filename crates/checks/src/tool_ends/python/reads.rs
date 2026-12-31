//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.
//!
//! In Python the way a field is read says it: `args["id"]` and a parameter without a default fail
//! without it, `args.get("id")` does not.

mod places;
mod run_as;
use self::places::{by_parameter, given_by, is_wrapped};
pub(super) use self::run_as::{calls_of_own, gives_arguments, RunAs};

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::acts::Acts;
use super::answers::answers_all;
use super::comes_by::comes_by;
use super::fits::{Fits, NO_FIELD};
use super::flow::Flow;
use super::given_anew::{holds, Holds};
use super::insists::insists_on_key;
use super::left_out::left_out;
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
use crate::tool_ends::left_out::LeftOut;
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
    /// The names at which each function that picks a tool gives up.
    pub(super) refused: RefCell<HashMap<At, Names>>,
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
    /// The fields that a function takes out by their names, each with the call that gives it.
    taken_out: Vec<(String, At, LeftOut)>,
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
            taken_out: Vec::new(),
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
        let entered = entered.filter(|(function, _)| !known.contains(function));
        let (its_own, shared): (Vec<_>, Vec<_>) =
            entered.partition(|(function, _)| named.contains(function) || is_alone(function));
        let shared: BTreeMap<At, At> = shared
            .into_iter()
            .filter(|(function, _)| self.always_comes_by(*function, &found, MAX_FUNCTIONS))
            .collect();
        let mut below: Vec<(At, Option<At>)> = its_own
            .into_iter()
            .map(|(function, call)| (function, Some(call)))
            .collect();
        below.sort_unstable();
        below.dedup_by_key(|(function, _)| *function);
        let is_own = |owner: &At| known.contains(owner) || below.iter().any(|(at, _)| at == owner);
        for (key, call, left_out) in std::mem::take(&mut found.taken_out) {
            let owner = self.flow.owner(call);
            if is_own(&owner) || shared.contains_key(&owner) {
                let is_shared = !is_own(&owner);
                let uses = self.fits_taken_out(call, (owner, is_shared), &key, left_out, &found);
                found.uses.entry(key).or_default().extend(uses);
            }
        }
        let shared = shared
            .iter()
            .map(|(function, call)| (*function, Some(*call)));
        let shared = shared.map(|one| (one, true));
        for ((function, call), is_shared) in own
            .into_iter()
            .chain(picked.collect::<Vec<_>>())
            .chain(below)
            .map(|one| (one, false))
            .chain(shared)
        {
            let fields = call.map_or_else(Vec::new, |call| self.fields_of(call, function));
            let mut uses = BTreeMap::new();
            self.fits((function, is_shared), &fields, found.start.name, &mut uses);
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
                uses.retain(|one| !is_shared || one.is_refused_without());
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
            set_on_call: BTreeSet::new(),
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
        // It always comes to code that gives up at its name, and other code of the way does not
        // ask for it.
        let is_refused = || {
            let refused = self.refused.borrow();
            let mut below = found.below.iter();
            let is_asked = |function: &At| {
                let asks = self.asks.get(function);
                asks.is_some_and(|names| names.contains(name))
            };
            !found.below.iter().any(is_asked)
                && below.any(|function| {
                    refused.get(function).is_some_and(|names| names.has(name))
                        && self.is_sure_to_get(*function, name)
                })
        };
        let with = if runs_nothing || (run.lost.is_none() && is_refused()) {
            With::Others
        } else if found.uses_arguments {
            With::Arguments
        } else {
            With::Nothing
        };
        (run, with)
    }

    /// Whether a function that asks for the name `name` hands it to `function` in each case.
    fn is_sure_to_get(&self, function: At, name: &str) -> bool {
        let roles = self.flow.roles;
        roles.callers(function).iter().any(|call| {
            let around = self.flow.owner(*call);
            let names = self.flow.names(*call);
            names.listed().is_some_and(|names| names.contains(name))
                && self
                    .program()
                    .tree(call.file)
                    .is_some_and(|tree| comes_by(roles, tree, *call, around, true))
        })
    }

    /// Whether the code of the tool gets to `function`, which other tools run as well, whatever the
    /// call holds.
    fn always_comes_by(&self, function: At, found: &Found<'_>, left: usize) -> bool {
        let start = &found.start;
        if start.runs.iter().any(|(run, _)| *run == function) {
            return true;
        }
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let roles = self.flow.roles;
        let mut calls = roles.callers(function).iter();
        calls.any(|call| {
            let around = self.flow.owner(*call);
            let picks = start.picked_in.contains(&around);
            let names = self.flow.names(*call);
            names
                .listed()
                .is_some_and(|names| names.contains(start.name))
                && self
                    .program()
                    .tree(call.file)
                    .is_some_and(|tree| comes_by(roles, tree, *call, around, picks))
                && (picks || self.always_comes_by(around, found, left))
        })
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
                is_shared: false,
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
            // One place that puts something else there copes with it.
            let leaves = |read: &Read| read.need != Need::Copes || read.leaves_nothing;
            let leaves_nothing = leaves(known) && leaves(&read);
            let is_new = read.need == Need::Copes || read.need > known.need;
            if known.need != Need::Copes && is_new {
                known.need = read.need;
                known.place = read.place;
            }
            known.leaves_nothing = leaves_nothing && known.need == Need::Copes;
        }
    }
}
