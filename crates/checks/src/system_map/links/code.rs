//! Small questions about one expression, and the one this module exists for: which package does
//! the object behind it come from ([`Code::origin`])?

use std::cell::Cell;

use crate::client_server::limits::MAX_SCOPES;
use crate::client_server::syntax::module::{is_class, is_function, Binding, Param};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::text::{Piece, Reader};

/// Names, calls and wrappers followed from an object to the package it comes from.
const MAX_ORIGIN: usize = 24;
/// Expressions looked at for one object, every branch counted.
const MAX_ORIGIN_STEPS: usize = 400;
/// Calls looked at in one chain (`db.from("orders").select().eq()`).
const MAX_CHAIN: usize = 40;

/// Methods that give a client or a part of it, and not the answer of a request.
pub(super) const GIVES_CLIENT: &[&str] = &[
    "$extends",
    "auth",
    "connect",
    "connection",
    "database",
    "db",
    "duplicate",
    "firestore",
    "getConnection",
    "getRepository",
    "messaging",
    "schema",
    "storage",
    "withOptions",
    "withSchema",
];

/// Whether an import names a file of the app itself and not a package.
pub(super) fn is_own(specifier: &str) -> bool {
    let starts = [".", "/", "@/", "~", "#", "src/"];
    starts.iter().any(|s| specifier.starts_with(s))
}

/// What is left of the work for one object, so no shape of code multiplies it.
#[derive(Clone, Copy)]
struct Left<'c> {
    depth: usize,
    steps: &'c Cell<usize>,
}

impl Left<'_> {
    fn next(self) -> Option<Self> {
        self.steps.set(self.steps.get().checked_sub(1)?);
        Some(Left {
            depth: self.depth.checked_sub(1)?,
            ..self
        })
    }
}

/// The package an object comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Origin<'s> {
    pub specifier: &'s str,
    /// The names from the package to it, the export first. `None` for what a call of the package
    /// gave back, such as a client.
    pub direct: Option<Vec<&'s str>>,
}

/// A text the code gives, as far as it shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shown {
    Whole(String),
    /// Not whole. A hole is [`HOLE`].
    Part(String),
}

/// Stands for a value that is only known while the app runs.
pub(in crate::system_map) const HOLE: char = '\u{0}';

impl Shown {
    pub(super) fn whole(self) -> Option<String> {
        match self {
            Shown::Whole(text) => Some(text),
            Shown::Part(_) => None,
        }
    }

    pub(super) fn text(&self) -> &str {
        let (Shown::Whole(text) | Shown::Part(text)) = self;
        text
    }
}

/// What `this` stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum This {
    /// The object a method is written in.
    Object(At),
    /// An object of the class around it.
    OfClass,
    /// Whatever the function is called on.
    NotShown,
}

/// One step of a chain after a call: `.select("id")`.
pub(super) struct Step<'s> {
    pub name: &'s str,
    pub call: At,
}

#[derive(Clone, Copy)]
pub(super) struct Code<'p, 's> {
    pub program: &'p Program<'s>,
}

impl<'p, 's> Code<'p, 's> {
    pub(super) fn kind(self, at: At) -> &'static str {
        self.program.kind(at)
    }

    pub(super) fn text(self, at: At) -> &'s str {
        self.program.text(at)
    }

    pub(super) fn child(self, at: At, field: &str) -> Option<At> {
        let node = self.program.module(at.file)?.tree.child(at.node, field)?;
        Some(At {
            file: at.file,
            node,
        })
    }

    pub(super) fn children(self, at: At) -> Vec<At> {
        let here = |node| At {
            file: at.file,
            node,
        };
        self.program
            .module(at.file)
            .map_or_else(Vec::new, |m| m.tree.children(at.node).map(here).collect())
    }

    /// The node around `at`, wrappers that change no value left out.
    pub(super) fn around(self, at: At) -> Option<At> {
        let module = self.program.module(at.file)?;
        let mut node = at.node;
        while node != module.tree.root() {
            node = module.tree.parent(node);
            let wraps = matches!(
                module.tree.kind(node),
                "parenthesized_expression" | "as_expression" | "non_null_expression"
            );
            if !wraps {
                return Some(At {
                    file: at.file,
                    node,
                });
            }
        }
        None
    }

    pub(super) fn bare(self, at: At) -> At {
        self.program.module(at.file).map_or(at, |m| At {
            file: at.file,
            node: m.bare(at.node),
        })
    }

    pub(super) fn arguments(self, call: At) -> Vec<At> {
        let here = |node| At {
            file: call.file,
            node,
        };
        self.program.module(call.file).map_or_else(Vec::new, |m| {
            m.arguments(call.node).into_iter().map(here).collect()
        })
    }

    /// The object and the name of `object.name`.
    pub(super) fn member(self, at: At) -> Option<(At, &'s str)> {
        let at = self.bare(at);
        if self.kind(at) != "member_expression" {
            return None;
        }
        Some((
            self.child(at, "object")?,
            self.text(self.child(at, "property")?),
        ))
    }

    /// The object and the method a call runs.
    pub(super) fn method(self, call: At) -> Option<(At, &'s str)> {
        self.member(self.child(call, "function")?)
    }

    /// The value of `key` in an object literal, also behind a name.
    pub(super) fn field(self, object: At, key: &'s str) -> Option<At> {
        let Value::Code(object) = self.program.value(object) else {
            return None;
        };
        if self.kind(object) != "object" {
            return None;
        }
        self.children(object).into_iter().find_map(|pair| {
            let name = self.child(pair, "key").or_else(|| self.child(pair, "name"));
            let is = |at| crate::client_server::syntax::plain_key(self.text(at)) == key;
            match self.kind(pair) {
                "pair" if name.is_some_and(is) => self.child(pair, "value"),
                "method_definition" if name.is_some_and(is) => Some(pair),
                "shorthand_property_identifier" if is(pair) => Some(pair),
                _ => None,
            }
        })
    }

    /// Every text an expression may be.
    pub(super) fn texts(self, at: At) -> Vec<Shown> {
        let shown = |pieces: Vec<Piece<'_>>| {
            let mut out = String::new();
            let mut whole = true;
            for piece in pieces {
                match piece {
                    Piece::Text(text) => out.push_str(&text.replace(HOLE, "")),
                    _ => {
                        whole = false;
                        out.push(HOLE);
                    }
                }
            }
            if whole && !out.trim().is_empty() {
                Shown::Whole(out)
            } else {
                Shown::Part(out)
            }
        };
        Reader::new(self.program)
            .read(at)
            .into_iter()
            .map(shown)
            .collect()
    }

    /// The parameter of a function that a text is, when it is one whole.
    pub(super) fn parameter(self, at: At) -> Option<(At, usize)> {
        match self.program.value(at) {
            Value::Param(file, param) if param.path.is_empty() => Some((
                At {
                    file,
                    node: param.function,
                },
                param.index,
            )),
            _ => None,
        }
    }

    /// The package the object `at` comes from.
    pub(super) fn origin(self, at: At) -> Option<Origin<'s>> {
        let steps = Cell::new(MAX_ORIGIN_STEPS);
        let left = Left {
            depth: MAX_ORIGIN,
            steps: &steps,
        };
        self.origin_in(at, true, left)
    }

    /// `written` is whether the expression itself is looked at, and not the value of a name: the
    /// answer of a request that was given a name is no client.
    fn origin_in(self, at: At, written: bool, left: Left<'_>) -> Option<Origin<'s>> {
        let left = left.next()?;
        let bare = self.bare(at);
        let value = self.program.value(at);
        match value {
            // A file of the app that is not in the repository says nothing about where it came from.
            Value::Outside(outside) if is_own(outside.specifier) => None,
            Value::Outside(outside) => Some(Origin {
                specifier: outside.specifier,
                direct: Some(outside.path),
            }),
            Value::Param(file, param) => self.given(file, &param, left),
            Value::Code(code) => self.made_by(code, written && code == bare, left),
            Value::Unknown | Value::Absent => self.unshown(bare, written, left),
            _ => None,
        }
    }

    /// The package behind a name whose one value is not shown: one that is filled on first use, a
    /// part of an object or a field.
    fn unshown(self, bare: At, written: bool, left: Left<'_>) -> Option<Origin<'s>> {
        let given = self.program.given(bare).into_iter();
        let of_a_value = given
            .filter(|v| *v != bare)
            .find_map(|v| self.origin_in(v, false, left));
        if of_a_value.is_some() {
            return of_a_value;
        }
        let further = |from: Origin<'s>, names: &[&'s str]| {
            let direct = from.direct.map(|mut path| {
                path.extend(names);
                path
            });
            Origin { direct, ..from }
        };
        match self.kind(bare) {
            "member_expression" => {
                let (object, name) = self.member(bare)?;
                if self.kind(self.bare(object)) == "this" {
                    if let This::Object(holder) = self.this_at(object) {
                        return self.origin_in(self.field(holder, name)?, written, left);
                    }
                    let (file, declared) = self.field_type(bare, name)?;
                    return self.package_of_type(file, declared);
                }
                let from = self.origin_in(object, written, left)?;
                Some(further(from, &[name]))
            }
            "identifier" => {
                let module = self.program.module(bare.file)?;
                // `const { charges } = stripe`
                let Binding::Taken { from, path } =
                    module.binding(module.tree.text(bare.node), bare.node)?
                else {
                    return None;
                };
                let object = At {
                    file: bare.file,
                    node: *from,
                };
                Some(further(self.origin_in(object, false, left)?, path))
            }
            _ => None,
        }
    }

    /// The package behind an expression that makes something.
    fn made_by(self, at: At, written: bool, left: Left<'_>) -> Option<Origin<'s>> {
        let client = |from: Origin<'s>| Origin {
            direct: None,
            ..from
        };
        match self.kind(at) {
            "new_expression" => {
                let class = self.child(at, "constructor")?;
                self.origin_in(class, false, left).map(client)
            }
            "call_expression" => {
                if let Some(function) = self.program.callee(at) {
                    let returns = self.program.returns(function);
                    return returns
                        .into_iter()
                        .take(MAX_ORIGIN)
                        .find_map(|r| self.origin_in(r, false, left))
                        .map(client);
                }
                let function = self.child(at, "function")?;
                let from = self.origin_in(function, written, left)?;
                let gives = from.direct.is_some()
                    || written
                    || self
                        .member(function)
                        .is_some_and(|(_, name)| GIVES_CLIENT.contains(&name));
                gives.then(|| client(from))
            }
            "binary_expression" => [self.child(at, "right"), self.child(at, "left")]
                .into_iter()
                .flatten()
                .find_map(|side| self.origin_in(side, false, left)),
            "ternary_expression" => ["consequence", "alternative"]
                .into_iter()
                .filter_map(|f| self.child(at, f))
                .find_map(|side| self.origin_in(side, false, left)),
            "assignment_expression" => {
                let right = self.child(at, "right")?;
                self.origin_in(right, false, left)
            }
            "class_declaration" | "class" => self.origin_in(self.base_of(at)?, false, left),
            // `stripe[name]`: one of the parts of the client.
            "subscript_expression" => self.origin_in(self.child(at, "object")?, written, left),
            // `get client() { return new Stripe(key); }`
            "method_definition" if self.text(at).starts_with("get ") => {
                let returns = self.program.returns(at).into_iter().take(MAX_ORIGIN);
                returns
                    .into_iter()
                    .find_map(|r| self.origin_in(r, false, left))
                    .map(client)
            }
            _ => None,
        }
    }

    /// What the class at `class` extends.
    pub(super) fn base_of(self, class: At) -> Option<At> {
        let heritage = self
            .children(class)
            .into_iter()
            .find(|c| self.kind(*c) == "class_heritage")?;
        let first = self.children(heritage).into_iter().next()?;
        Some(self.child(first, "value").unwrap_or(first))
    }

    /// The package behind a parameter: the type it is declared with, or the call that hands it to
    /// this function (`prisma.$transaction(async (tx) => ...)`).
    fn given(self, file: FileId, param: &Param<'s>, left: Left<'_>) -> Option<Origin<'s>> {
        let function = At {
            file,
            node: param.function,
        };
        self.declared_type(function, param)
            .or_else(|| {
                let arguments = self.around(function)?;
                if self.kind(arguments) != "arguments" {
                    return None;
                }
                let call = self.around(arguments)?;
                let callee = self.child(call, "function")?;
                self.origin_in(callee, true, left)
            })
            .map(|from| Origin {
                direct: None,
                ..from
            })
    }

    fn declared_type(self, function: At, param: &Param<'s>) -> Option<Origin<'s>> {
        self.package_of_type(function.file, self.type_of(function, param)?)
    }

    /// The type a parameter is declared with. `{ db }: { db: Client }` names one type for each
    /// key: only a plain one is read.
    fn type_of(self, function: At, param: &Param<'s>) -> Option<NodeId> {
        let parameters = self.child(function, "parameters")?;
        let one = *self.children(parameters).get(param.index)?;
        let declared = self.child(one, "type")?;
        param.path.is_empty().then_some(declared.node)
    }

    /// The type of `this.name`: of the field, or of the parameter of the constructor that makes it
    /// (`constructor(private repo: Repo)`).
    fn field_type(self, at: At, name: &str) -> Option<(FileId, NodeId)> {
        let class = self.program.class_of(at)?;
        let members = self.children(self.child(class, "body")?);
        let is = |at: At, field: &str| self.child(at, field).is_some_and(|n| self.text(n) == name);
        let of_member = members.iter().find_map(|member| {
            if self.kind(*member) != "method_definition" {
                let named = is(*member, "name") || is(*member, "property");
                return named.then(|| self.child(*member, "type")).flatten();
            }
            let constructor = self.child(*member, "name")?;
            if self.text(constructor) != "constructor" {
                return None;
            }
            let parameters = self.children(self.child(*member, "parameters")?);
            let one = parameters.into_iter().find(|p| {
                let kinds = self.children(*p);
                let is_field = kinds
                    .iter()
                    .any(|k| matches!(self.kind(*k), "accessibility_modifier" | "readonly"));
                is_field && is(*p, "pattern")
            })?;
            self.child(one, "type")
        })?;
        Some((class.file, of_member.node))
    }

    /// The names of a type, the first ones of a long one.
    fn names_of_type(self, file: FileId, declared: NodeId) -> Vec<At> {
        let Some(module) = self.program.module(file) else {
            return Vec::new();
        };
        let names = module
            .tree
            .subtree(declared)
            .filter(|n| module.tree.is(*n, "type_identifier"));
        names
            .take(MAX_ORIGIN)
            .map(|node| At { file, node })
            .collect()
    }

    fn package_of_type(self, file: FileId, declared: NodeId) -> Option<Origin<'s>> {
        let module = self.program.module(file)?;
        let names = self.names_of_type(file, declared);
        names.into_iter().find_map(|at| {
            match module.binding(module.tree.text(at.node), at.node)? {
                Binding::Import { specifier, .. }
                    if self.program.import(file, specifier).is_none() =>
                {
                    Some(Origin {
                        specifier,
                        direct: None,
                    })
                }
                _ => None,
            }
        })
    }

    /// The class of the app that a type names.
    fn class_of_type(self, file: FileId, declared: NodeId) -> Option<Value<'s>> {
        let names = self.names_of_type(file, declared).into_iter();
        names
            .map(|at| self.program.name_at(at))
            .find_map(|value| match value {
                Value::Code(class) if is_class(self.kind(class)) => Some(Value::Instance(class)),
                _ => None,
            })
    }

    /// Everything that `at` may stand for, for an expression that has more than one value or whose
    /// value is only shown by its type or by what a function gives back.
    pub(super) fn values(self, at: At) -> Vec<Value<'s>> {
        self.values_counted(at).0
    }

    /// [`Code::values`] with the steps they took.
    fn values_counted(self, at: At) -> (Vec<Value<'s>>, usize) {
        let steps = Cell::new(MAX_ORIGIN_STEPS);
        let left = Left {
            depth: MAX_ORIGIN,
            steps: &steps,
        };
        let mut out = Vec::new();
        self.values_in(at, left, &mut out);
        (out, MAX_ORIGIN_STEPS - steps.get())
    }

    fn values_in(self, at: At, left: Left<'_>, out: &mut Vec<Value<'s>>) {
        let Some(left) = left.next() else { return };
        let each = |all: Vec<At>, out: &mut Vec<Value<'s>>| {
            for one in all {
                self.values_in(one, left, out);
            }
        };
        let bare = self.bare(at);
        match self.program.value(bare) {
            Value::Code(code) => match self.kind(code) {
                "call_expression" => match self.program.callee(code) {
                    Some(function) => each(self.program.returns(function), out),
                    None => out.push(Value::Code(code)),
                },
                "binary_expression" => each(self.sides(code, &["left", "right"]), out),
                "ternary_expression" => {
                    each(self.sides(code, &["consequence", "alternative"]), out);
                }
                "assignment_expression" | "augmented_assignment_expression" => {
                    each(self.sides(code, &["right"]), out);
                }
                _ => out.push(Value::Code(code)),
            },
            // `repo.all` of a parameter `repo`
            Value::Param(..) if self.kind(bare) == "member_expression" => {
                self.parts(bare, left, out);
            }
            Value::Param(file, param) => {
                let function = At {
                    file,
                    node: param.function,
                };
                if let Some(node) = param.default {
                    return each(vec![At { file, node }], out);
                }
                let class = self
                    .type_of(function, &param)
                    .and_then(|declared| self.class_of_type(file, declared));
                out.push(class.unwrap_or(Value::Param(file, param)));
            }
            Value::Unknown | Value::Absent => {
                let given: Vec<At> = self.program.given(bare);
                let given: Vec<At> = given.into_iter().filter(|v| *v != bare).collect();
                if !given.is_empty() {
                    return each(given, out);
                }
                self.parts(bare, left, out);
            }
            value => out.push(value),
        }
    }

    fn sides(self, at: At, fields: &[&str]) -> Vec<At> {
        fields.iter().filter_map(|f| self.child(at, f)).collect()
    }

    /// What `this` stands for at `at`.
    pub(super) fn this_at(self, at: At) -> This {
        let mut at = at;
        for _ in 0..MAX_SCOPES {
            let Some(up) = self.around(at) else {
                break;
            };
            match self.kind(up) {
                "class_body" => return This::OfClass,
                "method_definition" | "function_expression" | "generator_function" => {
                    let mut holder = self.around(up);
                    if let Some(pair) = holder.filter(|h| self.kind(*h) == "pair") {
                        holder = self.around(pair);
                    }
                    return match holder {
                        Some(h) if self.kind(h) == "object" => This::Object(h),
                        Some(h) if self.kind(h) == "class_body" => This::OfClass,
                        _ => This::NotShown,
                    };
                }
                "function_declaration" | "generator_function_declaration" => break,
                _ => at = up,
            }
        }
        This::NotShown
    }

    /// The values of `object.name` and of a name that is taken from an object.
    fn parts(self, bare: At, left: Left<'_>, out: &mut Vec<Value<'s>>) {
        let mut from = Vec::new();
        let names = match self.kind(bare) {
            "member_expression" => {
                let Some((object, name)) = self.member(bare) else {
                    return;
                };
                let this = match self.kind(self.bare(object)) {
                    "this" => Some(self.this_at(object)),
                    _ => None,
                };
                if let Some(This::Object(object)) = this {
                    from.push(Value::Code(object));
                } else if this.is_some() {
                    let declared = self.field_type(bare, name);
                    out.extend(declared.and_then(|(file, node)| self.class_of_type(file, node)));
                    let class = self.program.class_of(bare);
                    let method = class.and_then(|c| self.program.written_method(c, name));
                    out.extend(method.map(Value::Code));
                    return;
                } else if self.kind(self.bare(object)) == "super" {
                    let base = self.program.class_of(bare).and_then(|c| self.base_of(c));
                    from.extend(base.map(|b| match self.program.value(b) {
                        Value::Code(class) => Value::Instance(class),
                        value => value,
                    }));
                } else {
                    self.values_in(object, left, &mut from);
                }
                vec![name]
            }
            "identifier" => {
                let binding = self
                    .program
                    .module(bare.file)
                    .and_then(|m| m.binding(m.tree.text(bare.node), bare.node));
                let Some(Binding::Taken { from: node, path }) = binding else {
                    return;
                };
                let object = At {
                    file: bare.file,
                    node: *node,
                };
                self.values_in(object, left, &mut from);
                path.clone()
            }
            _ => return,
        };
        for mut value in from {
            for name in &names {
                let of_class = match &value {
                    Value::Instance(class) => self.program.written_method(*class, name),
                    _ => None,
                };
                value = match self.program.member_of(value, name) {
                    // A class below has a method of this name as well.
                    Value::Unknown => of_class.map_or(Value::Unknown, Value::Code),
                    value => value,
                };
            }
            if !matches!(value, Value::Unknown | Value::Absent) {
                out.push(value);
            }
        }
    }

    /// The calls that follow `call` in its chain, the next one first.
    pub(super) fn chain(self, call: At) -> Vec<Step<'s>> {
        let mut out = Vec::new();
        let mut at = call;
        while out.len() < MAX_CHAIN {
            let Some(member) = self.around(at) else { break };
            let Some(object) = self.child(member, "object") else {
                break;
            };
            if self.bare(object) != self.bare(at) {
                break;
            }
            let (Some(next), Some(name)) = (self.around(member), self.child(member, "property"))
            else {
                break;
            };
            let runs = self.child(next, "function").map(|f| self.bare(f)) == Some(member);
            if self.kind(next) != "call_expression" || !runs {
                break;
            }
            out.push(Step {
                name: self.text(name),
                call: next,
            });
            at = next;
        }
        out
    }

    /// The places an expression goes on from: itself, and where the name it is given is used.
    pub(super) fn carried(self, at: At) -> Vec<At> {
        let mut out = vec![at];
        let mut from = at;
        // `const ref = doc(db, "orders", id)`, with `await` in front as well.
        while let Some(up) = self.around(from) {
            match self.kind(up) {
                "await_expression" => from = up,
                "variable_declarator" => {
                    let name = self.child(up, "name");
                    let Some((module, name)) = self.program.module(at.file).zip(name) else {
                        break;
                    };
                    if module.tree.is(name.node, "identifier") {
                        let text = module.tree.text(name.node);
                        let (uses, _) = module.uses_of(text, name.node, MAX_CHAIN);
                        out.extend(uses.into_iter().map(|node| At {
                            file: at.file,
                            node,
                        }));
                    }
                    break;
                }
                _ => break,
            }
        }
        out
    }

    pub(super) fn is_function(self, at: At) -> bool {
        is_function(self.kind(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_given_to_each_other_end_after_a_counted_number_of_steps() {
        let names: Vec<String> = (0..60).map(|i| format!("a{i}")).collect();
        let mut text = String::new();
        for name in &names {
            text.push_str(&format!("let {name} = null;\n"));
        }
        // Each name gets every other one: every path through them would never end.
        for name in &names {
            for other in &names {
                text.push_str(&format!("{name} = {other} ?? {other}.b;\n"));
            }
        }
        text.push_str("a0();\n");
        let files = vec![("a.ts".to_string(), text)];
        let (program, _) = Program::read(&files, |_| true);
        let code = Code { program: &program };
        let file = program.file_at("a.ts").expect("the file is read");
        let call = *program
            .module(file)
            .expect("read")
            .calls
            .last()
            .expect("a call");
        let function = code.child(At { file, node: call }, "function").expect("a0");
        let (values, steps) = code.values_counted(function);
        assert!(steps <= MAX_ORIGIN_STEPS && steps > 100, "{steps}");
        assert!(values.len() <= steps);
        assert_eq!(code.origin(function), None);
    }
}
