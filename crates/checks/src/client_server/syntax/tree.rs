//! A syntax tree flattened into one list, in document order.
//!
//! The map asks many small questions of a tree (which function is this in, what does this name
//! stand for), some of them for every call of a repository. On a `tree-sitter` tree a parent is
//! found by walking down from the root, so such questions grow with the file. Here every node
//! holds its parent, its scope and the end of its subtree, so each question is one lookup, no
//! walk recurses and the tree itself can be dropped.

use tree_sitter::{Language, Node, Tree};

/// One node of a [`Syntax`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct NodeId(u32);

pub(crate) const ROOT: NodeId = NodeId(0);

#[derive(Debug, Clone, Copy)]
struct Raw {
    kind: u16,
    field: u16,
    start: u32,
    end: u32,
    parent: u32,
    /// The first node after this node's subtree.
    after: u32,
    /// The nearest enclosing node that opens a scope.
    scope: u32,
}

/// The named nodes of a file (comments left out), and the unnamed ones that fill a field, such as
/// the operator of `a ?? b`.
#[derive(Debug)]
pub(crate) struct Syntax<'s> {
    source: &'s str,
    language: Language,
    nodes: Vec<Raw>,
    line_starts: Vec<u32>,
    damaged: bool,
    /// The parts the grammar could not read and where something may be missing for it.
    breaks: Vec<(u32, u32)>,
}

impl<'s> Syntax<'s> {
    /// Flatten `tree`. `opens_scope` names the kinds that hold names of their own.
    pub(crate) fn new(tree: &Tree, source: &'s str, opens_scope: fn(&str) -> bool) -> Self {
        let language: Language = Language::clone(&tree.language());
        let mut nodes: Vec<Raw> = Vec::new();
        // The ancestors of the cursor, each with the scope its children live in. A node that is
        // not kept is never entered, so every ancestor is in the list.
        let mut open: Vec<(u32, u32)> = Vec::new();
        let mut cursor = tree.walk();
        'walk: loop {
            let node = cursor.node();
            let field = cursor.field_id().map_or(0, std::num::NonZero::get);
            let keep = nodes.is_empty()
                || node.is_error()
                || (node.is_named() && !node.is_extra())
                || (!node.is_named() && field != 0);
            let index = u32::try_from(nodes.len()).unwrap_or(u32::MAX);
            if keep {
                let (parent, scope) = open.last().copied().unwrap_or((0, 0));
                nodes.push(Raw {
                    kind: cast(node).unwrap_or(node).kind_id(),
                    field,
                    start: u32::try_from(node.start_byte()).unwrap_or(u32::MAX),
                    end: u32::try_from(node.end_byte()).unwrap_or(u32::MAX),
                    parent,
                    after: index + 1,
                    scope,
                });
            }
            if keep && cursor.goto_first_child() {
                let inner = if index == 0 || opens_scope(node.kind()) {
                    index
                } else {
                    open.last().map_or(0, |(_, scope)| *scope)
                };
                open.push((index, inner));
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    break 'walk;
                }
                if let Some((closed, _)) = open.pop() {
                    let end = u32::try_from(nodes.len()).unwrap_or(u32::MAX);
                    nodes[closed as usize].after = end;
                }
            }
        }
        let line_starts = std::iter::once(0)
            .chain(
                source
                    .bytes()
                    .enumerate()
                    .filter(|(_, b)| *b == b'\n')
                    .map(|(i, _)| u32::try_from(i + 1).unwrap_or(u32::MAX)),
            )
            .collect();
        Syntax {
            source,
            language,
            nodes,
            line_starts,
            damaged: tree.root_node().has_error(),
            breaks: breaks(tree, source),
        }
    }

    pub(crate) fn root(&self) -> NodeId {
        ROOT
    }

    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the grammar could not read some part of the file.
    pub(crate) fn damaged(&self) -> bool {
        self.damaged
    }

    /// Whether some code of the file may be missing. A damaged file whose only trouble is a sign in
    /// the text of a page lacks nothing.
    pub(crate) fn lacks_code(&self) -> bool {
        !self.breaks.is_empty()
    }

    /// Whether code around or inside the node may be missing, because the grammar could not read
    /// a part of it.
    pub(crate) fn is_broken(&self, id: NodeId) -> bool {
        let raw = self.raw(id);
        let mut breaks = self.breaks.iter();
        breaks.any(|(start, end)| *start <= raw.end && raw.start <= *end)
    }

    fn raw(&self, id: NodeId) -> &Raw {
        crate::ends_stop::look();
        #[cfg(test)]
        crate::ends_shared::steps::add(1);
        &self.nodes[id.0 as usize]
    }

    pub(crate) fn kind(&self, id: NodeId) -> &'static str {
        self.language
            .node_kind_for_id(self.raw(id).kind)
            .unwrap_or("")
    }

    pub(crate) fn is(&self, id: NodeId, kind: &str) -> bool {
        self.kind(id) == kind
    }

    pub(crate) fn field(&self, id: NodeId) -> &'static str {
        self.language
            .field_name_for_id(self.raw(id).field)
            .unwrap_or("")
    }

    pub(crate) fn text(&self, id: NodeId) -> &'s str {
        let raw = self.raw(id);
        self.source
            .get(raw.start as usize..raw.end as usize)
            .unwrap_or_default()
    }

    /// The source between two byte offsets of this file.
    pub(crate) fn between(&self, start: usize, end: usize) -> &'s str {
        self.source.get(start..end).unwrap_or_default()
    }

    pub(crate) fn span(&self, id: NodeId) -> (usize, usize) {
        let raw = self.raw(id);
        (raw.start as usize, raw.end as usize)
    }

    fn line_at(&self, byte: u32) -> u32 {
        u32::try_from(self.line_starts.partition_point(|s| *s <= byte)).unwrap_or(u32::MAX)
    }

    /// 1-based first line.
    pub(crate) fn line(&self, id: NodeId) -> u32 {
        self.line_at(self.raw(id).start)
    }

    /// 1-based last line.
    pub(crate) fn end_line(&self, id: NodeId) -> u32 {
        let raw = self.raw(id);
        self.line_at(raw.end.saturating_sub(1).max(raw.start))
    }

    /// The enclosing node; the root is its own parent.
    pub(crate) fn parent(&self, id: NodeId) -> NodeId {
        NodeId(self.raw(id).parent)
    }

    /// The nearest enclosing node that opens a scope; the root is its own scope.
    pub(crate) fn scope(&self, id: NodeId) -> NodeId {
        NodeId(self.raw(id).scope)
    }

    /// Whether `inner` is `outer` or stands inside it.
    pub(crate) fn holds(&self, outer: NodeId, inner: NodeId) -> bool {
        outer <= inner && inner.0 < self.raw(outer).after
    }

    /// The direct children, in order.
    pub(crate) fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let end = self.raw(id).after;
        let mut next = id.0 + 1;
        std::iter::from_fn(move || {
            (next < end).then(|| {
                let child = NodeId(next);
                next = self.raw(child).after;
                child
            })
        })
    }

    /// The child that fills `field`.
    pub(crate) fn child(&self, id: NodeId, field: &str) -> Option<NodeId> {
        self.children(id).find(|c| self.field(*c) == field)
    }

    /// The first child of `kind`.
    pub(crate) fn child_of_kind(&self, id: NodeId, kind: &str) -> Option<NodeId> {
        self.children(id).find(|c| self.is(*c, kind))
    }

    /// Every node of the subtree in document order, `id` first.
    pub(crate) fn subtree(&self, id: NodeId) -> impl Iterator<Item = NodeId> {
        (id.0..self.raw(id).after).map(NodeId)
    }

    /// Every node of the subtree, with what lies inside a nested node `stop` names left out.
    pub(crate) fn subtree_without<'a>(
        &'a self,
        id: NodeId,
        stop: fn(&str) -> bool,
    ) -> impl Iterator<Item = NodeId> + 'a {
        let end = self.raw(id).after;
        let mut next = id.0;
        std::iter::from_fn(move || {
            (next < end).then(|| {
                let node = NodeId(next);
                next = if node != id && stop(self.kind(node)) {
                    self.raw(node).after
                } else {
                    next + 1
                };
                node
            })
        })
    }
}

/// `value as z.core.Schema`, which the grammar takes for a part `Schema` of `value as z.core`. No
/// code can write that without brackets around the first part, so all of it is one cast.
fn cast(node: Node<'_>) -> Option<Node<'_>> {
    let is_member = node.kind() == "member_expression";
    let object = node.child(0).filter(|_| is_member)?;
    matches!(object.kind(), "as_expression" | "satisfies_expression").then_some(object)
}

/// What the grammar could not read, but for things that take nothing away: a sign such as `&` in the
/// text of a page, the tag of a template that names its types (``sql<Row[]>`..` ``, or the `!` it
/// wants after them), a type such as `import('./x').T['id']` with the `;` it wants after a part of
/// it, and other places that only hold types or a text.
fn breaks(tree: &Tree, source: &str) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    let mut open = vec![tree.root_node()];
    while let Some(node) = open.pop() {
        if !node.has_error() && !node.is_missing() {
            continue;
        }
        let is_no_code = node.is_error() && {
            let up = node.parent().map_or("", |up| up.kind());
            let text = source.get(node.byte_range()).unwrap_or_default().trim();
            match up {
                "jsx_element" | "jsx_fragment" | "type_annotation" | "string" => true,
                // `<in out T extends Tag>` and the like.
                "type_parameters" | "type_parameter" | "type_arguments" | "interface_body" => true,
                // `export type * from "./types"`.
                "export_statement" => text == "type",
                // `load<typeof import("./x")>()`, and `i < unique.length`, which begins like a type.
                _ => matches!(text, ">()" | "unique."),
            }
        };
        if node.is_error() || node.is_missing() {
            if !is_no_code && !is_tag(node) && !matches!(node.kind(), "!" | ";") {
                let place = |byte| u32::try_from(byte).unwrap_or(u32::MAX);
                found.push((place(node.start_byte()), place(node.end_byte())));
            }
            continue;
        }
        let mut cursor = node.walk();
        open.extend(node.children(&mut cursor));
    }
    found
}

/// `sql<Row[]>` in front of a template: a name with types, and nothing else.
fn is_tag(error: Node<'_>) -> bool {
    let only = error
        .named_child(0)
        .filter(|_| error.named_child_count() == 1);
    only.is_some_and(|only| only.kind() == "instantiation_expression" && !only.has_error())
        && error
            .next_sibling()
            .is_some_and(|next| next.kind() == "template_string")
}
