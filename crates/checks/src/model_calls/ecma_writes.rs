//! JavaScript and TypeScript: the writes into a name's keys (`CONFIG.model = ...`,
//! `CONFIG["models"] = ...`, `delete CONFIG.model`, `Object.assign(CONFIG, ...)`). A `const`
//! object can still be changed this way, so a key the file writes is never read as settled.

use tree_sitter::Node;

use super::ecma::unwrap;
use super::ecma_values::string_content;
use crate::extract::ecma_walk::{named_children, text};

/// A write into `base` at `keys` (`None`: a key the code computes, which can be any key).
pub(super) struct MemberWrite<'t> {
    pub(super) base: Node<'t>,
    pub(super) keys: Vec<Option<String>>,
}

/// The calls that change the keys of the object passed first.
const OBJECT_WRITERS: &[&str] = &[
    "Object.assign",
    "Object.defineProperty",
    "Object.defineProperties",
    "Reflect.set",
    "Reflect.defineProperty",
    "Reflect.deleteProperty",
];

/// The writes into a name's keys at `node`: an assignment, an update (`++`) or a `delete` whose
/// target is `BASE.key` or `BASE["key"]`, and the [`OBJECT_WRITERS`].
pub(super) fn record_member_writes<'t>(
    node: Node<'t>,
    source: &str,
    into: &mut Vec<MemberWrite<'t>>,
) {
    let target = match node.kind() {
        "assignment_expression" | "augmented_assignment_expression" => {
            node.child_by_field_name("left")
        }
        "update_expression" => node.child_by_field_name("argument"),
        "unary_expression"
            if node
                .child_by_field_name("operator")
                .is_some_and(|o| text(o, source) == "delete") =>
        {
            node.child_by_field_name("argument")
        }
        "call_expression" => {
            let writes = node.child_by_field_name("function").is_some_and(|callee| {
                let callee: String = text(callee, source).split_whitespace().collect();
                OBJECT_WRITERS.contains(&callee.as_str())
            });
            let first = node
                .child_by_field_name("arguments")
                .and_then(|a| named_children(a).into_iter().next());
            if let (true, Some((base, mut keys))) =
                (writes, first.and_then(|a| member_path(a, source)))
            {
                keys.push(None);
                into.push(MemberWrite { base, keys });
            }
            return;
        }
        _ => return,
    };
    if let Some((base, keys)) = target.and_then(|t| member_path(t, source)) {
        if !keys.is_empty() {
            into.push(MemberWrite { base, keys });
        }
    }
}

/// `BASE.a["b"]` as its base name and its keys, outermost first; a subscript the code computes
/// is `None`.
fn member_path<'t>(node: Node<'t>, source: &str) -> Option<(Node<'t>, Vec<Option<String>>)> {
    let mut keys = Vec::new();
    let mut current = unwrap(node);
    loop {
        match current.kind() {
            "member_expression" => {
                keys.push(Some(
                    text(current.child_by_field_name("property")?, source).to_string(),
                ));
                current = unwrap(current.child_by_field_name("object")?);
            }
            "subscript_expression" => {
                let index = current.child_by_field_name("index")?;
                keys.push(
                    (index.kind() == "string").then(|| string_content(index, source).to_string()),
                );
                current = unwrap(current.child_by_field_name("object")?);
            }
            "identifier" => break,
            _ => return None,
        }
    }
    keys.reverse();
    Some((current, keys))
}
