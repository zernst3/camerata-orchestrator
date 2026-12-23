//! A field that is read before the code asks whether the answer is good: `log(data.message)` and
//! then `if (!res.ok) return`. It is read from the good answer and from an error alike, so it is
//! no proof that the good one has it, and the list of fields is open.

use super::{Asking, Branch, EITHER, UNSURE};
use crate::client_server::app::answer::Reads;
use crate::client_server::app::library::Answer;
use crate::client_server::limits::{MAX_FOLLOW, MAX_USES};
use crate::client_server::syntax::tree::NodeId;

impl Reads<'_, '_> {
    /// Whether the code asks about the response only after one of the reads in `early`. Each
    /// entry holds the places one field is read at, all of them with no check before.
    pub(in crate::client_server::app::answer) fn reads_too_early(&self) -> bool {
        if self.early.is_empty() {
            return false;
        }
        let Some(last) = self.last_check() else {
            return false;
        };
        let tree = &self.module.tree;
        self.early
            .iter()
            .any(|places| places.iter().all(|place| tree.span(*place).0 < last))
    }

    /// Where the last question about the response stands in the function around the call.
    fn last_check(&self) -> Option<usize> {
        let tree = &self.module.tree;
        let around = self.home.unwrap_or(tree.root());
        let after = tree.span(self.call.node).1;
        let mut left = MAX_USES;
        let mut last = None;
        for node in tree.subtree(around) {
            let condition = match tree.kind(node) {
                "if_statement" | "ternary_expression" | "while_statement" | "do_statement" => {
                    tree.child(node, "condition")
                }
                "switch_statement" => tree.child(node, "value"),
                "binary_expression" => tree
                    .child(node, "operator")
                    .filter(|o| matches!(tree.text(*o), "&&" | "||"))
                    .and_then(|_| tree.child(node, "left")),
                _ => None,
            };
            let Some(condition) = condition.filter(|c| tree.span(*c).1 > after) else {
                continue;
            };
            left -= 1;
            if left == 0 {
                // More questions than are looked at: one of them may be the last.
                return Some(usize::MAX);
            }
            if self.is_check(condition) {
                last = last.max(Some(tree.span(condition).1));
            }
        }
        last
    }

    /// Whether a condition tells a good answer from an error, or asks something about the
    /// response that is not read. The errors of a hook do not come in place of the data.
    fn is_check(&self, condition: NodeId) -> bool {
        let mut asking = Asking {
            reads: self,
            field: None,
            checked: false,
            steps: MAX_USES,
        };
        let when = asking.asks(condition, MAX_FOLLOW);
        if when == EITHER {
            return false;
        }
        if when.0 == Branch::Error || when.1 == Branch::Error {
            return true;
        }
        let tree = &self.module.tree;
        let is_whole = self
            .seen
            .iter()
            .any(|(_, answer)| *answer == Answer::Response);
        when == UNSURE
            && is_whole
            && tree
                .subtree(condition)
                .any(|n| tree.is(n, "identifier") && asking.is_response(n, MAX_FOLLOW))
    }
}
