//! A message that a function of Python gets and sends on: `sio.emit("said", data)` in the handler
//! of `say`.

use tree_sitter::Node;

use super::callers::In;
use super::Walk;
use crate::message_ends::fields::got::{Gets, Got};
use crate::message_ends::fields::{Fields, Shape};
use crate::message_ends::form::End;

impl<'t> Walk<'t> {
    /// A function by its file and where it starts there.
    fn function_name(&self, (at, function): In<'t>) -> String {
        format!("{}:{}", self.files[at].path, function.start_byte())
    }

    /// The value of a parameter that no caller gives, after what the function does with it.
    pub(super) fn got(&self, (at, node): In<'t>) -> Option<Shape> {
        let file = &self.files[at];
        let name = file.text(node);
        let function = file.scopes.around(node, name)?;
        (function.kind() == "function_definition").then_some(())?;
        let index = self.parameter_called(at, function, name)?;
        let is_called = self.calls_of(at, function);
        if is_called.is_some_and(|calls| !calls.all.is_empty()) || self.is_set_before(at, node) {
            return None;
        }
        let got = Got {
            function: self.function_name((at, function)),
            parameter: index,
            fields: Vec::new(),
            is_parsed: false,
            runs: 1,
        };
        let whole = Fields {
            from: vec![got.clone()],
            ..Fields::default()
        };
        let after = self.changed(at, node, function, whole.clone());
        Some(match after == whole {
            true => Shape::Got(got),
            false => Shape::Fields(after),
        })
    }

    fn parameter_called(&self, at: usize, function: Node<'t>, name: &str) -> Option<usize> {
        let file = &self.files[at];
        let mut cursor = function.walk();
        let parameters = function.child_by_field_name("parameters")?;
        let all = parameters.named_children(&mut cursor);
        let mut all = all.filter(|p| p.kind() != "comment").enumerate();
        let (index, parameter) = all.find(|(_, p)| file.name_of_parameter(*p) == Some(name))?;
        let is_plain = parameter.child_by_field_name("value").is_none();
        is_plain.then_some(index)
    }

    /// That a function gets the message that the end `of` receives, after `skip` values that are
    /// none of the message.
    pub(super) fn gets(&mut self, (at, function): In<'t>, skip: usize, of: &End) {
        let first = function.child_by_field_name("parameters");
        let first = first.and_then(|all| all.named_child(0));
        let first = first.and_then(|p| self.files[at].name_of_parameter(p));
        let own = skip + usize::from(matches!(first, Some("self" | "cls")));
        let gets = Gets {
            function: self.function_name((at, function)),
            of: (of.repo.clone(), of.road.name, of.place.clone()),
            own,
        };
        self.gets.push(gets);
    }
}
