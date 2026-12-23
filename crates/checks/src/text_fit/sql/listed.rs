//! Is a value checked against a list before it is joined? Only a check that stops counts.

use tree_sitter::Node;

use super::super::{collect, last_part, named_children};
use super::{Scope, DEPTH};

impl<'a> Scope<'a, '_> {
    /// Whether `place` is reached only when `piece` stands on a list: `if column not in ALLOWED:
    /// raise`, `if (!ALLOWED.includes(column)) throw`, or the place inside `if column in ALLOWED:`.
    pub(super) fn is_list_checked(&self, piece: Node<'a>, place: Node<'a>) -> bool {
        let name = self.file.text(piece);
        let here = self.functions_around(place).first().map(|n| n.id());
        collect(self.root, &|n| n.kind() == "if_statement")
            .into_iter()
            .filter(|test| self.functions_around(*test).first().map(|n| n.id()) == here)
            .any(|test| {
                let Some(condition) = test.child_by_field_name("condition") else {
                    return false;
                };
                let Some(then) = test.child_by_field_name("consequence") else {
                    return false;
                };
                let inside = |n: Node<'a>| {
                    n.start_byte() <= place.start_byte() && place.end_byte() <= n.end_byte()
                };
                let holds = if inside(then) {
                    self.says_listed(condition, name, true)
                } else {
                    test.end_byte() <= place.start_byte()
                        && test.parent().is_some_and(inside)
                        && self.says_listed(condition, name, false)
                        && self.always_leaves(then)
                };
                holds && !self.is_assigned_between(name, condition.end_byte(), place.start_byte())
            })
    }

    /// Whether `condition` can only be true with `name` on a list (`listed`), or is always true
    /// with it on none.
    fn says_listed(&self, condition: Node<'a>, name: &str, listed: bool) -> bool {
        let side = |n: Option<Node<'a>>| n.is_some_and(|n| self.says_listed(n, name, listed));
        let left = condition.child_by_field_name("left");
        let right = condition.child_by_field_name("right");
        let is_own = |list: Node<'a>| self.is_own_list(list);
        match condition.kind() {
            "parenthesized_expression" => side(condition.named_child(0)),
            // `a and b` holds what each says; `a or b` is true as soon as one is.
            "boolean_operator" | "binary_expression"
                if matches!(
                    self.field(condition, "operator"),
                    "and" | "or" | "&&" | "||"
                ) =>
            {
                let both = matches!(self.field(condition, "operator"), "and" | "&&");
                both == listed && (side(left) || side(right))
            }
            "comparison_operator" => {
                let parts = named_children(condition);
                let wanted = if listed { "in" } else { "not in" };
                parts.len() == 2
                    && self.file.text(parts[0]) == name
                    && self
                        .file
                        .source
                        .get(parts[0].end_byte()..parts[1].start_byte())
                        .is_some_and(|op| op.trim() == wanted)
                    && is_own(parts[1])
            }
            "unary_expression" if !listed && self.field(condition, "operator") == "!" => condition
                .child_by_field_name("argument")
                .is_some_and(|n| self.says_listed(n, name, true)),
            "call_expression" if listed => {
                let function = condition.child_by_field_name("function");
                let list = function.and_then(|f| f.child_by_field_name("object"));
                let method = last_part(self.field(condition, "function"));
                matches!(method, "includes" | "has")
                    && self
                        .call_values(condition)
                        .first()
                        .is_some_and(|a| self.file.text(*a) == name)
                    && list.is_some_and(is_own)
            }
            _ => false,
        }
    }

    /// A list that is written in the file whole, or under a name that the file only imports or
    /// uses. One that is made of anything else may hold what the sender of a request wants.
    fn is_own_list(&self, list: Node<'a>) -> bool {
        const LISTS: &[&str] = &["array", "list", "tuple", "set", "object", "dictionary"];
        let is_written = |n: Node<'a>| {
            // `const { COLS } = require('./columns')`: an import, too.
            if self.field(n, "function") == "require" {
                return true;
            }
            let entries = if n.kind() == "new_expression" && self.field(n, "constructor") == "Set" {
                self.call_values(n).first().copied()
            } else {
                Some(n)
            };
            entries.is_some_and(|e| LISTS.contains(&e.kind()) && self.is_safe(e, DEPTH))
        };
        if list.kind() != "identifier" {
            return is_written(list);
        }
        let name = self.file.text(list);
        match self.values_of(name) {
            Some(values) => values.into_iter().all(is_written),
            None => self.is_only_imported(name),
        }
    }

    /// Whether the last statement of a branch leaves the function or the loop.
    fn always_leaves(&self, branch: Node<'a>) -> bool {
        const LEAVES: &[&str] = &[
            "return_statement",
            "throw_statement",
            "raise_statement",
            "continue_statement",
        ];
        LEAVES.contains(&branch.kind())
            || matches!(branch.kind(), "statement_block" | "block")
                && named_children(branch)
                    .last()
                    .is_some_and(|n| LEAVES.contains(&n.kind()))
    }

    fn is_assigned_between(&self, name: &str, from: usize, to: usize) -> bool {
        !collect(self.root, &|n| {
            from <= n.start_byte()
                && n.end_byte() <= to
                && matches!(
                    n.kind(),
                    "assignment"
                        | "assignment_expression"
                        | "augmented_assignment"
                        | "augmented_assignment_expression"
                )
                && self
                    .field(n, "left")
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .any(|w| w == name)
        })
        .is_empty()
    }
}
