//! Classes of the repository whose objects keep a tool call: its name and its arguments.

use std::rc::Rc;

use super::super::makers::fields_in_order;
use super::{Role, Roles};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Star, Value};
use crate::tool_ends::added::Added;

/// A class whose objects keep a tool call: `ToolCall(name=block.name, args=block.input)`.
pub(super) struct Carrier<'s> {
    class: At,
    /// The attribute that holds the name, and the one that holds the arguments.
    name: &'s str,
    arguments: &'s str,
    /// What the arguments are there.
    role: Role,
}

/// How a class is called that stands for a tool call: `ToolCall`, `AgentToolCall`.
const CALLED: &[&str] = &["ToolCall", "FunctionCall", "ToolUse"];

/// The names such a class has for the arguments.
const ARGUMENTS: &[&str] = &["args", "arguments", "input", "parameters", "params"];

impl<'s> Roles<'_, 's> {
    /// `step.call.name` beside `step.call.args`, for a class that keeps a tool call under these
    /// names.
    pub(super) fn carried(&self, at: At, on: &str, key: &str) -> Option<Role> {
        let carriers = self.carriers();
        let mut fits = carriers
            .iter()
            .filter(|one| key == one.name || key == one.arguments)
            .peekable();
        fits.peek()?;
        let around = self.program.function_of(at)?;
        let source = self.program.source(around);
        let reads = |key: &str| source.contains(&format!("{on}.{key}"));
        let one = fits.find(|one| reads(one.name) && reads(one.arguments))?;
        Some(match key == one.name {
            true => Role::Name,
            false => one.role.clone(),
        })
    }

    pub(super) fn carriers(&self) -> Rc<Vec<Carrier<'s>>> {
        if let Some(known) = self.carriers.borrow().as_ref() {
            return Rc::clone(known);
        }
        // While they are looked for there are none.
        *self.carriers.borrow_mut() = Some(Rc::default());
        let calls = self.program.all("call");
        let mut found: Vec<Carrier<'s>> = Vec::new();
        let classes = self.program.all("class_definition");
        let named_so = classes.filter_map(|class| self.is_a_call(class));
        for one in calls.filter_map(|call| self.carrier(call)).chain(named_so) {
            if !found.iter().any(|known| known.class == one.class) {
                found.push(one);
            }
        }
        let found = Rc::new(found);
        if !found.is_empty() {
            self.forget();
        }
        *self.carriers.borrow_mut() = Some(Rc::clone(&found));
        found
    }

    fn carrier(&self, call: At) -> Option<Carrier<'s>> {
        // Most calls of a repository do not name two of their arguments.
        let arguments = self.program.arguments(call);
        if arguments.iter().filter(|a| a.name.is_some()).count() < 2 {
            return None;
        }
        let callee = self.program.child(call, "function")?;
        let Value::Code(class) = self.program.value(callee) else {
            return None;
        };
        if self.program.kind(class) != "class_definition" {
            return None;
        }
        let role = |node| self.of(At { node, ..call });
        let name = arguments
            .iter()
            .find_map(|a| a.name.filter(|_| role(a.value) == Some(Role::Name)))?;
        let (arguments, role) = arguments.iter().find_map(|a| {
            let role = role(a.value).filter(|r| matches!(r, Role::Args(_) | Role::Raw))?;
            Some((a.name.filter(|_| a.star == Star::None)?, role))
        })?;
        Some(Carrier {
            class,
            name,
            arguments,
            role,
        })
    }

    /// Whether a call makes an object that keeps a tool call.
    pub(in super::super) fn is_kept_by(&self, call: At) -> bool {
        let class = self.program.child(call, "function");
        let class = class.map(|class| self.program.value(class));
        let carriers = self.carriers();
        carriers
            .iter()
            .any(|one| class == Some(Value::Code(one.class)))
    }

    /// Whether `init` fills the objects of a class that keep a tool call.
    pub(in super::super) fn keeps_a_call(&self, init: At) -> bool {
        let class = self.program.class_of_method(init);
        class.is_some_and(|class| self.carriers().iter().any(|one| one.class == class))
    }

    /// Whether code may read the parts of a tool call from an object that keeps one.
    pub(in super::super) fn may_carry(&self, source: &str) -> bool {
        let reads = |key: &str| source.contains(&format!(".{key}"));
        let carriers = self.carriers();
        carriers
            .iter()
            .any(|one| reads(one.name) && reads(one.arguments))
    }

    /// `class ToolCall: def __init__(self, name: str, args: dict)`, however its objects are made.
    fn is_a_call(&self, class: At) -> Option<Carrier<'s>> {
        let name = self.program.source(self.program.child(class, "name")?);
        if !CALLED.iter().any(|end| name.ends_with(end)) {
            return None;
        }
        let mut fields = fields_in_order(self.program, class);
        if let Value::Code(init) = self.program.attribute(class, "__init__") {
            let parameters = self.program.parameters(init).into_iter();
            fields.extend(parameters.map(|p| {
                let node = p.annotation.unwrap_or(init.node);
                let is_shown = p.annotation.is_some();
                let kind = self.program.source(At { node, ..init });
                (p.name, if is_shown { kind } else { "" })
            }));
        }
        let of = |wanted: &[&str]| fields.iter().find(|(name, _)| wanted.contains(name));
        let (name, _) = of(&["name", "tool_name"])?;
        let (arguments, kind) = of(ARGUMENTS)?;
        let is_text = kind.trim_start_matches("Optional[").starts_with("str");
        Some(Carrier {
            class,
            name,
            arguments,
            role: match is_text {
                true => Role::Raw,
                false => Role::Args(Added::default()),
            },
        })
    }
}
