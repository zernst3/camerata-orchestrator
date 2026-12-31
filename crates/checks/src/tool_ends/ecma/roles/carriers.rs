//! Objects of an app's own form that keep a tool call: `{ id, tool: block.name, params: block.input }`.
//! Code that reads both parts from one value reads them from such an object.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::super::objects::members;
use super::{parameter_name, Role, Roles, MAX_ADDING};
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::tool_ends::added::{Added, ANY};
use crate::tool_ends::order::Before;
use crate::tool_ends::words::{is_parsing, may_handle_calls};

pub(super) struct Carrier<'s> {
    /// The key that holds the name, and the one that holds the arguments.
    name: &'s str,
    arguments: &'s str,
    /// What the arguments are there.
    role: Role<'s>,
    /// What code sets in them later, in any function.
    later: Added<&'s str>,
    /// The objects that are written out so.
    made: Vec<At>,
    /// The files that may get one of them, see [`near`].
    near: HashSet<FileId>,
}

impl<'s> Roles<'_, 's> {
    pub(super) fn carriers(&self) -> Rc<Vec<Carrier<'s>>> {
        if let Some(known) = self.carriers.borrow().as_ref() {
            return Rc::clone(known);
        }
        // While they are looked for there are none.
        *self.carriers.borrow_mut() = Some(Rc::default());
        let mut found: Vec<Carrier<'s>> = Vec::new();
        for (file, module) in self.program.files() {
            let tree = &module.tree;
            if !may_handle_calls(tree.text(tree.root())) {
                continue;
            }
            for node in tree.subtree(tree.root()).filter(|n| tree.is(*n, "object")) {
                let Some(one) = self.carrier(At { file, node }) else {
                    continue;
                };
                let known = found
                    .iter_mut()
                    .find(|known| known.name == one.name && known.arguments == one.arguments);
                match known {
                    Some(known) => {
                        known.made.extend(one.made);
                        // Parsed in one place, they are not a text in the other for its reader.
                        known.role = known.role.clone().or(one.role);
                    }
                    None => found.push(one),
                }
            }
        }
        found.sort_by_key(|one| (one.name, one.arguments));
        if !found.is_empty() {
            let imports = Imports::read(self.program);
            for one in &mut found {
                one.near = imports.near(one.made.iter().map(|at| at.file));
                self.set_later(one);
            }
        }
        let found = Rc::new(found);
        // What was worked out without them may be wrong now.
        self.known.clear();
        self.writes.borrow_mut().clear();
        *self.carriers.borrow_mut() = Some(Rc::clone(&found));
        found
    }

    /// Take in what code sets in the arguments that such an object keeps: `call.params.id = ..`,
    /// `call.params = { ..call.params, id }`. When it runs is not followed.
    fn set_later(&self, carrier: &mut Carrier<'s>) {
        if !matches!(carrier.role, Role::Args(_)) {
            return;
        }
        let files = self.program.files();
        for (file, module) in files.filter(|(file, _)| carrier.near.contains(file)) {
            let tree = &module.tree;
            let named = |on: NodeId| {
                let names = module.members_called(carrier.name).iter();
                let mut on_names = names.filter_map(|name| tree.child(*name, "object"));
                on_names.any(|name| tree.text(name) == tree.text(on))
            };
            for place in module.members_called(carrier.arguments) {
                let is_of_call = tree.child(*place, "object").is_some_and(|on| {
                    named(on) || self.may_be_one(&carrier.made, At { file, node: on }, MAX_ADDING)
                });
                if !is_of_call {
                    continue;
                }
                let up = tree.parent(*place);
                let is_replaced =
                    tree.is(up, "assignment_expression") && tree.field(*place) == "left";
                let more = match tree.child(up, "right").filter(|_| is_replaced) {
                    Some(node) => match self.of(At { file, node }) {
                        Some(Role::Args(more)) => more,
                        // Parsed, or checked, and nothing more.
                        Some(_) => continue,
                        None if self.sets_no_field(
                            module,
                            tree.text(*place),
                            At { file, node },
                        ) =>
                        {
                            continue
                        }
                        None => {
                            let mut any = Added::default();
                            any.set(ANY, false);
                            any
                        }
                    },
                    None => self.set_at(file, module, *place, MAX_ADDING),
                };
                carrier.later.write(Before::Maybe, &more);
            }
            // `const { params } = call; params.id = ..`.
            for place in module.taken_as(carrier.arguments) {
                let up = |node| tree.parent(node);
                let mut pattern = up(*place);
                if tree.is(pattern, "pair_pattern") {
                    pattern = up(pattern);
                }
                let from = tree.child(up(pattern), "value");
                let is_of_call = from.is_some_and(|from| {
                    self.may_be_one(&carrier.made, At { file, node: from }, MAX_ADDING)
                });
                let name = module.key_of(tree.text(*place), *place);
                for write in name
                    .filter(|_| is_of_call)
                    .iter()
                    .flat_map(|name| self.written(file, *name, MAX_ADDING))
                {
                    carrier.later.write(Before::Maybe, &write.keys);
                }
            }
        }
    }

    /// Whether a value that takes the place of the arguments brings no field of its own: a plain
    /// text, or a text that is parsed, `call.params = parsedJson(call.params)`. `place`: how the
    /// arguments are written there.
    fn sets_no_field(&self, module: &Module<'s>, place: &str, value: At) -> bool {
        let tree = &module.tree;
        let node = module.bare(value.node);
        match tree.kind(node) {
            "string" | "null" | "undefined" => true,
            "object" => tree.children(node).next().is_none(),
            "member_expression" => tree.text(node) == place,
            // `isText ? parsedJson(call.params) : {}`, `parsedJson(call.params) ?? {}`
            kind @ ("ternary_expression" | "binary_expression") => {
                let sides = match kind {
                    "ternary_expression" => ["consequence", "alternative"],
                    _ => ["left", "right"],
                };
                let sides = sides.map(|side| tree.child(node, side));
                sides.into_iter().all(|side| {
                    side.is_some_and(|node| self.sets_no_field(module, place, At { node, ..value }))
                })
            }
            "call_expression" => {
                let callee = tree.child(node, "function");
                callee.is_some_and(|callee| is_parsing(tree.text(callee)))
                    && self
                        .callee(At { node, ..value })
                        .is_none_or(|function| self.only_parses(function))
            }
            _ => false,
        }
    }

    /// Whether the body of a function writes no key and calls no function of the repository.
    fn only_parses(&self, function: At) -> bool {
        let Some(module) = self.program.module(function.file) else {
            return false;
        };
        let tree = &module.tree;
        tree.subtree(function.node).all(|node| {
            let at = At { node, ..function };
            match tree.kind(node) {
                "object" => tree.children(node).next().is_none(),
                "assignment_expression" | "augmented_assignment_expression" => tree
                    .child(node, "left")
                    .is_some_and(|left| tree.is(left, "identifier")),
                "call_expression" => {
                    let callee = tree.child(node, "function").map_or("", |c| tree.text(c));
                    callee != "Object.assign" && self.callee(at).is_none()
                }
                _ => true,
            }
        })
    }

    /// Whether the value at `at` is one of the objects `made`, or a parameter that some caller
    /// gives one.
    fn may_be_one(&self, made: &[At], at: At, left: usize) -> bool {
        match (self.program.value(at), left.checked_sub(1)) {
            (Value::Code(object), _) => made.contains(&object),
            (Value::Param(file, param), Some(left)) if param.path.is_empty() => {
                let node = param.function;
                self.callers_of(At { file, node }).iter().any(|call| {
                    let module = self.program.module(call.file);
                    let given = module.map(|m| m.arguments(call.node));
                    let given = given.and_then(|all| all.get(param.index).copied());
                    given.is_some_and(|node| self.may_be_one(made, At { node, ..*call }, left))
                })
            }
            _ => false,
        }
    }

    fn carrier(&self, object: At) -> Option<Carrier<'s>> {
        let parts = members(self.program, object).list;
        let (name, _) = parts
            .iter()
            .find(|(_, at)| self.of(*at) == Some(Role::Name))?;
        let (arguments, role) = parts.iter().find_map(|(key, at)| {
            let role = self.of(*at)?;
            matches!(role, Role::Args(_) | Role::Raw).then_some((*key, role))
        })?;
        Some(Carrier {
            name,
            arguments,
            role,
            later: Added::default(),
            made: vec![object],
            near: HashSet::new(),
        })
    }

    /// The part `key` of an object, when the code around it reads both parts of one: `call.tool`
    /// beside `call.params`.
    pub(super) fn carried(
        &self,
        module: &Module<'s>,
        at: At,
        on: At,
        key: &str,
    ) -> Option<Role<'s>> {
        let carriers = self.carriers();
        let fits = |one: &&Carrier<'s>| one.has(key) && one.near.contains(&at.file);
        let mut fits = carriers.iter().filter(fits).peekable();
        fits.peek()?;
        let tree = &module.tree;
        let around = module.function_of(at.node).unwrap_or(tree.root());
        let (start, end) = tree.span(around);
        let object_of_call = on;
        let on = tree.text(module.bare(on.node));
        let reads = |key: &str| {
            module.members_called(key).iter().any(|node| {
                let (from, to) = tree.span(*node);
                let object = tree
                    .child(*node, "object")
                    .map(|o| tree.text(module.bare(o)));
                start <= from && to <= end && object == Some(on)
            })
        };
        let one = fits.find(|one| reads(one.name) && reads(one.arguments))?;
        let mut role = one.role_of(key)?;
        if let Role::Args(added) = &mut role {
            if self.is_made_over(object_of_call) {
                added.set(ANY, false);
            }
        }
        Some(role)
    }

    /// The arguments found under `key` of an object that is shown, with what code sets there later:
    /// another function may have got the same object before.
    pub(super) fn set_since(&self, file: FileId, key: &str, role: Role<'s>) -> Role<'s> {
        let carriers = self.carriers();
        let mut near = carriers.iter().filter(|one| one.near.contains(&file));
        match near.find(|one| one.arguments == key) {
            Some(one) => one.with_later(role),
            None => role,
        }
    }

    /// Whether some caller gives the function what another function made of the object at `on`:
    /// `runTool(renamed(call))`.
    fn is_made_over(&self, on: At) -> bool {
        let program = self.program;
        let Value::Param(file, param) = program.value(on) else {
            return false;
        };
        let function = At {
            file,
            node: param.function,
        };
        let is_written = |at: At| matches!(program.value(at), Value::Code(made) if program.kind(made) == "object");
        param.path.is_empty()
            && self.callers_of(function).iter().any(|call| {
                let arguments = program.module(call.file).map(|m| m.arguments(call.node));
                let node = arguments.and_then(|all| all.get(param.index).copied());
                let Some(node) = node else { return false };
                let at = At { node, ..*call };
                let made = match program.value(at) {
                    Value::Code(made) => made,
                    _ => at,
                };
                if program.kind(made) != "call_expression" {
                    return false;
                }
                let returns = program
                    .callee(made)
                    .map(|function| program.returns(function));
                returns.is_none_or(|all| !all.into_iter().all(is_written))
            })
    }

    /// The part that a name gets out of a pattern with both: `const { tool, params } = call`,
    /// `for (const { tool, params } of calls)`, `({ tool, params }) => ..`.
    pub(super) fn taken_apart(
        &self,
        module: &Module<'s>,
        binding: &Binding<'s>,
        holder: At,
        name: &str,
    ) -> Option<Role<'s>> {
        let tree = &module.tree;
        let pattern = match binding {
            Binding::Taken { from, path } if path.len() == 1 => {
                tree.child(tree.parent(*from), "name")?
            }
            Binding::Param(param) if param.path.len() == 1 => {
                parameter_name(module, param.function, param.index)?.1
            }
            Binding::Other if tree.is(holder.node, "for_in_statement") => {
                tree.child(holder.node, "left")?
            }
            _ => return None,
        };
        let taken = keys_of_pattern(tree, pattern);
        let (key, _) = taken.iter().find(|(_, to)| *to == name)?;
        let has = |wanted: &str| taken.iter().any(|(key, _)| *key == wanted);
        let carriers = self.carriers();
        let one = carriers
            .iter()
            .filter(|one| one.near.contains(&holder.file))
            .find(|one| one.has(key) && has(one.name) && has(one.arguments))?;
        one.role_of(key)
    }

    /// Whether the object at `at` keeps a tool call that some code takes out again.
    pub(in super::super) fn is_kept_by(&self, at: At) -> bool {
        let carriers = self.carriers();
        let mut kept = carriers.iter().filter(|one| one.made.contains(&at));
        kept.any(|one| {
            let mut files = self.program.files();
            files.any(|(file, module)| one.near.contains(&file) && one.is_taken_in(module))
        })
    }

    /// Whether code may take the parts of a tool call out of such an object.
    pub(in super::super) fn may_carry(&self, file: FileId, module: &Module<'_>) -> bool {
        let carriers = self.carriers();
        let mut near = carriers.iter().filter(|one| one.near.contains(&file));
        near.any(|one| one.is_taken_in(module))
    }
}

impl<'s> Carrier<'s> {
    fn has(&self, key: &str) -> bool {
        key == self.name || key == self.arguments
    }

    /// Whether a file reads both parts from something.
    fn is_taken_in(&self, module: &Module<'_>) -> bool {
        let tree = &module.tree;
        let reads = |key: &str| {
            let mut read = module.members_called(key).iter();
            // `kept.name = ..` gives it a value.
            read.any(|node| {
                let is_assigned = tree.is(tree.parent(*node), "assignment_expression");
                !(is_assigned && tree.field(*node) == "left")
            }) || !module.taken_as(key).is_empty()
        };
        reads(self.name) && reads(self.arguments)
    }

    fn with_later(&self, mut role: Role<'s>) -> Role<'s> {
        if let Role::Args(added) = &mut role {
            added.write(Before::Maybe, &self.later);
        }
        role
    }

    fn role_of(&self, key: &str) -> Option<Role<'s>> {
        match key == self.name {
            true => Some(Role::Name),
            false => Some(self.with_later(self.role.clone())),
        }
    }
}

/// Which files import one another.
struct Imports {
    of: HashMap<FileId, Vec<FileId>>,
    by: HashMap<FileId, Vec<FileId>>,
}

impl Imports {
    fn read(program: &Program<'_>) -> Self {
        let mut found = Imports {
            of: HashMap::new(),
            by: HashMap::new(),
        };
        for (file, module) in program.files() {
            for specifier in module.specifiers() {
                if let Some(other) = program.import(file, specifier) {
                    found.of.entry(file).or_default().push(other);
                    found.by.entry(other).or_default().push(file);
                }
            }
        }
        found
    }

    /// The files an object made in one of `files` may get to: those that import it, those it
    /// imports, and what stands beside it in a file that imports it. Elsewhere the same two keys
    /// are something else.
    fn near(&self, files: impl Iterator<Item = FileId>) -> HashSet<FileId> {
        let files: HashSet<FileId> = files.collect();
        let mut found = reached(&self.of, &files);
        found.extend(reached(&self.by, &files));
        let users = files.iter().flat_map(|file| self.by.get(file));
        let beside = users.flatten().flat_map(|user| self.of.get(user));
        found.extend(beside.flatten());
        found
    }
}

fn reached(steps: &HashMap<FileId, Vec<FileId>>, from: &HashSet<FileId>) -> HashSet<FileId> {
    let mut open: Vec<FileId> = from.iter().copied().collect();
    let mut found = from.clone();
    while let Some(file) = open.pop() {
        let next = steps.get(&file).into_iter().flatten();
        open.extend(next.filter(|next| found.insert(**next)));
    }
    found
}

/// The keys of the first level of a pattern, each with the name it gives.
fn keys_of_pattern<'s>(tree: &Syntax<'s>, pattern: NodeId) -> Vec<(&'s str, &'s str)> {
    let parts = tree.children(pattern).filter_map(|part| {
        let (key, to) = match tree.kind(part) {
            "shorthand_property_identifier_pattern" => (part, part),
            "pair_pattern" => (tree.child(part, "key")?, tree.child(part, "value")?),
            "object_assignment_pattern" => {
                let name = tree.child(part, "left")?;
                (name, name)
            }
            _ => return None,
        };
        Some((plain_key(tree.text(key)), tree.text(to)))
    });
    parts.collect()
}
