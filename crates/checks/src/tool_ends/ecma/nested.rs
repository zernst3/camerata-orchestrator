//! A tool whose description is an object of its own beside the code:
//! `{ schema: { name, description, inputSchema }, handle }`.

use std::collections::HashMap;

use super::objects::{code_of, members, object, CODE_KEYS};
use super::own::schema;
use crate::client_server::syntax::{plain_key, At, Program};

/// The objects that hold a description together with its code, each with that description.
pub(super) struct Nested(HashMap<At, At>);

impl Nested {
    pub(super) fn new(program: &Program<'_>) -> Self {
        let mut found: HashMap<At, Option<At>> = HashMap::new();
        for (file, module) in program.files() {
            let tree = &module.tree;
            for node in tree.subtree(tree.root()) {
                let mut parts = tree.children(node);
                let has_code = tree.is(node, "object")
                    && parts.any(|part| {
                        // `{ schema, handle }` and `{ schema, handle() { .. } }` as well.
                        let key = tree.child(part, "key").or_else(|| tree.child(part, "name"));
                        CODE_KEYS.contains(&plain_key(tree.text(key.unwrap_or(part))))
                    });
                let around = At { file, node };
                if let Some(inner) = has_code.then(|| description_in(program, around)).flatten() {
                    // Where two objects hold it, neither is the only code.
                    let known = found.entry(inner).or_insert(Some(around));
                    *known = known.filter(|known| *known == around);
                }
            }
        }
        let found = found.into_iter();
        Nested(found.filter_map(|(at, by)| Some((by?, at))).collect())
    }

    /// The description in the object at `around`.
    pub(super) fn inside(&self, around: At) -> Option<At> {
        self.0.get(&around).copied()
    }
}

/// The only description in the object at `around`, which has none itself.
fn description_in(program: &Program<'_>, around: At) -> Option<At> {
    let outer = members(program, around);
    let is_flat = outer.get("description").is_some() || outer.get("type").is_some();
    if is_flat || code_of(program, &outer).is_none() {
        return None;
    }
    let mut inner = outer.list.iter().filter_map(|(_, at)| {
        let inner = object(program, *at)?;
        let parts = members(program, inner);
        let is_told = parts.get("name").is_some() && parts.get("description").is_some();
        let is_alone = is_told && code_of(program, &parts).is_none();
        (is_alone && schema(program, &parts).is_some()).then_some(inner)
    });
    inner.next().filter(|_| inner.next().is_none())
}
