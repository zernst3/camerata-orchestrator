//! Whether a tool list (or a request object holding one) a name holds can change out of sight
//! (#460 review, round 1, must-fix 3).
//!
//! The store side's rule, applied to tools: a name's value is whole only when every use of the
//! name reads it into a place the inventory follows, and no other file reaches it. For a tool
//! list those places are a request's tool key (`tools=tools`, `{ tools }`, `tools: tools`, also
//! inside a list literal or a `+` there), a binder's tool slot (`llm.bind_tools(tools)`) and an
//! agent factory's tool slot (`create_react_agent(llm, tools)`). For a request object they are
//! a model call's argument, a binder or factory call, a config key and a spread into another
//! request. Any other use (passed to another function, assigned to another name or attribute,
//! returned, a method called on it, an index assigned) may change the list, so the list is
//! set at runtime and not enumerated.

use super::bound::{argument_of, Slot};
use super::*;

/// What a name holds, which decides where a use is safe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Held {
    /// A tool list.
    List,
    /// A request (or config) object that may hold a tool list.
    Request,
}

impl<'a, 't, S: Syntax> ToolReader<'a, 't, S> {
    /// Why the value `decl` holds may not be what the code shows, or `None` when every use is
    /// safe for `held` and no other file reaches the name.
    pub(super) fn changed(&self, decl: usize, held: Held) -> Option<String> {
        if let Some(known) = self.changes.borrow().get(&(decl, held)) {
            return known.clone();
        }
        let why = self.why_changed(decl, held);
        self.changes.borrow_mut().insert((decl, held), why.clone());
        why
    }

    fn why_changed(&self, decl: usize, held: Held) -> Option<String> {
        let d = self.names.decl(decl);
        if let Some(why) = self.reached_from_another_file(decl) {
            return Some(why);
        }
        for use_ in self.names.uses(decl) {
            self.step();
            let safe = match held {
                Held::List => self.tool_slot_use(*use_, 0),
                Held::Request => self.request_use(*use_, 0),
            };
            if !safe {
                let what = match held {
                    Held::List => "the list",
                    Held::Request => "the request",
                };
                return Some(format!(
                    "{what} {} is also used at line {}, outside a tool slot, where it may be \
                     changed",
                    shown(&d.name),
                    line(*use_)
                ));
            }
        }
        None
    }

    /// Why another file may change the value `decl` holds: it is exported, or (Python) it is a
    /// module-level name another file imports.
    fn reached_from_another_file(&self, decl: usize) -> Option<String> {
        let d = self.names.decl(decl);
        let top_level = S::function_around(d.at).is_none();
        let python_module_level = top_level && S::LANG == SdkLang::Python;
        if !(d.exported || python_module_level) {
            return None;
        }
        if let Some(other) = elsewhere::importer(self.files, self.path, &d.name) {
            return Some(format!(
                "{} may be changed in {other}, which is not followed",
                shown(&d.name)
            ));
        }
        d.exported.then(|| {
            format!(
                "{} is exported, so another file may change it, and other files are not followed",
                shown(&d.name)
            )
        })
    }

    /// Whether a use of a tool list reads it into a tool slot.
    fn tool_slot_use(&self, use_: Node<'t>, hops: usize) -> bool {
        self.step();
        // Through a list literal, a spread in one, or a `+` (`[...base, extra]`, `base + [x]`).
        let mut node = S::outer(use_);
        for _ in 0..MAX_HOPS {
            let Some(parent) = node.parent() else {
                return false;
            };
            let through = match parent.kind() {
                "spread_element" | "list_splat" | "array" | "list" => true,
                "binary_operator" | "binary_expression" => parent
                    .child_by_field_name("operator")
                    .is_some_and(|o| text(o, self.source) == "+"),
                _ => false,
            };
            if !through {
                break;
            }
            node = S::outer(parent);
        }
        if hops < MAX_HOPS {
            if let Some(decl) = self.by_value.get(&S::inner(node).id()).copied() {
                // A new list made from this one (`more = base + [x]`, `[...base, x]`): this one
                // is unchanged, and the new one must itself be read only into tool slots.
                return self.all_followed(decl, Held::List, hops);
            }
        }
        if let Some((container, key)) = self.keyed_in(node) {
            return TOOL_KEYS.iter().any(|(k, _)| *k == key)
                && self.container_read(container, hops);
        }
        let Some((call, slot)) = argument_of::<S>(node, self.source) else {
            return false;
        };
        self.tool_slot_of(call, &slot)
    }

    /// Whether every use of `decl` is one the reader follows and no other file reaches it. Each
    /// name is answered once: names that hold each other twice would otherwise be asked once for
    /// every way to them.
    fn all_followed(&self, decl: usize, held: Held, hops: usize) -> bool {
        if let Some(known) = self.followed.borrow().get(&(decl, held)) {
            // Asked again inside its own answer: a circle, which no call reads.
            return known.unwrap_or(false);
        }
        self.followed.borrow_mut().insert((decl, held), None);
        let all = self.reached_from_another_file(decl).is_none()
            && self.names.uses(decl).iter().all(|u| match held {
                Held::List => self.tool_slot_use(*u, hops + 1),
                Held::Request => self.request_use(*u, hops + 1),
            });
        self.followed.borrow_mut().insert((decl, held), Some(all));
        all
    }

    /// Whether a call's argument slot is a binder's or an agent factory's tool slot.
    fn tool_slot_of(&self, call: Node<'t>, slot: &Slot<'t>) -> bool {
        let Some(name) = S::callee(call).map(|c| last_segment(text(c, self.source))) else {
            return false;
        };
        let fits = |position: Option<usize>, keys: &[&str]| match slot {
            Slot::Position(i) => position == Some(*i),
            Slot::Key(k) => keys.contains(k),
        };
        BINDERS
            .iter()
            .any(|(method, position, keys)| *method == name && fits(*position, keys))
            || AGENT_FACTORIES
                .iter()
                .any(|f| f.name == name && fits(f.tools_position, f.tools_keys))
    }

    /// Whether a use of a request (or config) object, or the node that makes one, puts it where
    /// the inventory reads it: a model call's argument, a binder or factory call, a config key,
    /// a spread into another request, or a name whose own uses are all such.
    pub(super) fn request_use(&self, node: Node<'t>, hops: usize) -> bool {
        self.step();
        if hops > MAX_HOPS {
            return false;
        }
        let inner = S::inner(node);
        if let Some(decl) = self.by_value.get(&inner.id()).copied() {
            // A request held by a name: every use of the name must be safe.
            return self.all_followed(decl, Held::Request, hops);
        }
        let outer = S::outer(node);
        let Some(parent) = outer.parent() else {
            return false;
        };
        match parent.kind() {
            "arguments" | "argument_list" => parent.parent().is_some_and(|call| self.reads(call)),
            "dictionary_splat" => parent
                .parent()
                .and_then(|args| args.parent())
                .is_some_and(|call| self.reads(call)),
            "spread_element" => parent
                .parent()
                .is_some_and(|object| self.request_use(object, hops + 1)),
            _ => match self.keyed_in(outer) {
                Some((container, key)) if CONFIG_KEYS.contains(&key) => {
                    self.container_read(container, hops + 1)
                }
                _ => false,
            },
        }
    }

    /// Whether the object or call a key sits in is read: a call the inventory reads, or a
    /// request put where it is read.
    fn container_read(&self, container: Node<'t>, hops: usize) -> bool {
        (S::is_call(container) && self.reads(container)) || self.request_use(container, hops)
    }

    /// Whether the inventory reads a call's arguments for tools: a model call site, a binder or
    /// an agent factory.
    fn reads(&self, call: Node<'t>) -> bool {
        if self.model_calls.contains(&call.id()) {
            return true;
        }
        let Some(name) = S::callee(call).map(|c| last_segment(text(c, self.source))) else {
            return false;
        };
        BINDERS.iter().any(|(method, _, _)| *method == name)
            || AGENT_FACTORIES.iter().any(|f| f.name == name)
    }

    /// The object (or call) a node is the value of a key in, and the key: `{ tools: x }`,
    /// `{ tools }`, `{"tools": x}`, `f(tools=x)`.
    fn keyed_in(&self, outer: Node<'t>) -> Option<(Node<'t>, &'t str)> {
        let parent = outer.parent()?;
        match parent.kind() {
            "pair" => {
                let value = parent.child_by_field_name("value")?;
                if value.id() != outer.id() {
                    return None;
                }
                let key = parent.child_by_field_name("key")?;
                let key = match key.kind() {
                    "property_identifier" | "identifier" => text(key, self.source),
                    _ => {
                        let raw = text(key, self.source);
                        raw.trim_matches(|c| c == '"' || c == '\'' || c == '`')
                    }
                };
                Some((parent.parent()?, key))
            }
            "object" if outer.kind() == "shorthand_property_identifier" => {
                Some((parent, text(outer, self.source)))
            }
            "keyword_argument" => {
                let value = parent.child_by_field_name("value")?;
                if value.id() != outer.id() {
                    return None;
                }
                let name = parent.child_by_field_name("name")?;
                let call = parent.parent()?.parent()?;
                Some((call, text(name, self.source)))
            }
            _ => None,
        }
    }
}
