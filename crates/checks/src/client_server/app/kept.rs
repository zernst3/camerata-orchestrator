//! Whether an object still holds what its code shows: an object handed to a function may have
//! been changed there.

use std::collections::HashSet;

use super::request::{is_request, settled};
use super::slot::Slot;
use crate::client_server::limits::{MAX_FOLLOW, MAX_HANDED_ON, MAX_USES};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::{At, Program, Value};

/// Functions of the language and of the frameworks that leave what they get as it is:
/// `response.json(body)` and `reply.send(body)` write it out.
pub(super) fn is_harmless(called: &str) -> bool {
    let writes_out = called
        .rsplit_once('.')
        .is_some_and(|(_, method)| matches!(method, "json" | "jsonp" | "send"));
    writes_out
        || called.starts_with("console.")
        || called.starts_with("JSON.")
        || matches!(
            called,
            "Object.keys"
                | "Object.values"
                | "Object.entries"
                | "Object.freeze"
                | "Array.isArray"
                | "structuredClone"
                | "String"
                | "Boolean"
                | "Number"
        )
}

/// Whether the call at `call` may change the object it gets as its argument `index`.
pub(super) fn may_change(program: &Program<'_>, call: At, index: usize) -> bool {
    Look::new(program, None).call_changes(call, index, MAX_FOLLOW)
}

/// Whether `key` of what the name at `at` holds may have been changed: written to, or handed to
/// a function that may write to it. With no `key`: whether anything of it may have. False for
/// anything that is no name.
pub(crate) fn is_changed<'s>(program: &Program<'s>, at: At, key: Option<&'s str>) -> bool {
    let Some(module) = program.module(at.file) else {
        return true;
    };
    let name = module.bare(at.node);
    if !matches!(
        module.tree.kind(name),
        "identifier" | "shorthand_property_identifier"
    ) {
        return false;
    }
    let Some(declared) = module.key_of(module.tree.text(name), name) else {
        return false;
    };
    program.changed_once((at.file, declared, key), || {
        Look::new(program, key).name_changes(module, At { node: name, ..at }, MAX_FOLLOW)
    })
}

/// The slot, or that it is not shown when it is a parameter the function around it changes.
pub(super) fn kept<'s>(program: &Program<'s>, slot: Slot<'s>) -> Slot<'s> {
    if let Slot::Code(at) = &slot {
        if matches!(program.value(*at), Value::Param(..)) && is_changed(program, *at, None) {
            return Slot::Unknown;
        }
    }
    settled(program, slot)
}

/// One search for a change. It looks into [`MAX_HANDED_ON`] functions, each once, and then says
/// "changed".
struct Look<'p, 's, 'k> {
    program: &'p Program<'s>,
    key: Option<&'k str>,
    /// The functions looked into, with the position the object was handed in at.
    seen: HashSet<(At, usize)>,
}

impl<'p, 's, 'k> Look<'p, 's, 'k> {
    fn new(program: &'p Program<'s>, key: Option<&'k str>) -> Self {
        Look {
            program,
            key,
            seen: HashSet::new(),
        }
    }

    fn call_changes(&mut self, call: At, index: usize, left: usize) -> bool {
        let Some(module) = self.program.module(call.file) else {
            return true;
        };
        let tree = &module.tree;
        if tree.is(call.node, "new_expression") {
            return !tree.child(call.node, "constructor").is_some_and(|c| {
                matches!(
                    tree.text(c),
                    "URLSearchParams" | "Request" | "Headers" | "Map" | "Set" | "Error"
                )
            });
        }
        let name = tree
            .child(call.node, "function")
            .map_or("", |f| tree.text(f));
        if is_harmless(name)
            || (name == "Object.assign" && index > 0)
            || is_request(self.program, call)
        {
            return false;
        }
        let Some(function) = self.program.callee(call) else {
            return true;
        };
        if !self.seen.insert((function, index)) {
            return false;
        }
        let (Some(left), true) = (left.checked_sub(1), self.seen.len() <= MAX_HANDED_ON) else {
            return true;
        };
        let Some(module) = self.program.module(function.file) else {
            return true;
        };
        let tree = &module.tree;
        let parameter = tree.child(function.node, "parameters").map_or_else(
            || {
                tree.child(function.node, "parameter")
                    .filter(|_| index == 0)
            },
            |list| tree.children(list).nth(index),
        );
        let Some(parameter) = parameter else {
            // It takes fewer arguments, unless `...rest` or `arguments` holds this one.
            return tree.subtree(function.node).any(|n| {
                tree.is(n, "rest_pattern")
                    || (tree.is(n, "identifier") && tree.text(n) == "arguments")
            });
        };
        let mut pattern = tree.child(parameter, "pattern").unwrap_or(parameter);
        if tree.is(pattern, "assignment_pattern") {
            pattern = tree.child(pattern, "left").unwrap_or(pattern);
        }
        match tree.kind(pattern) {
            "identifier" => self.name_changes(
                module,
                At {
                    file: function.file,
                    node: pattern,
                },
                left,
            ),
            // Its keys are taken out into names of their own.
            "object_pattern" => false,
            _ => true,
        }
    }

    /// Whether the object behind the name at `name` may be changed after it is made.
    fn name_changes(&mut self, module: &Module<'s>, name: At, left: usize) -> bool {
        if module.is_changed(name.node, self.key) {
            return true;
        }
        let tree = &module.tree;
        let (uses, all) = module.uses_of(tree.text(name.node), name.node, MAX_USES);
        self.program.work.add(uses.len() as u64);
        // The place that asks is a use like any other, so the answer is the same for all of them.
        !all || std::iter::once(name.node)
            .chain(uses)
            .any(|used| self.use_changes(module, At { node: used, ..name }, left))
    }

    fn use_changes(&mut self, module: &Module<'s>, used: At, left: usize) -> bool {
        let tree = &module.tree;
        let mut node = used.node;
        let mut up = tree.parent(node);
        while module.bare(up) == used.node && up != node {
            node = up;
            up = tree.parent(node);
        }
        if tree.is(up, "variable_declarator") && tree.child(up, "value") == Some(node) {
            // `const again = data;` is a second name for the same object.
            let again = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
            let Some(left) = left.checked_sub(1) else {
                return true;
            };
            return again.is_some_and(|name| {
                self.name_changes(
                    module,
                    At {
                        file: used.file,
                        node: name,
                    },
                    left,
                )
            });
        }
        if !tree.is(up, "arguments") {
            return false;
        }
        let call = tree.parent(up);
        let index = module.arguments(call).iter().position(|a| *a == node);
        index.is_none_or(|index| {
            self.call_changes(
                At {
                    file: used.file,
                    node: call,
                },
                index,
                left,
            )
        })
    }
}
