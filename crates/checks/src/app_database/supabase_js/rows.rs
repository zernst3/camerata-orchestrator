//! The names in an object that a query gets: the row or the rows of a write, the arguments of a
//! function.

use std::collections::BTreeSet;

use super::changes;
use super::clients::Clients;
use super::items;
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
    /// The ones of these that every form of the row has.
    always: BTreeSet<String>,
    /// The ones of these that a form does not have whose names are all written out.
    lost: BTreeSet<String>,
    /// Whether these are all.
    pub(super) all: bool,
    /// Whether a condition decides which of them are there.
    pub(super) varies: bool,
    /// Whether some of them stand only in a type, so that a value may hold more.
    pub(super) by_type: bool,
    /// The tables and functions whose types from the live database a part of it has.
    pub(super) of: BTreeSet<String>,
    /// Whether there is no row at all: `null`, an empty list.
    is_none: bool,
    /// Whether this is a part of a row: `...more`.
    is_a_part: bool,
    /// Whether the query gets it by a name, so that what chose its form may choose the query too.
    by_name: bool,
    /// The other queries that get the same row.
    shared: changes::Shared,
    /// The functions of the app that made a part of it, each with its call.
    made_by: Vec<(At, At)>,
    /// How many functions with several rows stand around it.
    deep: usize,
    /// How often its type may still be read.
    types: usize,
    /// The values on the way to this one: `row = rest` with `const { id, ...rest } = row`.
    way: Vec<At>,
    /// How many values may still be read, for all parts together.
    left: usize,
    /// Where the query gets it, when it is the same object that another name or a list holds.
    later: Option<At>,
}

/// What is known about the forms that a row may have.
#[derive(Debug, Clone, Copy)]
struct Choice {
    /// Each form reaches the query, so that a wrong name in one of them is a wrong name.
    is_shown: bool,
    /// So does a form that lacks a name.
    lacks: bool,
}

const EACH: Choice = Choice {
    is_shown: true,
    lacks: true,
};
const PERHAPS: Choice = Choice {
    is_shown: true,
    lacks: false,
};
/// `return { error }` beside `return row`
const OF_A_FUNCTION: Choice = Choice {
    is_shown: false,
    lacks: false,
};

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
        left: MAX_USES,
        ..Names::default()
    };
    found.follow(program, vec![at]);
    found
}

impl Names {
    /// The names that some form of the row does not have, each with whether that form is shown.
    pub(super) fn in_some(&self) -> impl Iterator<Item = (&String, bool)> + '_ {
        let some = self.names.difference(&self.always);
        some.map(|name| (name, self.lost.contains(name)))
    }

    /// Nothing yet, for a form of this row.
    fn form(&self) -> Names {
        Names {
            all: true,
            is_a_part: self.is_a_part,
            by_name: self.by_name,
            shared: self.shared,
            made_by: self.made_by.clone(),
            deep: self.deep,
            types: self.types,
            way: self.way.clone(),
            left: self.left,
            later: self.later,
            ..Names::default()
        }
    }

    /// What only some of the rows have may be what a condition keeps from the query.
    fn only_perhaps(&mut self) {
        let some = self.names.difference(&self.always);
        self.sometimes = some.cloned().collect();
        self.lost.clear();
    }

    /// Nothing yet, for what is copied into this row.
    fn part(&self) -> Names {
        Names {
            is_a_part: true,
            later: None,
            ..self.form()
        }
    }

    /// The names of the value at `at` alone, without its type.
    fn behind(&mut self, program: &Clients<'_, '_>, at: At) -> Names {
        let mut found = self.form();
        found.types -= 1;
        let mut open = Vec::new();
        let is_shown = read(program, at, &mut found, &mut open).is_some();
        found.all &= is_shown;
        for one in open {
            let mut inside = found.form();
            inside.follow(program, vec![one]);
            found.take(inside);
        }
        found
    }

    fn follow(&mut self, program: &Clients<'_, '_>, mut open: Vec<At>) {
        while let Some(at) = open.pop() {
            // What leads back to itself has no names that are not on the way already.
            if self.way.contains(&at) {
                continue;
            }
            let Some(left) = self
                .left
                .checked_sub(1)
                .filter(|_| self.way.len() < MAX_WAY)
            else {
                self.all = false;
                break;
            };
            self.left = left;
            self.way.push(at);
            // What the value shows is exact, and its type is what is left when it shows too little.
            let can_read = self.types > 0;
            let typed = can_read.then(|| typed::of_value(program, at)).flatten();
            let Some(typed) = typed else {
                let is_shown = read(program, at, self, &mut open).is_some();
                self.all &= is_shown;
                continue;
            };
            let by_value = self.behind(program, at);
            if by_value.all {
                self.take(by_value);
            } else {
                self.always.extend(by_value.always.iter().cloned());
                self.left = by_value.left;
                self.add(by_value.shown());
                self.add(typed);
                self.by_type = true;
            }
        }
    }

    fn shown(&self) -> Typed {
        Typed {
            names: self.names.clone(),
            sometimes: self.sometimes.clone(),
            ..Typed::default()
        }
    }

    fn add(&mut self, names: Typed) {
        let always = names.names.difference(&names.sometimes);
        self.always.extend(always.cloned());
        self.lost.retain(|name| !names.names.contains(name));
        let names = self.shown().with(names);
        (self.names, self.sometimes) = (names.names, names.sometimes);
        self.of.extend(names.of);
    }

    /// A name that the object at hand has for certain.
    fn own(&mut self, name: String) {
        self.sometimes.remove(&name);
        self.lost.remove(&name);
        self.always.insert(name.clone());
        self.names.insert(name);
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
        self.by_name = true;
        self.choose(program, rows, OF_A_FUNCTION);
        self.deep -= 1;
    }

    /// The forms that a row may have, or the rows of a list.
    fn choose(&mut self, program: &Clients<'_, '_>, forms: Vec<At>, choice: Choice) {
        let mut all = Vec::new();
        for at in forms {
            let mut form = self.form();
            form.follow(program, vec![at]);
            self.left = form.left;
            all.push(form);
        }
        self.take_one(all, choice);
    }

    /// One of these forms.
    fn take_one(&mut self, mut forms: Vec<Names>, choice: Choice) {
        // `if (isNew) insert(row); else update(row)`: each query gets the form that is made for it.
        let choice = Choice {
            is_shown: choice.is_shown && self.shared != changes::Shared::WithAnotherTable,
            lacks: choice.lacks && self.shared == changes::Shared::No,
        };
        let mut one = self.form();
        let is_none = |form: &Names| form.is_none && form.names.is_empty() && form.all;
        one.is_none = forms.iter().all(is_none);
        if !self.is_a_part {
            // No row is no form of a row.
            forms.retain(|form| !is_none(form));
        }
        for form in &forms {
            one.names.extend(form.names.iter().cloned());
        }
        for name in &one.names {
            let has = |form: &Names| form.names.contains(name);
            let is_sure = |form: &Names| has(form) && !form.sometimes.contains(name);
            let is_always = forms.iter().all(|form| form.always.contains(name));
            let is_known = match choice.is_shown {
                true => forms.iter().any(is_sure),
                false => forms.iter().all(is_sure),
            };
            if is_always {
                one.always.insert(name.clone());
            }
            if !is_known {
                one.sometimes.insert(name.clone());
            }
            let is_written = |form: &Names| {
                form.all && !form.by_type && form.of.is_empty() && !form.names.is_empty()
            };
            let lacks = |form: &Names| {
                form.lost.contains(name) || (choice.lacks && is_written(form) && !has(form))
            };
            if forms.iter().any(lacks) {
                one.lost.insert(name.clone());
            }
        }
        for form in forms {
            one.all &= form.all;
            one.varies |= form.varies;
            one.by_type |= form.by_type;
            one.of.extend(form.of);
            one.made_by.extend(form.made_by);
        }
        self.take(one);
    }

    /// The names of another part of the same row.
    fn take(&mut self, other: Names) {
        self.lost.retain(|name| !other.names.contains(name));
        let lost = other.lost.iter().filter(|name| !self.names.contains(*name));
        let lost: Vec<String> = lost.cloned().collect();
        let shown = self.shown().with(other.shown());
        (self.names, self.sometimes) = (shown.names, shown.sometimes);
        self.lost.extend(lost);
        self.always.extend(other.always);
        self.of.extend(other.of);
        self.all &= other.all;
        self.varies |= other.varies;
        self.by_type |= other.by_type;
        self.is_none |= other.is_none;
        self.left = self.left.min(other.left);
        for made in other.made_by {
            if !self.made_by.contains(&made) {
                self.made_by.push(made);
            }
        }
    }

    /// What the code did with it after it was made.
    fn change(&mut self, names: Vec<(String, bool)>) {
        self.varies |= !names.is_empty();
        for (name, is_sure) in names {
            if is_sure {
                self.own(name);
                continue;
            }
            self.lost.remove(&name);
            let is_new = self.names.insert(name.clone());
            match self.shared {
                changes::Shared::WithAnotherTable if is_new => {
                    self.sometimes.insert(name);
                }
                changes::Shared::WithAnotherTable => {}
                _ => {
                    self.sometimes.remove(&name);
                }
            }
        }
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
            let mut own = BTreeSet::new();
            let mut parts = Vec::new();
            for member in tree.children(node) {
                all = all.and(own_name(module, member, &mut own, |from| {
                    parts.push(here(from))
                }));
            }
            for from in parts {
                let mut part = found.part();
                part.follow(program, vec![from]);
                found.take(part);
            }
            found.is_none = false;
            own.into_iter().for_each(|name| found.own(name));
            all
        }
        "array" => {
            let rows: Vec<At> = tree.children(node).map(here).collect();
            found.is_none |= rows.is_empty();
            match rows.len() {
                0 | 1 => open.extend(rows),
                _ => found.choose(program, rows, EACH),
            }
            Some(())
        }
        // A list in a list: `[...lines, last]`.
        "spread_element" => {
            open.push(here(tree.children(node).next()?));
            Some(())
        }
        "null" | "undefined" | "false" => {
            found.is_none = true;
            Some(())
        }
        "ternary_expression" | "binary_expression" => {
            found.varies = true;
            let (forms, mut choice) = forms_of(module, node)?;
            choice.lacks &= !found.by_name;
            let forms: Vec<At> = forms.into_iter().map(here).collect();
            if let ([only], false) = (forms.as_slice(), found.is_a_part) {
                open.push(*only);
                return Some(());
            }
            let mut all = Vec::new();
            if forms.len() == 1 {
                // `...(note && { note })`
                all.push(Names {
                    is_none: true,
                    ..found.form()
                });
            }
            for at in forms {
                let mut form = found.form();
                form.follow(program, vec![at]);
                found.left = form.left;
                all.push(form);
            }
            found.take_one(all, choice);
            Some(())
        }
        "call_expression" => {
            if let Some(names) = schema::checked(program, here(node)) {
                found.add(names);
                return Some(());
            }
            // Another object from here on.
            found.later = None;
            if let Some(copied) = made::copied(program, here(node)) {
                found.varies = true;
                for from in copied.of {
                    let mut part = found.part();
                    part.follow(program, vec![from]);
                    if copied.by_name {
                        part.sometimes = part.names.clone();
                        part.always.clear();
                        part.lost.clear();
                    }
                    found.take(part);
                }
                found.is_none = false;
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
                    found.later = None;
                    let mut own = found.form();
                    let mut inside = Vec::new();
                    own.one_of(program, made, &mut inside);
                    own.follow(program, inside);
                    changed(program, found, own, later, here(node));
                    Some(())
                }
                None => behind(program, here(node), found, open),
            }
        }
        "identifier" | "shorthand_property_identifier" => {
            let values = changes::values(module, node);
            // The same object under another name or in a list, which goes on changing until the
            // query gets it.
            let later = found.later.filter(|at| at.file == here(node).file);
            let until = later.map(|at| at.node).filter(|_| values.is_none());
            let later = changes::of_name(module, node, values.as_ref(), until)?;
            let place = found.later.unwrap_or(here(node));
            found.by_name = true;
            found.shared = found.shared.max(changes::shared(module, node));
            found.later = Some(place);
            let mut own = found.form();
            let mut inside = Vec::new();
            let all = of_a_name(program, here(node), values, &mut own, &mut inside);
            own.follow(program, inside);
            own.all &= all.is_some();
            changed(program, found, own, later, place);
            Some(())
        }
        _ => behind(program, here(node), found, open),
    }
}

/// What `row` is with what the code did with it before the query at `place` got it.
fn changed(
    program: &Clients<'_, '_>,
    found: &mut Names,
    own: Names,
    later: changes::Changes,
    place: At,
) {
    found.left = own.left;
    let mut forms = vec![own];
    for node in later.rows {
        let mut row = found.form();
        row.later = Some(place);
        row.follow(program, vec![At { node, ..place }]);
        found.left = row.left;
        forms.push(row);
    }
    match forms.len() {
        1 => forms.into_iter().for_each(|own| found.take(own)),
        _ => found.take_one(forms, EACH),
    }
    found.change(later.names);
}

/// The expressions that a condition chooses from: `a ? x : y`, `a || x`, `a && x`.
fn forms_of(module: &Module<'_>, node: NodeId) -> Option<(Vec<NodeId>, Choice)> {
    let tree = &module.tree;
    let mut found = Vec::new();
    let mut choice = EACH;
    let mut left = vec![node];
    while let Some(node) = left.pop() {
        let node = module.bare(node);
        match tree.kind(node) {
            "ternary_expression" => {
                left.push(tree.child(node, "alternative")?);
                left.push(tree.child(node, "consequence")?);
            }
            "binary_expression" => {
                choice = PERHAPS;
                left.push(tree.child(node, "right")?);
                if tree.child(node, "operator").map(|o| tree.text(o)) != Some("&&") {
                    left.push(tree.child(node, "left")?);
                }
            }
            _ => found.push(node),
        }
    }
    Some((found, choice))
}

/// What the name at `at` stands for, before anything changed it.
fn of_a_name(
    program: &Clients<'_, '_>,
    at: At,
    values: Option<changes::Values>,
    found: &mut Names,
    open: &mut Vec<At>,
) -> Option<()> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let node = at.node;
    if let Some((from, taken)) = rest::of(program, at) {
        let mut left = match from {
            rest::From::Value(value) => {
                let mut whole = found.form();
                whole.types = whole.types.saturating_sub(1);
                whole.later = None;
                whole.follow(program, vec![value]);
                whole
            }
            rest::From::Type(typed) => {
                let mut whole = found.form();
                whole.add(typed::of_type(program, typed)?);
                whole.by_type = true;
                whole
            }
        };
        // A type of the live database has the names that were taken out too.
        let shows_all = left.all && left.of.is_empty();
        for names in [&mut left.names, &mut left.always, &mut left.lost] {
            names.retain(|name| !taken.contains(name));
        }
        left.of.clear();
        found.take(left);
        return shows_all.then_some(());
    }
    if let Some(names) = schema::checked(program, at) {
        found.add(names);
        return Some(());
    }
    if let Some(values) = values {
        let given: Vec<At> = values.all.iter().copied().map(here).collect();
        (!given.is_empty()).then_some(())?;
        if given.len() < 2 {
            open.extend(given);
            return Some(());
        }
        found.varies = true;
        let choice = match values.is_each {
            true => EACH,
            false => PERHAPS,
        };
        found.choose(program, given, choice);
        return Some(());
    }
    if let Some(Binding::Value(value)) = module.binding(tree.text(node), node) {
        // `{ rows }` with `const rows = [...]`, and `const same = row`
        let is_a_name = tree.is(module.bare(*value), "identifier");
        if is_a_name || tree.is(node, "shorthand_property_identifier") {
            open.push(here(*value));
            return Some(());
        }
    }
    // Before its value: that one says nothing of what a list got later.
    match made::taken_out(program, at) {
        Some(made) => {
            found.one_of(program, made, open);
            Some(())
        }
        None => behind(program, at, found, open),
    }
}

fn behind(program: &Clients<'_, '_>, at: At, found: &mut Names, open: &mut Vec<At>) -> Option<()> {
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
            // An empty list has no item, and not one without names.
            (found.later, found.is_a_part) = (None, false);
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
            found.later = None;
            open.extend(&given);
            (!given.is_empty()).then_some(())
        }
        _ => {
            let (list, each_comes) = items::of(program, at)?;
            let mut item = Names {
                is_a_part: false,
                later: None,
                ..found.form()
            };
            item.follow(program, vec![list]);
            if !each_comes {
                item.only_perhaps();
            }
            // An empty list has no item, and not one without names.
            item.is_none = false;
            found.take(item);
            Some(())
        }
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
