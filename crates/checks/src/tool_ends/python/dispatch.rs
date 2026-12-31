//! The code that picks what to run by the name of a tool call: conditions, `match`, a dict of
//! functions, and a list of tools that is searched by the name.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::acts;
use super::beside;
use super::by_names;
use super::described::{Given, Own, Tables};
use super::dicts::{code_of, dict, function, made_texts, may_be_function, members};
use super::flow::{operator, Flow};
use super::gives_up;
use super::held::given_to_class;
use super::makers::Takes;
use super::own;
use super::passed::function_in;
use super::passed_on::is_passed_on;
use super::reads::{Runner, Start};
use super::roles::{operands, Role, Roles};
use super::set_on_call::SetOnCall;
use super::uses::{self, Known, Use, Uses};
use super::wrappers::code_beside;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::extract::python_program::{is_function, PythonProgram, Value};
use crate::tool_ends::form::{fields_of, Dispatch, GivesUp, Loose, RunBy, ToolEnds, Unsure, With};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{CODE_NOT_SHOWN, EVERY_OTHER, NO_CALL, PICKED, TESTED};

/// Dicts of functions that call one another, each found once the one before it is known.
const MAX_ROUNDS: usize = 4;
/// Names followed from the place a value is made to what is done with it.
const MAX_NAMES: usize = 8;

/// One place where a tool is picked by its name.
struct Pick {
    name: String,
    place: At,
    /// Where a table has it.
    entry: Option<At>,
    /// The function a table holds for it.
    function: Option<At>,
    /// The call that runs what a table holds for it.
    call: Option<At>,
    /// Why the code that runs it is not known.
    hidden: Option<(At, &'static str)>,
    /// Whether the place only asks whether the name is one of several.
    is_list: bool,
    /// Whether the name is not asked for, because the model gets one tool there.
    is_unnamed: bool,
}

/// What the files say about how tools are picked.
#[derive(Default)]
struct Picked {
    picks: Vec<Pick>,
    /// The calls of what a table holds.
    table_calls: Vec<At>,
    /// What runs when a table has nothing under the name, and for which names.
    others: Vec<(At, Names)>,
}

/// Fill in the code that runs the described tools.
pub(super) fn read<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    (own, given, tables): (&[Own], &[Given], &Tables),
    damaged: &HashSet<FileId>,
    ends: &mut ToolEnds,
) {
    let names: BTreeSet<&str> = ends.described.iter().map(|d| d.name.as_str()).collect();
    by_names::hand(program, roles, &names);
    let flow = Flow::new(program, roles);
    let mut own_calls: HashMap<&str, own::Held> = HashMap::new();
    // Tools whose code gets the arguments, with nothing in the code that hands them over.
    let mut handed: HashSet<usize> = HashSet::new();
    let (mut runs, mut gets) = (Vec::new(), Vec::new());
    for one in own {
        let Some(code) = code_beside(program, one.at) else {
            continue;
        };
        let name = Names::only([ends.described[one.tool].name.clone()]);
        match &one.takes {
            Takes::ByCall(key) => {
                let held = own_calls
                    .entry(key.as_str())
                    .or_insert_with(|| own::held(program, roles, key));
                flow.hand(code, &name);
                let fields = &ends.described[one.tool].fields;
                match (held.call, own::gets_arguments(program, code, fields, held)) {
                    (Some(call), _) => runs.push((call, code)),
                    (None, Some(index)) => {
                        handed.insert(one.tool);
                        gets.push(((code, index), Role::Args(held.added.clone())));
                    }
                    (None, None) => {}
                }
            }
            Takes::AsOne(index) => {
                flow.hand(code, &name);
                gets.push(((code, *index), Role::args()));
            }
            Takes::AsText(index) => {
                flow.hand(code, &name);
                gets.push(((code, *index), Role::Raw));
            }
            Takes::Each => {}
        }
    }
    roles.give(gets);
    // The code of one tool may call another one.
    for _ in 0..MAX_ROUNDS {
        if !roles.hand(&runs) {
            break;
        }
    }
    for (function, name) in alone(&flow, given) {
        flow.gives_only(function, name);
    }
    let mut files = uses::files(program, roles);
    let mut picked = Picked::default();
    for _ in 0..MAX_ROUNDS {
        picked = find(&flow, &files);
        let mut is_new = false;
        let mut runs = Vec::new();
        for one in &picked.picks {
            let Some(function) = one.function else {
                continue;
            };
            flow.hand(function, &Names::only([one.name.clone()]));
            // What a table holds may ask for the name once more.
            is_new |= files.insert(function.file);
            runs.extend(one.call.map(|call| (call, function)));
        }
        is_new |= roles.hand(&runs);
        if !is_new {
            break;
        }
    }
    let acts = acts::read(&flow, &mut files);
    picked.picks.extend(unnamed(&flow, given, &picked.picks));
    files.extend(uses::files(program, roles));
    let table_calls = picked.table_calls.iter().chain(acts.keys());
    let table_calls: HashSet<At> = table_calls.copied().collect();
    let places: HashSet<(At, At)> = picked
        .picks
        .iter()
        .map(|p| (p.place, flow.owner(p.place)))
        .collect();
    let own_keys: BTreeSet<String> = own
        .iter()
        .filter_map(|one| match &one.takes {
            Takes::ByCall(key) => Some(key.clone()),
            _ => None,
        })
        .collect();
    let uses = Uses {
        flow: &flow,
        known: Known {
            table_calls: &table_calls,
            picks: &places,
            own_keys: &own_keys,
            tables: &tables.names,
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
    found.sort_by_key(|one| (program.place(one.at), one.reason == EVERY_OTHER));
    ends.loose.extend(found.iter().map(|one| Loose {
        unsure: Unsure {
            place: program.place(one.at),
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
        acts: &acts,
        nodes: RefCell::default(),
        refused: RefCell::default(),
    };
    let (dispatches, no_use) = build(&runner, picked.picks);
    ends.dispatches.extend(dispatches);
    ends.no_use.extend(no_use);
    // Taken in under a name that no description has.
    let taken_in = tables.with_others.iter().map(|names| {
        let runs = names.iter().map(|(name, at)| Start {
            name,
            place: program.place(*at),
            picked_in: Vec::new(),
            runs: Vec::new(),
            lost: None,
            within: None,
        });
        Dispatch {
            runs: runs.map(|start| runner.run(start).0).collect(),
            uses_arguments: true,
            gives_up: None,
            place: program.place(names[0].1),
        }
    });
    ends.dispatches.extend(taken_in);
    let set = SetOnCall::of(&flow);
    for one in own {
        let code = code_beside(program, one.at);
        if let (Takes::Each, Some(code)) = (&one.takes, code) {
            let tool = &mut ends.described[one.tool];
            let mut run = runner.of_parameters(code, &tool.name);
            run.set_on_call = set.among(&flow, &tool.name, run.uses.keys());
            tool.by = RunBy::Itself(Some(Box::new(run)));
            continue;
        }
        let call = match &one.takes {
            Takes::ByCall(key) => own_calls.get(key.as_str()).and_then(|held| held.call),
            _ => None,
        };
        let is_by_call = matches!(one.takes, Takes::ByCall(_));
        let hidden = match (code, call) {
            (None, _) => Some((one.at, CODE_NOT_SHOWN)),
            // One that takes nothing reads nothing.
            (Some(code), None)
                if is_by_call
                    && !handed.contains(&one.tool)
                    && !program.parameters(code).is_empty() =>
            {
                Some((one.at, NO_CALL))
            }
            _ => None,
        };
        let tool = &mut ends.described[one.tool];
        let start = Start {
            name: &tool.name,
            place: program.place(code.unwrap_or(one.at)),
            picked_in: call.map(|call| flow.owner(call)).into_iter().collect(),
            runs: code.map(|code| (code, call)).into_iter().collect(),
            lost: hidden.map(|hidden| unsure(program, hidden)),
            within: Some(one.at),
        };
        let (mut run, _) = runner.run(start);
        beside::settle(program, one.at, &tool.fields.needed, &mut run);
        run.set_on_call = set.among(&flow, &tool.name, run.uses.keys());
        tool.by = RunBy::Itself(Some(Box::new(run)));
    }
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
        let tree = program.tree(home.file)?;
        let mut nodes = tree.subtree(home.node).map(|node| At { node, ..home });
        let place = nodes.find(|at| {
            let role = flow.roles.of(*at);
            let is_whole = matches!(role, Some(Role::Args(_) | Role::Raw | Role::Checked(..)));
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

fn unsure(program: &PythonProgram<'_>, (at, reason): (At, &str)) -> Unsure {
    Unsure {
        place: program.place(at),
        reason: reason.to_string(),
    }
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
            place: program.place(picks[0].place),
        };
        for name in names {
            let own: Vec<&Pick> = picks.iter().filter(|p| p.name == name).collect();
            // The function a table holds says more than a check that the name is in it.
            let first = own.iter().find(|p| p.call.is_some()).unwrap_or(&own[0]);
            let hidden = own.iter().find_map(|p| p.hidden);
            let (run, with) = runner.run(Start {
                name,
                place: program.place(first.place),
                picked_in: vec![owner],
                runs: own
                    .iter()
                    .filter_map(|p| Some((p.function?, p.call)))
                    .collect(),
                lost: hidden.map(|hidden| unsure(program, hidden)),
                within: None,
            });
            let is_called = own.iter().any(|p| p.call.is_some());
            let is_list = own.iter().all(|p| p.is_list);
            if with == With::Others {
                let places = own.iter().flat_map(|p| [Some(p.place), p.entry]);
                let places = places.flatten().map(|at| program.place(at));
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
        let Some(tree) = flow.program.tree(*file) else {
            continue;
        };
        let mut finder = Finder {
            flow,
            tree,
            file: *file,
            found: &mut found,
        };
        for node in tree.subtree(tree.root()) {
            match tree.kind(node) {
                "match_statement" => finder.matched(node),
                "comparison_operator" => finder.comparison(node),
                "subscript" | "call" => finder.table(node),
                _ => {}
            }
        }
    }
    found
}

struct Finder<'a, 'f, 'r, 'p, 's> {
    flow: &'a Flow<'r, 'p, 's>,
    tree: &'a Syntax<'s>,
    file: FileId,
    found: &'f mut Picked,
}

/// Whether the answer of a comparison decides what runs.
#[derive(PartialEq, Eq)]
enum Decided {
    Here,
    /// It picks something out of a list.
    InAList,
    Elsewhere,
}

impl<'s> Finder<'_, '_, '_, '_, 's> {
    fn at(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    fn pick(&mut self, node: NodeId, name: String, hidden: Option<&'static str>, is_list: bool) {
        let place = self.at(node);
        self.found.picks.push(Pick {
            name,
            place,
            entry: None,
            function: None,
            call: None,
            hidden: hidden.map(|reason| (place, reason)),
            is_list,
            is_unnamed: false,
        });
    }

    fn matched(&mut self, node: NodeId) {
        let tree = self.tree;
        let role = tree
            .child(node, "subject")
            .and_then(|subject| self.flow.roles.of(self.at(subject)));
        if !matches!(role, Some(Role::Name | Role::Call)) {
            return;
        }
        let body = tree.child(node, "body");
        for case in body.into_iter().flat_map(|body| tree.children(body)) {
            for name in self.flow.labels(tree, self.at(case), role.as_ref()) {
                self.pick(case, name, None, false);
            }
        }
    }

    fn comparison(&mut self, node: NodeId) {
        let tree = self.tree;
        let sides = operands(tree, node);
        let [one, other] = sides.as_slice() else {
            return;
        };
        let (one, other) = (self.at(*one), self.at(*other));
        let program = self.flow.program;
        let (names, mut is_list) = match operator(tree, node).as_str() {
            "in" | "not in" if self.flow.is_name(one) => {
                // A table says itself what it runs.
                let is_table = dict(program, other).is_some();
                let names = self.flow.texts(other).filter(|_| !is_table);
                let names = names.or_else(|| self.flow.made_texts(other));
                (names.unwrap_or_default(), true)
            }
            "==" | "!=" | "is" | "is not" => {
                let other = if self.flow.is_name(one) {
                    other
                } else if self.flow.is_name(other) {
                    one
                } else {
                    return;
                };
                match program.text(other) {
                    Some(text) => (vec![text], false),
                    None => (made_texts(program, other).unwrap_or_default(), true),
                }
            }
            _ => return,
        };
        if names.is_empty() {
            return;
        }
        let hidden = match self.decided(node, MAX_NAMES) {
            Decided::Here => None,
            // `[c for c in calls if c.name in READING]` sorts calls that are followed further.
            Decided::InAList if is_list && self.sorts_calls(node) => None,
            Decided::InAList => Some(PICKED),
            Decided::Elsewhere if self.flow.is_asked_in_conditions(self.at(node)) => {
                is_list = true;
                None
            }
            Decided::Elsewhere => Some(TESTED),
        };
        for name in names {
            self.pick(node, name, hidden, is_list);
        }
    }

    /// Whether the condition at `node` stands in a list of tool calls that is made of another one.
    fn sorts_calls(&self, node: NodeId) -> bool {
        let tree = self.tree;
        let mut node = node;
        while !tree.is(node, "if_clause") && node != tree.root() {
            node = tree.parent(node);
        }
        self.flow.roles.of(self.at(tree.parent(node))) == Some(Role::Calls)
    }

    /// Whether the condition at `node` decides what runs, also through the name it is given.
    fn decided(&self, node: NodeId, left: usize) -> Decided {
        let tree = self.tree;
        let Some(left) = left.checked_sub(1) else {
            return Decided::Elsewhere;
        };
        let mut node = node;
        loop {
            let up = tree.parent(node);
            match tree.kind(up) {
                "parenthesized_expression" | "not_operator" => {}
                "if_statement" | "elif_clause" | "while_statement" | "assert_statement" => {
                    return Decided::Here;
                }
                "conditional_expression" if tree.children(up).nth(1) == Some(node) => {
                    return Decided::Here;
                }
                "boolean_operator" => {
                    let above = self.decided(up, left);
                    return match above {
                        Decided::Elsewhere if tree.field(node) == "left" => Decided::Here,
                        above => above,
                    };
                }
                "if_clause" => return Decided::InAList,
                "assignment" | "named_expression" => {
                    let name = tree
                        .child(up, "left")
                        .or_else(|| tree.child(up, "name"))
                        .filter(|n| tree.is(*n, "identifier"));
                    let key = name.and_then(|n| self.flow.program.name_at(self.at(n)));
                    let Some((name, key)) = name.zip(key) else {
                        return Decided::Elsewhere;
                    };
                    if tree.is(up, "named_expression") && self.decided(up, left) == Decided::Here {
                        return Decided::Here;
                    }
                    let mut places = self.flow.program.places(self.file, key);
                    let is_here = places
                        .all(|place| place == name || self.decided(place, left) == Decided::Here);
                    return if is_here {
                        Decided::Here
                    } else {
                        Decided::Elsewhere
                    };
                }
                _ => return Decided::Elsewhere,
            }
            node = up;
        }
    }

    /// `HANDLERS[name]`, `HANDLERS.get(name)` and `next(t for t in TOOLS if t["name"] == name)`.
    fn table(&mut self, node: NodeId) {
        let program = self.flow.program;
        let Some(Some(taken)) = self.flow.taken(self.at(node)) else {
            return;
        };
        let call = called(program, self.tree, self.at(node));
        let mut names = Vec::new();
        for (name, at) in taken.list {
            let held = match call.as_ref().and_then(|c| c.key.as_deref()) {
                None => function(program, at),
                Some(key) => match dict(program, at) {
                    Some(dict) => members(program, dict)
                        .get(key)
                        .and_then(|code| function(program, code)),
                    None => match program.attribute(at, key) {
                        Value::Code(code) if is_function(program.kind(code)) => Some(code),
                        // `Tool(name="a", run=run)` of a dataclass.
                        _ => match program.value(at) {
                            Value::Code(made) => given_to_class(program, made, key)
                                .and_then(|given| function(program, given)),
                            _ => None,
                        },
                    },
                },
            };
            // With no call in sight a dict that holds code still shows what is meant.
            let is_code = held.is_some()
                || match dict(program, at) {
                    Some(dict) => code_of(program, &members(program, dict)).is_some(),
                    None => may_be_function(program, at),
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
                call: call.as_ref().map(|c| c.call),
                hidden: held.is_none().then_some((at, CODE_NOT_SHOWN)),
                is_list: false,
                is_unnamed: false,
            });
        }
        if let Some(call) = call {
            let names = Names::only(names);
            let others = call.others.into_iter().chain(taken.other);
            self.found.others.extend(others.map(|at| (at, names.not())));
            self.found.table_calls.push(call.call);
        }
    }
}

/// How something taken out of a table is run.
pub(super) struct Called {
    call: At,
    /// The key or the attribute that is called: `run` in `TOOLS[name]["run"](args)`.
    key: Option<String>,
    /// What is run instead when nothing was taken.
    others: Vec<At>,
}

/// The call that runs what is taken out of a table at `at`: at once, through a key, or through
/// the name it is given.
pub(super) fn called(program: &PythonProgram<'_>, tree: &Syntax<'_>, at: At) -> Option<Called> {
    called_in(program, tree, at, None, MAX_NAMES)
}

fn called_in(
    program: &PythonProgram<'_>,
    tree: &Syntax<'_>,
    at: At,
    key: Option<String>,
    left: usize,
) -> Option<Called> {
    let left = left.checked_sub(1)?;
    let here = |node| At { node, ..at };
    let (mut node, mut key) = (at.node, key);
    let mut others = Vec::new();
    loop {
        let up = tree.parent(node);
        let field = tree.field(node);
        let mut name = None;
        match tree.kind(up) {
            "parenthesized_expression" | "await" => {}
            "boolean_operator" if field == "left" => {
                let is_or = tree.child(up, "operator").map(|o| tree.text(o)) == Some("or");
                others.extend(tree.child(up, "right").filter(|_| is_or).map(here));
                if !is_or {
                    return None;
                }
            }
            "conditional_expression" => {
                let parts: Vec<NodeId> = tree.children(up).collect();
                let [then, condition, other] = parts.as_slice() else {
                    return None;
                };
                if *condition == node {
                    return None;
                }
                others.push(here(if *then == node { *other } else { *then }));
            }
            "attribute" => {
                key = tree
                    .child(up, "attribute")
                    .map(|k| tree.text(k).to_string());
            }
            "subscript" if field == "value" => {
                let index = here(tree.child(up, "subscript")?);
                // `TABLE[name][1]`: what stands there is not looked up.
                let text = program.text(index);
                key = Some(text.unwrap_or_else(|| program.source(index).to_string()));
            }
            "call" if field == "function" => {
                return Some(Called {
                    call: here(up),
                    key,
                    others,
                });
            }
            // `pool.submit(TABLE[name], **args)`.
            "argument_list" => {
                let call = here(tree.parent(up));
                let is_it = function_in(program, call) == Some(here(node));
                return is_it.then_some(Called { call, key, others });
            }
            "assignment" if field == "right" => {
                name = Some(
                    tree.child(up, "left")
                        .filter(|n| tree.is(*n, "identifier"))?,
                );
            }
            "named_expression" => name = tree.child(up, "name"),
            _ => return None,
        }
        if let Some(name) = name {
            let holder = program.name_at(here(name))?;
            let mut found = program
                .places(at.file, holder)
                .filter(|n| *n != name)
                .find_map(|n| called_in(program, tree, here(n), key.clone(), left))?;
            for bound in program.bound(at.file, holder) {
                use crate::extract::python_program::Bound;
                if let Bound::Value(value) = bound {
                    let (start, end) = tree.span(*value);
                    let (from, to) = tree.span(at.node);
                    if !(start <= from && to <= end) {
                        found.others.push(here(*value));
                    }
                }
            }
            found.others.append(&mut others);
            return Some(found);
        }
        node = up;
    }
}
