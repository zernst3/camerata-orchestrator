//! `document.cookie`: one text with every cookie of the page.

use super::keys::Done;
use super::{own, shown, Finder};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::Value;
use crate::stored_ends::form::{Act, Hides, Store};

impl Finder<'_, '_, '_> {
    /// `document.cookie = "theme=dark; path=/"`.
    pub(super) fn page_cookie(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
        else {
            return;
        };
        if self.is_page_cookie(left) {
            self.cookie_text(right);
        }
    }

    pub(super) fn is_page_cookie(&self, node: NodeId) -> bool {
        matches!(self.program.value(self.here(node)), Value::Global(path)
            if own(&path) == ["document", "cookie"])
    }

    /// The text of a `Set-Cookie`: the key stands before the first `=`.
    pub(super) fn cookie_text(&mut self, node: NodeId) {
        for mut key in self.keys(node) {
            let written = shown(&key.text);
            let lower = written.to_ascii_lowercase();
            let is_removed = ["max-age=0", "max-age=-", "01 jan 1970"]
                .iter()
                .any(|sign| lower.contains(sign));
            let act = if is_removed { Act::Remove } else { Act::Write };
            let name = written.split_once('=').map_or("{}", |(key, _)| key);
            key.text = vec![crate::client_server::text::Piece::Text(
                name.trim().to_string(),
            )];
            let done = Done {
                store: Store::Cookie,
                act,
                at: node,
                value: None,
            };
            self.used_as(done, vec![key], node);
        }
    }

    /// The page's cookies are read. The code looks for its own one by the text `theme=`, in the
    /// function around it.
    pub(super) fn page_cookies_read(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let mut around = node;
        loop {
            let up = tree.parent(around);
            // Outside a function only the statement itself is looked at.
            if tree.parent(up) == up || is_function(tree.kind(up)) && !is_inline(self, up) {
                break;
            }
            around = up;
        }
        let done = Done {
            store: Store::Cookie,
            act: Act::Read,
            at: node,
            // What is cut out of the text is not followed.
            value: Some(node),
        };
        let mut is_found = false;
        let mut texts: Vec<NodeId> = Vec::new();
        for one in tree.subtree(around) {
            match tree.kind(one) {
                "string" | "template_string" => texts.push(one),
                "regex" => {
                    for name in named_in(tree.text(one)) {
                        is_found = true;
                        self.plain(done, name, one);
                    }
                }
                _ => {}
            }
        }
        for text in texts {
            // One that is given to the page is written.
            if tree.is(tree.parent(text), "assignment_expression") {
                continue;
            }
            let mut keys = self.keys(text);
            keys.retain_mut(|key| {
                let shown = shown(&key.text);
                let name = shown
                    .strip_suffix('=')
                    .map(|name| name.trim_start_matches([';', ' ']));
                let name = name.filter(|name| !name.is_empty() && !name.contains(['=', ' ', ';']));
                let Some(name) = name else {
                    return false;
                };
                key.text = vec![crate::client_server::text::Piece::Text(name.to_string())];
                true
            });
            if !keys.is_empty() {
                is_found = true;
                self.used_as(done, keys, text);
            }
        }
        if !is_found {
            let reason = "`document.cookie` is read as a whole".to_string();
            self.not_counted(node, reason, Hides::Store(Store::Cookie));
        }
    }
}

/// A function that is handed over where it stands: `.find((row) => row.startsWith("theme="))`.
fn is_inline(finder: &Finder<'_, '_, '_>, function: NodeId) -> bool {
    let tree = &finder.module.tree;
    tree.is(tree.parent(function), "arguments")
}

/// The names of cookies in a pattern: `theme` in `/(?:^|; )theme=([^;]*)/`.
fn named_in(pattern: &str) -> Vec<String> {
    let is_part = |c: char| c.is_alphanumeric() || "_-.".contains(c);
    let mut names = Vec::new();
    for (at, _) in pattern.match_indices('=') {
        let before = &pattern[..at];
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_part(*c))
            .last()
            .map_or(at, |(at, _)| at);
        let name = &before[start..];
        // `(?=` and `\s=` are signs of the pattern.
        if name.len() > 1 && !before[..start].ends_with('\\') {
            names.push(name.to_string());
        }
    }
    names
}
