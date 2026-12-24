//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.
//!
//! In Python the way a field is read says it: `args["id"]` and a parameter without a default fail
//! without it, `args.get("id")` does not.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use super::dicts::bare;
use super::flow::{operator, Flow};
use super::missing::instead_of;
use super::roles::{operands, Role, Roles, ANY};
use super::schema::checked_by;
use super::uses::Use;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::extract::python_program::{Bound, Parameter, PythonProgram, Star};
use crate::tool_ends::form::{Need, Read, Run, Unsure};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{CHECKED, DAMAGED, DECORATED, KEYS_ADDED, KEYS_READ, TOO_DEEP};

/// Functions followed into one another from the code that runs a tool.
const MAX_FUNCTIONS: usize = 4;
/// Functions that call one another, up from the code that picks a tool.
const MAX_CALLERS: usize = 6;
/// Names followed back to the place a field is read.
const MAX_NAMES: usize = 8;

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
    /// The tool holds its code beside its description, so how that is looked up is no question.
    pub(super) holds_its_code: bool,
}

/// Works out what the code reads for one tool.
pub(super) struct Runner<'f, 'a, 'p, 's> {
    pub(super) flow: &'f Flow<'a, 'p, 's>,
    pub(super) uses: &'f [Use],
    /// Files with a part that could not be read.
    pub(super) damaged: &'f HashSet<FileId>,
    /// The places of each function that say something about a tool call.
    pub(super) nodes: RefCell<HashMap<FileId, Rc<Nodes>>>,
}

/// The places of a file by the function they belong to.
type Nodes = HashMap<At, Vec<At>>;

/// What is known about one tool so far.
struct Found<'n> {
    start: Start<'n>,
    reads: BTreeMap<String, Read>,
    /// The fields that code for every tool reads. This one may do without them.
    shared: BTreeMap<String, Read>,
    seen: HashSet<At>,
    checked: HashSet<At>,
    /// Whether code that runs for this tool and not for every one uses the arguments.
    uses_arguments: bool,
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
    pub(super) fn run(&self, start: Start<'_>) -> (Run, bool) {
        let mut found = Found {
            reads: BTreeMap::new(),
            shared: BTreeMap::new(),
            seen: HashSet::new(),
            checked: HashSet::new(),
            uses_arguments: false,
            start,
        };
        for (function, call) in found.start.runs.clone() {
            if let Some(call) = call {
                self.parameters(call, function, true, &mut found);
            }
            self.enter(function, MAX_FUNCTIONS, &mut found);
        }
        for owner in found.start.picked_in.clone() {
            self.up(owner, MAX_CALLERS, &mut found);
        }
        for (key, read) in std::mem::take(&mut found.shared) {
            found.reads.entry(key).or_insert(read);
        }
        let name = found.start.name;
        let is_own = found.start.holds_its_code;
        let lost = self.uses.iter().find(|one| {
            one.hides_fields
                && found.seen.contains(&one.owner)
                && one.names.has(name)
                && !(is_own && one.spares_own)
        });
        let run = Run {
            name: name.to_string(),
            reads: found.reads,
            lost: found.start.lost.or_else(|| {
                lost.map(|one| Unsure {
                    place: self.program().place(one.at),
                    reason: one.reason.clone(),
                })
            }),
            place: found.start.place,
        };
        (run, found.uses_arguments)
    }

    fn lose(&self, found: &mut Found<'_>, at: At, reason: &str) {
        found.start.lost.get_or_insert_with(|| Unsure {
            place: self.program().place(at),
            reason: reason.to_string(),
        });
    }

    /// The code that picks the tool, and the code that calls it.
    fn up(&self, owner: At, left: usize, found: &mut Found<'_>) {
        if found.seen.contains(&owner) {
            return;
        }
        self.down(owner, MAX_FUNCTIONS, found);
        let Some(left) = left.checked_sub(1) else {
            self.lose(found, owner, TOO_DEEP);
            return;
        };
        for call in self.program().callers(owner) {
            if self.gives(*call) && self.flow.names(*call).has(found.start.name) {
                if is_wrapped(self.program(), owner) {
                    self.lose(found, owner, DECORATED);
                }
                self.up(self.flow.owner(*call), left, found);
            }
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

    /// Go into a function that gets the arguments.
    fn enter(&self, function: At, left: usize, found: &mut Found<'_>) {
        if is_wrapped(self.program(), function) {
            self.lose(found, function, DECORATED);
        }
        self.down(function, left, found);
    }

    /// What a function reads, and the functions it gives the tool call to.
    fn down(&self, owner: At, left: usize, found: &mut Found<'_>) {
        if !found.seen.insert(owner) {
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
            let is_for_it = names.listed().is_some();
            self.place(tree, *at, is_for_it, found);
            if !tree.is(at.node, "call") || !self.gives(*at) {
                continue;
            }
            if let Some(function) = program.callee(*at) {
                self.parameters(*at, function, is_for_it, found);
                match left.checked_sub(1) {
                    Some(left) => self.enter(function, left, found),
                    None if found.seen.contains(&function) => {}
                    None => self.lose(found, *at, TOO_DEEP),
                }
            }
        }
    }

    /// `f(user=user, **args)`: every parameter that nothing else fills is a field.
    fn parameters(&self, call: At, function: At, is_for_it: bool, found: &mut Found<'_>) {
        let program = self.program();
        let Some(Role::Args(added)) = self.flow.roles.spread_into(call) else {
            return;
        };
        if added.contains(ANY) {
            self.lose(found, call, KEYS_ADDED);
            return;
        }
        let given = program.given(call, function);
        let given: HashSet<usize> = given.into_iter().map(|(index, _)| index).collect();
        let bound = program.first_given(call, function);
        for (index, parameter) in program.parameters(function).iter().enumerate() {
            let is_field = parameter.star == Star::None
                && index >= bound
                && !given.contains(&index)
                && !added.contains(parameter.name);
            if is_field {
                let (need, place) = by_parameter(program, function, parameter);
                found.read(parameter.name, need, place, is_for_it);
            }
        }
        found.uses_arguments |= is_for_it;
    }

    /// What one place says.
    fn place(&self, tree: &Syntax<'s>, at: At, is_for_it: bool, found: &mut Found<'_>) {
        let program = self.program();
        if let Some(key) = asked_for(self.flow, tree, at) {
            found.read(&key, Need::Copes, program.place(at), is_for_it);
        }
        let Some(role) = self.flow.roles.of(at) else {
            return;
        };
        match role {
            Role::Field(key) => {
                if let Some(need) = need(program, self.flow.roles, at, &key, MAX_NAMES) {
                    let mut read = Read::new(need, program.place(at));
                    read.instead_of = instead_of(self.flow, at, &key);
                    found.add(&key, read, is_for_it);
                }
            }
            Role::Checked(class, added) if found.checked.insert(class) => {
                // A check that every tool goes through fails for this one as well.
                let is_for_it = is_for_it || self.flow.names(at) == Names::all();
                if added.contains(ANY) {
                    self.lose(found, at, KEYS_ADDED);
                    return;
                }
                let Some(fields) = checked_by(program, class) else {
                    self.lose(found, at, CHECKED);
                    return;
                };
                for (key, needed) in fields.needed {
                    if !added.contains(&key) {
                        let need = if needed { Need::Needed } else { Need::Copes };
                        found.read(&key, need, program.place(at), is_for_it);
                    }
                }
            }
            Role::Name | Role::Calls | Role::Call => return,
            _ => {}
        }
        found.uses_arguments |= is_for_it;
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
                    "identifier" | "attribute" | "subscript" | "dictionary" | "binary_operator" => {
                        self.flow.roles.of(at).is_some()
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

/// Whether a decorator stands above a function that may give it more than its caller does, such as
/// the user.
fn is_wrapped(program: &PythonProgram<'_>, function: At) -> bool {
    program.decorators(function).iter().any(|decorator| {
        let text = program.source(*decorator);
        let name = text.split('(').next().unwrap_or_default();
        let name = name.rsplit('.').next().unwrap_or_default();
        !PLAIN_DECORATORS.contains(&name)
    })
}

/// The parameters of a function that an SDK runs, as the fields it reads.
pub(super) fn of_parameters(program: &PythonProgram<'_>, function: At, name: &str) -> Run {
    let mut reads = BTreeMap::new();
    let mut lost = is_wrapped(program, function).then_some(DECORATED);
    for parameter in program.parameters(function) {
        match parameter.star {
            Star::None => {
                let (need, place) = by_parameter(program, function, &parameter);
                add(&mut reads, parameter.name, Read::new(need, place));
            }
            Star::Two => lost = Some(KEYS_READ),
            Star::One => {}
        }
    }
    let place = program.place(function);
    Run {
        name: name.to_string(),
        reads,
        lost: lost.map(|reason| Unsure {
            place: place.clone(),
            reason: reason.to_string(),
        }),
        place,
    }
}

fn by_parameter(
    program: &PythonProgram<'_>,
    function: At,
    parameter: &Parameter<'_>,
) -> (Need, Place) {
    let need = match parameter.default {
        Some(_) => Need::Copes,
        None => Need::Needed,
    };
    let at = At {
        node: parameter.node,
        ..function
    };
    (need, program.place(at))
}

/// The key asked for in `"key" in args`.
pub(super) fn asked_for(flow: &Flow<'_, '_, '_>, tree: &Syntax<'_>, at: At) -> Option<String> {
    if !tree.is(at.node, "comparison_operator")
        || !matches!(operator(tree, at.node).as_str(), "in" | "not in")
    {
        return None;
    }
    let sides = operands(tree, at.node);
    let [key, on] = sides.as_slice() else {
        return None;
    };
    let here = |node| At { node, ..at };
    let role = flow.roles.of(here(*on))?;
    matches!(role, Role::Args(_))
        .then(|| flow.program.text(here(*key)))
        .flatten()
}

/// A call that gives the arguments to what tools hold under `key`: `tool["run"](block.input)`.
pub(super) fn call_of_own(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    key: &str,
) -> Option<At> {
    let found = program.all("call").find(|call| {
        let callee = program.child(*call, "function");
        let named = callee.and_then(|callee| match program.kind(callee) {
            "attribute" => {
                let last = program.child(callee, "attribute")?;
                Some(program.source(last).to_string())
            }
            "subscript" => program.text(program.child(callee, "subscript")?),
            _ => None,
        });
        let is_whole = |node| {
            let role = roles.of(At { node, ..*call });
            role.is_some_and(|role| role.is_whole() && role != Role::Call)
        };
        named.as_deref() == Some(key) && program.arguments(*call).iter().any(|a| is_whole(a.value))
    });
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
            let is_new = read.need == Need::Copes || read.need > known.need;
            if known.need != Need::Copes && is_new {
                known.need = read.need;
                known.place = read.place;
            }
        }
    }
}

/// How much the code at `at` needs the field `key` it reads there. `None` when it writes it.
fn need(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    at: At,
    key: &str,
    left: usize,
) -> Option<Need> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let asked = || is_asked_for(program, at, key);
    match tree.kind(at.node) {
        "subscript" => {
            let up = tree.parent(at.node);
            if tree.field(at.node) == "left" || tree.is(up, "delete_statement") {
                return None;
            }
            let on = tree.child(at.node, "value").map(here);
            let is_field = on.is_some_and(|on| roles.of(on).is_some_and(|r| r.is_whole()));
            if !is_field {
                return None;
            }
            Some(if asked() { Need::Copes } else { Need::Needed })
        }
        "call" => {
            let method = tree.child(at.node, "function")?;
            let fails = match tree.child(method, "attribute").map(|m| tree.text(m)) {
                Some("pop") => program.arguments(at).len() == 1,
                Some("get") => false,
                None if tree.text(method) == "getattr" => program.arguments(at).len() == 2,
                // What a function gives back is read inside it.
                _ => return None,
            };
            Some(if fails && !asked() {
                Need::Needed
            } else {
                Need::Copes
            })
        }
        "attribute" => {
            // The fields of a checked object are those of its class.
            let on = roles.of(here(tree.child(at.node, "object")?))?;
            matches!(on, Role::Args(_)).then_some(Need::HandedOn)
        }
        // The place the value comes from says it.
        "identifier" => {
            let left = left.checked_sub(1)?;
            let name = program.name_at(at)?;
            let bound = program.bound(at.file, name).iter();
            // `case {"order_id": order_id}` takes only a call that has it.
            if let [Bound::Other(node)] = bound.as_slice() {
                return (*node != at.node).then_some(Need::Needed);
            }
            bound
                .filter_map(|bound| match bound {
                    Bound::Value(node) => {
                        let from = bare(program, here(*node));
                        match roles.of(from) {
                            Some(Role::Field(of)) if of == key => {
                                need(program, roles, from, key, left)
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .max()
        }
        _ => None,
    }
}

/// Whether the function around `at` asks if the field is there: `"key" in args`, or it catches the
/// `KeyError`.
fn is_asked_for(program: &PythonProgram<'_>, at: At, key: &str) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return false;
    };
    let mut node = at.node;
    while node != tree.root() {
        let up = tree.parent(node);
        if tree.is(up, "try_statement") && tree.field(node) == "body" {
            let catches = tree.children(up).any(|clause| {
                tree.is(clause, "except_clause")
                    && tree
                        .children(clause)
                        .filter(|n| !tree.is(*n, "block"))
                        .any(|n| tree.text(n).contains("KeyError"))
            });
            if catches {
                return true;
            }
        }
        node = up;
    }
    let around = program.function_of(at).map_or(tree.root(), |f| f.node);
    tree.subtree(around).any(|n| {
        let asks = |n: NodeId| {
            tree.children(n)
                .any(|o| tree.field(o) == "operators" && tree.text(o).ends_with("in"))
        };
        tree.is(n, "comparison_operator")
            && asks(n)
            && operands(tree, n).first().is_some_and(|first| {
                program.text(At { node: *first, ..at }).as_deref() == Some(key)
            })
    })
}
