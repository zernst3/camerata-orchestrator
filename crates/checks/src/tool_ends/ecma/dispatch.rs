//! The code that picks what to run by the name of a tool call: conditions, a `switch`, a table of
//! functions, and a list of tools that is searched by the name.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::another_key;
use super::beside;
use super::by_names;
use super::described::{Given, Own, Within};
use super::flow::Flow;
use super::gives_up;
use super::makers;
use super::makers::code_behind;
use super::objects::{code_of, constant, function, may_be_function, members, object};
use super::own;
use super::passed_on::is_passed_on;
use super::reads::{calls_of_own, Runner, Start};
use super::roles::{Role, Roles};
use super::schema::is_zod_value;
use super::second;
use super::set_on_call::SetOnCall;
use super::uses::{self, Known, Use, Uses};
use super::wrapped;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::added::Added;
use crate::tool_ends::form::{
    fields_of, Dispatch, GivesUp, Held, Loose, RunBy, ToolEnds, Unsure, With,
};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{CODE_NOT_SHOWN, EVERY_OTHER, NO_CALL, PICKED, TESTED};

/// Tables that call one another, each found once the one before it is known.
const MAX_ROUNDS: usize = 4;
/// Enclosing expressions looked at for what a value decides or where it is called.
const MAX_UP: usize = 40;

/// One place where a tool is picked by its name.
struct Pick {
    name: String,
    place: At,
    /// Where a table has it.
    entry: Option<At>,
    /// The function a table holds for it.
    function: Option<At>,
    /// Why the code that runs it is not known.
    hidden: Option<(At, &'static str)>,
    /// The call that runs what a table holds for it.
    call: Option<At>,
    /// Whether the place only asks whether the name is one of several.
    is_list: bool,
    /// Whether the name is not asked for, because the model gets one tool there.
    is_unnamed: bool,
}

/// What the files say about how tools are picked.
#[derive(Default)]
struct Picked {
    picks: Vec<Pick>,
    /// The calls of what a table holds, with the names it is known to hold something for.
    table_calls: Vec<(At, Names)>,
    /// What runs when a table has nothing under the name, and for which names.
    others: Vec<(At, Names)>,
}

/// Fill in the code that runs the described tools.
pub(super) fn read<'s>(
    program: &Program<'s>,
    roles: &Roles<'_, 's>,
    ([own, maybe], given): ([Vec<Own<'s>>; 2], &[Given]),
    damaged: &HashSet<FileId>,
    ends: &mut ToolEnds,
) {
    for (file, module) in program.files() {
        let calls = module.calls.iter().map(|node| At { file, node: *node });
        for code in calls.filter_map(|call| makers::code_without_a_name(program, call)) {
            roles.hand(code, 0, Role::Args(Added::default()));
        }
    }
    let around = another_key::around(program, roles, &maybe);
    let chosen = another_key::chosen(program, roles, maybe, &ends.described);
    let unsure_of: HashMap<usize, bool> = chosen.iter().map(|(one, is)| (one.tool, *is)).collect();
    let own: Vec<Own<'s>> = own
        .into_iter()
        .chain(chosen.into_iter().map(|(one, _)| one))
        .collect();
    let own = own.as_slice();
    let names: BTreeSet<&str> = ends.described.iter().map(|d| d.name.as_str()).collect();
    let by_names = by_names::hand(program, roles, &names);
    let flow = Flow::new(program, roles);
    let mut own_calls: HashMap<&str, Vec<At>> = HashMap::new();
    // Tools whose code gets the arguments first, with nothing in the code that hands them over.
    let mut handed: HashSet<usize> = HashSet::new();
    let mut known: HashMap<&str, Vec<_>> = HashMap::new();
    // The files of code that is called with `tool.handler(args)`.
    let mut called: Vec<FileId> = Vec::new();
    let mut wrapped = Vec::new();
    for one in own {
        let names = Names::only([ends.described[one.tool].name.clone()]);
        for inner in wrapped::inner(program, one.at) {
            flow.hand(inner.function, &names);
            called.push(inner.function.file);
            wrapped.push(inner);
        }
        let given = match one.by_library {
            true => Vec::new(),
            false => known
                .entry(one.key)
                .or_insert_with(|| calls_of_own(program, roles, one.key))
                .clone(),
        };
        let tool = &ends.described[one.tool];
        if given.is_empty() {
            let code = match one.by_library {
                true => code_behind(program, one.at).map(|code| (code, (0, None))),
                false => code_beside(program, one.at).and_then(|code| {
                    Some((code, own::gets_arguments(program, code, &tool.fields)?))
                }),
            };
            if one.by_library || code.is_some() {
                handed.insert(one.tool);
            }
            if let Some((code, (index, inside))) = code {
                flow.hand(code, &Names::only([tool.name.clone()]));
                let within = one.within.and_then(|within| match within {
                    Within::Always(key) => Some(key),
                    Within::Perhaps(key) => Some(key)
                        .filter(|key| own::takes_key(program, code, key))
                        .filter(|key| !tool.fields.needed.contains_key(*key)),
                });
                let role = within
                    .or(inside)
                    .map_or_else(|| Role::Args(Added::default()), Role::Around);
                roles.hand(code, index, role);
            }
            continue;
        }
        if let Some(code) = code_beside(program, one.at) {
            flow.hand(code, &Names::only([ends.described[one.tool].name.clone()]));
            called.push(code.file);
            // A text has no fields: code that reads those of the description gets an object.
            let reads = own::gets_arguments(program, code, &tool.fields);
            for (_, index, role) in &given {
                let is_object = *role == Role::Raw && reads == Some((*index, None));
                let role = match is_object {
                    true => Role::Args(Added::default()),
                    false => role.clone(),
                };
                roles.hand(code, *index, role);
            }
        }
        let calls = given.into_iter().map(|(call, ..)| call);
        own_calls.entry(one.key).or_default().extend(calls);
    }
    wrapped::hand(program, roles, &wrapped);
    let seconds = second::hand(&flow, roles, own, ends);
    for (function, name) in alone(&flow, given) {
        flow.gives_only(function, name);
    }
    let own_files: Vec<FileId> = own
        .iter()
        .filter(|one| handed.contains(&one.tool))
        .filter_map(|one| Some(code_beside(program, one.at)?.file))
        .chain(roles.handlers().files())
        .chain(by_names)
        .chain(called)
        .chain(around)
        .collect();
    let mut files = uses::files(program, roles, &own_files);
    let mut picked = Picked::default();
    for _ in 0..MAX_ROUNDS {
        picked = find(&flow, &files);
        let mut is_new = false;
        for one in &picked.picks {
            let Some(function) = one.function else {
                continue;
            };
            flow.hand(function, &Names::only([one.name.clone()]));
            // What a table holds may ask for the name once more.
            is_new |= files.insert(function.file);
        }
        for (call, _) in &picked.table_calls {
            let functions = picked.picks.iter().filter(|p| p.call == Some(*call));
            for function in functions.filter_map(|p| p.function) {
                is_new |= hand(program, roles, function, *call);
            }
        }
        if !is_new {
            break;
        }
    }
    picked.picks.extend(unnamed(&flow, given, &picked.picks));
    files.extend(uses::files(program, roles, &own_files));
    let table_calls: HashSet<At> = picked.table_calls.iter().map(|(call, _)| *call).collect();
    let places: HashSet<(At, At)> = picked
        .picks
        .iter()
        .map(|p| (p.place, flow.owner(p.place)))
        .collect();
    // A function that only may be the code of its tool says nothing about its key.
    let sure = own
        .iter()
        .filter(|one| unsure_of.get(&one.tool) != Some(&false));
    let own_keys: BTreeSet<String> = sure.map(|one| one.key.to_string()).collect();
    let uses = Uses {
        flow: &flow,
        known: Known {
            table_calls: &table_calls,
            picks: &places,
            own_keys: &own_keys,
        },
    };
    let mut found: Vec<Use> = Vec::new();
    for file in &files {
        uses.in_file(*file, &mut found);
    }
    for (at, names) in &picked.others {
        let runs_nothing = match program.value(*at) {
            Value::Code(code) if is_function(program.kind(code)) => uses.is_quiet(code, 3),
            Value::Code(code) => !may_be_function(program, code),
            _ => false,
        };
        if !runs_nothing {
            found.push(Use {
                at: *at,
                reason: EVERY_OTHER.to_string(),
                names: Rc::new(names.clone()),
                owner: flow.owner(*at),
                hides_fields: false,
                spares_own: false,
                of_call: true,
                takes: BTreeSet::new(),
            });
        }
    }
    // A test of the name that is not understood may keep the only tool out.
    let tested: HashSet<At> = found
        .iter()
        .filter(|one| !one.hides_fields && one.reason != EVERY_OTHER)
        .map(|one| one.owner)
        .collect();
    let is_kept = |one: &Pick| !(one.is_unnamed && tested.contains(&flow.owner(one.place)));
    picked.picks.retain(is_kept);
    // On one line the reason that says more comes first.
    found.sort_by_key(|one| (Place::of(program, one.at), one.reason == EVERY_OTHER));
    ends.loose.extend(found.iter().map(|one| Loose {
        unsure: Unsure {
            place: Place::of(program, one.at),
            reason: one.reason.clone(),
        },
        names: Names::clone(&one.names),
        passed_on: is_passed_on(program, roles, one.at),
    }));
    let described = fields_of(&ends.described);
    let mut asks: HashMap<At, BTreeSet<String>> = HashMap::new();
    for one in picked.picks.iter().filter(|one| !one.is_list) {
        let names = asks.entry(flow.owner(one.place)).or_default();
        names.insert(one.name.clone());
    }
    let runner = Runner {
        flow: &flow,
        uses: &found,
        damaged,
        described: &described,
        asks: &asks,
        nodes: RefCell::default(),
        refused: RefCell::default(),
    };
    let (dispatches, no_use) = build(&runner, picked.picks);
    ends.dispatches.extend(dispatches);
    ends.no_use.extend(no_use);
    let elsewhere = run_elsewhere(program, own, &found);
    let set = SetOnCall::of(&flow);
    for one in own {
        let calls = own_calls.get(one.key).map_or(&[][..], Vec::as_slice);
        let by_library = handed.contains(&one.tool);
        let calls = if by_library { &[][..] } else { calls };
        let code = match one.by_library {
            true => code_behind(program, one.at),
            false => code_beside(program, one.at),
        };
        let hidden = match code {
            None => Some((one.at, CODE_NOT_SHOWN)),
            // One that takes nothing reads nothing.
            Some(code) if !by_library && calls.is_empty() && takes_something(program, code) => {
                Some((one.at, NO_CALL))
            }
            Some(_) => None,
        };
        let tool = &ends.described[one.tool];
        let start = Start {
            name: &tool.name,
            place: Place::of(program, one.at),
            picked_in: calls.iter().map(|call| flow.owner(*call)).collect(),
            runs: code
                .into_iter()
                .chain(
                    wrapped::inner(program, one.at)
                        .into_iter()
                        .map(|i| i.function),
                )
                .collect(),
            lost: hidden.map(|hidden| unsure(program, hidden)),
            within: Some(one.at),
            by_library,
        };
        let (mut run, _) = runner.run(start);
        beside::settle(program, one.at, &tool.fields.needed, &mut run);
        if one.by_library {
            run.set_on_call = set.among(&flow, &tool.name, run.uses.keys());
        }
        if let Some(second) = seconds.get(&one.tool) {
            second::read(&runner, (one, second), ends, &mut run);
        }
        // Its description stands beside the code, and other code may be the one that asks for the
        // name: a table where another function was put.
        let tool = &ends.described[one.tool];
        let is_beside = unsure_of.contains_key(&one.tool) && tool.by == RunBy::Code;
        if is_beside && (is_run(ends, &tool.name) || elsewhere.iter().any(|n| n.has(&tool.name))) {
            continue;
        }
        ends.described[one.tool].by = match unsure_of.get(&one.tool) {
            None => RunBy::Itself(Some(Box::new(run))),
            Some(is_called) => RunBy::NotShown(Some(Box::new(Held {
                run,
                is_called: *is_called,
            }))),
        };
    }
}

/// Whether some code that we read asks for the tool by its name.
fn is_run(ends: &ToolEnds, name: &str) -> bool {
    let mut runs = ends.dispatches.iter().flat_map(|one| &one.runs);
    runs.any(|run| run.name == name)
}

/// The names that code outside of the tools in `own` may run something for. What is done there
/// with the arguments of these tools alone comes from their own code.
fn run_elsewhere(program: &Program<'_>, own: &[Own<'_>], found: &[Use]) -> Vec<Rc<Names>> {
    let codes: Vec<At> = own
        .iter()
        .filter_map(|one| code_beside(program, one.at))
        .collect();
    let is_inside = |at: At| {
        program.module(at.file).is_some_and(|module| {
            let (from, to) = module.tree.span(at.node);
            let mut codes = codes.iter().filter(|code| code.file == at.file);
            codes.any(|code| {
                let (start, end) = module.tree.span(code.node);
                start <= from && to <= end
            })
        })
    };
    let others = found
        .iter()
        .filter(|one| !one.hides_fields && !is_inside(one.at));
    others.map(|one| Rc::clone(&one.names)).collect()
}

/// The code a tool holds itself. `handler: rendered("chart")` gives back a function.
fn code_beside(program: &Program<'_>, at: At) -> Option<At> {
    function(program, at).or_else(|| code_behind(program, at))
}

/// The functions in which a model gets one tool, the same at every call.
fn alone<'g>(flow: &Flow<'_, '_, '_>, given: &'g [Given]) -> Vec<(At, &'g str)> {
    let mut homes: BTreeMap<(FileId, NodeId), Vec<Option<&str>>> = BTreeMap::new();
    for one in given {
        let owner = flow.owner(one.at);
        let names = homes.entry((owner.file, owner.node)).or_default();
        names.push(one.only.as_deref());
    }
    let same = homes.into_iter().filter_map(|((file, node), names)| {
        let name = names[0].filter(|_| names.iter().all(|name| *name == names[0]))?;
        Some((At { file, node }, name))
    });
    same.collect()
}

/// Code that takes what the model wrote without asking for the name of its only tool.
fn unnamed(flow: &Flow<'_, '_, '_>, given: &[Given], picks: &[Pick]) -> Vec<Pick> {
    let program = flow.program;
    let homes = alone(flow, given).into_iter();
    let homes = homes.filter(|(home, name)| {
        let mut picks = picks.iter().filter(|p| p.name == *name);
        !picks.any(|p| flow.owner(p.place) == *home)
    });
    let found = homes.filter_map(|(home, name)| {
        let tree = &program.module(home.file)?.tree;
        let mut nodes = tree.subtree(home.node).map(|node| At { node, ..home });
        let place = nodes.find(|at| {
            let role = flow.roles.of(*at);
            let is_whole = matches!(
                role,
                Some(Role::Args(_) | Role::Raw | Role::Checked(..) | Role::Sifted)
            );
            (is_whole || role.is_some_and(|role| role.is_a_call())) && flow.owner(*at) == home
        })?;
        Some(Pick {
            name: name.to_string(),
            place,
            entry: None,
            function: None,
            call: None,
            hidden: None,
            is_list: true,
            is_unnamed: true,
        })
    });
    found.collect()
}

fn unsure(program: &Program<'_>, (at, reason): (At, &str)) -> Unsure {
    Unsure {
        place: Place::of(program, at),
        reason: reason.to_string(),
    }
}

fn takes_something(program: &Program<'_>, function: At) -> bool {
    program.module(function.file).is_some_and(|module| {
        let tree = &module.tree;
        tree.child(function.node, "parameter").is_some()
            || tree
                .child(function.node, "parameters")
                .is_some_and(|list| tree.children(list).next().is_some())
    })
}

/// The arguments of a call through a table go to the function the table holds.
fn hand<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, function: At, call: At) -> bool {
    let arguments = program
        .module(call.file)
        .map(|m| m.arguments(call.node))
        .unwrap_or_default();
    let mut is_new = false;
    for (index, node) in arguments.into_iter().enumerate() {
        if let Some(role) = roles.of(At { node, ..call }) {
            is_new |= roles.hand(function, index, role);
        }
    }
    is_new
}

/// The picks of one function are one dispatch.
fn build(
    runner: &Runner<'_, '_, '_, '_>,
    picks: Vec<Pick>,
) -> (Vec<Dispatch>, Vec<(String, Place)>) {
    let (flow, program) = (runner.flow, runner.flow.program);
    let mut homes: BTreeMap<(FileId, NodeId), Vec<Pick>> = BTreeMap::new();
    for one in picks {
        let owner = flow.owner(one.place);
        homes.entry((owner.file, owner.node)).or_default().push(one);
    }
    let (mut dispatches, mut no_use) = (Vec::new(), Vec::new());
    let mut given_up: HashMap<At, GivesUp> = HashMap::new();
    for ((file, node), picks) in &homes {
        let places: Vec<At> = picks.iter().map(|pick| pick.place).collect();
        let owner = At {
            file: *file,
            node: *node,
        };
        given_up.extend(gives_up::of(flow, &places, runner.uses).map(|names| (owner, names)));
    }
    let refused = given_up.iter().map(|(at, one)| (*at, one.names.clone()));
    runner.refused.replace(refused.collect());
    for ((file, node), picks) in homes {
        let owner = At { file, node };
        let mut names: Vec<&str> = Vec::new();
        for pick in &picks {
            if !names.contains(&pick.name.as_str()) {
                names.push(&pick.name);
            }
        }
        let mut dispatch = Dispatch {
            runs: Vec::new(),
            uses_arguments: false,
            gives_up: given_up.remove(&owner),
            place: Place::of(program, picks[0].place),
        };
        for name in names {
            let own: Vec<&Pick> = picks.iter().filter(|p| p.name == name).collect();
            // The function a table holds says more than a check that the name is in it.
            let first = own.iter().find(|p| p.call.is_some()).unwrap_or(&own[0]);
            let hidden = own.iter().find_map(|p| p.hidden);
            let (run, with) = runner.run(Start {
                name,
                place: Place::of(program, first.place),
                picked_in: vec![owner],
                runs: own.iter().filter_map(|p| p.function).collect(),
                lost: hidden.map(|hidden| unsure(program, hidden)),
                within: None,
                by_library: false,
            });
            let is_called = own.iter().any(|p| p.call.is_some());
            let is_list = own.iter().all(|p| p.is_list);
            if with == With::Others {
                let places = own.iter().flat_map(|p| [Some(p.place), p.entry]);
                let places = places.flatten().map(|at| Place::of(program, at));
                no_use.extend(places.map(|place| (name.to_string(), place)));
            }
            if with == With::Others || (is_list && with == With::Nothing) {
                continue;
            }
            dispatch.uses_arguments |= with == With::Arguments || is_called;
            dispatch.runs.push(run);
        }
        if !dispatch.runs.is_empty() {
            dispatches.push(dispatch);
        }
    }
    dispatches.sort_by(|a, b| a.place.cmp(&b.place));
    (dispatches, no_use)
}

fn find(flow: &Flow<'_, '_, '_>, files: &BTreeSet<FileId>) -> Picked {
    let mut found = Picked::default();
    for file in files {
        let Some(module) = flow.program.module(*file) else {
            continue;
        };
        let mut finder = Finder {
            flow,
            module,
            file: *file,
            found: &mut found,
        };
        for node in module.tree.subtree(module.tree.root()) {
            match module.tree.kind(node) {
                "switch_statement" => finder.switch(node),
                "binary_expression" => finder.comparison(node),
                "subscript_expression" => finder.table(node),
                "call_expression" => {
                    finder.table(node);
                    finder.list(node);
                }
                _ => {}
            }
        }
    }
    found
}

struct Finder<'a, 'f, 'r, 'p, 's> {
    flow: &'a Flow<'r, 'p, 's>,
    module: &'a Module<'s>,
    file: FileId,
    found: &'f mut Picked,
}

/// What a condition decides.
enum Decided {
    /// Which of these parts runs.
    Parts(Vec<NodeId>),
    /// The answer goes somewhere else.
    Elsewhere,
}

impl<'s> Finder<'_, '_, '_, '_, 's> {
    fn at(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    fn is_name(&self, node: NodeId) -> bool {
        self.flow.is_name(self.at(node))
    }

    fn pick(&mut self, node: NodeId, name: String, hidden: Option<&'static str>) {
        let place = self.at(node);
        self.found.picks.push(Pick {
            name,
            place,
            entry: None,
            function: None,
            hidden: hidden.map(|reason| (place, reason)),
            call: None,
            is_list: false,
            is_unnamed: false,
        });
    }

    fn switch(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(value), Some(body)) = (tree.child(node, "value"), tree.child(node, "body"))
        else {
            return;
        };
        if !self.is_name(value) {
            return;
        }
        for case in tree.children(body) {
            let label = tree.child(case, "value");
            let name = label.and_then(|label| constant(self.flow.program, self.at(label)));
            if let Some(name) = name.filter(|_| !self.makes_a_page(case)) {
                self.pick(case, name, None);
            }
        }
    }

    fn comparison(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
        if !matches!(operator, "===" | "==" | "!==" | "!=") {
            return;
        }
        let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
        else {
            return;
        };
        let other = if self.is_name(left) {
            right
        } else if self.is_name(right) {
            left
        } else {
            return;
        };
        let Some(name) = constant(self.flow.program, self.at(other)) else {
            return;
        };
        match self.decided(node, MAX_UP) {
            // A branch that makes a part of a page shows the call and runs nothing.
            Decided::Parts(parts) if parts.iter().any(|part| self.makes_a_page(*part)) => {}
            Decided::Parts(_) => self.pick(node, name, None),
            Decided::Elsewhere if self.is_in_a_callback(node) => {
                self.pick(node, name, Some(PICKED));
            }
            Decided::Elsewhere if self.flow.is_asked_in_conditions(self.at(node)) => {
                self.pick(node, name, None);
                if let Some(one) = self.found.picks.last_mut() {
                    one.is_list = true;
                }
            }
            Decided::Elsewhere => self.pick(node, name, Some(TESTED)),
        }
    }

    /// `NAMES.includes(name)`: code for several tools at once.
    fn list(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let callee = tree.child(node, "function").map(|c| self.module.bare(c));
        let method = callee.and_then(|c| tree.child(c, "property"));
        if !method.is_some_and(|m| matches!(tree.text(m), "includes" | "has")) {
            return;
        }
        let decides = self.flow.decides(self.at(node));
        for name in decides.holds.listed().into_iter().flatten() {
            let place = self.at(node);
            self.found.picks.push(Pick {
                name: name.clone(),
                place,
                entry: None,
                function: None,
                hidden: None,
                call: None,
                is_list: true,
                is_unnamed: false,
            });
        }
    }

    fn makes_a_page(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        tree.subtree(node).any(|n| tree.kind(n).starts_with("jsx_"))
    }

    fn is_in_a_callback(&self, node: NodeId) -> bool {
        let function = self.module.function_of(node);
        function.is_some_and(|f| super::flow::is_inline(&self.module.tree, f))
    }

    /// What the condition at `node` decides, also through the name it is given.
    fn decided(&self, node: NodeId, left: usize) -> Decided {
        let tree = &self.module.tree;
        let mut node = node;
        for left in (0..left).rev() {
            let up = tree.parent(node);
            let field = tree.field(node);
            let parts = |fields: &[&str]| {
                let parts = fields.iter().filter_map(|f| tree.child(up, f));
                Decided::Parts(parts.collect())
            };
            match tree.kind(up) {
                "parenthesized_expression" | "unary_expression" => {}
                "if_statement" | "ternary_expression" if field == "condition" => {
                    return parts(&["consequence", "alternative"]);
                }
                "switch_case" if field == "value" => return Decided::Parts(vec![up]),
                "while_statement" | "do_statement" | "for_statement" => return parts(&["body"]),
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    match operator {
                        "&&" | "||" if field == "left" => {
                            // In a condition the whole of it decides; elsewhere what follows is run.
                            return match self.decided(up, left / 2) {
                                Decided::Elsewhere => parts(&["right"]),
                                found => found,
                            };
                        }
                        "&&" | "||" => {}
                        _ => return Decided::Elsewhere,
                    }
                }
                "variable_declarator" => {
                    let name = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
                    let key = name.and_then(|n| self.module.key_of(tree.text(n), n));
                    let places = key.map_or(&[][..], |key| self.module.places_of(key));
                    let mut all = Vec::new();
                    for place in places.iter().filter(|p| Some(**p) != name) {
                        match self.decided(*place, left / 2) {
                            Decided::Parts(parts) => all.extend(parts),
                            Decided::Elsewhere => return Decided::Elsewhere,
                        }
                    }
                    return Decided::Parts(all);
                }
                _ => return Decided::Elsewhere,
            }
            node = up;
        }
        Decided::Elsewhere
    }

    /// `handlers[name]`, `byName.get(name)` and `tools.find((t) => t.name === name)`.
    fn table(&mut self, node: NodeId) {
        let program = self.flow.program;
        let Some(Some(taken)) = self.flow.taken(self.at(node)) else {
            return;
        };
        let call = called(self.module, self.at(node));
        let mut names = Vec::new();
        for (name, at) in taken.list {
            let held = match call.as_ref().and_then(|c| c.member) {
                None => function(program, at),
                Some(member) => match program.member_of(program.value(at), member) {
                    Value::Code(code) if is_function(program.kind(code)) => Some(code),
                    // `tool({ execute })` of a library.
                    _ => match program.value(at) {
                        Value::Code(made) => makers::code_under(program, made, member),
                        _ => None,
                    },
                },
            };
            // With no call in sight an object that holds code still shows what is meant.
            let is_code = held.is_some()
                || match object(program, at) {
                    Some(object) => code_of(program, &members(program, object)).is_some(),
                    // `schemas[name]` gives what a tool takes, not what runs it.
                    None => may_be_function(program, at) && !is_zod_value(program, at),
                };
            names.push(name.clone());
            if !is_code {
                continue;
            }
            self.found.picks.push(Pick {
                name,
                place: self.at(node),
                entry: Some(at),
                function: held.filter(|_| call.is_some()),
                hidden: held.is_none().then_some((at, CODE_NOT_SHOWN)),
                call: call.as_ref().map(|c| c.call),
                is_list: false,
                is_unnamed: false,
            });
        }
        if let Some(call) = call {
            let names = Names::only(names);
            let others = call.others.into_iter().map(|at| (at, names.not()));
            self.found.others.extend(others);
            self.found.table_calls.push((call.call, names));
        }
    }
}

/// How something taken out of a table is run.
pub(super) struct Called<'s> {
    call: At,
    /// The member that is called: `run` in `tools[name].run(args)`.
    member: Option<&'s str>,
    /// What is run instead when nothing was taken.
    others: Vec<At>,
}

/// The call that runs what is taken out of a table at `at`: at once, through a member, or through
/// the name it is given.
pub(super) fn called<'s>(module: &Module<'s>, at: At) -> Option<Called<'s>> {
    called_in(module, at, None, MAX_UP)
}

fn called_in<'s>(
    module: &Module<'s>,
    at: At,
    member: Option<&'s str>,
    left: usize,
) -> Option<Called<'s>> {
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let mut node = at.node;
    let mut member = member;
    let mut others = Vec::new();
    for left in (0..left).rev() {
        let up = tree.parent(node);
        let field = tree.field(node);
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression" => {}
            "binary_expression" if field == "left" => {
                let operator = tree.child(up, "operator").map(|o| tree.text(o));
                if !matches!(operator, Some("??" | "||")) {
                    return None;
                }
                others.extend(tree.child(up, "right").map(here));
            }
            "member_expression" if field == "object" => {
                member = tree.child(up, "property").map(|p| tree.text(p));
            }
            "call_expression" if field == "function" => {
                return Some(Called {
                    call: here(up),
                    member,
                    others,
                });
            }
            "variable_declarator" if field == "value" => {
                let name = tree.child(up, "name")?;
                let names: Vec<(NodeId, Option<&'s str>)> = if tree.is(name, "identifier") {
                    vec![(name, member)]
                } else {
                    tree.subtree(name)
                        .filter(|n| tree.is(*n, "shorthand_property_identifier_pattern"))
                        .map(|n| (n, Some(tree.text(n))))
                        .collect()
                };
                return names.into_iter().find_map(|(name, member)| {
                    let key = module.key_of(tree.text(name), up)?;
                    let places = module.places_of(key);
                    let mut found = places
                        .iter()
                        .filter(|n| **n != name)
                        .find_map(|n| called_in(module, here(*n), member, left / 2))?;
                    let given = places.iter().filter_map(|place| {
                        let up = tree.parent(*place);
                        let is_given =
                            tree.is(up, "assignment_expression") && tree.field(*place) == "left";
                        tree.child(up, "right").filter(|_| is_given)
                    });
                    found.others.extend(given.map(here));
                    found.others.append(&mut others);
                    Some(found)
                });
            }
            _ => return None,
        }
        node = up;
    }
    None
}
