//! Classes of the repository whose objects keep a tool call: its name and its arguments.

use std::rc::Rc;

use super::super::makers::fields_in_order;
use super::{Role, Roles, MAX_ADDING};
use crate::client_server::syntax::tree::Syntax;
use crate::client_server::syntax::At;
use crate::extract::python_program::{Star, Value};
use crate::tool_ends::added::{Added, ANY};
use crate::tool_ends::order::Before;
use crate::tool_ends::words::is_parsing;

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
        if key == one.name {
            return Some(Role::Name);
        }
        let mut role = one.role.clone();
        if let (Role::Args(added), true) = (&mut role, self.is_made_over(at)) {
            added.set(ANY.to_string(), false);
        }
        Some(role)
    }

    /// Whether some caller gives the function what another function made of the object that is read
    /// at `at`: `run_tool(renamed(call))`.
    fn is_made_over(&self, at: At) -> bool {
        let program = self.program;
        let Some(on) = program.child(at, "object") else {
            return false;
        };
        let Value::Param { function, index } = program.value(on) else {
            return false;
        };
        let makes_one = |at: At| {
            let class = program
                .child(at, "function")
                .map(|class| program.value(class));
            matches!(class, Some(Value::Code(class)) if program.kind(class) == "class_definition")
        };
        program.callers(function).iter().any(|call| {
            let given = program.given(*call, function).into_iter();
            let mut given = given.filter(|(to, _)| *to == index).map(|(_, at)| at);
            given.any(|at| {
                let made = match program.value(at) {
                    Value::Code(made) => made,
                    _ => at,
                };
                if program.kind(made) != "call" || makes_one(made) {
                    return false;
                }
                let returns = program
                    .callee(made)
                    .map(|function| program.returns(function));
                returns.is_none_or(|all| !all.into_iter().all(makes_one))
            })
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
        for one in &mut found {
            self.set_later(one);
        }
        let found = Rc::new(found);
        if !found.is_empty() {
            self.forget();
        }
        *self.carriers.borrow_mut() = Some(Rc::clone(&found));
        found
    }

    /// Take in what code sets in the arguments that such an object keeps:
    /// `call.args["id"] = ..`, `call.args = {**call.args, "id": ..}`. When it runs is not followed.
    fn set_later(&self, carrier: &mut Carrier<'s>) {
        let Role::Args(added) = &mut carrier.role else {
            return;
        };
        let program = self.program;
        let on = |place: At, key: &str| {
            let name = program.child(place, "attribute")?;
            let on = program.source(program.child(place, "object")?);
            (program.source(name) == key).then_some(on)
        };
        for (file, tree) in program.files() {
            let source = tree.text(tree.root());
            let reads = |key: &str| source.contains(&format!(".{key}"));
            if !reads(carrier.name) || !reads(carrier.arguments) {
                continue;
            }
            for node in tree
                .subtree(tree.root())
                .filter(|n| tree.is(*n, "attribute"))
            {
                let place = At { file, node };
                let Some(on) = on(place, carrier.arguments).filter(|on| *on != "self") else {
                    continue;
                };
                if !source.contains(&format!("{on}.{}", carrier.name)) {
                    continue;
                }
                let up = tree.parent(node);
                let is_replaced = tree.is(up, "assignment") && tree.field(node) == "left";
                let more = match tree.child(up, "right").filter(|_| is_replaced) {
                    Some(node) => match self.of(At { file, node }) {
                        Some(Role::Args(more)) => more,
                        Some(_) => continue,
                        None if self.sets_no_field(
                            tree,
                            tree.text(place.node),
                            At { file, node },
                        ) =>
                        {
                            continue
                        }
                        None => {
                            let mut any = Added::default();
                            any.set(ANY.to_string(), false);
                            any
                        }
                    },
                    None => self.set_at(tree, place, MAX_ADDING).keys,
                };
                added.write(Before::Maybe, &more);
            }
        }
    }

    /// Whether a value that takes the place of the arguments brings no field of its own: a plain
    /// text, or a text that is parsed, `call.params = parsed_json(call.params)`. `place`: how the
    /// arguments are written there.
    fn sets_no_field(&self, tree: &Syntax<'_>, place: &str, value: At) -> bool {
        let sets_none = |node| self.sets_no_field(tree, place, At { node, ..value });
        match tree.kind(value.node) {
            "string" | "none" => true,
            "dictionary" => tree.children(value.node).next().is_none(),
            "attribute" => tree.text(value.node) == place,
            "parenthesized_expression" => tree.children(value.node).all(sets_none),
            // `parsed_json(call.params) or {}`
            "boolean_operator" => ["left", "right"]
                .iter()
                .all(|side| tree.child(value.node, side).is_some_and(sets_none)),
            // `parsed_json(call.params) if is_text else {}`: the middle one only decides.
            "conditional_expression" => tree
                .children(value.node)
                .enumerate()
                .all(|(at, node)| at == 1 || sets_none(node)),
            "call" => {
                let callee = tree.child(value.node, "function");
                callee.is_some_and(|callee| is_parsing(tree.text(callee)))
                    && self
                        .callee(value)
                        .is_none_or(|function| self.only_parses(function))
            }
            _ => false,
        }
    }

    /// Whether the body of a function writes no key and calls no function of the repository.
    fn only_parses(&self, function: At) -> bool {
        let Some(tree) = self.program.tree(function.file) else {
            return false;
        };
        tree.subtree(function.node).all(|node| {
            let at = At { node, ..function };
            match tree.kind(node) {
                "dictionary" => tree.children(node).next().is_none(),
                "dictionary_comprehension" => false,
                "assignment" | "augmented_assignment" => tree
                    .child(node, "left")
                    .is_some_and(|left| tree.is(left, "identifier")),
                "call" => {
                    let callee = tree.child(node, "function").map_or("", |c| tree.text(c));
                    callee != "dict" && !callee.ends_with(".update") && self.callee(at).is_none()
                }
                _ => true,
            }
        })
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
