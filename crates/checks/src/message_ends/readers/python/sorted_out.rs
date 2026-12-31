//! Helpers that look at a message before they send it: `if not order.get("text"): return`. What
//! one caller gives may never be sent then, or under another name.

use super::changes::Runs;
use super::*;

impl<'t> Walk<'t> {
    /// Whether the function around asks for something of what it gives on, in front of it.
    pub(super) fn is_looked_at(&self, at: usize, given: Node<'t>) -> bool {
        let file = &self.files[at];
        let Some(function) = file.above(given, &["function_definition"]) else {
            return false;
        };
        let parameters = function.child_by_field_name("parameters");
        let parameters = parameters.map_or(Vec::new(), named_children);
        let is_param = |node: &Node<'t>| {
            let name = file.text(*node);
            let mut all = parameters.iter();
            node.kind() == "identifier"
                && all.any(|p| file.name_of_parameter(*p) == Some(name))
                && file.scopes.around(*node, name) == Some(function)
        };
        let name = file.text(given);
        let conditions = descendants(function).into_iter();
        let conditions = conditions.filter_map(|node| match node.kind() {
            "if_statement" | "elif_clause" | "while_statement" => {
                node.child_by_field_name("condition")
            }
            "match_statement" => node.child_by_field_name("subject"),
            "conditional_expression" => named_children(node).get(1).copied(),
            _ => None,
        });
        let mut conditions = conditions.filter(|one| one.start_byte() < given.start_byte());
        conditions.any(|condition| {
            let mut all = descendants(condition).into_iter().chain([condition]);
            all.any(|node| is_param(&node) && self.decides(file, node, name))
        })
    }

    /// `order.text`, `order["text"]`, `"text" in order`, and `kind == "paid"` of any parameter.
    fn decides(&self, file: &File<'t>, node: Node<'t>, name: &str) -> bool {
        let Some(up) = file.up(node) else {
            return false;
        };
        let is_of_a_part = match up.kind() {
            "attribute" => up.child_by_field_name("object") == Some(node),
            "subscript" => up.child_by_field_name("value") == Some(node),
            "comparison_operator" => {
                named_children(up).first() != Some(&node) && file.text(up).contains(" in ")
            }
            _ => false,
        };
        let is_compared = match up.kind() {
            "comparison_operator" => {
                let sides = named_children(up).into_iter();
                let mut sides = sides.filter(|side| *side != node);
                sides.any(|side| matches!(side.kind(), "string" | "tuple" | "list" | "set"))
            }
            "match_statement" => true,
            _ => false,
        };
        is_compared || is_of_a_part && file.text(node) == name
    }

    /// Whether the name gets another value in its function before it is used there.
    pub(super) fn is_set_before(&self, at: usize, used: Node<'t>) -> bool {
        let file = &self.files[at];
        let name = file.text(used);
        let scope = file.scopes.around(used, name);
        let places = file.names.get(name).into_iter().flatten();
        let mut set = places.filter(|place| {
            file.scopes.around(**place, name) == scope
                && file.up(**place).is_some_and(|up| {
                    // `clean(m)` of `m = clean(m)` gets the one before.
                    let is_in_it = up.kind() == "assignment"
                        && up.start_byte() <= used.start_byte()
                        && used.end_byte() <= up.end_byte()
                        && file
                            .above(up, &["for_statement", "while_statement"])
                            .is_none();
                    !is_in_it
                        && matches!(
                            up.kind(),
                            "assignment" | "named_expression" | "for_statement"
                        )
                        && [
                            up.child_by_field_name("left"),
                            up.child_by_field_name("name"),
                        ]
                        .contains(&Some(**place))
                })
        });
        set.any(|place| self.runs(at, *place, used) != Runs::After)
    }
}
