//! What is put somewhere and used later: `waiting = json` and `send(waiting)`,
//! `queue.push(json)` and `queue.shift()`.

use super::*;
use crate::client_server::syntax::module::{is_class, Binding, Scoped};

/// Something that keeps one value, or a list of them.
#[derive(Clone, Copy)]
enum Keeper<'s> {
    Name(Scoped<'s>),
    /// `this.waiting`, `app.waiting`: the object and the field.
    Field(&'s str, &'s str),
}

/// What of a list is no other content: it is read, made shorter or copied.
const ONLY_READS: &[&str] = &[
    "at", "entries", "every", "filter", "find", "forEach", "includes", "indexOf", "join", "length",
    "map", "pop", "reverse", "shift", "slice", "some", "values", // A set has these too.
    "clear", "delete", "has", "size",
];
/// They give a list with some of the same content.
const SAME: &[&str] = &["filter", "reverse", "slice", "splice", "values"];

/// The values a keeper is given. `None` for one that the code doesn't show whole.
struct Filling<'c, 's> {
    module: &'c Module<'s>,
    keeper: Keeper<'s>,
    is_list: bool,
    found: Vec<NodeId>,
}

impl<'p, 's> Code<'p, 's> {
    /// Everything that `at` may be when it was put away before. `None` when it wasn't, or when
    /// something else may have been put there.
    pub(super) fn stored(&self, at: At) -> Option<Vec<At>> {
        let module = self.program.module(at.file)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        let found = match tree.kind(node) {
            "identifier" => match one_of(module, node) {
                Some(list) => self.kept_in(module, at.file, list, true)?,
                None => match self.program.value(at) {
                    Value::Unknown => self.kept_in(module, at.file, node, false)?,
                    // `const next = queue.shift()`
                    Value::Code(made) if made.file == at.file => {
                        self.taken_out(module, at.file, made.node)?
                    }
                    _ => return None,
                },
            },
            "member_expression" => self.kept_in(module, at.file, node, false)?,
            _ => self.taken_out(module, at.file, node)?,
        };
        let here = |node| At {
            file: at.file,
            node,
        };
        Some(found.into_iter().map(here).collect())
    }

    /// The fields that are set later on what `queue.push(message)` puts away:
    /// `const next = queue.shift(); next.tries = 1`. `None` when the list isn't shown whole, or
    /// when what is taken out of it may get any field.
    pub(in crate::message_ends) fn changed_in_a_list(&self, call: At) -> Option<Vec<&'s str>> {
        let (list, "push" | "unshift") = self.method(call)? else {
            return None;
        };
        let module = self.program.module(list.file)?;
        self.kept_in(module, list.file, list.node, true)?;
        let is_out_of_one = |name: Scoped<'s>| {
            let place = module.places_of(name).first();
            place.is_some_and(|node| {
                let at = At {
                    file: list.file,
                    node: *node,
                };
                self.stored(at).is_some()
            })
        };
        let changed = module.changed().filter(|(name, _)| is_out_of_one(*name));
        changed.map(|(_, field)| field).collect()
    }

    /// `queue.shift()`, `queue[0]`
    fn taken_out(&self, module: &Module<'s>, file: FileId, node: NodeId) -> Option<Vec<NodeId>> {
        let tree = &module.tree;
        let list = match tree.kind(node) {
            "call_expression" => {
                let called = tree.child(node, "function")?;
                let method = tree.text(tree.child(called, "property")?);
                let is_it = matches!(method, "shift" | "pop" | "at");
                tree.child(called, "object").filter(|_| is_it)?
            }
            "subscript_expression" => {
                let index = tree.child(node, "index")?;
                let is_it = tree.is(index, "number");
                tree.child(node, "object").filter(|_| is_it)?
            }
            _ => return None,
        };
        self.kept_in(module, file, list, true)
    }

    fn kept_in(
        &self,
        module: &Module<'s>,
        file: FileId,
        node: NodeId,
        is_list: bool,
    ) -> Option<Vec<NodeId>> {
        let tree = &module.tree;
        let node = match is_list {
            true => list_of(module, node),
            false => module.bare(node),
        };
        let (keeper, places) = match tree.kind(node) {
            "identifier" => {
                let key = module.key_of(tree.text(node), node)?;
                let binding = module.binding_at(key)?;
                if !matches!(binding, Binding::Value(_) | Binding::Other) {
                    return None;
                }
                (Keeper::Name(key), module.places_of(key).to_vec())
            }
            "member_expression" => {
                let of = tree.child(node, "object")?;
                let name = tree.text(tree.child(node, "property")?);
                let of = module.bare(of);
                if !is_plain_object(module, of) {
                    return None;
                }
                let places = module.members_called(name).to_vec();
                (Keeper::Field(tree.text(of), name), places)
            }
            _ => return None,
        };
        let mut given = Filling {
            module,
            keeper,
            is_list,
            found: Vec::new(),
        };
        if let Keeper::Field(of, name) = keeper {
            // `waiting = [];` in the class, `const app = { waiting: null }`
            for value in module.given_as(name) {
                let is_of_class = tree.kind(tree.parent(*value)).ends_with("field_definition");
                if is_of_class == (of == "this") {
                    given.add(*value)?;
                }
            }
        }
        for place in places.into_iter().take(MAX_NAMES) {
            given.look(place)?;
        }
        // Last, because it looks through every file.
        match keeper {
            Keeper::Field(of, name) if self.is_reached_from_outside(file, of, name) => None,
            _ => Some(given.found),
        }
    }

    /// Whether something else than its own class in its own file uses a field with this name. A
    /// field of `app` is used through `app` alone.
    fn is_reached_from_outside(&self, own: FileId, by: &'s str, name: &'s str) -> bool {
        if let Some(known) = self.reached.borrow().get(&(own, by, name)) {
            return *known;
        }
        let is_reached = self.program.files().any(|(file, module)| {
            let tree = &module.tree;
            // `const { waiting } = this`
            let is_taken = file == own && !module.taken_as(name).is_empty();
            is_taken
                || module.members_called(name).iter().any(|place| {
                    let of = tree.child(*place, "object");
                    if by != "this" {
                        return file != own || of.map(|of| tree.text(module.bare(of))) != Some(by);
                    }
                    let is_this = of.is_some_and(|of| tree.is(of, "this"));
                    !is_this || (file != own && is_in_an_heir(module, *place))
                })
        });
        self.reached
            .borrow_mut()
            .insert((own, by, name), is_reached);
        is_reached
    }
}

impl<'s> Filling<'_, 's> {
    fn is_it(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let node = list_of(self.module, node);
        match self.keeper {
            Keeper::Name(key) => {
                tree.is(node, "identifier")
                    && self.module.key_of(tree.text(node), node) == Some(key)
            }
            Keeper::Field(_, name) => {
                tree.is(node, "member_expression")
                    && tree.child(node, "property").map(|p| tree.text(p)) == Some(name)
            }
        }
    }

    /// Something that is put there.
    fn add(&mut self, value: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        let value = self.module.bare(value);
        if tree.is(value, "assignment_expression") {
            return self.add(tree.child(value, "right")?);
        }
        if matches!(tree.kind(value), "null" | "undefined" | "false") {
            return Some(());
        }
        if !self.is_list {
            let is_empty = tree.is(value, "string") && tree.text(value).len() == 2;
            self.found.extend((!is_empty).then_some(value));
            return Some(());
        }
        if self.is_it(value) {
            return Some(());
        }
        if tree.is(value, "new_expression") {
            let of = tree.child(value, "constructor").map(|c| tree.text(c));
            let arguments = self.module.arguments(value);
            return match (of, arguments.as_slice()) {
                (Some("Set"), []) => Some(()),
                (Some("Set"), [list]) => self.add(*list),
                _ => None,
            };
        }
        tree.is(value, "array").then_some(())?;
        for item in tree.children(value) {
            self.item(item)?;
        }
        Some(())
    }

    /// One more item of the list, or `...queue`.
    fn item(&mut self, item: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        if tree.is(item, "spread_element") {
            let of = tree.children(item).next()?;
            return self.is_it(of).then_some(());
        }
        self.found.push(item);
        Some(())
    }

    /// Looks at one place where the keeper is named.
    fn look(&mut self, place: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        let mut place = place;
        let mut up = tree.parent(place);
        while matches!(
            tree.kind(up),
            "parenthesized_expression" | "non_null_expression" | "as_expression"
        ) {
            (place, up) = (up, tree.parent(up));
        }
        let is = |field: &str| tree.child(up, field) == Some(place);
        match tree.kind(up) {
            "variable_declarator" if is("name") => {
                let list = tree.parent(tree.parent(up));
                if self.is_list && tree.is(list, "export_statement") {
                    return None;
                }
                tree.child(up, "value")
                    .map_or(Some(()), |value| self.add(value))
            }
            "assignment_expression" if is("left") => self.add(tree.child(up, "right")?),
            "augmented_assignment_expression" if is("left") => None,
            "update_expression" | "array_pattern" | "object_pattern" => None,
            "for_in_statement" if is("left") => None,
            _ if !self.is_list => Some(()),
            "member_expression" if is("object") => self.used(up),
            "subscript_expression" if is("object") => {
                let over = tree.parent(up);
                let is_set =
                    tree.is(over, "assignment_expression") && tree.child(over, "left") == Some(up);
                match is_set {
                    true => self.item(tree.child(over, "right")?),
                    false => Some(()),
                }
            }
            "arguments" => {
                let called = tree.child(tree.parent(up), "function")?;
                let called = tree.text(called);
                let only_looks = matches!(called, "JSON.stringify" | "Array.from")
                    || called.starts_with("console.");
                only_looks.then_some(())
            }
            "for_in_statement"
            | "spread_element"
            | "if_statement"
            | "while_statement"
            | "unary_expression"
            | "binary_expression"
            | "expression_statement" => Some(()),
            _ => None,
        }
    }

    /// `queue.push(json)`
    fn used(&mut self, member: NodeId) -> Option<()> {
        let tree = &self.module.tree;
        let method = tree.text(tree.child(member, "property")?);
        if ONLY_READS.contains(&method) {
            return Some(());
        }
        let call = tree.parent(member);
        let is_called = tree.child(call, "function") == Some(member);
        let arguments = self.module.arguments(call);
        match method {
            "push" | "unshift" | "add" if is_called => {
                for argument in arguments {
                    self.item(argument)?;
                }
                Some(())
            }
            "splice" if is_called => {
                for argument in arguments.into_iter().skip(2) {
                    self.item(argument)?;
                }
                Some(())
            }
            _ => None,
        }
    }
}

/// `this`, `app`, `app.live`
fn is_plain_object(module: &Module<'_>, of: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = of;
    while tree.is(node, "member_expression") {
        let Some(inner) = tree.child(node, "object") else {
            return false;
        };
        node = inner;
    }
    matches!(tree.kind(node), "this" | "identifier")
}

/// `queue` of `[...queue]`, `queue.splice(0)` and `queue.slice()`.
fn list_of(module: &Module<'_>, node: NodeId) -> NodeId {
    let tree = &module.tree;
    let mut node = module.bare(node);
    loop {
        let inner = match tree.kind(node) {
            "call_expression" => tree.child(node, "function").and_then(|called| {
                let method = tree.child(called, "property")?;
                let is_it = SAME.contains(&tree.text(method));
                tree.child(called, "object").filter(|_| is_it)
            }),
            "array" => {
                let mut all = tree.children(node);
                let only = all.next().filter(|one| tree.is(*one, "spread_element"));
                let only = only.filter(|_| all.next().is_none());
                only.and_then(|one| tree.children(one).next())
            }
            _ => None,
        };
        match inner {
            Some(inner) => node = module.bare(inner),
            None => return node,
        }
    }
}

/// The list that a name goes over: `for (const one of queue)`, `queue.forEach((one) => ...)`.
pub(super) fn one_of(module: &Module<'_>, name: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let (scope, text) = module.key_of(tree.text(name), name)?;
    if let Some(Binding::Param(param)) = module.binding_at((scope, text)) {
        let arguments = tree.parent(param.function);
        let is_it = param.index == 0 && param.path.is_empty() && tree.is(arguments, "arguments");
        let called = tree
            .child(tree.parent(arguments), "function")
            .filter(|_| is_it)?;
        let method = tree.text(tree.child(called, "property")?);
        let is_it = matches!(method, "forEach" | "map");
        return tree.child(called, "object").filter(|_| is_it);
    }
    let mut node = name;
    while tree.parent(node) != node {
        node = tree.parent(node);
        if tree.is(node, "for_in_statement") {
            let left = tree.child(node, "left").map(|left| tree.text(left));
            let is_of = tree.child(node, "operator").map(|word| tree.text(word)) == Some("of");
            if left == Some(text) {
                return tree.child(node, "right").filter(|_| is_of);
            }
        }
        if is_function(tree.kind(node)) {
            return None;
        }
    }
    None
}

fn is_in_an_heir(module: &Module<'_>, place: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = place;
    while tree.parent(node) != node {
        node = tree.parent(node);
        if is_class(tree.kind(node)) {
            return tree.child_of_kind(node, "class_heritage").is_some();
        }
    }
    true
}
