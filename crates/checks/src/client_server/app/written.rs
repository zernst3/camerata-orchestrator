//! Addresses that are written in the app and are not part of a call the map reads: the argument
//! of an `EventSource`, the `action` of a form, a client the map does not know. They keep an
//! unknown shape from being silent. Which of them go to a server is settled when the server side
//! is known.

use std::collections::HashSet;

use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program};
use crate::client_server::text::{Piece, Reader};
use crate::client_server::Place;
use crate::extract::ecma_walk::unquote;

/// A path written in the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenAddress {
    pub place: Place,
    /// The text up to its first hole.
    pub start: String,
    /// The text itself: other code can stand on its line.
    pub(crate) at: At,
}

pub(crate) fn read(
    program: &Program<'_>,
    files: &[FileId],
    seen: &HashSet<At>,
) -> Vec<WrittenAddress> {
    let mut out = Vec::new();
    for file in files {
        let Some(module) = program.module(*file) else {
            continue;
        };
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if !matches!(tree.kind(node), "string" | "template_string") {
                continue;
            }
            let at = At { file: *file, node };
            let raw = unquote(tree.text(node));
            if !raw.starts_with('/') || raw.starts_with("//") || raw.len() < 3 {
                continue;
            }
            if seen.contains(&at) || !is_request_place(program, at) {
                continue;
            }
            let start = match Reader::new(program)
                .read(at)
                .first()
                .and_then(|t| t.first())
            {
                Some(Piece::Text(text)) => text.clone(),
                _ => continue,
            };
            out.push(WrittenAddress {
                place: Place::of(program, at),
                start,
                at,
            });
        }
    }
    out
}

/// Whether a text may be the address of a request where it stands. A link, a page change, an
/// import, an object key and a type are none.
fn is_request_place(program: &Program<'_>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let mut inner = at.node;
    // The nearest call or attribute decides; an address is written close to it.
    for _ in 0..6 {
        let up: NodeId = tree.parent(inner);
        match tree.kind(up) {
            "import_statement"
            | "export_statement"
            | "literal_type"
            | "expression_statement"
            | "decorator"
            | "comparison" => return false,
            "pair" if tree.child(up, "key") == Some(inner) => return false,
            "pair" => {
                let key = tree.child(up, "key").map_or("", |k| unquote(tree.text(k)));
                if matches!(
                    key,
                    "path"
                        | "pathname"
                        | "href"
                        | "to"
                        | "link"
                        | "route"
                        | "source"
                        | "destination"
                        | "redirect"
                        | "redirectTo"
                ) {
                    return false;
                }
            }
            "jsx_attribute" => {
                let name = tree.children(up).next().map_or("", |n| tree.text(n));
                return matches!(name, "action" | "formAction");
            }
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                if matches!(operator, "===" | "!==" | "==" | "!=") {
                    return false;
                }
            }
            "call_expression" | "new_expression" => {
                let name = tree
                    .child(up, "function")
                    .or_else(|| tree.child(up, "constructor"))
                    .map_or("", |f| tree.text(f));
                let last = name.rsplit('.').next().unwrap_or(name);
                return !matches!(
                    last,
                    "push"
                        | "replace"
                        | "navigate"
                        | "redirect"
                        | "permanentRedirect"
                        | "prefetch"
                        | "startsWith"
                        | "endsWith"
                        | "includes"
                        | "require"
                        | "import"
                        | "Link"
                        | "revalidatePath"
                        | "resolve"
                        | "join"
                        | "log"
                        | "error"
                        | "warn"
                        | "info"
                        | "debug"
                        | "test"
                        | "match"
                );
            }
            _ => {}
        }
        if up == inner || up == tree.root() {
            break;
        }
        inner = up;
    }
    true
}
