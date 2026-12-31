//! The values that a sender in JavaScript or TypeScript gives a message.

use std::cell::Cell;

use super::sorted_out::is_looked_at;
use super::{Body, Fields, Given, Shape, What};
use crate::client_server::app::flow::{uses, Act, Reach, Start};
use crate::client_server::app::kept::is_changed;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{plain_key, At, Value};
use crate::message_ends::code::written::Runs;
use crate::message_ends::code::Code;

/// Objects in objects, names for names, functions that give a value back.
const MAX_DEPTH: usize = 6;
/// Of a function that more places run, the values of its callers aren't looked at.
const MAX_CALLERS: usize = 40;
/// A service that calls a gateway that sends.
const MAX_HOPS: usize = 3;
const REACH: Reach = Reach {
    everywhere: false,
    copies: false,
    steps: 400,
};

/// The values `values` of the message that `call` sends. `by` is the call of the helper around it
/// that is looked at, when one is.
pub(in crate::message_ends) fn given(
    code: &Code<'_, '_>,
    values: &[At],
    call: At,
    by: Option<At>,
) -> Given {
    let asked = Cell::new(None);
    let mut way: Vec<At> = by.into_iter().collect();
    let mut found = given_by(code, values, call, &way, &asked);
    // `const tell = (order) => socket.emit("paid", order)`, and those who call the caller.
    if let Some(function) = asked.get() {
        let mut each = Vec::new();
        way.truncate(1);
        let of = Of { code, values, call };
        if of.each_caller(function, &way, MAX_HOPS, &mut each) {
            found.either = each;
            return found;
        }
    }
    // `paid ? { total } : { why }`
    let branches = values.iter().enumerate().find_map(|(at, value)| {
        let Value::Code(made) = code.program.value(*value) else {
            return None;
        };
        let tree = &code.program.module(made.file)?.tree;
        tree.is(made.node, "ternary_expression").then_some(())?;
        let of = |field| {
            let node = tree.child(made.node, field)?;
            Some(At { node, ..made })
        };
        Some((at, of("consequence")?, of("alternative")?))
    });
    if let Some((at, one, other)) = branches {
        let each = [one, other].map(|branch| {
            let mut values = values.to_vec();
            values[at] = branch;
            Body::Given(given_by(code, &values, call, &way, &Cell::new(None)))
        });
        found.either = each.to_vec();
    }
    found
}

/// A message whose values the callers of the function around it give.
struct Of<'a, 'p, 's> {
    code: &'a Code<'p, 's>,
    values: &'a [At],
    pub(super) call: At,
}

impl Of<'_, '_, '_> {
    /// The message as every caller of `function` gives it. `false` when nobody is seen to call it.
    fn each_caller(&self, function: At, way: &[At], left: usize, each: &mut Vec<Body>) -> bool {
        let left = left.checked_sub(1);
        let callers = left.and_then(|_| self.code.callers_of(function));
        let Some((calls, is_all)) = callers else {
            return false;
        };
        if each.len() + calls.len() > MAX_CALLERS {
            return false;
        }
        for by in calls.iter().filter(|by| **by != self.call) {
            if way.contains(by) {
                continue;
            }
            let mut way = way.to_vec();
            way.push(*by);
            let asked = Cell::new(None);
            let given = given_by(self.code, self.values, self.call, &way, &asked);
            let next = asked.get().filter(|next| *next != function);
            let is_split =
                next.is_some_and(|next| self.each_caller(next, &way, left.unwrap_or(0), each));
            if !is_split {
                each.push(Body::Given(given));
            }
        }
        if !is_all {
            let given = given_by(self.code, self.values, self.call, way, &Cell::new(None));
            each.push(Body::Given(given));
        }
        !each.is_empty()
    }
}

fn given_by(
    code: &Code<'_, '_>,
    values: &[At],
    call: At,
    by: &[At],
    asked: &Cell<Option<At>>,
) -> Given {
    let mut found = Given::default();
    let look = Look {
        code,
        call,
        sends: call,
        by: by.to_vec(),
        asked,
    };
    for value in values {
        if code.program.kind(*value) == "spread_element" {
            // `(name, ...rest) => socket.emit(name, ...rest)`
            let first = by.first().copied().filter(|by| *by != call);
            let rest = code.program.rest_of(*value).zip(first);
            let Some((rest, by)) = rest else {
                found.open = true;
                break;
            };
            let more = code.arguments(by).into_iter().skip(rest.index);
            let look = Look {
                call: by,
                by: Vec::new(),
                ..look
            };
            for value in more {
                if code.program.kind(value) == "spread_element" {
                    found.open = true;
                    break;
                }
                found.values.push(look.shape(value, MAX_DEPTH));
            }
            break;
        }
        let mut shape = look.shape(*value, MAX_DEPTH);
        changed(code, *value, &mut shape);
        found.values.push(shape);
        found.said.push(said(code, *value));
    }
    found
}

/// `cols` of `cols` and of `size.cols`.
fn said(code: &Code<'_, '_>, value: At) -> String {
    let Some(module) = code.program.module(value.file) else {
        return String::new();
    };
    let tree = &module.tree;
    let name = match tree.kind(value.node) {
        "identifier" => Some(value.node),
        _ => tree.child(value.node, "property"),
    };
    name.map_or(String::new(), |name| tree.text(name).to_string())
}

/// What is left of an object after the changes by the name at `used`: `delete data.nick`.
pub(in crate::message_ends) fn changed(code: &Code<'_, '_>, used: At, shape: &mut Shape) {
    let Shape::Fields(fields) = shape else {
        return;
    };
    let changes = code.changes_of(used);
    for (at, change) in changes.iter().enumerate() {
        if change.value.is_some() || change.when == Runs::After {
            continue;
        }
        let again = changes.iter().skip(at + 1);
        let again = again.filter(|c| c.key == change.key && c.value.is_some());
        let again: Vec<Runs> = again
            .map(|c| c.when)
            .filter(|w| *w != Runs::After)
            .collect();
        if again.contains(&Runs::Always) {
            continue;
        }
        match &change.key {
            Some(key) => {
                fields.all.remove(key);
                fields.is_gone(key);
            }
            None => fields.all.clear(),
        }
        fields.open |= change.key.is_none() || change.when == Runs::Maybe || !again.is_empty();
    }
}

pub(super) struct Look<'c, 'p, 's> {
    pub(super) code: &'c Code<'p, 's>,
    /// The call whose arguments are looked at.
    pub(super) call: At,
    /// The call that sends the message.
    pub(super) sends: At,
    /// The calls that lead to it, of the helpers around it.
    pub(super) by: Vec<At>,
    /// The function whose caller gives a value.
    pub(super) asked: &'c Cell<Option<At>>,
}

impl<'s> Look<'_, '_, 's> {
    pub(super) fn shape(&self, at: At, left: usize) -> Shape {
        let Some(left) = left.checked_sub(1) else {
            return Shape::Unknown;
        };
        let program = self.code.program;
        let value = match program.value(at) {
            Value::Unknown => self.first_value(at).unwrap_or(Value::Unknown),
            value => value,
        };
        let made = match value {
            Value::Code(made) => made,
            // The helper around the call gets it from its caller.
            Value::Param(file, param) if param.path.is_empty() && param.default.is_none() => {
                let of = At {
                    file,
                    node: param.function,
                };
                if let Some(shape) = self.set_anew(at, of, param.index, left) {
                    return shape;
                }
                let by = self.by.iter().copied();
                let mut by = by.filter(|by| *by != self.sends && self.is_run_by(of, *by));
                let by = by.next();
                let given = by.and_then(|by| Some((by, self.code.argument(by, param.index)?)));
                return match given.filter(|(_, given)| *given != at) {
                    Some((by, given)) => {
                        let rest = self.by.iter().copied().filter(|other| *other != by);
                        let look = Look {
                            by: rest.collect(),
                            call: by,
                            ..*self
                        };
                        let shape = look.shape(given, left);
                        match is_looked_at(self.code, at, of) {
                            true => shape.or_not_sent(),
                            false => shape,
                        }
                    }
                    None => {
                        if by.is_some() {
                            return Shape::Unknown;
                        }
                        self.asked.set(self.asked.get().or(Some(of)));
                        self.got(at, (file, &param))
                    }
                };
            }
            Value::Param(file, param) => return self.got(at, (file, &param)),
            Value::Global(path) if path == ["undefined"] => return Shape::Nothing,
            _ => {
                let checked = self.data_of_a_check(at);
                return checked.map_or(Shape::Unknown, Shape::Fields);
            }
        };
        let Some(module) = program.module(made.file) else {
            return Shape::Unknown;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: made.file,
            node,
        };
        match tree.kind(made.node) {
            "object" => Shape::Fields(self.object(at, made, left)),
            "string" | "template_string" => Shape::One(What::Text),
            "number" => Shape::One(What::Number),
            "true" => Shape::Is(true),
            "false" => Shape::Is(false),
            "null" | "undefined" => Shape::Nothing,
            "array" => self.list(at, made, left),
            kind if is_function(kind) => Shape::One(What::Function),
            "ternary_expression" => {
                let of = |field| tree.child(made.node, field).map(here);
                match (of("consequence"), of("alternative")) {
                    (Some(one), Some(other)) => self.shape(one, left).or(self.shape(other, left)),
                    _ => Shape::Unknown,
                }
            }
            "unary_expression" if tree.text(made.node).starts_with('!') => Shape::One(What::Truth),
            "binary_expression" => {
                let operator = tree.child(made.node, "operator");
                match operator.map_or("", |o| tree.text(o)) {
                    "===" | "!==" | "==" | "!=" | "<" | ">" | "<=" | ">=" | "in" | "instanceof" => {
                        Shape::One(What::Truth)
                    }
                    "-" | "*" | "/" | "%" => Shape::One(What::Number),
                    _ => Shape::Unknown,
                }
            }
            "call_expression" if self.is_a_list(made) => self.list(at, made, left),
            "call_expression" => self.called(at, made, left),
            "new_expression" => self.described_by_the_code(made, left),
            _ => Shape::Unknown,
        }
    }

    /// Whether `by` is a call of `function`, and not of another one around it:
    /// `(name) => new Promise((resolve) => socket.emit(name, resolve))`.
    fn is_run_by(&self, function: At, by: At) -> bool {
        if let Some(called) = self.code.program.callee(by) {
            return called == function;
        }
        self.code.is_called_by(function, by)
    }

    /// What a call gives: a known one, or a function of the repository with one `return`.
    fn called(&self, at: At, call: At, left: usize) -> Shape {
        let program = self.code.program;
        if let Some(text) = self.text_of_got(call, left) {
            return text;
        }
        let known = program.module(call.file).and_then(|module| {
            let called = module.tree.child(call.node, "function")?;
            match module.tree.text(called) {
                "String" | "JSON.stringify" => Some(What::Text),
                "Number" | "parseInt" | "parseFloat" | "Date.now" => Some(What::Number),
                "Boolean" => Some(What::Truth),
                "Object.keys" | "Object.values" | "Object.entries" | "Array.from" => {
                    Some(What::List)
                }
                _ => None,
            }
        });
        if known == Some(What::List) {
            return self.list(at, call, left);
        }
        if let Some(what) = known {
            return Shape::One(what);
        }
        let from = self.code.called_from(call);
        if from.is_some_and(|(package, path)| package.is_empty() && path == ["JSON", "parse"]) {
            return self.parsed(call, left);
        }
        if self.puts_together(call) {
            return self.together(call, left);
        }
        let Some(function) = program.callee(call) else {
            return self.described_by_the_code(call, left);
        };
        let is_awaited = program.module(call.file).is_some_and(|module| {
            let up = module.tree.parent(call.node);
            module.tree.is(up, "await_expression")
        });
        let is_plain = program.module(function.file).is_some_and(|module| {
            let head = module.tree.text(function.node);
            let is_later = head.starts_with("async");
            (!is_later || is_awaited && !head.contains("function*"))
                && !head.starts_with("function*")
        });
        match program.returns(function).as_slice() {
            [only] if is_plain => {
                // `build(order)` that gives back `{ order }`
                let by = std::iter::once(call).chain(self.by.iter().copied());
                let inner = Look {
                    by: by.collect(),
                    call,
                    ..*self
                };
                let mut shape = inner.shape(*only, left);
                if let Shape::Fields(fields) = &mut shape {
                    self.kept_object(call, left, fields);
                }
                shape
            }
            _ => Shape::Unknown,
        }
    }

    /// A document of a database, or what a check leaves of a message.
    fn described_by_the_code(&self, made: At, left: usize) -> Shape {
        let found = self.document(made).or_else(|| self.checked(made));
        let Some(mut fields) = found else {
            return Shape::Unknown;
        };
        self.kept_object(made, left, &mut fields);
        Shape::Fields(fields)
    }

    fn object(&self, at: At, made: At, left: usize) -> Fields {
        let program = self.code.program;
        let mut fields = Fields::default();
        let Some(module) = program.module(made.file) else {
            fields.open = true;
            return fields;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: made.file,
            node,
        };
        for member in tree.children(made.node) {
            match tree.kind(member) {
                "pair" => match (tree.child(member, "key"), tree.child(member, "value")) {
                    (Some(key), Some(value)) if !tree.is(key, "computed_property_name") => {
                        let shape = self.shape(here(value), left);
                        fields
                            .all
                            .insert(plain_key(tree.text(key)).to_string(), shape);
                    }
                    _ => fields.open = true,
                },
                "shorthand_property_identifier" => {
                    let shape = self.shape(here(member), left);
                    fields.all.insert(tree.text(member).to_string(), shape);
                }
                "method_definition" => match tree.child(member, "name") {
                    Some(name) => {
                        let shape = Shape::One(What::Function);
                        fields
                            .all
                            .insert(plain_key(tree.text(name)).to_string(), shape);
                    }
                    None => fields.open = true,
                },
                "spread_element" => match tree.children(member).next() {
                    Some(from) => fields.spread(self.maybe(here(from), left)),
                    None => fields.open = true,
                },
                "comment" => {}
                _ => fields.open = true,
            }
        }
        if is_changed(program, at, None) {
            self.changes(made, left, &mut fields);
        } else if self.is_given_back(made) {
            self.kept_object(made, left, &mut fields);
        }
        fields
    }

    /// `...(paid && { total })`: the fields may be there.
    fn maybe(&self, at: At, left: usize) -> Shape {
        let Some(module) = self.code.program.module(at.file) else {
            return Shape::Unknown;
        };
        let tree = &module.tree;
        let node = module.bare(at.node);
        let part = |field| {
            let node = tree.child(node, field)?;
            Some(self.shape(At { node, ..at }, left))
        };
        // `...more` of a caller that gives nothing there.
        if let Value::Param(file, param) = self.code.program.value(at) {
            let of = At {
                file,
                node: param.function,
            };
            let mut by = self.by.iter().copied();
            let by = by.find(|by| self.is_run_by(of, *by));
            let given = by.map(|by| self.code.arguments(by));
            let is_nothing = given.is_some_and(|given| {
                let is_spread = |at: &At| self.code.program.kind(*at) == "spread_element";
                given.len() <= param.index && !given.iter().any(is_spread)
            });
            if is_nothing && param.path.is_empty() && param.default.is_none() {
                return Shape::Fields(Fields::default());
            }
        }
        let (one, other) = match tree.kind(node) {
            "binary_expression" => (Some(Shape::Fields(Fields::default())), part("right")),
            "ternary_expression" => (part("consequence"), part("alternative")),
            _ => return self.shape(at, left),
        };
        let some = |shape: Option<Shape>| match shape {
            Some(Shape::Nothing) => Shape::Fields(Fields::default()),
            Some(shape) => shape,
            None => Shape::Unknown,
        };
        some(one).or(some(other))
    }

    /// `order.total = 5` after the object was made. Any other change may add every field.
    fn changes(&self, made: At, left: usize, fields: &mut Fields) {
        let mut leaves = self.is_given_back(made);
        for one in uses(self.code.program, &[Start::Made(made)], REACH).uses {
            match (one.path.as_slice(), one.act) {
                ([field], Act::Written(_)) if *field != "*" => {
                    fields.all.insert((*field).to_string(), Shape::Unknown);
                }
                // A change further in.
                ([field, ..], Act::Written(_) | Act::Called(_)) if *field != "*" => {
                    fields.all.insert((*field).to_string(), Shape::Unknown);
                }
                ([_, ..], Act::Leaves(_)) | (_, Act::Copied) => {}
                ([], Act::Leaves(Some(call))) if self.only_reads(call) => {}
                ([], Act::Leaves(Some(call))) => match self.code.changed_in_a_list(call) {
                    Some(changed) => {
                        for field in changed {
                            fields.all.insert(field.to_string(), Shape::Unknown);
                        }
                    }
                    None => leaves = true,
                },
                _ => leaves = true,
            }
        }
        // It goes to code that this doesn't follow, or to a caller.
        if leaves && !fields.open {
            self.kept_object(made, left, fields);
        }
    }

    /// Whether a call that gets the object leaves it as it is: the one that sends it.
    pub(super) fn only_reads(&self, call: At) -> bool {
        call == self.call
            || call == self.sends
            || self.by.contains(&call)
            || self.code.program.module(call.file).is_some_and(|module| {
                let called = module.tree.child(call.node, "function");
                let name = called.map_or("", |c| module.tree.text(c));
                name.starts_with("console.") || name == "JSON.stringify"
            })
            || self.put_in_by_a_package(call, None) == Some(&[])
    }

    /// `Object.assign({}, note, { at: now() })`
    fn puts_together(&self, call: At) -> bool {
        let from = self.code.called_from(call);
        from.is_some_and(|(package, path)| package.is_empty() && path == ["Object", "assign"])
    }

    fn together(&self, call: At, left: usize) -> Shape {
        let look = Look {
            by: self.by.clone(),
            call,
            ..*self
        };
        let mut fields = Fields::default();
        for one in self.code.arguments(call) {
            match self.code.program.kind(one) {
                "spread_element" => fields.open = true,
                _ => fields.spread(look.maybe(one, left)),
            }
        }
        self.kept_object(call, left, &mut fields);
        Shape::Fields(fields)
    }

    /// The fields that such a call puts into its value at `index`. `None` when it isn't one, or
    /// when it doesn't show them.
    pub(super) fn puts_in(&self, call: At, index: usize) -> Option<Vec<String>> {
        self.puts_together(call).then_some(())?;
        let mut found = Vec::new();
        for more in self.code.arguments(call).into_iter().skip(1) {
            if index > 0 {
                break;
            }
            match self.shape(more, 2) {
                Shape::Fields(more) if !more.open && more.from.is_empty() => {
                    found.extend(more.all.into_keys().chain(more.may));
                }
                _ => return None,
            }
        }
        Some(found)
    }
}
