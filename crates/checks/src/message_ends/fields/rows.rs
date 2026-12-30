//! The rows of a list in a message: `all.map((order) => ({ id: order.id }))` on the side that
//! sends, and `all.forEach((order) => show(order.id))` on the one that receives.
//!
//! A row stands in a path as one more step, [`EACH`], and what is in it comes behind that.

use std::cell::Cell;

use super::compare::OF_LISTS;
use super::given;
use super::taken::{parameters, From, Look};
use super::{Fields, Need, Path, Shape, What};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{plain_key, At, Value};

/// The step to each of the rows of a list. No name of a field is written so.
pub(in crate::message_ends) const EACH: &str = "[]";

/// What gives a list with some or all of the same rows.
pub(super) const SAME_ROWS: &[&str] = &[
    "filter",
    "reverse",
    "slice",
    "sort",
    "toReversed",
    "toSorted",
];

impl Path {
    /// Whether it is a part of what `outer` leads to.
    pub(super) fn is_in(&self, outer: &Path) -> bool {
        self.value == outer.value
            && self.fields.len() > outer.fields.len()
            && self.fields.starts_with(&outer.fields)
    }

    pub(super) fn is_a_row(&self) -> bool {
        self.fields.last().is_some_and(|last| last == EACH)
    }
}

impl Shape {
    /// The list of such rows.
    pub(in crate::message_ends) fn rows(row: Shape) -> Shape {
        match row {
            Shape::Unknown | Shape::Nothing => Shape::One(What::List),
            row => Shape::Rows(Box::new(row)),
        }
    }

    /// The field `field` of an object, or a row of a list.
    pub(in crate::message_ends) fn inside(&self, field: &str) -> Option<&Shape> {
        match self {
            Shape::Fields(fields) => fields.all.get(field),
            Shape::Rows(row) if field == EACH => Some(row),
            _ => None,
        }
    }

    /// Two rows of one list. A field that one of them lacks may be missing.
    pub(in crate::message_ends) fn beside(self, other: Shape) -> Shape {
        let (mut one, mut other) = match (self, other) {
            (Shape::Fields(one), Shape::Fields(other)) => (one, other),
            (one, other) => return one.or(other),
        };
        let mut all = Fields {
            open: one.open || other.open || one.from != other.from,
            may: std::mem::take(&mut one.may),
            from: std::mem::take(&mut one.from),
            ..Fields::default()
        };
        all.may.append(&mut other.may);
        for (name, shape) in one.all {
            match other.all.remove(&name) {
                Some(second) => {
                    all.all.insert(name, shape.beside(second));
                }
                None => {
                    all.may.insert(name);
                }
            }
        }
        all.may.extend(other.all.into_keys());
        Shape::Fields(all)
    }
}

/// The rows of a list while they are put together. `None` as long as there is none.
pub(super) type Rows = Option<Shape>;

pub(super) fn add(rows: &mut Rows, row: Shape) {
    *rows = Some(match rows.take() {
        Some(others) => others.beside(row),
        None => row,
    });
}

impl given::Look<'_, '_, '_> {
    /// The list `made`, seen from the place `at` that sends it. When the app gives its lists more
    /// than the language does, it may have any field.
    pub(super) fn list(&self, at: At, made: At, left: usize) -> Shape {
        if self.code.lists_have_more(OF_LISTS) {
            return Shape::Unknown;
        }
        let mut rows = None;
        self.rows_of(made, left, &mut rows);
        self.kept(at, made, left, &mut rows);
        Shape::rows(rows.unwrap_or(Shape::Unknown))
    }

    /// Whether a call gives a list whose rows may be shown.
    pub(super) fn is_a_list(&self, call: At) -> bool {
        match self.code.method(call) {
            Some((of, "from")) => self.code.program.text(of) == "Array",
            Some((of, "all")) => {
                let given = self.code.argument(call, 0);
                self.code.program.text(of) == "Promise"
                    && given.is_some_and(|given| self.is_mapped(given))
            }
            Some((_, "map")) => self.mapped_by(call, 0).is_some(),
            Some((of, name)) if SAME_ROWS.contains(&name) => {
                matches!(self.shape(of, 4), Shape::Rows(_) | Shape::One(What::List))
            }
            _ => false,
        }
    }

    fn is_mapped(&self, at: At) -> bool {
        let Value::Code(made) = self.code.program.value(at) else {
            return false;
        };
        self.code.program.kind(made) == "array"
            || matches!(self.code.method(made), Some((_, "map")))
                && self.mapped_by(made, 0).is_some()
    }

    fn mapped_by(&self, call: At, index: usize) -> Option<At> {
        let function = self.code.function(self.code.argument(call, index)?)?;
        is_function(self.code.program.kind(function)).then_some(function)
    }

    fn rows_of(&self, made: At, left: usize, rows: &mut Rows) {
        let program = self.code.program;
        let Some(module) = program.module(made.file) else {
            return add(rows, Shape::Unknown);
        };
        let tree = &module.tree;
        let here = |node| At { node, ..made };
        if tree.is(made.node, "array") {
            for item in tree.children(made.node) {
                match tree.kind(item) {
                    "comment" => {}
                    "spread_element" => {
                        let of = tree.children(item).next();
                        add(
                            rows,
                            of.map_or(Shape::Unknown, |of| self.row_in(here(of), left)),
                        );
                    }
                    _ => add(rows, self.shape(here(item), left)),
                }
            }
            return;
        }
        let row = match self.code.method(made) {
            Some((of, "from")) if program.text(of) == "Array" => {
                match self.code.argument(made, 1) {
                    Some(_) => self.given_by(made, 1, false, left),
                    None => Shape::Unknown,
                }
            }
            // `await Promise.all(rows.map(async (row) => ({ ... })))`
            Some((of, "all")) if program.text(of) == "Promise" => {
                let list = self.code.argument(made, 0).map(|list| program.value(list));
                match list {
                    Some(Value::Code(list))
                        if matches!(self.code.method(list), Some((_, "map"))) =>
                    {
                        self.given_by(list, 0, true, left)
                    }
                    _ => Shape::Unknown,
                }
            }
            Some((_, "map")) => self.given_by(made, 0, false, left),
            Some((of, name)) if SAME_ROWS.contains(&name) => self.row_in(of, left),
            _ => Shape::Unknown,
        };
        add(rows, row);
    }

    /// A row of the list that an expression holds.
    pub(super) fn row_in(&self, list: At, left: usize) -> Shape {
        match self.shape(list, left) {
            Shape::Rows(row) => *row,
            _ => Shape::Unknown,
        }
    }

    /// What the function that `call` gets as its value `index` makes of a row.
    fn given_by(&self, call: At, index: usize, waits: bool, left: usize) -> Shape {
        let program = self.code.program;
        let Some(function) = self.mapped_by(call, index) else {
            return Shape::Unknown;
        };
        let head = program.text(function);
        if head.starts_with("function*") || (head.starts_with("async") && !waits) {
            return Shape::Unknown;
        }
        // What it gets is a row of the other list, and no caller of a helper gives it.
        let asked = Cell::new(None);
        let inner = given::Look {
            by: self.by.clone(),
            asked: &asked,
            ..*self
        };
        let mut rows = None;
        for one in program.returns(function) {
            add(&mut rows, inner.shape(one, left));
        }
        rows.unwrap_or(Shape::Unknown)
    }
}

impl<'c, 'p, 's> Look<'c, 'p, 's> {
    /// `rows.forEach((row) => ...)`: what the function takes of each row, and what the call
    /// gives.
    pub(super) fn rows_taken(&mut self, call: At, name: &str, from: &From) -> After {
        let row = from.a_row();
        let places: &[usize] = match name {
            "map" | "forEach" | "filter" | "some" | "every" | "flatMap" | "find" | "findLast"
            | "findIndex" | "findLastIndex" => &[0],
            "sort" | "toSorted" => &[0, 1],
            "reduce" | "reduceRight" => &[1],
            _ => &[],
        };
        let given = self.code.argument(call, 0);
        let function = given.and_then(|given| self.code.function(given));
        if let (Some(function), false) = (function, places.is_empty()) {
            let module = self.module(function.file);
            let is_it = is_function(self.code.program.kind(function));
            let all = module.filter(|_| is_it);
            let all = all.map(|module| parameters(module, function.node));
            let all = all.unwrap_or_default();
            for at in places {
                if let Some(parameter) = all.get(*at) {
                    self.parameter(function, *parameter, &row);
                }
            }
        }
        match name {
            _ if SAME_ROWS.contains(&name) && name != "slice" => After::SameRows,
            "find" | "findLast" | "pop" | "shift" => After::Row,
            _ => After::Nothing,
        }
    }

    /// `Object.assign(order, { open: true })`, `$.extend(order, more)`: the receiver puts more into
    /// the message, and what the call gives is the message too.
    pub(super) fn fills_up(&mut self, call: At, given: At, from: &From) -> bool {
        const FILLS: &[&str] = &[
            "$.extend",
            "Object.assign",
            "_.assign",
            "_.assignIn",
            "_.defaults",
            "_.defaultsDeep",
            "_.extend",
            "_.merge",
            "angular.extend",
            "jQuery.extend",
        ];
        let program = self.code.program;
        let called = self.module(call.file).and_then(|module| {
            let called = module.tree.child(call.node, "function")?;
            Some(module.tree.text(called))
        });
        if !called.is_some_and(|called| FILLS.contains(&called)) {
            return false;
        }
        let all = self.code.arguments(call).into_iter();
        // `$.extend(true, order, more)`
        let mut all = all.filter(|one| program.kind(*one) != "true");
        if all.next() != Some(given) {
            return false;
        }
        for more in all {
            let keys = self.keys_in(more);
            for key in keys.iter().flatten() {
                let inner = From {
                    path: from.path.with(key),
                    ..from.clone()
                };
                self.read(more, &inner, Need::Set, None, &[]);
            }
            if keys.is_none() {
                self.filled.push(from.path.clone());
            }
        }
        self.place(call, from);
        true
    }

    /// The keys of an object that is written out.
    fn keys_in(&self, at: At) -> Option<Vec<&'s str>> {
        let Value::Code(made) = self.code.program.value(at) else {
            return None;
        };
        let tree = &self.module(made.file)?.tree;
        tree.is(made.node, "object").then_some(())?;
        let keys = tree.children(made.node).map(|member| {
            let key = match tree.kind(member) {
                "pair" => tree.child(member, "key")?,
                "method_definition" => tree.child(member, "name")?,
                "shorthand_property_identifier" => member,
                _ => return None,
            };
            let is_plain = !tree.is(key, "computed_property_name");
            is_plain.then(|| plain_key(tree.text(key)))
        });
        keys.collect()
    }

    /// Whether `rows[0]` or `rows[at]` is a row, and no letter of a text or part of an object: a
    /// field of it is read, and `at` counts in a loop.
    pub(super) fn is_a_row_of(&self, member: At) -> bool {
        let Some(module) = self.module(member.file) else {
            return false;
        };
        let tree = &module.tree;
        let up = tree.parent(member.node);
        let is_called = tree.is(tree.parent(up), "call_expression")
            && tree.child(tree.parent(up), "function") == Some(up);
        let is_read = tree.child(up, "object") == Some(member.node)
            && tree.child(up, "property").is_some()
            && !is_called;
        let index = tree.child(member.node, "index").filter(|_| is_read);
        index.is_some_and(|index| match tree.kind(index) {
            "number" => true,
            "identifier" => {
                let mut node = member.node;
                loop {
                    let up = tree.parent(node);
                    if up == node {
                        return false;
                    }
                    let first = tree.child(up, "initializer");
                    let counts = first.filter(|_| tree.is(up, "for_statement"));
                    let mut names = counts.into_iter().flat_map(|first| tree.children(first));
                    if names.any(|one| {
                        let name = tree.child(one, "name");
                        name.is_some_and(|name| tree.text(name) == tree.text(index))
                    }) {
                        return true;
                    }
                    node = up;
                }
            }
            _ => false,
        })
    }
}

/// What a call on a list gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum After {
    SameRows,
    Row,
    Nothing,
}

impl From {
    pub(super) fn a_row(&self) -> From {
        From {
            path: self.path.with(EACH),
            rows_at: Some(self.by.len()),
            ..self.clone()
        }
    }

    /// Whether it stands in the function that a list runs for each row. What that gives back is no
    /// answer of the function around it.
    pub(super) fn is_in_rows(&self) -> bool {
        self.rows_at == Some(self.by.len())
    }
}
