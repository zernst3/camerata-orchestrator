//! Code that hands the arguments back in its answer: `return { plan: { ...args } }`. Whoever gets
//! the answer has every field, so none of them is lost.

use super::roles::Roles;
use crate::client_server::syntax::{At, Program};

pub(super) fn answers_all(program: &Program<'_>, roles: &Roles<'_, '_>, function: At) -> bool {
    let Some(module) = program.module(function.file) else {
        return false;
    };
    let tree = &module.tree;
    let body = tree.child(function.node, "body");
    let mut open: Vec<_> = body
        .into_iter()
        .flat_map(|body| {
            let is_answer = |node| {
                tree.is(node, "return_statement") && module.function_of(node) == Some(function.node)
            };
            let answers = tree.subtree(body).filter(move |node| is_answer(*node));
            let given = answers.filter_map(|answer| tree.children(answer).next());
            let own = (!tree.is(body, "statement_block")).then_some(body);
            given.chain(own).collect::<Vec<_>>()
        })
        .collect();
    while let Some(node) = open.pop() {
        let node = module.bare(node);
        let role = roles.of(At { node, ..function });
        if role.is_some_and(|role| role.is_whole() && !role.is_a_call()) {
            return true;
        }
        match tree.kind(node) {
            "object" | "array" | "spread_element" => open.extend(tree.children(node)),
            "pair" => open.extend(tree.child(node, "value")),
            _ => {}
        }
    }
    false
}
