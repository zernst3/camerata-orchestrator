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

    /// Whether one of `writes` has run by the time the place does, whichever way leads there, and
    /// none of `undone` after it.
    pub(super) fn after_one_of(&self, writes: &[NodeId], undone: &[NodeId]) -> bool {
        let tree = self.tree;
        let ways = Ways {
            tree,
            writes,
            undone,
            place: Some(self.place),
        };
        writes.iter().any(|write| {
            // What stands beside the way to the place and holds the write.
            let mut node = *write;
            while !tree.holds(tree.parent(node), self.place) {
                if is_function(tree.kind(node)) && !is_inline(tree, node) {
                    return false;
                }
                node = tree.parent(node);
            }
            let around = tree.kind(tree.parent(node));
            let is_before = tree.span(node).1 <= tree.span(self.place).0;
            let is_on_the_way = !is_branch(tree, node)
                && !is_function(tree.kind(node))
                && !matches!(around, "try_statement" | "switch_body");
            let is_undone = undone.iter().any(|new| {
                *new > node
                    && *new < self.place
                    && !tree.holds(node, *new)
                    && !tree.holds(*new, self.place)
            });
            is_before && is_on_the_way && !is_undone && ways.all_write(node)
        })
    }

    /// Whether both stand in one statement and in none of the blocks it holds, where the order in
    /// the text says little: `berth.split() if berth else []`.
    pub(super) fn is_in_one_statement(&self, other: NodeId) -> bool {
        let tree = self.tree;
        let mut node = other;
        while !tree.holds(node, self.place) {
            node = tree.parent(node);
        }
        let kind = tree.kind(node);
        !is_block(kind) && !is_function(kind) && !kind.ends_with("_statement")
    }

    /// The same as `after` without a second round of any loop.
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
        let last = tree.children(block).last();
        last.is_some_and(|last| leaves(tree, last, Some(self.place)))
    }
}

/// Whether a statement ends the way that would lead to `place`, or to the end of the function when
/// there is no place.
fn leaves(tree: &Syntax<'_>, statement: NodeId, place: Option<NodeId>) -> bool {
    let from = |is_it: fn(&str) -> bool| {
        let around = around(tree, statement, is_it);
        place.is_some_and(|place| tree.holds(around, place))
    };
    match tree.kind(statement) {
        "throw_statement" | "raise_statement" => true,
        "return_statement" => place.is_some(),
        "continue_statement" => from(is_loop),
        "break_statement" => from(ends_with_break),
        "expression_statement" => tree.children(statement).any(|n| ends_the_program(tree, n)),
        _ => false,
    }
}

/// `process.exit(1)`, `sys.exit("no user")`.
fn ends_the_program(tree: &Syntax<'_>, call: NodeId) -> bool {
    let called = tree.child(call, "function").map(|f| tree.text(f));
    matches!(called, Some("process.exit" | "sys.exit" | "os._exit"))
        && matches!(tree.kind(call), "call_expression" | "call")
}

/// Whether a pattern of `match` fits everything: `_`, or a name that takes the value. A name with a
/// dot in it is a constant.
fn takes_all(pattern: &str) -> bool {
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    pattern.chars().all(is_name)
        && !pattern.starts_with(|c: char| c.is_ascii_digit())
        && !matches!(pattern, "None" | "True" | "False")
}

fn ends_with_break(kind: &str) -> bool {
    is_loop(kind) || kind == "switch_statement"
}

/// The nearest node around `node` that is one, or the root.
fn around(tree: &Syntax<'_>, node: NodeId, is_it: fn(&str) -> bool) -> NodeId {
    let mut node = node;
    while node != tree.root() && !is_it(tree.kind(node)) {
        node = tree.parent(node);
    }
    node
}

/// What became of the ways through some statements.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Each has written or has left.
    Written,
    /// One may have gone past the rest of the statements.
    Skipped,
    /// None has gone past them, and one may not have written.
    Open,
}

/// The ways through a piece of code that holds several writes of one key: `if` and `else` that both
/// set it, or of which one sets it and the other throws.
struct Ways<'t, 's, 'w> {
    tree: &'t Syntax<'s>,
    writes: &'w [NodeId],
    /// Where what was written is gone again.
    undone: &'w [NodeId],
    /// `None`: the end of the function.
    place: Option<NodeId>,
}

impl Ways<'_, '_, '_> {
    /// Whether every way through `node` writes, or never gets to the place.
    fn all_write(&self, node: NodeId) -> bool {
        let tree = self.tree;
        if self.writes.contains(&node) || leaves(tree, node, self.place) {
            return true;
        }
        let writes = |part: Option<NodeId>| part.is_some_and(|part| self.all_write(part));
        match tree.kind(node) {
            "statement_block" | "block" | "else_clause" | "elif_clause" | "catch_clause"
            | "except_clause" | "finally_clause" => self.in_turn(node) == Way::Written,
            "expression_statement" | "parenthesized_expression" | "with_statement" => {
                self.has_plain(node) || tree.children(node).any(|part| self.all_write(part))
            }
            "if_statement" => {
                let is_other = |n: &NodeId| matches!(tree.kind(*n), "elif_clause" | "else_clause");
                let others: Vec<NodeId> = tree.children(node).filter(is_other).collect();
                let has_else = others.last().is_some_and(|n| tree.is(*n, "else_clause"));
                self.has_plain(node)
                    || (has_else
                        && writes(tree.child(node, "consequence"))
                        && others.into_iter().all(|other| self.all_write(other)))
            }
            "ternary_expression" => {
                self.has_plain(node)
                    || (writes(tree.child(node, "consequence"))
                        && writes(tree.child(node, "alternative")))
            }
            // `then if condition else other`.
            "conditional_expression" => {
                let parts: Vec<NodeId> = tree.children(node).collect();
                writes(parts.first().copied()) && writes(parts.get(2).copied())
            }
            "switch_statement" => self.has_plain(node) || self.all_cases_write(node),
            "match_statement" => {
                let body = tree.child(node, "body").unwrap_or(node);
                let cases = tree.children(body).filter(|n| tree.is(*n, "case_clause"));
                let cases: Vec<NodeId> = cases.collect();
                let takes_all = |case: NodeId| {
                    let pattern = tree.child_of_kind(case, "case_pattern");
                    pattern.is_some_and(|pattern| {
                        // `case a, b:` and `case a,:` take only a list of that length, and
                        // `case a if b:` has a condition.
                        let rest = tree.between(tree.span(pattern).1, tree.span(case).1);
                        takes_all(tree.text(pattern)) && rest.trim_start().starts_with(':')
                    })
                };
                cases.last().is_some_and(|last| takes_all(*last))
                    && cases
                        .iter()
                        .all(|case| writes(tree.child(*case, "consequence")))
            }
            "try_statement" => {
                let is =
                    |kind: &'static str| tree.children(node).filter(move |n| tree.is(*n, kind));
                let mut handlers = is("catch_clause").chain(is("except_clause"));
                writes(is("finally_clause").next())
                    || (writes(tree.child(node, "body")) || writes(is("else_clause").next()))
                        && handlers.all(|handler| self.all_write(handler))
            }
            _ => self.has_plain(node),
        }
    }

    /// Whether a write stands in `node` that runs whenever it does.
    fn has_plain(&self, node: NodeId) -> bool {
        let tree = self.tree;
        let mut writes = self.writes.iter();
        writes.any(|write| tree.holds(node, *write) && runs_always(tree, *write, node))
    }

    /// The ways through the parts of `node`, which run one after the other.
    fn in_turn(&self, node: NodeId) -> Way {
        let mut found = Way::Open;
        for part in self.tree.children(node) {
            if self.all_write(part) {
                found = Way::Written;
            } else if self.undone.iter().any(|new| self.tree.holds(part, *new)) {
                found = Way::Open;
            }
            if found == Way::Open && self.may_skip(part) {
                return Way::Skipped;
            }
        }
        found
    }

    /// Whether the code in `part` may go past what follows it and still get to the place.
    fn may_skip(&self, part: NodeId) -> bool {
        let tree = self.tree;
        tree.subtree(part).any(|node| match tree.kind(node) {
            "return_statement" => self.place.is_none(),
            "break_statement" => {
                let ended = around(tree, node, ends_with_break);
                let has_label = tree.children(node).next().is_some();
                let is_inside = tree.holds(part, ended) && !has_label;
                !is_inside && !self.place.is_some_and(|place| tree.holds(ended, place))
            }
            _ => false,
        })
    }

    /// Whether each case of a `switch` writes, one of them for all other values. A case without
    /// `break` goes on in the next one.
    fn all_cases_write(&self, node: NodeId) -> bool {
        let tree = self.tree;
        let Some(body) = tree.child(node, "body") else {
            return false;
        };
        let cases: Vec<NodeId> = tree.children(body).collect();
        let mut goes_on = false;
        let mut written = true;
        for case in cases.iter().rev() {
            goes_on = match self.in_turn(*case) {
                Way::Written => true,
                Way::Skipped => false,
                Way::Open => goes_on,
            };
            written &= goes_on;
        }
        written && cases.iter().any(|case| tree.is(*case, "switch_default"))
    }
}

/// Whether every way through a function runs one of `writes` or throws.
pub(super) fn one_runs_always(tree: &Syntax<'_>, writes: &[NodeId], function: NodeId) -> bool {
    let ways = Ways {
        tree,
        writes,
        undone: &[],
        place: None,
    };
    let body = tree.child(function, "body");
    body.is_some_and(|body| ways.all_write(body))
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
