//! A tool of the package `ai` that is written in two halves: `const MOOR = tool({ description,
//! inputSchema })`, and elsewhere `moor: tool({ ...MOOR, execute })`.

use std::collections::HashMap;

use super::makers::{given_back, made, Code, Schema};
use super::sets::Sets;
use crate::client_server::syntax::{At, Program, Value};

/// The calls that make a first half, each with those that put the code to it.
pub(super) struct Halves(HashMap<At, Vec<At>>);

impl Halves {
    pub(super) fn new(program: &Program<'_>) -> Self {
        let mut found: HashMap<At, Vec<At>> = HashMap::new();
        for (file, module) in program.files() {
            let tree = &module.tree;
            for node in tree.subtree(tree.root()) {
                if !tree.is(node, "spread_element") {
                    continue;
                }
                let from = tree.children(node).next().map(|node| At { file, node });
                let Some(from) = from.filter(|from| given_back(program, *from).is_some()) else {
                    continue;
                };
                let arguments = tree.parent(tree.parent(node));
                let whole = At {
                    file,
                    node: tree.parent(arguments),
                };
                if let (true, Value::Code(half)) =
                    (tree.is(arguments, "arguments"), program.value(from))
                {
                    found.entry(half).or_default().push(whole);
                }
            }
        }
        Halves(found)
    }

    /// Whether the tool made at `half` is told to a model only as the one that has its code, or
    /// beside it under the same name.
    pub(super) fn has_other(&self, program: &Program<'_>, sets: &Sets<'_, '_>, half: At) -> bool {
        let schema = |call| match made(program, call).map(|made| (made.schema, made.code)) {
            Some((Schema::At(at), code)) => Some((at, matches!(code, Code::At(..)))),
            _ => None,
        };
        let Some((own, false)) = schema(half) else {
            return false;
        };
        let names = sets.names_and_variables(half).0;
        self.0.get(&half).is_some_and(|others| {
            let others = others.iter().filter(|o| schema(**o) == Some((own, true)));
            let known: Vec<String> = others.flat_map(|other| sets.names(*other)).collect();
            !known.is_empty() && names.iter().all(|name| known.contains(name))
        })
    }
}
