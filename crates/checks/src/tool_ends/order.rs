//! Whether one place of a file has run by the time another does, read from how the two stand in the
//! code. Of use for a field the code writes itself: only what is read after that is the code's own.
//!
//! The same for both languages: their trees differ in a few names of kinds.

use crate::client_server::syntax::tree::{NodeId, Syntax};

/// Whether a place has run before another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Before {
    Never,
    /// Only on some ways, or the code does not show it.
    Maybe,
    Always,
}

/// A place that asks what has run before it. What it is inside of is looked up once.
pub(super) struct Reached<'t, 's> {
    tree: &'t Syntax<'s>,
    place: NodeId,
    /// The loops around the place, up to where the name in question is declared.
    loops: Vec<NodeId>,
    /// The functions around it up to there that run when somebody calls them.
    functions: Vec<NodeId>,
}

impl<'t, 's> Reached<'t, 's> {
    /// `scope`: where the name in question is declared.
    pub(super) fn new(tree: &'t Syntax<'s>, place: NodeId, scope: NodeId) -> Self {
        let mut found = Reached {
            tree,
            place,
            loops: Vec::new(),
            functions: Vec::new(),
        };
        let mut node = place;
        while node != scope && node != tree.root() {
            let up = tree.parent(node);
            if is_loop(tree.kind(up)) && up != scope {
                found.loops.push(up);
            }
            if is_function(tree.kind(node)) && !is_inline(tree, node) {
                found.functions.push(node);
            }
            node = up;
        }
        found
    }

    /// Whether `write` has run when the place does. `renews`: where the name gets a new value, so
    /// that what an earlier round of a loop did to the old one is gone.
    pub(super) fn after(&self, write: NodeId, renews: &[NodeId]) -> Before {
        let tree = self.tree;
        let goes_round = |each: &NodeId| {
            tree.holds(*each, write)
                && !renews
                    .iter()
                    .any(|new| tree.holds(*each, *new) && self.in_order(*new) == Before::Always)
        };
        let in_order = self.in_order(write);
        if in_order == Before::Never && self.loops.iter().any(goes_round) {
            return Before::Maybe;
        }
        in_order
    }

    /// The same without a second round of any loop.
    fn in_order(&self, write: NodeId) -> Before {
        let tree = self.tree;
        if tree.holds(write, self.place) || tree.span(write).1 > tree.span(self.place).0 {
            // A function that is called later sees it.
            let is_later = |f: &NodeId| !tree.holds(*f, write);
            return match self.functions.iter().any(is_later) {
                true => Before::Maybe,
                false => Before::Never,
            };
        }
        let mut node = write;
        let mut found = Before::Always;
        loop {
            let up = tree.parent(node);
            let is_common = tree.holds(up, self.place);
            if up == node {
                return found;
            }
            if is_function(tree.kind(node)) && !is_inline(tree, node) {
                return Before::Maybe;
            }
            if is_common {
                return match tree.kind(up) {
                    // One branch or the other.
                    _ if is_branch(tree, node) => Before::Never,
                    "switch_body" if found == Before::Always => Before::Maybe,
                    // What stands in `try` may have stopped before the write.
                    "try_statement" if self.is_in_case_of_need(up) => Before::Maybe,
                    _ => found,
                };
            }
            if runs_sometimes(tree, node) {
                found = Before::Maybe;
            }
            if is_block(tree.kind(up)) && self.is_left_out(up) {
                // What fails after the write gets there all the same.
                return match self.catches(up) {
                    true => Before::Maybe,
                    false => Before::Never,
                };
            }
            node = up;
        }
    }

    /// Whether the place stands in the part of a `try` that runs when something fails, or always.
    fn is_in_case_of_need(&self, tries: NodeId) -> bool {
        let tree = self.tree;
        let mut parts = tree.children(tries);
        parts.any(|part| {
            tree.holds(part, self.place)
                && matches!(
                    tree.kind(part),
                    "catch_clause" | "except_clause" | "finally_clause"
                )
        })
    }

    /// Whether the place stands where a `try` around `block` goes when something fails.
    fn catches(&self, block: NodeId) -> bool {
        let tree = self.tree;
        let mut node = block;
        while node != tree.root() && !tree.holds(node, self.place) {
            node = tree.parent(node);
        }
        tree.is(node, "try_statement") && self.is_in_case_of_need(node)
    }

    /// Whether the code that follows a block, at the place, never runs after it: the block always
    /// leaves.
    fn is_left_out(&self, block: NodeId) -> bool {
        let tree = self.tree;
        let Some(last) = tree.children(block).last() else {
            return false;
        };
        let leaves_to = |is_it: fn(&str) -> bool| {
            let mut node = block;
            while node != tree.root() && !is_it(tree.kind(node)) {
                node = tree.parent(node);
            }
            tree.holds(node, self.place)
        };
        match tree.kind(last) {
            "return_statement" | "throw_statement" | "raise_statement" => true,
            "continue_statement" => leaves_to(is_loop),
            "break_statement" => leaves_to(|kind| is_loop(kind) || kind == "switch_statement"),
            _ => false,
        }
    }
}

/// Whether a write runs whenever the function `around` does.
pub(super) fn runs_always(tree: &Syntax<'_>, write: NodeId, around: NodeId) -> bool {
    let mut node = write;
    while node != around && node != tree.root() {
        if runs_sometimes(tree, node) || is_function(tree.kind(node)) {
            return false;
        }
        node = tree.parent(node);
    }
    true
}

/// Whether `node` runs only on some of the ways through what stands around it.
fn runs_sometimes(tree: &Syntax<'_>, node: NodeId) -> bool {
    let up = tree.parent(node);
    if is_branch(tree, node) {
        return true;
    }
    match tree.kind(node) {
        "switch_case" | "switch_default" | "catch_clause" | "except_clause" => return true,
        // Under a loop or a `try` as well.
        "else_clause" => return !tree.is(up, "if_statement"),
        kind if is_function(kind) => return true,
        _ => {}
    }
    match tree.kind(up) {
        "for_statement" | "for_in_statement" | "while_statement" => tree.field(node) == "body",
        "binary_expression" | "boolean_operator" => {
            let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
            tree.field(node) == "right" && matches!(operator, "&&" | "||" | "??" | "and" | "or")
        }
        _ => false,
    }
}

/// Whether `node` is one of several ways of which one runs.
fn is_branch(tree: &Syntax<'_>, node: NodeId) -> bool {
    let up = tree.parent(node);
    match tree.kind(up) {
        "if_statement" => {
            matches!(tree.field(node), "consequence" | "alternative")
                || matches!(tree.kind(node), "elif_clause" | "else_clause")
        }
        "ternary_expression" => tree.field(node) != "condition",
        // `then if condition else other`.
        "conditional_expression" => tree.children(up).nth(1) != Some(node),
        _ => tree.is(node, "case_clause"),
    }
}

fn is_loop(kind: &str) -> bool {
    matches!(
        kind,
        "for_statement" | "for_in_statement" | "while_statement" | "do_statement"
    )
}

fn is_block(kind: &str) -> bool {
    matches!(
        kind,
        "statement_block" | "switch_case" | "switch_default" | "block"
    )
}

fn is_function(kind: &str) -> bool {
    crate::client_server::syntax::module::is_function(kind)
        || crate::extract::python_program::is_function(kind)
}

/// Whether a function is written as the argument of a call: it runs where it stands.
fn is_inline(tree: &Syntax<'_>, function: NodeId) -> bool {
    let up = tree.parent(function);
    matches!(tree.kind(up), "arguments" | "argument_list")
        || (tree.is(up, "keyword_argument") && tree.is(tree.parent(up), "argument_list"))
}
