//! What React does with a value: a component gets it as one of its `props`, a state keeps it.

use super::forms::is_from_react;
use super::holders::in_file;
use super::{Held, Open, Walk, INSTANCE, RESULT};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};

/// Who gets what stands in an element.
enum Tag {
    /// The page itself: `<div>`, `<input>`, a fragment.
    Page,
    Component(At),
    Class(At),
    NotRead,
}

impl<'s> Walk<'_, 's> {
    /// `{value}` in an element: one of its attributes or what it stands around.
    pub(super) fn in_markup(&mut self, module: &Module<'s>, expression: At, held: Held<'s>) {
        let tree = &module.tree;
        let up = tree.parent(expression.node);
        let is_attribute = tree.is(up, "jsx_attribute");
        let (element, key) = if is_attribute {
            let key = tree.children(up).next().map_or("", |n| tree.text(n));
            (tree.parent(up), key)
        } else {
            let open = tree.child(up, "open_tag").unwrap_or(up);
            (open, "children")
        };
        // The page shows a value and calls a handler. It keeps itself in a `ref`.
        match self.tag(module, in_file(expression, element)) {
            Tag::Page if key == "ref" => self.lost(&held, None),
            Tag::Page => {}
            tag => self.given_to_component(tag, Some(key), held),
        }
    }

    /// `<Orders {...value} />`.
    pub(super) fn spread_in_markup(&mut self, module: &Module<'s>, expression: At, held: Held<'s>) {
        let element = module.tree.parent(expression.node);
        match self.tag(module, in_file(expression, element)) {
            Tag::Page => {}
            tag => self.given_to_component(tag, None, held),
        }
    }

    fn given_to_component(&mut self, tag: Tag, key: Option<&'s str>, mut held: Held<'s>) {
        held.inside.splice(0..0, key);
        match tag {
            Tag::Page => {}
            Tag::Component(function) => self.param(function, 0, held),
            Tag::Class(class) => {
                held.inside.insert(0, "props");
                self.open.push(Open::Class(class, held));
            }
            Tag::NotRead => self.lost(&held, None),
        }
    }

    fn tag(&self, module: &Module<'s>, element: At) -> Tag {
        let tree = &module.tree;
        let Some(name) = tree.child(element.node, "name") else {
            // `<>...</>`.
            return Tag::Page;
        };
        if tree
            .text(name)
            .starts_with(|c: char| c.is_ascii_lowercase())
            && !tree.is(name, "member_expression")
        {
            return Tag::Page;
        }
        let mut at = in_file(element, name);
        for _ in 0..MAX_FOLLOW {
            let value = self.program.value(at);
            if let Some(class) = self.class_behind(&value) {
                return Tag::Class(class);
            }
            let Value::Code(made) = value else {
                return Tag::NotRead;
            };
            if is_function(self.program.kind(made)) {
                return Tag::Component(made);
            }
            // `memo(Orders)`, `forwardRef((props, ref) => ...)`.
            let Some(inner) = self.kept_by_react(made, &["memo", "forwardRef"]) else {
                return Tag::NotRead;
            };
            at = inner;
        }
        Tag::NotRead
    }

    /// The first argument of a call of one of the functions of React in `names`.
    pub(super) fn kept_by_react(&self, call: At, names: &[&str]) -> Option<At> {
        let module = self.program.module(call.file)?;
        let function = module.tree.child(call.node, "function")?;
        let callee = self.program.value(in_file(call, function));
        is_from_react(&callee, names)
            .then(|| module.arguments(call.node).first().copied())
            .flatten()
            .map(|node| in_file(call, node))
    }

    /// The name a state has, when the call gives it a value: `client` for `setClient(value)`
    /// with `const [client, setClient] = useState()`.
    pub(super) fn state_set_by(&self, module: &Module<'s>, call: At) -> Option<Option<NodeId>> {
        let tree = &module.tree;
        let name = tree
            .child(call.node, "function")
            .filter(|f| tree.is(*f, "identifier"))?;
        let key = module.key_of(tree.text(name), name)?;
        module.places_of(key).iter().find_map(|place| {
            let pattern = tree.parent(*place);
            if !tree.is(pattern, "array_pattern") || tree.children(pattern).last() != Some(*place) {
                return None;
            }
            let made = tree.child(tree.parent(pattern), "value")?;
            let made = in_file(call, module.bare(made));
            let function = tree.child(made.node, "function")?;
            let callee = self.program.value(in_file(call, function));
            is_from_react(&callee, &["useState"]).then(|| {
                // `const [, setClient] = useState()`: nobody reads it.
                tree.children(pattern).next().filter(|first| first != place)
            })
        })
    }

    /// The value is given to a state: it is what the name of the state holds from then on.
    pub(super) fn given_to_state(
        &mut self,
        module: &Module<'s>,
        call: At,
        state: Option<NodeId>,
        mut held: Held<'s>,
    ) {
        // `setClient(() => value)`: React calls it for what to keep.
        if held.inside.first() == Some(&RESULT) {
            held.inside.remove(0);
        }
        if held.inside.first() == Some(&INSTANCE) {
            return self.lost(&held, Some(call));
        }
        if let Some(state) = state {
            self.bind(module, call.file, state, held);
        }
    }
}
