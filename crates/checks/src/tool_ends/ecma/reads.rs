//! The fields a piece of code reads from the arguments of a tool call, and whether it can do
//! without each.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use super::flow::Flow;
use super::missing::instead_of;
use super::objects::{constant, members, object};
use super::roles::{parameter_name, Role, Roles};
use super::schema::zod;
use super::types;
use super::uses::Use;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program};
use crate::client_server::Place;
use crate::tool_ends::form::{Need, Read, Run, Unsure};
use crate::tool_ends::names::Names;
use crate::tool_ends::reasons::{CHECKED, DAMAGED, TOO_DEEP};

/// Functions followed into one another from the code that runs a tool.
const MAX_FUNCTIONS: usize = 4;
/// Functions that call one another, up from the code that picks a tool.
const MAX_CALLERS: usize = 6;
/// Enclosing expressions looked at for what is done with one value.
const MAX_UP: usize = 60;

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

impl<'s> Runner<'_, '_, '_, 's> {
    fn program(&self) -> &Program<'s> {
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
        for owner in found.start.runs.clone() {
            self.down(owner, MAX_FUNCTIONS, &mut found);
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
                    place: Place::of(self.program(), one.at),
                    reason: one.reason.clone(),
                })
            }),
            place: found.start.place,
        };
        (run, found.uses_arguments)
    }

    fn lose(&self, found: &mut Found<'_>, at: At, reason: &str) {
        found.start.lost.get_or_insert_with(|| Unsure {
            place: Place::of(self.program(), at),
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
        for call in self.flow.roles.callers_of(owner) {
            if self.gives(*call) && self.flow.names(*call).has(found.start.name) {
                self.up(self.flow.owner(*call), left, found);
            }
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

    /// What a function reads, and the functions it gives the tool call to.
    fn down(&self, owner: At, left: usize, found: &mut Found<'_>) {
        if !found.seen.insert(owner) {
            return;
        }
        if self.damaged.contains(&owner.file) {
            self.lose(found, owner, DAMAGED);
        }
        let Some(module) = self.program().module(owner.file) else {
            return;
        };
        let nodes = self.nodes_of(owner.file);
        for at in nodes.get(&owner).into_iter().flatten() {
            let names = self.flow.names(*at);
            if !names.has(found.start.name) {
                continue;
            }
            let is_for_it = names.listed().is_some();
            self.place(module, *at, is_for_it, found);
            if !module.tree.is(at.node, "call_expression") || !self.gives(*at) {
                continue;
            }
            if let Some(function) = self.program().callee(*at) {
                match left.checked_sub(1) {
                    Some(left) => self.down(function, left, found),
                    None if found.seen.contains(&function) => {}
                    None => self.lose(found, *at, TOO_DEEP),
                }
            }
        }
    }

    /// What one place says. Code that runs for other tools as well can do without the field.
    fn place(&self, module: &Module<'s>, at: At, is_for_it: bool, found: &mut Found<'_>) {
        let program = self.program();
        let mut read = |key: &str, need: Need, at: At| {
            let mut read = Read::new(need, Place::of(program, at));
            if is_for_it || need == Need::Copes {
                if need != Need::Copes {
                    read.instead_of = instead_of(self.flow, at, key);
                }
                add(&mut found.reads, key, read);
            } else {
                read.need = Need::Copes;
                add(&mut found.shared, key, read);
            }
        };
        if let Some(key) = asked_for(self.flow, module, at) {
            read(&key, Need::Copes, at);
        }
        let Some(role) = self.flow.roles.of(at) else {
            return;
        };
        match role {
            Role::Field(key) => {
                let tree = &module.tree;
                let up = tree.parent(at.node);
                let is_method = tree.field(at.node) == "function" && tree.is(up, "call_expression");
                let is_asked =
                    is_method && asked_for(self.flow, module, At { node: up, ..at }).is_some();
                if let Some(need) = need(program, at, key).filter(|_| !is_asked) {
                    read(key, need, at);
                }
            }
            Role::Checked(schema) | Role::Result(schema) if found.checked.insert(schema) => {
                // A check that every tool goes through fails for this one as well.
                let is_for_all = self.flow.names(at) == Names::all();
                let schema = self.of_name(schema, found.start.name);
                let fields = zod(program, schema).filter(|fields| fields.whole);
                let Some(fields) = fields else {
                    self.lose(found, at, CHECKED);
                    return;
                };
                for (key, needed) in fields.needed {
                    let need = if needed { Need::Needed } else { Need::Copes };
                    let need = if is_for_it || is_for_all {
                        need
                    } else {
                        Need::Copes
                    };
                    add(
                        &mut found.reads,
                        &key,
                        Read::new(need, Place::of(program, at)),
                    );
                }
            }
            Role::Name | Role::Calls | Role::Call => return,
            _ => {}
        }
        found.uses_arguments |= is_for_it;
    }

    /// `schemas[name]` for one name.
    fn of_name(&self, schema: At, name: &str) -> At {
        let taken = self.flow.taken(schema).flatten();
        let own = taken.and_then(|taken| taken.list.into_iter().find(|(key, _)| key == name));
        own.map_or(schema, |(_, at)| at)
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
                    "identifier"
                    | "shorthand_property_identifier"
                    | "member_expression"
                    | "subscript_expression"
                    | "object" => self.flow.roles.of(at).is_some(),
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

/// The key asked for in `args.hasOwnProperty("key")`, `Object.hasOwn(args, "key")` and
/// `"key" in args`.
pub(super) fn asked_for(flow: &Flow<'_, '_, '_>, module: &Module<'_>, at: At) -> Option<String> {
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let (on, key) = if tree.is(at.node, "binary_expression") {
        let operator = tree.text(tree.child(at.node, "operator")?);
        let sides = (tree.child(at.node, "right")?, tree.child(at.node, "left")?);
        (operator == "in").then_some(sides)?
    } else {
        let callee = module.bare(tree.child(at.node, "function")?);
        let arguments = module.arguments(at.node);
        match (tree.text(callee), arguments.as_slice()) {
            ("Object.hasOwn", [on, key]) => (*on, *key),
            (text, [key]) if text.ends_with(".hasOwnProperty") => {
                (tree.child(callee, "object")?, *key)
            }
            _ => return None,
        }
    };
    let role = flow.roles.of(here(on))?;
    matches!(role, Role::Args(_) | Role::Checked(_))
        .then(|| constant(flow.program, here(key)))
        .flatten()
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
            let node = module.tree.parent(*member);
            let is_call = module.tree.is(node, "call_expression")
                && module.tree.child(node, "function") == Some(*member);
            if !is_call {
                continue;
            }
            let call = At { file, node };
            for (index, node) in module.arguments(node).into_iter().enumerate() {
                let role = roles.of(At { file, node });
                let role = role.filter(|role| role.is_whole() && *role != Role::Call);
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
            let is_new = read.need == Need::Copes || read.need > known.need;
            if known.need != Need::Copes && is_new {
                known.need = read.need;
                known.place = read.place;
            }
        }
    }
}

/// How much the code at `at` needs the field `key` it reads there. `None` when the value only
/// gets a name, whose uses speak for themselves, or is only written to a log.
fn need(program: &Program<'_>, at: At, key: &str) -> Option<Need> {
    if may_be_missing(program, at, key, MAX_FUNCTIONS) {
        return Some(Need::Copes);
    }
    by_use(program, at, MAX_FUNCTIONS)
}

/// Whether a default or a type at the place the value comes in says that it may be missing.
fn may_be_missing(program: &Program<'_>, at: At, key: &str, left: usize) -> bool {
    let (Some(module), Some(left)) = (program.module(at.file), left.checked_sub(1)) else {
        return false;
    };
    let tree = &module.tree;
    let here = |node| At {
        file: at.file,
        node: module.bare(node),
    };
    match tree.kind(at.node) {
        "member_expression" | "subscript_expression" => tree
            .child(at.node, "object")
            .is_some_and(|object| may_be_missing(program, here(object), key, left)),
        "identifier" | "shorthand_property_identifier" => {
            if types::may_be_missing(program, at, key) {
                return true;
            }
            let name = tree.text(at.node);
            let binding = module
                .key_of(name, at.node)
                .and_then(|name| module.binding_at(name));
            match binding {
                Some(Binding::Param(param)) => param.default.is_some(),
                Some(Binding::Value(value)) => {
                    matches!(
                        tree.kind(module.bare(*value)),
                        "member_expression" | "subscript_expression" | "identifier"
                    ) && may_be_missing(program, here(*value), key, left)
                }
                Some(Binding::Taken { from, .. }) => {
                    has_default(program, at.file, *from, name)
                        || (tree.is(module.bare(*from), "identifier")
                            && may_be_missing(program, here(*from), key, left))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// `const { name = 1 } = from`.
fn has_default(program: &Program<'_>, file: FileId, from: NodeId, name: &str) -> bool {
    let Some(tree) = program.module(file).map(|m| &m.tree) else {
        return false;
    };
    let Some(pattern) = tree.child(tree.parent(from), "name") else {
        return false;
    };
    tree.subtree(pattern).any(|n| {
        matches!(
            tree.kind(n),
            "object_assignment_pattern" | "assignment_pattern"
        ) && tree.child(n, "left").is_some_and(|l| tree.text(l) == name)
    })
}

/// How much the code needs a value, from what is done with it at one place.
fn by_use(program: &Program<'_>, at: At, left: usize) -> Option<Need> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let mut node = at.node;
    // Whether the value itself is asked for, and whether the answer is turned round.
    let mut is_tested = false;
    let mut is_missing = false;
    for _ in 0..MAX_UP {
        let up = tree.parent(node);
        if up == node {
            break;
        }
        let field = tree.field(node);
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression" => {}
            "unary_expression" => match tree.child(up, "operator").map(|o| tree.text(o)) {
                Some("!") => {
                    is_tested = true;
                    is_missing = !is_missing;
                }
                Some("typeof") => is_tested = true,
                _ => return Some(Need::Needed),
            },
            "if_statement" if field == "condition" => {
                let throws = is_missing
                    && tree
                        .child(up, "consequence")
                        .is_some_and(|then| always_throws(program, at.file, then));
                return Some(if throws { Need::Needed } else { Need::Copes });
            }
            "while_statement" | "do_statement" => return Some(Need::Copes),
            "ternary_expression" if field == "condition" => return Some(Need::Copes),
            "ternary_expression" => {}
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "&&" | "||" if is_missing => {}
                    "??" | "||" | "&&" if field == "left" => return Some(Need::Copes),
                    "??" | "||" | "&&" => {}
                    "===" | "==" | "!==" | "!=" => {
                        let other = if field == "left" { "right" } else { "left" };
                        let nothing = tree
                            .child(up, other)
                            .is_some_and(|o| matches!(tree.text(o), "undefined" | "null"));
                        if nothing {
                            is_tested = true;
                            is_missing = operator.starts_with('=');
                        } else if is_tested {
                            is_missing = operator.starts_with('!');
                        } else {
                            return Some(Need::HandedOn);
                        }
                    }
                    "in" | "instanceof" => return Some(Need::Copes),
                    _ => return Some(Need::Needed),
                }
            }
            _ if is_tested => return Some(Need::Copes),
            "member_expression" | "subscript_expression" if field == "object" => {
                let is_asked = tree.child(up, "optional_chain").is_some();
                return Some(if is_asked { Need::Copes } else { Need::Needed });
            }
            "call_expression" | "new_expression" | "template_substitution" => {
                return Some(Need::Needed);
            }
            "for_in_statement" if field == "right" => return Some(Need::Needed),
            "variable_declarator" => {
                let is_name = tree
                    .child(up, "name")
                    .is_some_and(|n| tree.is(n, "identifier"));
                // `let id = args.id; if (!id) id = args.code`: no use says which one it is.
                let is_set_again =
                    is_name && field == "value" && is_set_again(module, tree.child(up, "name")?);
                return match is_name {
                    true => is_set_again.then_some(Need::Copes),
                    false => Some(Need::Needed),
                };
            }
            "arguments" => {
                let index = tree.children(up).position(|a| a == node)?;
                let call = At {
                    file: at.file,
                    node: tree.parent(up),
                };
                return as_argument(program, call, index, left);
            }
            _ => return Some(Need::HandedOn),
        }
        node = up;
    }
    Some(if is_tested {
        Need::Copes
    } else {
        Need::HandedOn
    })
}

/// Whether a name gets another value after its declaration.
fn is_set_again(module: &Module<'_>, name: NodeId) -> bool {
    let tree = &module.tree;
    let places = module
        .key_of(tree.text(name), name)
        .map_or(&[][..], |key| module.places_of(key));
    places.iter().any(|place| {
        tree.field(*place) == "left" && tree.is(tree.parent(*place), "assignment_expression")
    })
}

fn always_throws(program: &Program<'_>, file: FileId, then: NodeId) -> bool {
    let Some(tree) = program.module(file).map(|m| &m.tree) else {
        return false;
    };
    let last = if tree.is(then, "statement_block") {
        tree.children(then).last()
    } else {
        Some(then)
    };
    last.is_some_and(|n| tree.is(n, "throw_statement"))
}

/// The need of a value that is argument `index` of a call.
fn as_argument(program: &Program<'_>, call: At, index: usize, left: usize) -> Option<Need> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    if let Some(function) = program.callee(call) {
        return Some(by_parameter(program, function, index, left));
    }
    let callee = tree
        .child(call.node, "function")
        .or_else(|| tree.child(call.node, "constructor"))?;
    let last = tree.text(callee).rsplit('.').next().unwrap_or_default();
    if is_log(tree.text(callee)) {
        return None;
    }
    if matches!(last, "Boolean" | "isArray" | "isNaN" | "isInteger") {
        return Some(Need::Copes);
    }
    if index == 0 && !matches!(last, "push" | "stringify" | "unshift") {
        return Some(Need::Needed);
    }
    Some(Need::HandedOn)
}

/// Whether a callee, as written, only writes something down.
pub(super) fn is_log(callee: &str) -> bool {
    let mut parts = callee.rsplit('.');
    let last = parts.next().unwrap_or_default();
    parts.next().is_some() && matches!(last, "log" | "info" | "debug" | "warn" | "error" | "trace")
}

/// How much a function of the repository needs what its parameter `index` gets.
fn by_parameter(program: &Program<'_>, function: At, index: usize, left: usize) -> Need {
    let (Some(module), Some(left)) = (program.module(function.file), left.checked_sub(1)) else {
        return Need::HandedOn;
    };
    let tree = &module.tree;
    let Some((written, name)) = parameter_name(module, function.node, index) else {
        // The function takes no such argument.
        return Need::Copes;
    };
    if matches!(
        tree.kind(written),
        "optional_parameter" | "assignment_pattern"
    ) || tree.child(written, "value").is_some()
    {
        return Need::Copes;
    }
    if let Some(said) = tree.child(written, "type") {
        let may_be_nothing = tree
            .text(said)
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| matches!(word, "undefined" | "null" | "any" | "unknown"));
        if !may_be_nothing {
            return Need::Needed;
        }
    }
    match tree.kind(name) {
        "identifier" => {}
        "object_pattern" | "array_pattern" => return Need::Needed,
        _ => return Need::HandedOn,
    }
    let Some(key) = module.key_of(tree.text(name), name).or_else(|| {
        // The name of a parameter stands outside the scope it opens.
        Some((function.node, tree.text(name)))
    }) else {
        return Need::HandedOn;
    };
    let uses = module.places_of(key).iter().filter(|n| **n != name);
    let needs: Vec<Need> = uses
        .filter_map(|node| {
            by_use(
                program,
                At {
                    file: function.file,
                    node: *node,
                },
                left,
            )
        })
        .collect();
    if needs.is_empty() || needs.contains(&Need::Copes) {
        return Need::Copes;
    }
    needs.into_iter().max().unwrap_or(Need::HandedOn)
}
