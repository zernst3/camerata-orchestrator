//! Lists, tables and objects that code changes after they were made, in whatever file.

use std::cell::OnceCell;
use std::collections::HashMap;

use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Methods that change the list, the set or the map they are called on.
const CHANGE: &[&str] = &[
    "set", "add", "push", "unshift", "splice", "delete", "clear", "pop", "shift", "fill",
];

/// Where something is changed: which key, and `None` for one that is not shown.
type Keys<'s> = Vec<Option<&'s str>>;

#[derive(Default)]
pub(super) struct Changed<'s>(OnceCell<HashMap<At, Keys<'s>>>);

impl<'s> Changed<'s> {
    /// Whether code changes what is made at `made`.
    pub(super) fn has(&self, program: &Program<'s>, made: At) -> bool {
        self.known(program).contains_key(&made)
    }

    /// Whether code may give the object made at `made` something else under `key`.
    pub(super) fn has_key(&self, program: &Program<'s>, made: At, key: &str) -> bool {
        let keys = self.known(program).get(&made).into_iter().flatten();
        keys.copied().any(|one| one.is_none_or(|one| one == key))
    }

    fn known(&self, program: &Program<'s>) -> &HashMap<At, Keys<'s>> {
        self.0.get_or_init(|| {
            let mut found: HashMap<At, Keys<'s>> = HashMap::new();
            for (file, module) in program.files() {
                for (on, key) in changes(module) {
                    if let Value::Code(made) = program.value(At { file, node: on }) {
                        found.entry(made).or_default().push(key);
                    }
                }
            }
            found
        })
    }
}

/// What the code of a file changes, each with the key: `TABLE.save = ..`, `LIST[0] = ..`,
/// `Object.assign(TABLE, ..)`, `TABLE.set(..)`, `delete TABLE.save`.
fn changes<'s>(module: &Module<'s>) -> Vec<(NodeId, Option<&'s str>)> {
    let tree = &module.tree;
    let entry = |part: NodeId| {
        let key = match tree.kind(part) {
            "member_expression" => tree.child(part, "property").map(|key| tree.text(key)),
            "subscript_expression" => {
                let index = tree.child(part, "index").filter(|i| tree.is(*i, "string"));
                index.map(|index| plain_key(tree.text(index)))
            }
            _ => return None,
        };
        let on = module.bare(tree.child(part, "object")?);
        // `this.save = ..` is a field of a class, which is followed as one.
        (!tree.is(on, "this")).then_some((on, key))
    };
    let mut found = Vec::new();
    for node in tree.subtree(tree.root()) {
        match tree.kind(node) {
            "assignment_expression" | "augmented_assignment_expression" => {
                found.extend(tree.child(node, "left").and_then(entry));
            }
            "unary_expression" if tree.text(node).starts_with("delete") => {
                found.extend(tree.child(node, "argument").and_then(entry));
            }
            "call_expression" => {
                let Some(callee) = tree.child(node, "function") else {
                    continue;
                };
                if tree.text(callee) == "Object.assign" {
                    let first = module.arguments(node).first().copied();
                    found.extend(first.map(|on| (module.bare(on), None)));
                    continue;
                }
                let method = tree.child(callee, "property").map(|m| tree.text(m));
                if method.is_some_and(|method| CHANGE.contains(&method)) {
                    let on = tree.child(callee, "object").map(|on| module.bare(on));
                    found.extend(on.map(|on| (on, None)));
                }
            }
            _ => {}
        }
    }
    found
}
