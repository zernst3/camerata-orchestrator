//! The names in an object that a query gets: the row or the rows of a write, the arguments of a
//! function.

use std::collections::BTreeSet;

use super::changes;
use super::clients::Clients;
use super::made;
use super::rest;
use super::schema;
use super::typed::{self, Typed};
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};

/// The names of every row.
#[derive(Debug, Default)]
pub(super) struct Names {
    pub(super) names: BTreeSet<String>,
    /// The ones of these that only some forms of the row have.
    pub(super) sometimes: BTreeSet<String>,
    /// Whether these are all.
    pub(super) all: bool,
    /// Whether a condition decides which of them are there.
    pub(super) varies: bool,
    /// Whether some of them stand only in a type, so that a value may hold more.
    pub(super) by_type: bool,
    /// The tables and functions whose types from the live database a part of it has.
    pub(super) of: BTreeSet<String>,
    /// The functions of the app that made a part of it, each with its call.
    made_by: Vec<(At, At)>,
    /// How many functions with several rows stand around it.
    deep: usize,
    /// How often its type may still be read.
    types: usize,
    /// The values on the way to this one: `row = rest` with `const { id, ...rest } = row`.
    way: Vec<At>,
}

/// How many values lead to one another.
const MAX_WAY: usize = 200;

/// How often the value behind a name is read before its type.
const MAX_DEEP: usize = 4;

/// The names of the row or the rows at `at`. `is_own`: whether a type there belongs to this query
/// alone, and not to a helper that writes to more than one table.
pub(super) fn names(program: &Clients<'_, '_>, at: At, is_own: bool) -> Names {
    let mut found = Names {
        all: true,
        types: if is_own { MAX_DEEP } else { 0 },
        ..Names::default()
    };
    found.follow(program, vec![at]);
    found
}

impl Names {
    /// Nothing yet, for a part of this row.
    fn part(&self) -> Names {
        Names {
            all: true,
            made_by: self.made_by.clone(),
            deep: self.deep,
            types: self.types,
            way: self.way.clone(),
            ..Names::default()
        }
    }

    /// The names of the value at `at` alone, without its type.
    fn behind(&self, program: &Clients<'_, '_>, at: At) -> Names {
        let mut found = self.part();
        found.types -= 1;
        let mut open = Vec::new();
        found.all = read(program, at, &mut found, &mut open).is_some();
        for one in open {
            let mut inside = found.part();
            inside.follow(program, vec![one]);
            found.take(inside);
        }
        found
    }

    fn follow(&mut self, program: &Clients<'_, '_>, mut open: Vec<At>) {
        let mut steps = MAX_USES;
        while let Some(at) = open.pop() {
            let Some(left) = steps.checked_sub(1) else {
                self.all = false;
                break;
            };
            steps = left;
            // What leads back to itself has no names that are not on the way already.
            if self.way.contains(&at) {
                continue;
            }
            self.all &= self.way.len() < MAX_WAY;
            self.way.push(at);
            // What the value shows is exact, and its type is what is left when it shows too little.
            let can_read = self.types > 0;
            let typed = can_read.then(|| typed::of_value(program, at)).flatten();
            let Some(typed) = typed else {
                self.all &= read(program, at, self, &mut open).is_some();
                continue;
            };
            let by_value = self.behind(program, at);
            if by_value.all {
                self.take(by_value);
            } else {
                self.add(by_value.shown());
                self.add(typed);
                self.by_type = true;
            }
        }
    }

    /// One of the rows that a function may give.
    fn or(mut self, other: Names) -> Names {
        let names = self.shown().or(other.shown());
        self.take(other);
        self.sometimes = names.sometimes;
        self
    }

    fn shown(&self) -> Typed {
        Typed {
            names: self.names.clone(),
            sometimes: self.sometimes.clone(),
            ..Typed::default()
        }
    }

    fn add(&mut self, names: Typed) {
        let names = self.shown().with(names);
        (self.names, self.sometimes) = (names.names, names.sometimes);
        self.of.extend(names.of);
    }

    /// The rows that a function gives in different places: one of them, with the names of it alone.
    fn one_of(&mut self, program: &Clients<'_, '_>, rows: Vec<At>, open: &mut Vec<At>) {
        if rows.len() < 2 {
            return open.extend(rows);
        }
        self.varies = true;
        self.deep += 1;
        if self.deep > MAX_DEEP {
            self.all = false;
            return;
        }
        let each = rows.into_iter().map(|row| {
            let mut found = self.part();
            found.follow(program, vec![row]);
            found
        });
        if let Some(one) = each.reduce(Names::or) {
            self.take(one);
        }
        self.deep -= 1;
    }

    fn take(&mut self, other: Names) {
        self.add(other.shown());
        self.of.extend(other.of);
        self.all &= other.all;
        self.varies |= other.varies;
        self.by_type |= other.by_type;
        self.made_by.extend(other.made_by);
    }
}

/// Read what stands at `at`: the names go into `found`, and what is behind it into `open`. `None`
/// when some names are not shown.
fn read(program: &Clients<'_, '_>, at: At, found: &mut Names, open: &mut Vec<At>) -> Option<()> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let node = module.bare(at.node);
    let here = |node| At {
        file: at.file,
        node,
    };
    match tree.kind(node) {
        "object" => {
            let mut all = Some(());
            for member in tree.children(node) {
                all = all.and(own_name(module, member, &mut found.names, |from| {
                    open.push(here(from))
                }));
            }
            all
        }
        "array" => {
            open.extend(tree.children(node).map(here));
            Some(())
        }
        // A list in a list: `[...lines, last]`.
        "spread_element" => {
            open.push(here(tree.children(node).next()?));
            Some(())
        }
        "null" | "undefined" | "false" => Some(()),
        "ternary_expression" => {
            found.varies = true;
            open.push(here(tree.child(node, "consequence")?));
            open.push(here(tree.child(node, "alternative")?));
            Some(())
        }
        "binary_expression" => {
            found.varies = true;
            // `...(note && { note })`
            if tree.child(node, "operator").map(|o| tree.text(o)) != Some("&&") {
                open.push(here(tree.child(node, "left")?));
            }
            open.push(here(tree.child(node, "right")?));
            Some(())
        }
        "call_expression" => {
            if let Some(names) = schema::checked(program, here(node)) {
                found.add(names);
                return Some(());
            }
            if let Some(copied) = made::copied(program, here(node)) {
                found.varies = true;
                open.extend(copied);
                return Some(());
            }
            if let Some(function) = program.callee(here(node)) {
                found.made_by.push((function, here(node)));
            }
            let made = made::by_call(program, here(node))?;
            found.one_of(program, made, open);
            Some(())
        }
        // `result.row`, of a function that gives `{ row }` or `{ error }`
        "member_expression" => {
            if let Some(names) = schema::checked(program, here(node)) {
                found.add(names);
                return Some(());
            }
            match made::field(program, here(node)) {
                Some(made) => {
                    let later = changes::of_field(module, node)?;
                    open.extend(later.rows.into_iter().map(here));
                    found.varies |= !later.names.is_empty();
                    found.names.extend(later.names);
                    found.one_of(program, made, open);
                    Some(())
                }
                None => behind(program, here(node), found, open),
            }
        }
        "identifier" | "shorthand_property_identifier" => {
            let values = changes::values(module, node);
            let later = changes::of_name(module, node, values.as_ref())?;
            open.extend(later.rows.into_iter().map(here));
            found.varies |= !later.names.is_empty();
            found.names.extend(later.names);
            if let Some((from, taken)) = rest::of(program, here(node)) {
                let left = match from {
                    rest::From::Value(value) => {
                        let mut whole = found.part();
                        whole.types = whole.types.saturating_sub(1);
                        whole.follow(program, vec![value]);
                        whole
                    }
                    rest::From::Type(typed) => {
                        let typed = typed::of_type(program, typed)?;
                        Names {
                            all: true,
                            by_type: true,
                            names: typed.names,
                            sometimes: typed.sometimes,
                            of: typed.of,
                            ..Names::default()
                        }
                    }
                };
                // A type of the live database has the names that were taken out too.
                let shows_all = left.all && left.of.is_empty();
                let mut left = left;
                left.names.retain(|name| !taken.contains(name));
                left.of.clear();
                found.take(left);
                return shows_all.then_some(());
            }
            if let Some(names) = schema::checked(program, here(node)) {
                found.add(names);
                return Some(());
            }
            // `{ rows }` with `const rows = [...]`
            if tree.is(node, "shorthand_property_identifier") {
                if let Some(Binding::Value(value)) = module.binding(tree.text(node), node) {
                    open.push(here(*value));
                    return Some(());
                }
            }
            if let Some(values) = values {
                let given: Vec<At> = values.all.into_iter().map(here).collect();
                (!given.is_empty()).then_some(())?;
                found.one_of(program, given, open);
                return Some(());
            }
            // Before its value: that one says nothing of what a list got later.
            match made::taken_out(program, here(node)) {
                Some(made) => {
                    found.one_of(program, made, open);
                    Some(())
                }
                None => behind(program, here(node), found, open),
            }
        }
        _ => behind(program, here(node), found, open),
    }
}

fn behind(program: &Program<'_>, at: At, found: &mut Names, open: &mut Vec<At>) -> Option<()> {
    match program.value(at) {
        Value::Code(value) if value != at => {
            open.push(value);
            Some(())
        }
        // `rows.map((row) => ({ ...row, at }))`: an item of the list.
        Value::Param(file, param)
            if param.path.is_empty() && param.index == 0 && {
                is_each(program, file, param.function)
            } =>
        {
            let tree = &program.module(file)?.tree;
            let call = tree.parent(tree.parent(param.function));
            let list = tree.child(tree.child(call, "function")?, "object")?;
            open.push(At { file, node: list });
            Some(())
        }
        // `toRow(body)` with `const toRow = (row) => ({ ...row, at })`: what the call gives it.
        Value::Param(file, param) if param.path.is_empty() => {
            let is_its = |made: &At| made.file == file && made.node == param.function;
            let calls = found.made_by.iter().filter(|(made, _)| is_its(made));
            let mut given = Vec::new();
            for (_, call) in calls {
                let module = program.module(call.file)?;
                let node = *module.arguments(call.node).get(param.index)?;
                given.push(At { node, ..*call });
            }
            open.extend(&given);
            (!given.is_empty()).then_some(())
        }
        _ => None,
    }
}

/// The names that stand in the object at `at` itself, under no condition.
pub(super) fn written(program: &Program<'_>, at: At) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let at = match program.value(at) {
        Value::Code(value) => value,
        _ => at,
    };
    let Some(module) = program.module(at.file) else {
        return names;
    };
    let node = module.bare(at.node);
    if module.tree.is(node, "object") {
        for member in module.tree.children(node) {
            let _ = own_name(module, member, &mut names, |_| {});
        }
    }
    names
}

/// Whether the function runs on each item of a list.
fn is_each(program: &Program<'_>, file: FileId, function: NodeId) -> bool {
    let Some(module) = program.module(file) else {
        return false;
    };
    let tree = &module.tree;
    let list = tree.parent(function);
    let method = tree
        .is(list, "arguments")
        .then(|| tree.child(tree.child(tree.parent(list), "function")?, "property"));
    let method = method.flatten().map(|p| tree.text(p));
    matches!(method, Some("map" | "flatMap" | "forEach" | "filter"))
}

fn own_name(
    module: &Module<'_>,
    member: NodeId,
    names: &mut BTreeSet<String>,
    mut open: impl FnMut(NodeId),
) -> Option<()> {
    let tree = &module.tree;
    let name = match tree.kind(member) {
        // What is `undefined` is not sent.
        "pair"
            if tree
                .child(member, "value")
                .is_some_and(|v| tree.text(v) == "undefined") =>
        {
            return Some(());
        }
        "pair" => plain_key(
            tree.text(
                tree.child(member, "key")
                    .filter(|key| !tree.is(*key, "computed_property_name"))?,
            ),
        ),
        "shorthand_property_identifier" => tree.text(member),
        "spread_element" => {
            open(tree.children(member).next()?);
            return Some(());
        }
        _ => return None,
    };
    names.insert(name.to_string());
    Some(())
}
