//! Descriptions that an object of the repository holds in a field: `ToolEntry(schema=schema)`,
//! and `entry.schema` wherever such an object is.

use std::collections::{BTreeSet, HashMap};

use super::{bare, At, Bound, Level, Part, Parts, PythonProgram, Value};
use crate::tool_ends::python::makers::{by_name, fields_in_order};

impl<'s> Parts<'_, 's> {
    /// Find the fields that hold a part of a description, by their names.
    pub(super) fn find_fields(&mut self) {
        let program = self.program;
        let mut fields: HashMap<&'s str, Vec<At>> = HashMap::new();
        for call in program.all("call") {
            for (field, at) in fields_given(program, call) {
                if self.of(at).is_some() {
                    fields.entry(field).or_default().push(at);
                }
            }
        }
        for left in program.all("attribute") {
            let Some(at) = set_in_init(program, left) else {
                continue;
            };
            let field = program.child(left, "attribute").map(|n| program.source(n));
            if let Some(field) = field.filter(|_| self.of(at).is_some()) {
                fields.entry(field).or_default().push(at);
            }
        }
        self.fields = fields;
        self.forget();
    }

    /// What the field at `at` of an object holds, when nothing shows which object it is.
    pub(super) fn field(&self, at: At) -> Option<Part> {
        let field = self.program.child(at, "attribute")?;
        let field = self.program.source(field);
        let held = self.fields.get(field)?.iter();
        if let Some(known) = self.held_as.borrow().get(field) {
            return known.clone();
        }
        let found = held.map(|at| self.of(*at)).fold(None, Part::join);
        if self.depth.get() <= 1 {
            let mut held_as = self.held_as.borrow_mut();
            held_as.insert(field, found.clone());
        }
        found
    }

    /// The tool whose name `entry.name` is.
    pub(super) fn named_by_field(&self, at: At) -> Option<Part> {
        let field = self.program.child(at, "attribute")?;
        if self.program.source(field) != "name" {
            return None;
        }
        let on = self.program.source(self.program.child(at, "object")?);
        let beside = self.program.tree(at.file)?;
        // `{**entry.schema, "name": entry.name}`: both of one object.
        let dict = beside.parent(beside.parent(at.node));
        let mut inside = beside
            .subtree(dict)
            .filter(|n| beside.is(*n, "attribute"))
            .map(|node| At { node, ..at });
        let part = inside.find_map(|one| {
            let holder = self.program.source(self.program.child(one, "object")?);
            self.field(one).filter(|_| holder == on)
        })?;
        Some(part.at(Level::Tool))
    }

    /// Whether `at` is given to a field of an object of the repository.
    pub(super) fn goes_into_a_field(&self, call: At, at: At) -> bool {
        let mut given = fields_given(self.program, call).into_iter();
        given.any(|(field, one)| one == at && self.fields.contains_key(field))
    }

    /// The tools that a change with the value at `at` is for, when that comes from a field that
    /// only some are taken in with: `entry.overrides()`.
    pub(super) fn only_for(&self, at: At) -> Option<BTreeSet<usize>> {
        let program = self.program;
        let at = bare(program, at);
        let from = match program.kind(at) {
            "identifier" => {
                let name = program.name_at(at)?;
                let mut from = None;
                for bound in program.bound(at.file, name) {
                    let Bound::Value(node) = bound else {
                        return None;
                    };
                    let value = At { node: *node, ..at };
                    if program.source(value) == "None" {
                        continue;
                    }
                    if from.replace(value).is_some() {
                        return None;
                    }
                }
                from?
            }
            _ => at,
        };
        let from = match program.kind(from) {
            "call" => program.child(from, "function")?,
            _ => from,
        };
        let field = program.source(program.child(from, "attribute")?);
        let mut parameters = BTreeSet::new();
        for call in program.all("call") {
            let mut given = fields_given(program, call).into_iter();
            let Some((_, value)) = given.find(|(name, _)| *name == field) else {
                continue;
            };
            let Value::Param { function, index } = program.value(value) else {
                return None;
            };
            parameters.insert((function.file, function.node, index));
        }
        let [(file, node, index)] = parameters.into_iter().collect::<Vec<_>>()[..] else {
            return None;
        };
        let function = At { file, node };
        let mut tools = BTreeSet::new();
        for call in program.callers(function) {
            let given = program.given(*call, function);
            if given.iter().any(|(i, _)| *i == index) {
                // One that is not read by itself may be any of them.
                tools.extend(self.written.get(call)?.tools.iter().copied());
            }
        }
        Some(tools)
    }
}

/// What a call gives the fields of a dataclass of the repository.
fn fields_given<'s>(program: &PythonProgram<'s>, call: At) -> Vec<(&'s str, At)> {
    let class = program.child(call, "function").map(|c| program.value(c));
    let Some(Value::Code(class)) = class else {
        return Vec::new();
    };
    if program.kind(class) != "class_definition" || program.callee(call).is_some() {
        return Vec::new();
    }
    let fields: Vec<&str> = fields_in_order(program, class)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let given = by_name(program, call, &fields).list.into_iter();
    let known = |key: &str| fields.iter().copied().find(|field| *field == key);
    given
        .filter_map(|(key, at)| Some((known(&key)?, at)))
        .collect()
}

/// The value of `self.schema = schema` in an `__init__`.
fn set_in_init(program: &PythonProgram<'_>, left: At) -> Option<At> {
    let tree = program.tree(left.file)?;
    let up = tree.parent(left.node);
    let is_set = tree.is(up, "assignment") && tree.field(left.node) == "left";
    let on = program.child(left, "object").filter(|_| is_set)?;
    let function = program.function_of(left)?;
    let name = program.child(function, "name")?;
    let is_own = program.source(on) == "self" && program.source(name) == "__init__";
    let right = tree.child(up, "right").filter(|_| is_own)?;
    Some(At {
        node: right,
        ..left
    })
}
