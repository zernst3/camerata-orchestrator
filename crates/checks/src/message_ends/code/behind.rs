//! The functions that stand behind something that is called: `take(message)` in a function that
//! gets `take`, `listeners.forEach((f) => f(message))`, `handlers.get(type)(message)`.

use std::collections::{BTreeMap, BTreeSet};

use super::stored::one_of;
use super::*;
use crate::client_server::syntax::module::Binding;

/// Names, lists and callers looked through, one after the other.
const MAX_BEHIND: usize = 6;

/// A function, and what it is kept under when it stands in a table: `when("paid", f)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::message_ends) struct Behind {
    pub(in crate::message_ends) function: At,
    /// The expression of the name.
    pub(in crate::message_ends) under: Option<At>,
    /// What the table was asked with: `type` of `handlers.get(type)`.
    pub(in crate::message_ends) asked: Option<At>,
    /// Whether it only runs when nothing else is there: `other` of `handlers[type] ?? other`.
    pub(in crate::message_ends) is_other: bool,
}

/// Tables in one table: `{ ...paid, ...left }`.
const MAX_TABLES: usize = 24;

/// A table of functions, and whether the code shows all of it.
#[derive(Debug, Clone, Copy)]
pub(in crate::message_ends) struct Table {
    pub(in crate::message_ends) at: At,
    pub(in crate::message_ends) complete: bool,
}

/// All that may stand there.
#[derive(Debug, Clone, Default)]
pub(in crate::message_ends) struct AllBehind {
    pub(in crate::message_ends) found: Vec<Behind>,
    /// The tables that are asked, by what they are asked with.
    pub(in crate::message_ends) tables: BTreeMap<At, Table>,
    pub(in crate::message_ends) complete: bool,
}

/// Which callers of the functions around a place count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::message_ends) enum Callers {
    /// Each of them gets every message.
    All,
    /// The message has its name from this one: `on("paid", f)`.
    Only(At),
    #[default]
    NotKnown,
}

impl Callers {
    /// For a name that the call `by` gives, or one that is the same for each caller.
    pub(in crate::message_ends) fn of(by: Option<By>) -> Self {
        by.map_or(Callers::All, |by| Callers::Only(by.call))
    }
}

/// What a parameter or an expression is for one caller.
#[derive(Clone)]
enum One<'s> {
    Code(At),
    Param(ParamRef<'s>),
    Unknown,
}

impl<'p, 's> Code<'p, 's> {
    /// What runs when `called` is called. Only for what the program can't name itself.
    pub(in crate::message_ends) fn behind(&self, called: At, of: Callers) -> AllBehind {
        let mut found = AllBehind {
            complete: true,
            ..AllBehind::default()
        };
        let own = match of {
            Callers::All => None,
            _ => self.param_around(called),
        };
        match (own, of) {
            (Some(param), Callers::Only(call)) => {
                let is_it = |by: &&By| by.sure && by.call == call;
                let is_one = self
                    .callers(param.function)
                    .calls
                    .iter()
                    .any(|by| is_it(&by));
                match given(self.program, &param, &self.arguments(call)) {
                    Given::Code(at) if is_one => self.add_behind(at, MAX_BEHIND, &mut found),
                    _ => found.complete = false,
                }
            }
            (Some(_), _) => found.complete = false,
            (None, _) => self.add_behind(called, MAX_BEHIND, &mut found),
        }
        found.found.sort();
        found.found.dedup();
        found.complete &= !found.found.is_empty() || !found.tables.is_empty();
        found
    }

    /// The names that a table is asked for with a fixed text, `handlers.get("*")` and
    /// `handlers.default`. They needn't be names of messages.
    pub(in crate::message_ends) fn asked_by_name(&self, table: At) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for (file, place) in self.places_of_table(table).unwrap_or_default() {
            let Some(module) = self.program.module(file) else {
                continue;
            };
            let tree = &module.tree;
            let up = tree.parent(place);
            let over = tree.parent(up);
            let is_set =
                tree.is(over, "assignment_expression") && tree.child(over, "left") == Some(up);
            if is_set || tree.child(up, "object") != Some(place) {
                continue;
            }
            let whole = if tree.child(over, "function") == Some(up) {
                over
            } else {
                up
            };
            // `ON.PAID(message)`
            let is_called = whole == over && asked(module, whole).is_none();
            if !is_called && !runs_it(module, whole) {
                continue;
            }
            match asked(module, whole).or_else(|| asked(module, up)) {
                Some((_, key)) => {
                    let is_text = matches!(
                        tree.kind(key),
                        "string" | "identifier" | "member_expression"
                    );
                    let names = is_text.then(|| self.names(At { file, node: key }));
                    let names = names.into_iter().flatten();
                    found.extend(names.filter_map(|n| n.pattern.plain().map(ToString::to_string)));
                }
                None => {
                    let key = tree.child(up, "property").map(|key| tree.text(key));
                    found.extend(key.map(ToString::to_string));
                }
            }
        }
        found
    }

    /// Every place of a table: in its own file, and in those that import it.
    fn places_of_table(&self, table: At) -> Option<Vec<(FileId, NodeId)>> {
        let module = self.program.module(table.file)?;
        let bare = At {
            node: module.bare(table.node),
            ..table
        };
        let own = table_places(module, bare.node);
        let is_name = module.tree.is(bare.node, "identifier");
        let made = match self.program.value(bare) {
            Value::Code(made) if is_name => made,
            _ => return own.map(|all| all.into_iter().map(|node| (table.file, node)).collect()),
        };
        if let Some(known) = self.tables.borrow().get(&made) {
            return known.clone();
        }
        let found = self
            .places_of_made(made)
            .or_else(|| own.map(|all| all.into_iter().map(|node| (table.file, node)).collect()));
        self.tables.borrow_mut().insert(made, found.clone());
        found
    }

    /// The places of the name that `made` is given, in its file and in all that import it.
    fn places_of_made(&self, made: At) -> Option<Vec<(FileId, NodeId)>> {
        let home = self.program.module(made.file)?;
        let tree = &home.tree;
        let mut up = tree.parent(made.node);
        while matches!(
            tree.kind(up),
            "as_expression" | "satisfies_expression" | "parenthesized_expression"
        ) {
            up = tree.parent(up);
        }
        let here = match tree.child(up, "name") {
            Some(name) if tree.is(name, "identifier") => table_places(home, name)?,
            // `export default { paid: f }`
            None if tree.is(up, "export_statement") => vec![made.node],
            _ => return None,
        };
        let here = here.into_iter();
        let mut found: Vec<(FileId, NodeId)> = here.map(|node| (made.file, node)).collect();
        for (file, module) in self.program.files().filter(|(file, _)| *file != made.file) {
            for (name, binding) in module.bindings() {
                if !matches!(binding, Binding::Import { .. }) {
                    continue;
                }
                if matches!(self.program.named(file, name), Value::Code(at) if at == made) {
                    let places = module.places_of(name).iter();
                    let places = places.filter(|p| !is_in_import(module, **p));
                    found.extend(places.map(|node| (file, *node)));
                }
            }
        }
        Some(found)
    }

    /// The parameter that `at` is, when it is one of a function around it.
    fn param_around(&self, at: At) -> Option<ParamRef<'s>> {
        let Value::Param(file, param) = self.program.value(at) else {
            return None;
        };
        let param = ParamRef::new(file, &param);
        self.around(at).contains(&param.function).then_some(param)
    }

    fn add_behind(&self, at: At, left: usize, found: &mut AllBehind) {
        let Some(left) = left.checked_sub(1) else {
            found.complete = false;
            return;
        };
        let Some(module) = self.program.module(at.file) else {
            found.complete = false;
            return;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let (first, others) = alternatives(module, at.node);
        if !others.is_empty() {
            self.add_behind(here(first), left, found);
            for other in others {
                let from = found.found.len();
                self.add_behind(here(other), left, found);
                for one in &mut found.found[from..] {
                    one.is_other = true;
                }
            }
            return;
        }
        let at = here(first);
        if is_nothing(module, at.node) {
            return;
        }
        if let Some(function) = self.kept_function(at) {
            found.found.push(Behind {
                function,
                under: None,
                asked: None,
                is_other: false,
            });
            return;
        }
        // `for (const f of listeners)`, `listeners.forEach((f) => ...)`
        if tree.is(at.node, "identifier") {
            if let Some(list) = one_of(module, at.node) {
                let (list, others) = alternatives(module, list);
                if self.in_a_table(here(list), left, found) {
                    for other in others {
                        found.complete &= is_nothing(module, other);
                    }
                    return;
                }
                return match self.stored(at) {
                    Some(all) => all
                        .into_iter()
                        .for_each(|one| self.add_behind(one, left, found)),
                    None => found.complete = false,
                };
            }
        }
        match self.program.value(at) {
            Value::Param(file, param) => {
                return self.given_behind(&ParamRef::new(file, &param), left, found);
            }
            Value::Code(made) if made != at => return self.add_behind(made, left, found),
            _ => {}
        }
        if self.in_a_table(at, left, found) {
            return;
        }
        let kept = self.in_a_ref(module, at).or_else(|| self.stored(at));
        match kept {
            Some(all) => all
                .into_iter()
                .for_each(|one| self.add_behind(one, left, found)),
            None => found.complete = false,
        }
    }

    /// What the callers give a parameter.
    fn given_behind(&self, param: &ParamRef<'s>, left: usize, found: &mut AllBehind) {
        let (all, complete) = self.by_callers(param);
        found.complete &= complete;
        for (_, one) in all {
            match one {
                One::Code(at) => self.add_behind(at, left, found),
                One::Param(param) => match left.checked_sub(1) {
                    Some(left) => self.given_behind(&param, left, found),
                    None => found.complete = false,
                },
                One::Unknown => found.complete = false,
            }
        }
    }

    /// What each caller gives a parameter, and whether those are all. A caller that gives
    /// nothing isn't among them.
    fn by_callers(&self, param: &ParamRef<'s>) -> (Vec<(At, One<'s>)>, bool) {
        let callers = self.callers(param.function);
        let mut complete = callers.complete;
        let mut found = Vec::new();
        for by in &callers.calls {
            if !by.sure {
                complete = false;
                continue;
            }
            match given(self.program, param, &self.arguments(by.call)) {
                Given::Code(at) => found.push((by.call, One::Code(at))),
                Given::Param(param) => found.push((by.call, One::Param(param))),
                Given::Nothing => {}
                Given::Unknown => found.push((by.call, One::Unknown)),
            }
        }
        // `<Page onMessage={f} />`
        if let ([key], 0) = (param.path.as_slice(), param.index) {
            for tag in self.tags_of(param.function) {
                complete |= callers.calls.is_empty();
                if let Some(value) = self.attribute(tag, key) {
                    found.push((tag, One::Code(value)));
                }
            }
        }
        (found, complete)
    }

    /// `last` of `const last = useRef(f); last.current = g`: `None` for anything else.
    fn in_a_ref(&self, module: &Module<'s>, at: At) -> Option<Vec<At>> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let is_current = |node| {
            tree.is(node, "member_expression")
                && tree.child(node, "property").map(|p| tree.text(p)) == Some("current")
        };
        let of = tree
            .child(at.node, "object")
            .filter(|_| is_current(at.node))?;
        let Value::Code(made) = self.program.value(here(of)) else {
            return None;
        };
        let made =
            Some(made).filter(|made| made.file == at.file && self.is_of_react(*made, "useRef"))?;
        let mut found: Vec<At> = self.argument(made, 0).into_iter().collect();
        let name = tree.child(tree.parent(made.node), "name")?;
        let name = module.key_of(tree.text(name), name)?;
        for place in module.places_of(name) {
            let up = tree.parent(*place);
            let over = tree.parent(up);
            let is_set = is_current(up) && tree.child(over, "left") == Some(up);
            if is_set {
                found.push(here(tree.child(over, "right")?));
            } else if !is_current(up) && tree.is(up, "arguments") {
                return None;
            }
        }
        Some(found)
    }

    // ── tables that are filled later ─────────────────────────────────────────

    /// `handlers[type]`, `handlers.get(type)`: what is kept in the table. `false` when it is
    /// neither.
    fn in_a_table(&self, at: At, left: usize, found: &mut AllBehind) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        let Some((table, key)) = asked(module, at.node) else {
            return false;
        };
        let here = |node| At { node, ..at };
        let Some(places) = self.places_of_table(here(table)) else {
            return false;
        };
        let asked = here(key);
        let mut inner = AllBehind {
            complete: true,
            ..AllBehind::default()
        };
        let mut places = places;
        let mut tables = 0;
        while let Some((file, place)) = places.pop() {
            let Some(module) = self.program.module(file) else {
                continue;
            };
            let mut filled = Vec::new();
            inner.complete &= fills(module, place, &mut filled).is_some();
            for (key, value) in filled {
                let there = |node| At { file, node };
                if !module.tree.is(value, "spread_element") {
                    self.add_pair(there(key), there(value), left, &mut inner);
                    continue;
                }
                tables += 1;
                let table = module.tree.children(value).next().map(there);
                let more = table.and_then(|table| self.places_of_table(table));
                match more.filter(|more| tables <= MAX_TABLES && !more.is_empty()) {
                    Some(more) => places.extend(more),
                    None => inner.complete = false,
                }
            }
        }
        let all = inner.found.into_iter().map(|one| Behind {
            asked: Some(asked),
            ..one
        });
        found.found.extend(all);
        found.tables.insert(
            asked,
            Table {
                at: here(table),
                complete: inner.complete,
            },
        );
        true
    }

    /// `on.set(type, f)`: both are often what a caller gives.
    fn add_pair(&self, key: At, value: At, left: usize, found: &mut AllBehind) {
        let one = |at: At| match self.program.value(at) {
            Value::Param(file, param) => One::Param(ParamRef::new(file, &param)),
            _ => One::Code(at),
        };
        self.add_both(one(key), one(value), left, found);
    }

    fn add_both(&self, key: One<'s>, value: One<'s>, left: usize, found: &mut AllBehind) {
        let Some(left) = left.checked_sub(1) else {
            found.complete = false;
            return;
        };
        match (key, value) {
            (One::Unknown, _) | (_, One::Unknown) => found.complete = false,
            (One::Code(key), One::Code(value)) => {
                let mut inner = AllBehind {
                    complete: true,
                    ..AllBehind::default()
                };
                self.add_behind(value, left, &mut inner);
                found.complete &= inner.complete;
                found
                    .found
                    .extend(inner.found.into_iter().map(|one| Behind {
                        under: Some(key),
                        ..one
                    }));
            }
            (One::Param(key), One::Code(value)) => {
                let (all, complete) = self.by_callers(&key);
                found.complete &= complete;
                for (_, key) in all {
                    self.add_both(key, One::Code(value), left, found);
                }
            }
            (key, One::Param(value)) => {
                let (all, complete) = self.by_callers(&value);
                found.complete &= complete;
                let keys = match &key {
                    One::Param(key) if key.function == value.function => self.by_callers(key).0,
                    _ => Vec::new(),
                };
                let is_by_caller =
                    matches!(&key, One::Param(key) if key.function == value.function);
                for (call, value) in all {
                    let key = match is_by_caller {
                        true => keys
                            .iter()
                            .find(|(by, _)| *by == call)
                            .map_or(One::Unknown, |(_, key)| key.clone()),
                        false => key.clone(),
                    };
                    self.add_both(key, value, left, found);
                }
            }
        }
    }
}

/// `f` and `other` of `f || other`, `f ?? other` and `f ? f : other`.
fn alternatives(module: &Module<'_>, node: NodeId) -> (NodeId, Vec<NodeId>) {
    let tree = &module.tree;
    let node = module.bare(node);
    let child = |field: &str| tree.child(node, field);
    let both = match tree.kind(node) {
        "binary_expression" => {
            let operator = child("operator").map_or("", |o| tree.text(o));
            let is_or = matches!(operator, "||" | "??");
            child("left").zip(child("right")).filter(|_| is_or)
        }
        // The table stands first in what is left: `on[type] ? on[type] : other`.
        "ternary_expression" => {
            let both = child("consequence").zip(child("alternative"));
            both.map(|(yes, no)| match asked(module, module.bare(no)).is_some() {
                true => (no, yes),
                false => (yes, no),
            })
        }
        _ => None,
    };
    let Some((first, other)) = both else {
        return (node, Vec::new());
    };
    let (first, mut others) = alternatives(module, first);
    if !is_nothing(module, other) {
        others.push(other);
    }
    (first, others)
}

/// `null`, `undefined`, `[]`, `false`
fn is_nothing(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let node = module.bare(node);
    matches!(tree.kind(node), "null" | "undefined" | "false")
        || tree.is(node, "array") && tree.children(node).next().is_none()
}

fn is_in_import(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    matches!(
        tree.kind(up),
        "import_specifier" | "import_clause" | "namespace_import" | "export_specifier"
    )
}

/// `list` of `list || []` and `list ?? []`.
fn or_nothing(module: &Module<'_>, node: NodeId) -> NodeId {
    let tree = &module.tree;
    let node = module.bare(node);
    let is_or = tree
        .child(node, "operator")
        .is_some_and(|o| matches!(tree.text(o), "||" | "??"));
    match tree.child(node, "left") {
        Some(left) if is_or && tree.is(node, "binary_expression") => or_nothing(module, left),
        _ => node,
    }
}

/// The table and the key of `handlers[type]` and `handlers.get(type)`.
fn asked(module: &Module<'_>, node: NodeId) -> Option<(NodeId, NodeId)> {
    let tree = &module.tree;
    match tree.kind(node) {
        "subscript_expression" => {
            let key = tree.child(node, "index")?;
            let is_a_place = tree.is(key, "number");
            Some((tree.child(node, "object")?, key)).filter(|_| !is_a_place)
        }
        "call_expression" => {
            let called = tree.child(node, "function")?;
            let method = tree.child(called, "property")?;
            let key = module.arguments(node).first().copied()?;
            let is_get = tree.text(method) == "get";
            Some((tree.child(called, "object")?, key)).filter(|_| is_get)
        }
        _ => None,
    }
}

/// Every place of a table in its file: a name, or a field of the class.
fn table_places(module: &Module<'_>, table: NodeId) -> Option<Vec<NodeId>> {
    let tree = &module.tree;
    let table = module.bare(table);
    match tree.kind(table) {
        "identifier" => {
            let key = module.key_of(tree.text(table), table)?;
            let binding = module.binding_at(key)?;
            matches!(binding, Binding::Value(_) | Binding::Other)
                .then(|| module.places_of(key).to_vec())
        }
        "member_expression" => {
            let of = tree
                .child(table, "object")
                .filter(|of| tree.is(*of, "this"));
            let name = tree.text(tree.child(table, "property")?);
            of?;
            let set = module.given_as(name).iter().copied();
            let set = set.filter(|v| tree.kind(tree.parent(*v)).ends_with("field_definition"));
            Some(
                set.chain(module.members_called(name).iter().copied())
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Whether what a table gives is run or may be: `ON["*"](message)`, `ON[kind] ?? ON.other`. Not
/// `export const last = ON.PAID`.
fn runs_it(module: &Module<'_>, given: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = given;
    loop {
        let up = tree.parent(node);
        if up == node {
            return false;
        }
        match tree.kind(up) {
            "parenthesized_expression"
            | "await_expression"
            | "non_null_expression"
            | "as_expression" => node = up,
            // `ON[kind] ?? ON.other`, `ON.other && ON.other(message)`
            "binary_expression" | "ternary_expression" => return true,
            "variable_declarator" => {
                let name = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
                let key = name.and_then(|name| module.key_of(tree.text(name), name));
                let mut places = key.map_or(&[][..], |key| module.places_of(key)).iter();
                return places.any(|place| Some(*place) != name && is_run(module, *place));
            }
            _ => return is_run(module, node),
        }
    }
}

/// `f(message)`, `all.forEach((f) => f(message))`, `for (const f of all)`, `[...all]`
fn is_run(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    let is = |field: &str| tree.child(up, field) == Some(node);
    match tree.kind(up) {
        "call_expression" => is("function"),
        "member_expression" => is("object"),
        "arguments" | "spread_element" | "binary_expression" | "ternary_expression" => true,
        "for_in_statement" => is("right"),
        _ => false,
    }
}

/// The keys and the values that a place puts into a table. `None` when it does something with the
/// table that isn't read.
fn fills(module: &Module<'_>, place: NodeId, found: &mut Vec<(NodeId, NodeId)>) -> Option<()> {
    let tree = &module.tree;
    let up = tree.parent(place);
    let is = |field: &str| tree.child(up, field) == Some(place);
    // `export default { paid: f }`
    if tree.is(up, "export_statement") && !tree.is(place, "identifier") {
        return made_with(module, place, found);
    }
    match tree.kind(up) {
        "variable_declarator" if is("name") => match tree.child(up, "value") {
            Some(made) => made_with(module, made, found),
            None => Some(()),
        },
        kind if kind.ends_with("field_definition") => made_with(module, place, found),
        "assignment_expression" if is("left") => made_with(module, tree.child(up, "right")?, found),
        "subscript_expression" if is("object") => put(module, up, tree.child(up, "index")?, found),
        "member_expression" if is("object") => {
            let method = tree.text(tree.child(up, "property")?);
            let call = tree.parent(up);
            let is_called = tree.child(call, "function") == Some(up);
            let arguments = module.arguments(call);
            // `handlers.default(message)`, `handlers.paid = f`
            let is_of_map = matches!(
                method,
                "get"
                    | "set"
                    | "has"
                    | "delete"
                    | "clear"
                    | "keys"
                    | "entries"
                    | "values"
                    | "forEach"
                    | "size"
            );
            if !is_of_map {
                let is_set = tree.child(call, "left") == Some(up);
                let is_added = tree.child(call, "object") == Some(up);
                return match (is_set, is_added) {
                    (true, _) => value_of(
                        module,
                        tree.child(up, "property")?,
                        tree.child(call, "right")?,
                        found,
                    ),
                    (_, true) => None,
                    _ => Some(()),
                };
            }
            match (method, arguments.as_slice()) {
                ("get", [key]) if is_called => put(module, call, *key, found),
                ("set", [key, value]) if is_called => value_of(module, *key, *value, found),
                ("has" | "delete" | "clear" | "keys" | "entries" | "values" | "forEach", _)
                | ("size", _) => Some(()),
                _ => None,
            }
        }
        "arguments" => {
            let called = tree.child(tree.parent(up), "function")?;
            let called = tree.text(called);
            (called.starts_with("Object.") && called != "Object.assign"
                || called.starts_with("console."))
            .then_some(())
        }
        // `{ ...handlers, left: f }` copies it.
        "spread_element"
        | "export_statement"
        | "export_specifier"
        | "binary_expression"
        | "unary_expression"
        | "if_statement"
        | "expression_statement"
        | "for_in_statement" => Some(()),
        _ => None,
    }
}

/// `{}`, `new Map()`, `new Map([["paid", f]])`, `{ paid: f }`
fn made_with(module: &Module<'_>, made: NodeId, found: &mut Vec<(NodeId, NodeId)>) -> Option<()> {
    let tree = &module.tree;
    let made = or_nothing(module, made);
    match tree.kind(made) {
        "null" | "undefined" => Some(()),
        "object" => {
            for entry in tree.children(made) {
                match tree.kind(entry) {
                    "comment" => {}
                    "pair" => {
                        let (key, value) = (tree.child(entry, "key")?, tree.child(entry, "value")?);
                        value_of(module, key, value, found)?;
                    }
                    "method_definition" => found.push((tree.child(entry, "name")?, entry)),
                    "shorthand_property_identifier" => found.push((entry, entry)),
                    // `{ ...paid, ...left }`: the table behind it.
                    "spread_element" => found.push((entry, entry)),
                    _ => return None,
                }
            }
            Some(())
        }
        "new_expression" => {
            let of = tree.child(made, "constructor").map_or("", |c| tree.text(c));
            let arguments = module.arguments(made);
            match arguments.as_slice() {
                [] => (of == "Map").then_some(()),
                [list] if of == "Map" && tree.is(*list, "array") => {
                    for pair in tree.children(*list).filter(|p| !tree.is(*p, "comment")) {
                        let both: Vec<NodeId> = tree.children(pair).collect();
                        let ([key, value], true) = (both.as_slice(), tree.is(pair, "array")) else {
                            return None;
                        };
                        value_of(module, *key, *value, found)?;
                    }
                    Some(())
                }
                _ => None,
            }
        }
        "call_expression" => {
            let called = tree.child(made, "function").map_or("", |c| tree.text(c));
            (called == "Object.create").then_some(())
        }
        _ => None,
    }
}

/// What is put under a key: a function, or a list of them.
fn value_of(
    module: &Module<'_>,
    key: NodeId,
    value: NodeId,
    found: &mut Vec<(NodeId, NodeId)>,
) -> Option<()> {
    let tree = &module.tree;
    let value = or_nothing(module, value);
    let list = match tree.kind(value) {
        "null" | "undefined" => return Some(()),
        "array" => Some(value),
        "new_expression" => {
            let of = tree
                .child(value, "constructor")
                .map_or("", |c| tree.text(c));
            (of == "Set").then_some(())?;
            match module.arguments(value).as_slice() {
                [] => return Some(()),
                [list] if tree.is(*list, "array") => Some(*list),
                _ => return None,
            }
        }
        // `on[type] = on[type].filter((one) => one !== f)` puts nothing in.
        "call_expression" => {
            let called = tree.child(value, "function");
            let method = called.and_then(|c| tree.child(c, "property"));
            let is_less = method.is_some_and(|m| matches!(tree.text(m), "filter" | "slice"));
            let of = called.and_then(|c| tree.child(c, "object"));
            let of = of.filter(|_| is_less).map(|of| or_nothing(module, of));
            if of.is_some_and(|of| asked(module, of).is_some()) {
                return Some(());
            }
            None
        }
        // `const list = on.get(type) ?? []; list.push(f); on.set(type, list)`
        "identifier" => {
            let name = module.key_of(tree.text(value), value)?;
            let declared = module.places_of(name).first().map(|p| tree.parent(*p));
            let made = declared.and_then(|d| tree.child(d, "value"));
            let is_asked =
                made.is_some_and(|made| asked(module, or_nothing(module, made)).is_some());
            if is_asked {
                return Some(());
            }
            None
        }
        _ => None,
    };
    match list {
        // `[...before, f]`
        Some(list) => {
            let items = tree.children(list);
            let items = items.filter(|i| !matches!(tree.kind(*i), "comment" | "spread_element"));
            found.extend(items.map(|item| (key, item)));
        }
        None => found.push((key, value)),
    }
    Some(())
}

/// What is done with `on[key]` or `on.get(key)`.
fn put(
    module: &Module<'_>,
    one: NodeId,
    key: NodeId,
    found: &mut Vec<(NodeId, NodeId)>,
) -> Option<()> {
    let tree = &module.tree;
    let (mut node, mut up) = (one, tree.parent(one));
    // `(on[type] ||= []).push(f)`, `on.get(type)!.add(f)`
    loop {
        let is_same = match tree.kind(up) {
            "parenthesized_expression" | "non_null_expression" | "as_expression" => true,
            "augmented_assignment_expression" => tree.child(up, "left") == Some(node),
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                matches!(operator, "||" | "??") && tree.child(up, "left") == Some(node)
            }
            _ => false,
        };
        if !is_same {
            break;
        }
        (node, up) = (up, tree.parent(up));
    }
    let is = |field: &str| tree.child(up, field) == Some(node);
    match tree.kind(up) {
        "assignment_expression" if is("left") => {
            return value_of(module, key, tree.child(up, "right")?, found);
        }
        "member_expression" if is("object") => added(module, up, key, found),
        "variable_declarator" if is("value") => {
            let name = tree.child(up, "name").filter(|n| tree.is(*n, "identifier"));
            let name = name.and_then(|name| module.key_of(tree.text(name), name));
            for place in name.map_or(&[][..], |name| module.places_of(name)) {
                let up = tree.parent(*place);
                if tree.child(up, "object") == Some(*place) {
                    added(module, up, key, found);
                }
            }
        }
        _ => {}
    }
    Some(())
}

/// `list.push(f)`, `set.add(f)`
fn added(module: &Module<'_>, member: NodeId, key: NodeId, found: &mut Vec<(NodeId, NodeId)>) {
    let tree = &module.tree;
    let call = tree.parent(member);
    let method = tree.child(member, "property").map_or("", |p| tree.text(p));
    let is_it = matches!(method, "add" | "push" | "unshift");
    if is_it && tree.child(call, "function") == Some(member) {
        found.extend(module.arguments(call).into_iter().map(|item| (key, item)));
    }
}
