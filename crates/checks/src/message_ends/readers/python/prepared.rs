//! `view = get_view(message["view"])` in front of the branches: it only prepares what they need,
//! and handles no message by itself.

use super::callers::In;
use super::kinds::{names_of_case, Told};
use super::*;
use crate::message_ends::fields::kinds::is_on_the_way;
use crate::message_ends::fields::Path;

const FUNCTIONS: &[&str] = &["function_definition", "lambda"];

impl<'t> Walk<'t> {
    /// The fields that are only read for a name that nothing but the branches use.
    pub(super) fn prepared(&self, told: &Told<'t>, key: &str) -> HashSet<Path> {
        let mut found: HashSet<Path> = HashSet::new();
        let mut not: HashSet<Path> = HashSet::new();
        let mut whole: Vec<Path> = Vec::new();
        for at in Self::files_of(told) {
            let file = &self.files[at];
            let parts = file.nodes.iter().filter_map(|node| {
                let is_one = matches!(
                    node.kind(),
                    "identifier" | "subscript" | "call" | "attribute"
                );
                let path = is_one.then(|| self.path_of(told, (at, *node))).flatten()?;
                (path.value == 0).then_some((*node, path))
            });
            let parts: Vec<(Node<'t>, Path)> = parts.collect();
            let names = file.nodes.iter().filter(|node| {
                let is_one = matches!(
                    node.kind(),
                    "identifier" | "subscript" | "call" | "attribute"
                );
                is_one && self.key_at(told, (at, **node)).as_deref() == Some(key)
            });
            let names: Vec<Node<'t>> = names.copied().collect();
            let own: Vec<_> = names.iter().map(|n| file.above(*n, FUNCTIONS)).collect();
            for (node, path) in parts {
                let is_here = own.contains(&file.above(node, FUNCTIONS));
                if !is_here || is_in_a_branch(file, node, &names) {
                    continue;
                }
                let up = file.up(node);
                if up.is_some_and(|up| up.kind() == "argument_list") {
                    whole.push(path.clone());
                }
                if path.fields.is_empty() || is_on_the_way(&path, key) {
                    continue;
                }
                match self.is_prepared((at, node), &names) {
                    true => found.insert(path),
                    false => not.insert(path),
                };
            }
        }
        found.retain(|path| {
            let holds = |of: &Path| of != path && path.fields.starts_with(&of.fields);
            !not.contains(path) && !whole.iter().any(holds)
        });
        found
    }

    /// `view = get_view(message["view"])` with a `view` that only the branches use.
    fn is_prepared(&self, (at, node): In<'t>, names: &[Node<'t>]) -> bool {
        let file = &self.files[at];
        let set = file.above(node, &["assignment", "block", "module"]);
        let set = set.filter(|set| set.kind() == "assignment");
        let name = set.and_then(|set| set.child_by_field_name("left"));
        let Some(name) = name.filter(|name| name.kind() == "identifier") else {
            return false;
        };
        let of = file.text(name);
        let scope = file.scopes.around(name, of);
        let places = file.names.get(of).into_iter().flatten();
        let places = places.filter(|place| {
            **place != name && file.is_name(**place) && file.scopes.around(**place, of) == scope
        });
        let mut places = places.peekable();
        scope.is_some()
            && places.peek().is_some()
            && places.all(|place| is_in_a_branch(file, *place, names) || is_guard(file, *place))
    }
}

/// Whether the name of the message decides that this runs: a `case`, or `if kind == "paid":`.
fn is_in_a_branch<'t>(file: &File<'t>, node: Node<'t>, names: &[Node<'t>]) -> bool {
    let has_name = |part: Option<Node<'t>>| {
        part.is_some_and(|part| {
            let holds = |n: &Node<'t>| {
                part.start_byte() <= n.start_byte() && n.end_byte() <= part.end_byte()
            };
            names.iter().any(holds)
        })
    };
    let mut at = node;
    while let Some(up) = file.up(at) {
        let field = |name: &str| up.child_by_field_name(name);
        match up.kind() {
            "function_definition" | "lambda" => return false,
            "case_clause" if field("consequence") == Some(at) => {
                let whole = file.above(up, &["match_statement"]);
                let is_other = names_of_case(up).is_empty();
                if !is_other && has_name(whole.and_then(|w| w.child_by_field_name("subject"))) {
                    return true;
                }
            }
            "if_statement" | "elif_clause" if field("consequence") == Some(at) => {
                let asks = field("condition");
                let text = asks.map_or("", |asks| file.text(asks));
                let is_not = text.contains("!=") || text.contains("not ");
                if !is_not && has_name(asks) {
                    return true;
                }
            }
            _ => {}
        }
        at = up;
    }
    false
}

/// `if view is None: return`
fn is_guard<'t>(file: &File<'t>, node: Node<'t>) -> bool {
    let mut at = node;
    while let Some(up) = file.up(at) {
        match up.kind() {
            "not_operator" | "comparison_operator" | "parenthesized_expression" => at = up,
            "if_statement" => {
                let leaves = up.child_by_field_name("consequence");
                let leaves = leaves.map_or("", |leaves| file.text(leaves).trim());
                let is_asked = up.child_by_field_name("condition") == Some(at);
                return is_asked && matches!(leaves, "return" | "continue" | "break");
            }
            _ => return false,
        }
    }
    false
}
