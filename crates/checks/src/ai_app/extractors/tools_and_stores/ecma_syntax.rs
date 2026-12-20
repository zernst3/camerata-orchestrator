//! [`Syntax`] for JavaScript and TypeScript.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use super::names::Names;
use super::syntax::{text, Arg, Member, Syntax};
use crate::ai_app::inventory::Scope;
use crate::extract::ecma_walk::{is_function_like, named_children, parse_path};
use crate::model_calls::table::SdkLang;

pub(super) struct Ecma;

/// Wrappers that keep the value inside them.
const WRAPPERS: &[&str] = &[
    "parenthesized_expression",
    "await_expression",
    "non_null_expression",
    "as_expression",
    "satisfies_expression",
    "type_assertion",
];

impl Syntax for Ecma {
    const LANG: SdkLang = SdkLang::Ecma;

    fn inner(mut node: Node<'_>) -> Node<'_> {
        while WRAPPERS.contains(&node.kind()) {
            match named_children(node).into_iter().find(|c| {
                !matches!(c.kind(), "type_annotation" | "type_identifier")
                    && !c.kind().ends_with("_type")
            }) {
                Some(child) => node = child,
                None => break,
            }
        }
        node
    }

    fn outer(mut node: Node<'_>) -> Node<'_> {
        while let Some(parent) = node.parent() {
            let keeps = WRAPPERS.contains(&parent.kind())
                && Self::inner(parent).id() == Self::inner(node).id();
            if !keeps {
                break;
            }
            node = parent;
        }
        node
    }

    fn member_of<'t>(node: Node<'t>, source: &'t str) -> Option<(Node<'t>, &'t str)> {
        let outer = Self::outer(node);
        let parent = outer.parent()?;
        if parent.kind() != "member_expression" {
            return None;
        }
        let object = parent.child_by_field_name("object")?;
        if object.id() != outer.id() {
            return None;
        }
        let property = parent.child_by_field_name("property")?;
        Some((parent, text(property, source)))
    }

    fn call_of(node: Node<'_>) -> Option<Node<'_>> {
        let outer = Self::outer(node);
        let parent = outer.parent()?;
        let field = match parent.kind() {
            "call_expression" => "function",
            "new_expression" => "constructor",
            _ => return None,
        };
        (parent.child_by_field_name(field)?.id() == outer.id()).then_some(parent)
    }

    fn is_call(node: Node<'_>) -> bool {
        matches!(node.kind(), "call_expression" | "new_expression")
    }

    fn callee(call: Node<'_>) -> Option<Node<'_>> {
        match call.kind() {
            "call_expression" => call.child_by_field_name("function"),
            "new_expression" => call.child_by_field_name("constructor"),
            _ => None,
        }
    }

    fn member_parts<'t>(node: Node<'t>, source: &'t str) -> Option<(Node<'t>, &'t str)> {
        if node.kind() != "member_expression" {
            return None;
        }
        let object = node.child_by_field_name("object")?;
        let property = node.child_by_field_name("property")?;
        if property.kind() != "property_identifier" {
            return None;
        }
        Some((object, text(property, source)))
    }

    fn args<'t>(call: Node<'t>, _source: &'t str) -> Vec<Arg<'t>> {
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return Vec::new();
        };
        named_children(arguments)
            .into_iter()
            .map(|a| {
                if a.kind() == "spread_element" {
                    Arg::Splat
                } else {
                    Arg::Positional(a)
                }
            })
            .collect()
    }

    fn string(node: Node<'_>, source: &str) -> Option<String> {
        let node = Self::inner(node);
        match node.kind() {
            "string" => {
                let raw = text(node, source);
                (raw.len() >= 2).then(|| raw[1..raw.len() - 1].to_string())
            }
            "template_string" => {
                if named_children(node)
                    .iter()
                    .any(|c| c.kind() == "template_substitution")
                {
                    return None;
                }
                let raw = text(node, source);
                (raw.len() >= 2).then(|| raw[1..raw.len() - 1].to_string())
            }
            _ => None,
        }
    }

    fn is_object(node: Node<'_>) -> bool {
        Self::inner(node).kind() == "object"
    }

    fn members<'t>(node: Node<'t>, source: &'t str) -> Vec<Member<'t>> {
        let node = Self::inner(node);
        named_children(node)
            .into_iter()
            .map(|m| match m.kind() {
                "pair" => {
                    let key = m.child_by_field_name("key");
                    let value = m.child_by_field_name("value");
                    match (key, value) {
                        (Some(k), Some(v)) => match k.kind() {
                            "property_identifier" => Member::Pair {
                                key: text(k, source),
                                key_node: k,
                                value: v,
                            },
                            "string" => {
                                let raw = text(k, source);
                                match raw.get(1..raw.len().saturating_sub(1)) {
                                    Some(inside) => Member::Pair {
                                        key: inside,
                                        key_node: k,
                                        value: v,
                                    },
                                    None => Member::Other(m),
                                }
                            }
                            _ => Member::Other(m),
                        },
                        _ => Member::Other(m),
                    }
                }
                "shorthand_property_identifier" => Member::Pair {
                    key: text(m, source),
                    key_node: m,
                    value: m,
                },
                "spread_element" => match named_children(m).into_iter().next() {
                    Some(inner) => Member::Spread(inner),
                    None => Member::Other(m),
                },
                _ => Member::Other(m),
            })
            .collect()
    }

    fn is_list(node: Node<'_>) -> bool {
        Self::inner(node).kind() == "array"
    }

    fn elements<'t>(node: Node<'t>) -> Vec<Member<'t>> {
        named_children(Self::inner(node))
            .into_iter()
            .map(|e| {
                if e.kind() == "spread_element" {
                    match named_children(e).into_iter().next() {
                        Some(inner) => Member::Spread(inner),
                        None => Member::Other(e),
                    }
                } else {
                    Member::Other(e)
                }
            })
            .collect()
    }

    fn is_identifier(node: Node<'_>) -> bool {
        matches!(node.kind(), "identifier" | "shorthand_property_identifier")
    }

    fn scope_of(node: Node<'_>, source: &str) -> Scope {
        crate::model_calls::ecma_scope(node, source)
    }

    fn function_around(node: Node<'_>) -> Option<Range<usize>> {
        let mut current = node.parent();
        while let Some(n) = current {
            if is_function_like(n) {
                return Some(n.byte_range());
            }
            current = n.parent();
        }
        None
    }

    fn names<'t>(tree: &'t Tree, source: &str) -> Names<'t> {
        super::ecma_names::read(tree, source)
    }

    fn parse(path: &str, source: &str) -> Option<Tree> {
        parse_path(path, source)
    }
}
