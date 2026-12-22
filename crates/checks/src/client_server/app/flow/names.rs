//! Where a value goes when it is given to a name, a pattern, a key or a parameter.

use super::{Act, Held, Open, Took, Walk, ANY, ITEM};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId};

impl<'s> Walk<'_, 's> {
    /// Give what is held to the names of `pattern`.
    pub(super) fn bind(
        &mut self,
        module: &Module<'s>,
        file: FileId,
        pattern: NodeId,
        held: Held<'s>,
    ) {
        let tree = &module.tree;
        match tree.kind(pattern) {
            "identifier" | "shorthand_property_identifier_pattern" => {
                match module.key_of(tree.text(pattern), pattern) {
                    Some(name) => self.open.push(Open::Name(file, name, held)),
                    None => self.lost(&held, None),
                }
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                match tree.child(pattern, "left") {
                    Some(left) => self.bind_key(module, file, left, held),
                    None => self.lost(&held, None),
                }
            }
            "object_pattern" => {
                for part in tree.children(pattern) {
                    if !self.step() {
                        return;
                    }
                    self.bind_key(module, file, part, held.clone());
                }
            }
            "array_pattern" => {
                for part in tree.children(pattern) {
                    let mut held = held.clone();
                    if held.take(ITEM) == Took::It && !tree.is(part, "rest_pattern") {
                        self.bind(module, file, part, held);
                    } else {
                        self.lost(&held, None);
                    }
                }
            }
            // `[x.y] = value`, `({ a: this.b } = value)`.
            _ => self.lost(&held, None),
        }
    }

    /// One part of `{ a, b: c, d = 1, ...rest }`.
    pub(super) fn bind_key(
        &mut self,
        module: &Module<'s>,
        file: FileId,
        part: NodeId,
        mut held: Held<'s>,
    ) {
        let tree = &module.tree;
        let (key, to) = match tree.kind(part) {
            "shorthand_property_identifier_pattern" => (tree.text(part), part),
            "object_assignment_pattern" | "assignment_pattern" => {
                return match tree.child(part, "left") {
                    Some(left) => self.bind_key(module, file, left, held),
                    None => self.lost(&held, None),
                };
            }
            "pair_pattern" => match (tree.child(part, "key"), tree.child(part, "value")) {
                (Some(key), Some(to)) if tree.is(key, "computed_property_name") => (ANY, to),
                (Some(key), Some(to)) => (plain_key(tree.text(key)), to),
                _ => return self.lost(&held, None),
            },
            // `...rest` is a new object with the other keys.
            "rest_pattern" if held.inside.is_empty() => {
                self.done(&held, Act::Copied);
                if !self.reach.copies || !held.path.is_empty() {
                    held.copy();
                }
                if let Some(name) = tree.children(part).next() {
                    self.bind(module, file, name, held);
                }
                return;
            }
            "rest_pattern" => match tree.children(part).next() {
                Some(name) => return self.bind(module, file, name, held),
                None => return self.lost(&held, None),
            },
            "identifier" => return self.bind(module, file, part, held),
            _ => return self.lost(&held, None),
        };
        match held.take(key) {
            Took::It => self.bind(module, file, to, held),
            Took::Another if held.is_beside(key) => {}
            Took::Another | Took::Perhaps => self.lost(&held, None),
        }
    }

    /// The argument `index` comes into `function`.
    pub(super) fn param(&mut self, function: At, index: usize, mut held: Held<'s>) {
        let Some(module) = self.program.module(function.file) else {
            return self.lost(&held, None);
        };
        let tree = &module.tree;
        if !is_function(tree.kind(function.node)) {
            return self.lost(&held, None);
        }
        let parameters: Vec<NodeId> = match tree.child(function.node, "parameter") {
            Some(single) => vec![single],
            None => tree
                .child(function.node, "parameters")
                .into_iter()
                .flat_map(|list| tree.children(list))
                // `this: Window` names a type, not an argument.
                .filter(|p| {
                    !tree
                        .child(*p, "pattern")
                        .is_some_and(|p| tree.is(p, "this"))
                })
                .collect(),
        };
        let pattern = |p: NodeId| tree.child(p, "pattern").unwrap_or(p);
        let rest = parameters
            .iter()
            .position(|p| tree.is(pattern(*p), "rest_pattern"))
            .filter(|first| *first <= index);
        if let Some(rest) = rest {
            held.inside.insert(0, ITEM);
            match tree.children(pattern(parameters[rest])).next() {
                Some(name) => return self.bind(module, function.file, name, held),
                None => return self.lost(&held, None),
            }
        }
        let Some(parameter) = parameters.get(index).copied() else {
            // It takes fewer arguments, unless `arguments` holds this one.
            let reads_all = tree
                .subtree(function.node)
                .any(|n| tree.is(n, "identifier") && tree.text(n) == "arguments");
            if reads_all {
                self.lost(&held, None);
            }
            return;
        };
        let to = pattern(parameter);
        // `constructor(private http: Client)` keeps it under its name.
        if tree
            .child_of_kind(parameter, "accessibility_modifier")
            .is_some()
        {
            self.member_of_class(module, function, tree.text(to), held.clone());
        }
        self.bind(module, function.file, to, held);
    }

    /// `x = value`, `x.key = value`.
    pub(super) fn kept_in(&mut self, module: &Module<'s>, target: At, held: Held<'s>) {
        let tree = &module.tree;
        let node = module.bare(target.node);
        match tree.kind(node) {
            "identifier" => match module.key_of(tree.text(node), node) {
                Some(name) => self.open.push(Open::Name(target.file, name, held)),
                None => self.open.push(Open::Global(tree.text(node), held)),
            },
            "object_pattern" | "array_pattern" => self.bind(module, target.file, node, held),
            "member_expression" => {
                let owner = tree.child(node, "object").map_or("", |o| tree.text(o));
                let Some(key) = tree.child(node, "property").map(|p| tree.text(p)) else {
                    return self.lost(&held, None);
                };
                match owner {
                    // Whoever imports it is found by its name.
                    "module" | "exports" | "module.exports" => {}
                    "window" | "globalThis" | "global" | "self" => {
                        self.open.push(Open::Global(key, held.clone()));
                        self.open.push(Open::Key(key, held));
                    }
                    _ => match tree.child(node, "object") {
                        Some(node) => {
                            self.kept_by(module, At { node, ..target }, key, held);
                        }
                        None => self.lost(&held, None),
                    },
                }
            }
            _ => self.lost(&held, None),
        }
    }
}
