//! What both lowerings share.

use tree_sitter::Node;

use super::form::{FileForm, Function, Lines};

/// How deep an expression is lowered. Deeper parts read as [`super::form::Expr::Deep`], which
/// the trace treats as not followed, never as nothing.
pub(crate) const MAX_DEPTH: usize = 120;

/// The 1-based lines a node spans.
pub(crate) fn lines(node: Node<'_>) -> Lines {
    let line = |row: usize| u32::try_from(row + 1).unwrap_or(u32::MAX);
    Lines {
        start: line(node.start_position().row),
        end: line(node.end_position().row),
    }
}

/// Add a function to the form and return its index, noting a name declared twice.
pub(crate) fn push_function(form: &mut FileForm, function: Function) -> usize {
    if let Some(name) = &function.name {
        if form.functions.iter().any(|f| f.name.as_ref() == Some(name)) {
            form.ambiguous_functions.insert(name.clone());
        }
    }
    form.functions.push(function);
    form.functions.len() - 1
}
