//! The rows of a list that a loop writes one by one: `for (const line of lines) insert(line)`.

use super::listed;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};

/// The list whose items a loop gives the name at `at`, with whether each of them surely reaches
/// that place.
pub(super) fn of(program: &Program<'_>, at: At) -> Option<(At, bool)> {
    let module = program.module(at.file)?;
    let (list, path) = listed::in_a_loop(module, at)?;
    let around = module.tree.parent(list.node);
    path.is_empty()
        .then(|| (list, each_comes(module, at.node, around)))
}

/// Whether nothing between the loop `around` and `node` skips an item: no condition stands around
/// it, and no `if` that may leave stands before it.
fn each_comes(module: &Module<'_>, node: NodeId, around: NodeId) -> bool {
    let tree = &module.tree;
    let mut inside = node;
    while tree.parent(inside) != around {
        let at = tree.parent(inside);
        if at == inside {
            return false;
        }
        let is_choice = matches!(
            tree.kind(at),
            "if_statement"
                | "ternary_expression"
                | "binary_expression"
                | "switch_statement"
                | "catch_clause"
                | "for_statement"
                | "for_in_statement"
                | "while_statement"
                | "do_statement"
        );
        let is_block = tree.is(at, "statement_block");
        let may_leave = is_block && {
            let mut before = tree.children(at).take_while(|one| *one != inside);
            before.any(|one| {
                !matches!(
                    tree.kind(one),
                    "lexical_declaration" | "expression_statement"
                )
            })
        };
        if is_choice || may_leave || is_function(tree.kind(at)) {
            return false;
        }
        inside = at;
    }
    true
}
