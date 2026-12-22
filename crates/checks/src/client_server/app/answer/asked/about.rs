//! Whether a piece of code has anything to do with the answer. Every name in it is followed to
//! where its value is made. A name that cannot be followed may hold something of the answer.

use std::collections::HashSet;

use super::{Asking, Branch};
use crate::client_server::app::answer::known::{is_beside, Beside};
use crate::client_server::app::kept::only_reads;
use crate::client_server::app::library::Answer;
use crate::client_server::syntax::module::{Binding, Scoped};
use crate::client_server::syntax::tree::NodeId;

/// What the names in a piece of code have to do with the answer.
#[derive(Debug, Default)]
struct About<'s> {
    /// The response, or a name whose value may depend on it.
    response: bool,
    /// Fields of the data.
    fields: HashSet<&'s str>,
}

impl<'s> Asking<'_, '_, 's> {
    /// [`Branch::Good`] when `node` is shown to have nothing to do with the answer.
    pub(super) fn unrelated(&mut self, node: NodeId, left: usize) -> Branch {
        let mut about = About::default();
        self.names_in(node, left, &mut about, &mut HashSet::new());
        // `data.items && data.items.map(...)` asks for what it reads. Another field may be what
        // tells one kind of answer from another: `if (data.error) return data.message;`.
        let other = about.fields.iter().any(|f| Some(*f) != self.field);
        if about.response || other {
            Branch::Perhaps
        } else {
            Branch::Good
        }
    }

    fn names_in(
        &mut self,
        node: NodeId,
        left: usize,
        about: &mut About<'s>,
        seen: &mut HashSet<NodeId>,
    ) {
        let module = self.reads.module;
        let tree = &module.tree;
        let Some(left) = left.checked_sub(1) else {
            about.response = true;
            return;
        };
        if !seen.insert(node) {
            return;
        }
        let (mut skip, last) = (0, tree.subtree(node).last());
        for one in tree.subtree(node) {
            if about.response {
                return;
            }
            if tree.span(one).1 <= skip && Some(one) != last {
                continue;
            }
            if !self.step() {
                about.response = true;
                return;
            }
            if one == self.reads.call.node {
                about.response = true;
                return;
            }
            // Data without a name: `(await res.json()).items`.
            if self.reads.seen.contains(&(one, Answer::Parsed)) {
                about.fields.extend(self.reads.key_read_at(one));
                skip = tree.span(one).1;
                continue;
            }
            if !matches!(
                tree.kind(one),
                "identifier" | "shorthand_property_identifier"
            ) {
                continue;
            }
            let name = tree.text(one);
            let Some(key) = module.key_of(name, one) else {
                continue;
            };
            if self.reads.data.contains(&key) {
                about.fields.extend(self.reads.key_read_at(one));
                continue;
            }
            // A name of a loop: what it goes over.
            if tree.is(key.0, "for_in_statement") {
                if let Some(right) = tree.child(key.0, "right") {
                    self.names_in(right, left, about, seen);
                }
                continue;
            }
            if tree.is(key.0, "for_statement") {
                continue;
            }
            if self.reads.responses.contains(&key) || self.is_set_after_the_call(key) {
                about.response = true;
                return;
            }
            match module.binding_at(key) {
                Some(Binding::Value(made) | Binding::Declared(made)) => {
                    self.names_in(*made, left, about, seen);
                }
                Some(Binding::Taken { from, path }) => {
                    self.taken(*from, path, left, about, seen);
                }
                Some(Binding::Param(param) | Binding::Rest(param)) => {
                    // What a function inside gets may come from the response.
                    about.response |= !self.reads.holds_the_call(param.function);
                }
                Some(Binding::Other) => {
                    about.response |= !self.reads.holds_the_call(key.0);
                }
                Some(Binding::Import { .. }) | None => {}
            }
        }
    }

    /// `const { error, isLoading } = useSWR(...)`, `const { items } = data`.
    fn taken(
        &mut self,
        from: NodeId,
        path: &[&'s str],
        left: usize,
        about: &mut About<'s>,
        seen: &mut HashSet<NodeId>,
    ) {
        let module = self.reads.module;
        let tree = &module.tree;
        let bare = module.bare(from);
        let first = path.first().copied();
        if self.is_response(bare, left) {
            let harmless = first.is_some_and(|key| is_beside(Answer::Data, key) == Beside::Nothing);
            match path {
                ["data", field, ..] => {
                    about.fields.insert(field);
                }
                _ => about.response |= !harmless,
            }
            return;
        }
        let is_data = self.reads.seen.contains(&(from, Answer::Parsed))
            || (tree.is(bare, "identifier")
                && module
                    .key_of(tree.text(bare), bare)
                    .is_some_and(|key| self.reads.data.contains(&key)));
        if is_data {
            about.fields.extend(first);
            return;
        }
        self.names_in(from, left, about, seen);
    }

    /// Whether the function around the call gives the name, or what it holds, another value once
    /// the call is made: `let failed = false; if (!res.ok) failed = true;`.
    fn is_set_after_the_call(&mut self, name: Scoped<'s>) -> bool {
        let module = self.reads.module;
        let tree = &module.tree;
        let (_, call) = tree.span(self.reads.call.node);
        let end = self.reads.home.map_or(usize::MAX, |home| tree.span(home).1);
        for place in module.places_of(name) {
            if !self.step() {
                return true;
            }
            let (at, _) = tree.span(*place);
            if at < call || at > end {
                continue;
            }
            let mut node = *place;
            let mut method = None;
            loop {
                let up = tree.parent(node);
                match tree.kind(up) {
                    "member_expression" | "subscript_expression"
                        if tree.child(up, "object") == Some(node) =>
                    {
                        method = tree.child(up, "property").map(|p| tree.text(p));
                        node = up;
                    }
                    "parenthesized_expression" | "non_null_expression" | "as_expression" => {
                        node = up;
                    }
                    "assignment_expression" | "augmented_assignment_expression"
                        if tree.child(up, "left") == Some(node) =>
                    {
                        return true;
                    }
                    "update_expression" | "array_pattern" | "object_pattern" | "pair_pattern" => {
                        return true;
                    }
                    "unary_expression" if tree.text(up).starts_with("delete") => return true,
                    // `errors.push(...)`: a method that is not known to only read.
                    "call_expression" if tree.child(up, "function") == Some(node) => {
                        if method.is_some_and(|m| !only_reads(m))
                            && tree.is(tree.parent(up), "expression_statement")
                        {
                            return true;
                        }
                        break;
                    }
                    _ => break,
                }
            }
        }
        false
    }
}
