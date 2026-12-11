//! [`Syntax`] for Python.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use super::names::Names;
use super::syntax::{text, Arg, Member, Syntax};
use crate::ai_app::inventory::Scope;
use crate::extract::ecma_walk::named_children;
use crate::model_calls::table::SdkLang;

pub(super) struct Py;

const WRAPPERS: &[&str] = &["parenthesized_expression", "await"];

impl Syntax for Py {
    const LANG: SdkLang = SdkLang::Python;

    fn inner(mut node: Node<'_>) -> Node<'_> {
        while WRAPPERS.contains(&node.kind()) {
            match named_children(node).into_iter().next() {
                Some(child) => node = child,
                None => break,
            }
        }
        node
    }

    fn outer(mut node: Node<'_>) -> Node<'_> {
        while let Some(parent) = node.parent() {
            if !WRAPPERS.contains(&parent.kind()) {
                break;
            }
            node = parent;
        }
        node
    }

    fn member_of<'t>(node: Node<'t>, source: &'t str) -> Option<(Node<'t>, &'t str)> {
        let outer = Self::outer(node);
        let parent = outer.parent()?;
        if parent.kind() != "attribute" {
            return None;
        }
        let object = parent.child_by_field_name("object")?;
        if object.id() != outer.id() {
            return None;
        }
        let attribute = parent.child_by_field_name("attribute")?;
        Some((parent, text(attribute, source)))
    }

    fn call_of(node: Node<'_>) -> Option<Node<'_>> {
        let outer = Self::outer(node);
        let parent = outer.parent()?;
        if parent.kind() != "call" {
            return None;
        }
        (parent.child_by_field_name("function")?.id() == outer.id()).then_some(parent)
    }

    fn is_call(node: Node<'_>) -> bool {
        node.kind() == "call"
    }

    fn callee(call: Node<'_>) -> Option<Node<'_>> {
        (call.kind() == "call")
            .then(|| call.child_by_field_name("function"))
            .flatten()
    }

    fn member_parts<'t>(node: Node<'t>, source: &'t str) -> Option<(Node<'t>, &'t str)> {
        if node.kind() != "attribute" {
            return None;
        }
        let object = node.child_by_field_name("object")?;
        let attribute = node.child_by_field_name("attribute")?;
        Some((object, text(attribute, source)))
    }

    fn args<'t>(call: Node<'t>, source: &'t str) -> Vec<Arg<'t>> {
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return Vec::new();
        };
        if arguments.kind() == "generator_expression" {
            return vec![Arg::Positional(arguments)];
        }
        named_children(arguments)
            .into_iter()
            .map(|a| match a.kind() {
                "keyword_argument" => match (
                    a.child_by_field_name("name"),
                    a.child_by_field_name("value"),
                ) {
                    (Some(n), Some(v)) => Arg::Keyword(text(n, source), v),
                    _ => Arg::Splat,
                },
                "list_splat" | "dictionary_splat" => Arg::Splat,
                _ => Arg::Positional(a),
            })
            .collect()
    }

    fn string(node: Node<'_>, source: &str) -> Option<String> {
        let node = Self::inner(node);
        if node.kind() != "string" {
            return None;
        }
        let parts = named_children(node);
        if parts.iter().any(|p| p.kind() == "interpolation") {
            return None;
        }
        if let Some(start) = parts.iter().find(|p| p.kind() == "string_start") {
            if text(*start, source)
                .chars()
                .any(|c| matches!(c, 'f' | 'F' | 'b' | 'B'))
            {
                return None;
            }
        }
        Some(
            parts
                .iter()
                .filter(|p| matches!(p.kind(), "string_content" | "escape_sequence"))
                .map(|p| text(*p, source))
                .collect(),
        )
    }

    fn is_object(node: Node<'_>) -> bool {
        Self::inner(node).kind() == "dictionary"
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
                        (Some(k), Some(v)) if k.kind() == "string" => {
                            match string_slice(k, source) {
                                Some(inside) => Member::Pair {
                                    key: inside,
                                    key_node: k,
                                    value: v,
                                },
                                None => Member::Other(m),
                            }
                        }
                        _ => Member::Other(m),
                    }
                }
                "dictionary_splat" => match named_children(m).into_iter().next() {
                    Some(inner) => Member::Spread(inner),
                    None => Member::Other(m),
                },
                _ => Member::Other(m),
            })
            .collect()
    }

    fn is_list(node: Node<'_>) -> bool {
        matches!(Self::inner(node).kind(), "list" | "tuple")
    }

    fn elements<'t>(node: Node<'t>) -> Vec<Member<'t>> {
        named_children(Self::inner(node))
            .into_iter()
            .map(|e| {
                if e.kind() == "list_splat" {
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
        node.kind() == "identifier"
    }

    fn scope_of(node: Node<'_>, source: &str) -> Scope {
        crate::model_calls::python_scope(node, source)
    }

    fn function_around(node: Node<'_>) -> Option<Range<usize>> {
        let mut current = node.parent();
        while let Some(n) = current {
            if matches!(n.kind(), "function_definition" | "lambda") {
                return Some(n.byte_range());
            }
            current = n.parent();
        }
        None
    }

    fn names<'t>(tree: &'t Tree, source: &str) -> Names<'t> {
        super::py_names::read(tree, source)
    }

    fn parse(_path: &str, source: &str) -> Option<Tree> {
        crate::extract::python::parse(source)
    }
}

/// The text inside a plain string key's quotes, borrowed from the source.
fn string_slice<'t>(node: Node<'t>, source: &'t str) -> Option<&'t str> {
    let parts = named_children(node);
    if parts.iter().any(|p| p.kind() == "interpolation") {
        return None;
    }
    let contents: Vec<Node<'t>> = parts
        .into_iter()
        .filter(|p| p.kind() == "string_content")
        .collect();
    match contents.as_slice() {
        [one] => Some(text(*one, source)),
        [] => Some(""),
        _ => None,
    }
}
