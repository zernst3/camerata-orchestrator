//! The few syntax questions the tools and stores walkers ask, answered once per language
//! ([`super::ecma_syntax::Ecma`], [`super::py_syntax::Py`]), so each walker is written once.

use std::ops::Range;

use tree_sitter::Node;

use super::names::{Bound, Names, Resolved};
use crate::ai_app::inventory::Scope;
use crate::model_calls::table::SdkLang;

/// One argument of a call, as the walkers read it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Arg<'t> {
    /// A positional argument.
    Positional(Node<'t>),
    /// A Python keyword argument.
    Keyword(&'t str, Node<'t>),
    /// `*args`, `**kwargs` or a JavaScript spread: arguments the code builds elsewhere.
    Splat,
}

/// One member of an object literal (JavaScript) or a dictionary (Python).
#[derive(Debug, Clone, Copy)]
pub(super) enum Member<'t> {
    /// `key: value` with a key the code spells (an identifier or a string).
    Pair {
        key: &'t str,
        key_node: Node<'t>,
        value: Node<'t>,
    },
    /// `...other` or `**other`.
    Spread(Node<'t>),
    /// A computed key, a method or anything else whose key the code does not spell.
    Other(Node<'t>),
}

pub(super) trait Syntax {
    const LANG: SdkLang;

    /// The node with every wrapper that keeps its value stripped from inside it: parentheses,
    /// `await`, a TypeScript cast or non-null assertion.
    fn inner(node: Node<'_>) -> Node<'_>;

    /// The outermost wrapper around `node` that keeps its value.
    fn outer(node: Node<'_>) -> Node<'_>;

    /// `node.prop` (with `node` as the object): the member node and the property's name.
    fn member_of<'t>(node: Node<'t>, source: &'t str) -> Option<(Node<'t>, &'t str)>;

    /// The call whose callee is `node`.
    fn call_of(node: Node<'_>) -> Option<Node<'_>>;

    /// Whether `node` is a call (or a `new`).
    fn is_call(node: Node<'_>) -> bool;

    /// The callee of a call (or the class of a `new`).
    fn callee(call: Node<'_>) -> Option<Node<'_>>;

    /// The object and property of a member node.
    fn member_parts<'t>(node: Node<'t>, source: &'t str) -> Option<(Node<'t>, &'t str)>;

    /// The arguments of a call, in order.
    fn args<'t>(call: Node<'t>, source: &'t str) -> Vec<Arg<'t>>;

    /// The contents of a plain string literal (no interpolation).
    fn string(node: Node<'_>, source: &str) -> Option<String>;

    /// Whether `node` is an object literal (JavaScript) or a dictionary (Python).
    fn is_object(node: Node<'_>) -> bool;

    /// The members of an object literal or a dictionary.
    fn members<'t>(node: Node<'t>, source: &'t str) -> Vec<Member<'t>>;

    /// Whether `node` is an array (JavaScript) or a list or tuple (Python).
    fn is_list(node: Node<'_>) -> bool;

    /// The elements of a list, with spreads (`...x`, `*x`) as [`Arg::Splat`]-like members.
    fn elements<'t>(node: Node<'t>) -> Vec<Member<'t>>;

    /// Whether `node` is a plain name.
    fn is_identifier(node: Node<'_>) -> bool;

    /// The identity scope of a node (the call sites' rule).
    fn scope_of(node: Node<'_>, source: &str) -> Scope;

    /// The innermost function around `node` (not `node` itself), as a byte range, or `None` at
    /// the top level of the file.
    fn function_around(node: Node<'_>) -> Option<Range<usize>>;

    /// The declarations and uses of a parsed file.
    fn names<'t>(tree: &'t tree_sitter::Tree, source: &str) -> Names<'t>;

    /// Parse a file, or `None` when it is nested too deeply to read safely.
    fn parse(path: &str, source: &str) -> Option<tree_sitter::Tree>;

    /// The import path a callee stands for: the module and the member path after it. JavaScript
    /// `new Pinecone()` after `import { Pinecone } from "@pinecone-database/pinecone"` is
    /// (`@pinecone-database/pinecone`, [`Pinecone`]); Python `chromadb.PersistentClient` after
    /// `import chromadb` is (`chromadb.PersistentClient`, []) since a Python module is dotted.
    fn qualified(
        callee: Node<'_>,
        names: &Names<'_>,
        source: &str,
    ) -> Option<(String, Vec<String>)> {
        let mut path: Vec<String> = Vec::new();
        let mut current = Self::inner(callee);
        while let Some((object, prop)) = Self::member_parts(current, source) {
            path.push(prop.to_string());
            current = Self::inner(object);
        }
        if !Self::is_identifier(current) {
            return None;
        }
        path.reverse();
        let name = text(current, source);
        let Resolved::One(index) = names.resolve(name, current.start_byte()) else {
            return None;
        };
        match &names.decl(index).bound {
            Bound::Import { module, export } => {
                let mut full = Vec::new();
                if let Some(export) = export.as_deref().filter(|e| *e != "default") {
                    full.push(export.to_string());
                }
                full.extend(path);
                Some((module.clone(), full))
            }
            _ => None,
        }
    }
}

/// A node's exact source text.
pub(super) fn text<'s>(node: Node<'_>, source: &'s str) -> &'s str {
    source.get(node.byte_range()).unwrap_or_default()
}

/// The 1-based line and column of a node.
pub(super) fn position(node: Node<'_>) -> (u32, u32) {
    let start = node.start_position();
    (
        u32::try_from(start.row + 1).unwrap_or(u32::MAX),
        u32::try_from(start.column + 1).unwrap_or(u32::MAX),
    )
}

/// The 1-based line of a node.
pub(super) fn line(node: Node<'_>) -> u32 {
    position(node).0
}
