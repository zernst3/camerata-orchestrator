//! What is left of a row when some names are taken out of it: `const { id, ...rest } = row`.

use std::collections::BTreeSet;

use crate::client_server::syntax::module::Binding;
use crate::client_server::syntax::{plain_key, At, Program};

/// What the pattern takes its names from.
pub(super) enum From {
    Value(At),
    /// The type of a parameter.
    Type(At),
}

/// What the name at `name` is left over from, and the names that it does not have.
pub(super) fn of(program: &Program<'_>, name: At) -> Option<(From, BTreeSet<String>)> {
    let module = program.module(name.file)?;
    let tree = &module.tree;
    let text = tree.text(name.node);
    if !matches!(module.binding(text, name.node), Some(Binding::Other)) {
        return None;
    }
    let mut around = module.function_of(name.node);
    let root = tree.root();
    // The nearest function that says the name says it once.
    let rest = loop {
        let scope = around.unwrap_or(root);
        let mut all = tree.subtree(scope).filter(|node| {
            tree.is(*node, "rest_pattern")
                && tree
                    .children(*node)
                    .next()
                    .is_some_and(|n| tree.text(n) == text)
        });
        match (all.next(), all.next()) {
            (Some(rest), None) => break rest,
            (Some(_), Some(_)) => return None,
            (None, _) if scope == root => return None,
            (None, _) => around = module.function_of(scope),
        }
    };
    let pattern = tree.parent(rest);
    if !tree.is(pattern, "object_pattern") {
        return None;
    }
    let mut taken = BTreeSet::new();
    for one in tree.children(pattern).filter(|one| *one != rest) {
        let one = match tree.kind(one) {
            "object_assignment_pattern" => tree.child(one, "left")?,
            _ => one,
        };
        let key = tree.child(one, "key").unwrap_or(one);
        if tree.is(key, "computed_property_name") {
            return None;
        }
        taken.insert(plain_key(tree.text(key)).to_string());
    }
    let here = |node| At { node, ..name };
    let holder = tree.parent(pattern);
    let from = match tree.kind(holder) {
        "variable_declarator" => From::Value(here(tree.child(holder, "value")?)),
        "required_parameter" | "optional_parameter" => {
            From::Type(here(tree.child(holder, "type")?))
        }
        _ => return None,
    };
    Some((from, taken))
}
