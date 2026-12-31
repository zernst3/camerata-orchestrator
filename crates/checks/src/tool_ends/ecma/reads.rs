//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.

mod places;

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::answers::answers_all;
use super::comes_by::comes_by;
use super::fits::{Fits, NO_FIELD};
use super::flow::Flow;
use super::insists::insists_on_key;
use super::keys::{named_elsewhere, of_a_loop, Named};
use super::listed::{beside, listed};
use super::missing::{instead_of, leaves};
use super::needs::need;
use super::objects::{constant, function as function_at, members, object};
use super::own_schema::is_of_the_tool;
use super::refused::Refused;
use super::roles::{Role, Roles};
use super::schema::{fields as shown_fields, shape_in_call, zod};
use super::uses::Use;
use super::whose::whose;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::added::By;
use crate::tool_ends::arms::are_apart;
use crate::tool_ends::asked::is_asked;
use crate::tool_ends::entered::{Entered, Only};
use crate::tool_ends::form::{Checks, FieldUse, FieldsOf, How, Need, Read, Run, Unsure, With};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{
    is_handed_out, What, AT_TIMES, CHECKED, DAMAGED, GOES_ON, TOO_DEEP,
};
use crate::tool_ends::spoken::Spoken;

/// Functions followed into one another from the code that runs a tool.
pub(super) const MAX_FUNCTIONS: usize = 12;
/// Functions that call one another, up from the code that picks a tool.
const MAX_CALLERS: usize = 16;

/// Where the code of one tool begins.
pub(super) struct Start<'n> {
    pub(super) name: &'n str,
    pub(super) place: Place,
    /// The code that picks it. What its callers do to the arguments counts as well.
    pub(super) picked_in: Vec<At>,
    /// The functions that are run for it.
    pub(super) runs: Vec<At>,
    /// What is known not to be shown.
    pub(super) lost: Option<Unsure>,
    /// The expression that is its code, when the tool holds that itself.
    pub(super) within: Option<At>,
    /// A library runs it, and gives it nothing but the arguments.
    pub(super) by_library: bool,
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
    /// A field whose name stands elsewhere than the code that reads it.
    fn read(&mut self, program: &Program<'_>, named: Named, is_for_it: bool) {
        let mut read = Read::new(named.need, Place::of(program, named.by));
        read.any_of = named.any_of;
        if is_for_it || read.need == Need::Copes {
            add(&mut self.reads, &named.key, read);
        } else {
            read.need = Need::Copes;
            add(&mut self.shared, &named.key, read);
        }
    }
}

impl<'s> Runner<'_, '_, '_, 's> {
    fn program(&self) -> &Program<'s> {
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
            below: HashSet::new(),
            uses_arguments: false,
            uses_them_itself: false,
            ways: HashMap::new(),
            aside: HashSet::new(),
            other_way: None,
            start,
        };
        for owner in found.start.runs.clone() {
            found.below.insert(owner);
            self.down(owner, MAX_FUNCTIONS, &mut found);
        }
        for owner in found.start.picked_in.clone() {
            self.up(owner, MAX_CALLERS, &mut found);
        }
        for (key, read) in std::mem::take(&mut found.shared) {
            found.reads.entry(key).or_insert(read);
        }
        found.spoken.settle(&mut found.reads, &mut found.uses);
        let name = found.start.name;
        let is_own = found.start.within.is_some();
        let by_library = found.start.by_library;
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
                && !(by_library && one.of_call)
                && !self.goes_into_its_own(one.at, &found)
        });
        let hiding: Vec<&Use> = hiding.collect();
        let (aside, lost): (Vec<&Use>, Vec<&Use>) = hiding
            .into_iter()
            .partition(|one| self.is_aside(one.owner, one.at, &found));
        let unsure = |one: &Use| Unsure {
            place: Place::of(self.program(), one.at),
            reason: one.reason.clone(),
        };
        // The columns of a table and the keys of a type are where these fields go.
        let of_tool = |one: &&Use| found.seen.has(one.owner) && one.names.has(name);
        let taken = self.uses.iter().filter(of_tool).flat_map(|one| {
            let keys = one.takes.iter();
            let keys = keys.filter(|key| described.is_some_and(|all| all.contains(*key)));
            keys.map(|key| (key.clone(), one.at))
        });
        let taken: Vec<(String, At)> = taken.collect();
        for (key, at) in taken {
            let read = || Read::new(Need::Copes, Place::of(self.program(), at));
            found.reads.entry(key).or_insert_with(read);
        }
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

    /// The lines of the function that hands the arguments out, up to the statement that does.
    fn handed(&self, lost: &[&Use]) -> Option<Place> {
        let first = *lost.iter().min_by_key(|one| one.at.node)?;
        if !lost
            .iter()
            .all(|one| is_handed_out(&one.reason) && one.owner == first.owner)
        {
            return None;
        }
        let tree = &self.program().module(first.at.file)?.tree;
        let mut node = first.at.node;
        while !matches!(tree.kind(tree.parent(node)), "statement_block" | "program")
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
            ..Place::of(self.program(), first.owner)
        })
    }

    fn lose(&self, found: &mut Found<'_>, at: At, reason: &str) {
        let is_aside = self.is_aside(self.flow.owner(at), at, found) || found.aside.contains(&at);
        let lost = match is_aside {
            true => &mut found.other_way,
            false => &mut found.start.lost,
        };
        lost.get_or_insert_with(|| Unsure {
            place: Place::of(self.program(), at),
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
        self.program().module(at.file).is_some_and(|module| {
            let leaves = |then| leaves(module, then);
            at.file == way.file && are_apart(&module.tree, at.node, way.node, leaves)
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
        let callers = self.flow.roles.callers_of(owner).iter().copied();
        let callers = callers.filter(|call| self.gives(*call) || self.flow.is_inner(owner));
        let mut calls: Vec<At> = callers.collect();
        calls.extend(self.flow.roles.goes_through(owner));
        calls.retain(|call| self.flow.names(*call).has(found.start.name));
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
        self.program().module(call.file).is_some_and(|module| {
            let mut arguments = module.arguments(call.node).into_iter();
            arguments.any(|node| {
                let at = At { node, ..call };
                self.flow.roles.of(at).is_some()
                    || object(self.program(), at).is_some_and(|object| {
                        let parts = members(self.program(), object).list;
                        parts
                            .iter()
                            .any(|(_, at)| self.flow.roles.of(*at).is_some())
                    })
            })
        })
    }

    /// Whether a call in a function that gets single fields gives on one of those, and not only
    /// what another tool gives there.
    fn gives_for_it(&self, module: &Module<'s>, call: At, found: &Found<'_>) -> bool {
        found.seen.only.is_none() || {
            let arguments = module.arguments(call.node).into_iter();
            let mut whole = arguments
                .map(|node| At { node, ..call })
                .filter(|at| matches!(self.flow.roles.of(*at), Some(Role::Args(_))));
            whole.next().is_none()
        }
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
        let Some(module) = self.program().module(owner.file) else {
            self.lose(found, owner, DAMAGED);
            return;
        };
        if self.damaged.contains(&owner.file) && module.tree.is_broken(owner.node) {
            self.lose(found, owner, DAMAGED);
        }
        let nodes = self.nodes_of(owner.file);
        for at in nodes.get(&owner).into_iter().flatten() {
            let names = self.flow.names(*at);
            if !names.has(found.start.name) {
                continue;
            }
            let is_aside = self.is_aside(owner, *at, found);
            let is_for_it = names.listed().is_some() && !is_aside;
            if !self.is_given(module, *at, found) {
                continue;
            }
            self.place(module, *at, is_for_it, found);
            self.fits_taken_out(module, *at, found);
            if is_for_it {
                self.fits(module, *at, owner, found);
            }
            if !module.tree.is(at.node, "call_expression") {
                continue;
            }
            let gives = self.gives(*at) && self.gives_for_it(module, *at, found);
            let function = self.flow.roles.callee(*at);
            let function = function.filter(|function| gives || self.flow.is_inner(*function));
            let each = self.flow.roles.gets_each(*at);
            let function = function.or(each);
            let choices = self.flow.roles.choices(*at);
            let function = match function {
                // `run: async () => save(args.id)`, given to a helper that many tools share.
                None if !gives => {
                    let own = self.chosen(choices, found);
                    own.filter(|function| self.flow.is_inner(*function))
                }
                None if !choices.is_empty() => {
                    let own = self.chosen(choices, found);
                    // What gets single fields hides no other.
                    if own.is_none() && self.only(module, *at, found).is_none() {
                        let callee = module.tree.child(at.node, "function");
                        let callee = callee.map_or("", |callee| module.tree.text(callee));
                        self.lose(found, *at, &What::Whole.goes_to(callee));
                    }
                    own
                }
                function => function,
            };
            if let Some(function) = function {
                found.below.insert(function);
                self.goes_into(function, is_aside, found);
                match left.checked_sub(1) {
                    Some(left) => {
                        // One inside this function sees all that this one sees.
                        let is_inner = each.is_some() || self.flow.is_inner(function);
                        let only = (!is_inner).then(|| self.only(module, *at, found)).flatten();
                        let before = std::mem::replace(&mut found.seen.only, only);
                        self.down(function, left, found);
                        found.seen.only = before;
                    }
                    None if found.seen.has(function) => {}
                    None => self.lose(found, *at, TOO_DEEP),
                }
            }
        }
    }

    /// The function that a tool's own code gives to a helper, when that calls one of several:
    /// `handler: inFolder(kind, (args) => ..)`.
    fn chosen(&self, choices: &[At], found: &Found<'_>) -> Option<At> {
        let mut own = choices
            .iter()
            .filter(|one| self.is_written_in_it(**one, found));
        own.next().copied().filter(|_| own.next().is_none())
    }

    /// Whether the value is given to the tool's own function, which was read: `handler(args)` in the
    /// wrapper of `checked(shape, handler)`.
    fn goes_into_its_own(&self, at: At, found: &Found<'_>) -> bool {
        let Some(module) = self.program().module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let arguments = tree.parent(at.node);
        let call = At {
            node: tree.parent(arguments),
            ..at
        };
        let is_given = tree.is(arguments, "arguments") && tree.is(call.node, "call_expression");
        let callee = tree.child(call.node, "function").filter(|_| is_given);
        let own = callee.and_then(|node| self.of_its_wrapper(At { node, ..at }, &found.start));
        let own = own.and_then(|own| function_at(self.program(), own));
        own.is_some_and(|function| found.seen.has(function))
    }

    /// Whether a function is written where the tool says what runs it.
    fn is_written_in_it(&self, function: At, found: &Found<'_>) -> bool {
        let within = found.start.within.filter(|at| at.file == function.file);
        let module = self.program().module(function.file);
        within.zip(module).is_some_and(|(within, module)| {
            let (start, end) = module.tree.span(within.node);
            let (from, to) = module.tree.span(function.node);
            start <= from && to <= end
        })
    }

    /// The fields a call gives one by one, when it gives nothing else of the tool call. A name that
    /// only holds a field when another tool runs gives none.
    fn only(&self, module: &Module<'s>, call: At, found: &Found<'_>) -> Only {
        let program = self.program();
        let mut keys = BTreeSet::new();
        for node in module.arguments(call.node) {
            let at = At { node, ..call };
            let parts = object(program, at).map(|object| members(program, object).list);
            let parts = parts.into_iter().flatten().map(|(_, at)| at);
            for at in std::iter::once(at).chain(parts) {
                // An object under a name may stand in another file.
                let Some(module) = program.module(at.file) else {
                    continue;
                };
                match self.flow.roles.of(at) {
                    Some(Role::Field(key, _)) => {
                        let mut inside = module.tree.subtree(at.node);
                        if inside.all(|node| self.is_given(module, At { node, ..at }, found)) {
                            keys.insert(key.to_string());
                        }
                    }
                    Some(Role::Name) | None => {}
                    Some(_) => return None,
                }
            }
        }
        Some(keys)
    }

    /// Whether the place has to do with this tool. In a function that gets single fields, the name
    /// of one that only another tool gives has not.
    fn is_given(&self, module: &Module<'s>, at: At, found: &Found<'_>) -> bool {
        let key = match self.flow.roles.of(at) {
            Some(Role::Field(key, _)) => key,
            // All of the arguments are what another tool gives here.
            Some(Role::Args(_) | Role::Checked(..) | Role::Result(..)) => {
                return found.seen.only.is_none();
            }
            _ => return true,
        };
        // `offset ?? 1` holds the field that `offset` does.
        found.seen.gets(key)
            || {
                let mut inside = module.tree.subtree(at.node);
                !inside.any(|node| {
                module.tree.kind(node).contains("identifier")
                    && matches!(self.flow.roles.of(At { node, ..at }), Some(Role::Field(k, _)) if k == key)
            })
            }
    }

    /// Whether the code of the tool runs `function` whatever the other fields hold.
    fn is_always_run(&self, function: At, key: &str, found: &Found<'_>, left: usize) -> bool {
        let start = &found.start;
        if start.runs.contains(&function) || start.picked_in.contains(&function) {
            return true;
        }
        let fits = Fits {
            program: self.program(),
            roles: self.flow.roles,
            is_shared: false,
        };
        let calls = self.flow.roles.callers_of(function).iter();
        let mut calls = calls.filter(|call| self.flow.names(**call).has(start.name));
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        calls.any(|call| {
            let around = self.flow.owner(*call);
            let module = self.program().module(call.file);
            module.is_some_and(|module| fits.always(module, *call, key, around))
                && self.is_always_run(around, key, found, left)
        })
    }

    /// Whether a function that asks for the name `name` hands it to `function` in each case.
    fn is_sure_to_get(&self, function: At, name: &str) -> bool {
        let roles = self.flow.roles;
        roles.callers_of(function).iter().any(|call| {
            let around = self.flow.owner(*call);
            let names = self.flow.names(*call);
            names.listed().is_some_and(|names| names.contains(name))
                && self
                    .program()
                    .module(call.file)
                    .is_some_and(|tree| comes_by(roles, tree, *call, around, true))
        })
    }

    /// Whether the code of the tool gets to `function`, which other tools run as well, whatever the
    /// call holds.
    fn always_comes_by(&self, function: At, found: &Found<'_>, left: usize) -> bool {
        let start = &found.start;
        if start.runs.contains(&function) {
            return true;
        }
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        let roles = self.flow.roles;
        let mut calls = roles.callers_of(function).iter();
        calls.any(|call| {
            let around = self.flow.owner(*call);
            let picks = start.picked_in.contains(&around);
            let names = self.flow.names(*call);
            names
                .listed()
                .is_some_and(|names| names.contains(start.name))
                && self
                    .program()
                    .module(call.file)
                    .is_some_and(|tree| comes_by(roles, tree, *call, around, picks))
                && (picks || self.always_comes_by(around, found, left))
        })
    }

    fn nodes_of(&self, file: FileId) -> Rc<Nodes> {
        if let Some(known) = self.nodes.borrow().get(&file) {
            return Rc::clone(known);
        }
        let mut found = Nodes::new();
        if let Some(module) = self.program().module(file) {
            let tree = &module.tree;
            for node in tree.subtree(tree.root()) {
                let at = At { file, node };
                let says = match tree.kind(node) {
                    "call_expression" | "binary_expression" => true,
                    "object_pattern" | "array_pattern" => {
                        self.flow.roles.field_apart(module, at).is_some()
                    }
                    "identifier"
                    | "shorthand_property_identifier"
                    | "member_expression"
                    | "subscript_expression"
                    | "object" => {
                        self.flow.roles.of(at).is_some()
                            || named_elsewhere(self.program(), self.flow.roles, module, at)
                                .is_some()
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

/// The keys asked for in `args.hasOwnProperty("key")`, `Object.hasOwn(args, "key")` and
/// `"key" in args`. A loop over some names asks for each.
pub(super) fn asked_for<'s>(
    flow: &Flow<'_, '_, 's>,
    module: &Module<'s>,
    at: At,
) -> Option<(Role<'s>, Vec<String>)> {
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let (on, key) = match tree.kind(at.node) {
        "binary_expression" => {
            let operator = tree.text(tree.child(at.node, "operator")?);
            let sides = (tree.child(at.node, "right")?, tree.child(at.node, "left")?);
            (operator == "in").then_some(sides)?
        }
        // `args[key]` in a loop asks nothing by itself.
        "call_expression" => {
            let callee = module.bare(tree.child(at.node, "function")?);
            let arguments = module.arguments(at.node);
            match (tree.text(callee), arguments.as_slice()) {
                ("Object.hasOwn", [on, key]) => (*on, *key),
                (text, [key]) if text.ends_with(".hasOwnProperty") => {
                    (tree.child(callee, "object")?, *key)
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let role = flow.roles.of(here(on))?;
    if !matches!(role, Role::Args(_)) && !role.is_sifted() {
        return None;
    }
    let one = constant(flow.program, here(key)).map(|key| vec![key]);
    let keys = one.or_else(|| {
        let key = module.bare(key);
        let is_name = tree.is(key, "identifier");
        is_name.then(|| of_a_loop(flow.program, module, here(key)))?
    });
    Some((role, keys?))
}

/// The calls that run the code tools hold under `key`: `tool.handler(block.input, context)`. Each
/// says which parameter gets the arguments.
pub(super) fn calls_of_own<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    key: &str,
) -> Vec<(At, usize, Role<'s>)> {
    let mut found = Vec::new();
    for (file, module) in program.files() {
        for member in module.members_called(key) {
            let mut node = module.tree.parent(*member);
            let mut callee = *member;
            // `tool.confirm!(args)`.
            if module.tree.is(node, "non_null_expression") {
                callee = node;
                node = module.tree.parent(node);
            }
            let is_call = module.tree.is(node, "call_expression")
                && module.tree.child(node, "function") == Some(callee);
            if !is_call {
                continue;
            }
            let call = At { file, node };
            for (index, node) in module.arguments(node).into_iter().enumerate() {
                let role = roles.of(At { file, node });
                let role = role.filter(|role| role.is_whole() && !role.is_a_call());
                found.extend(role.map(|role| (call, index, role)));
            }
        }
    }
    found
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
            // Other names beside it in another place: only what stands in both. One call may be
            // read twice, as a list that is given and as each name of it.
            if known.place != read.place || !read.any_of.is_empty() {
                match known.any_of.is_empty() && known.place == read.place {
                    true => known.any_of.clone_from(&read.any_of),
                    false => known.any_of.retain(|name| read.any_of.contains(name)),
                }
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
