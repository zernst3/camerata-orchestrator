//! What the code does with a list before it is sent, and with its rows: `users.push({ id })`,
//! `users.find((user) => user.id === id).nick = "a"`.
//!
//! What may put a field into a row makes that field one that may be there. Code that isn't
//! followed may put in any.

use std::collections::{BTreeSet, HashSet};

use super::given;
use super::rows::{add, Rows, SAME_ROWS};
use super::taken::parameters;
use super::{Fields, Shape};
use crate::client_server::syntax::module::{is_function, Binding};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Value};

/// Places that are looked at for one list.
const MAX_PLACES: usize = 400;
/// Names for names in what is put in there.
const MAX_NAMES: usize = 4;

/// What changes the list that it is a method of.
const CHANGES: &[&str] = &[
    "copyWithin",
    "fill",
    "pop",
    "push",
    "reverse",
    "shift",
    "sort",
    "splice",
    "unshift",
];

/// What says something of a list and changes nothing.
const ONLY_READS: &[&str] = &["includes", "indexOf", "join", "lastIndexOf", "length"];

/// What runs a function for each row, and which of its values is the row.
fn rows_given(method: &str) -> &'static [usize] {
    match method {
        "map" | "forEach" | "filter" | "some" | "every" | "flatMap" | "find" | "findLast"
        | "findIndex" | "findLastIndex" => &[0],
        "sort" | "toSorted" => &[0, 1],
        "reduce" | "reduceRight" => &[1],
        _ => &[],
    }
}

/// What an expression holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Holds {
    /// The very list.
    List,
    /// Another one with the same rows.
    SameRows,
    Row,
    /// A `Map` that has it under a key.
    Map,
    /// An object that has it under a key that is asked for: `users[id]`.
    Table,
}

struct Kept<'a, 'c, 'p, 's> {
    look: &'a given::Look<'c, 'p, 's>,
    left: usize,
    seen: HashSet<(At, Holds)>,
    open: Vec<(At, Holds)>,
    /// The fields that are put into a row, or taken out of it.
    fields: BTreeSet<String>,
    /// Those that something is changed in.
    inside: BTreeSet<String>,
    is_open: bool,
}

impl given::Look<'_, '_, '_> {
    /// Adds what the list `made`, that is sent at `at`, gets under its names.
    pub(super) fn kept(&self, at: At, made: At, left: usize, rows: &mut Rows) {
        let mut kept = Kept::new(self, left);
        kept.open.push((made, Holds::List));
        let module = self.code.program.module(at.file);
        let node = module.map(|module| module.bare(at.node));
        if let Some(node) = node.filter(|node| at.file != made.file || *node != made.node) {
            kept.other_uses(At { node, ..at }, Holds::List);
        }
        kept.follow(rows);
        if kept.is_open {
            return add(rows, Shape::Unknown);
        }
        if let Some(Shape::Fields(fields)) = rows {
            for field in kept.fields {
                fields.all.remove(&field);
                fields.may.insert(field);
            }
            for field in kept.inside {
                if let Some(shape) = fields.all.get_mut(&field) {
                    *shape = Shape::Unknown;
                }
            }
        }
    }

    /// The same for an object that `made` makes, a literal or a call of a helper.
    pub(super) fn kept_object(&self, made: At, left: usize, fields: &mut Fields) {
        let mut kept = Kept::new(self, left);
        kept.open.push((made, Holds::Row));
        kept.follow(&mut None);
        fields.open |= kept.is_open;
        // A field that is only set in some cases may be missing, and the code doesn't show when.
        for field in kept.fields.into_iter().chain(kept.inside) {
            fields.all.insert(field, Shape::Unknown);
        }
    }

    /// The fields that are put into the object that a name or a call holds, or out of it. `None`
    /// when code that isn't followed may do so.
    pub(super) fn changes_of_a_value(&self, of: At) -> Option<BTreeSet<String>> {
        let mut kept = Kept::new(self, MAX_NAMES);
        match self.code.program.kind(of) {
            "identifier" => kept.other_uses(of, Holds::Row),
            _ => kept.open.push((of, Holds::Row)),
        }
        kept.follow(&mut None);
        kept.fields.append(&mut kept.inside);
        (!kept.is_open).then_some(kept.fields)
    }

    /// Whether a function gives back the object `made` by its name.
    pub(super) fn is_given_back(&self, made: At) -> bool {
        let Some(module) = self.code.program.module(made.file) else {
            return false;
        };
        let tree = &module.tree;
        let up = tree.parent(made.node);
        let name = tree
            .child(up, "name")
            .filter(|name| tree.is(*name, "identifier"));
        let Some(name) = name.filter(|_| tree.is(up, "variable_declarator")) else {
            return false;
        };
        let (uses, all) = module.uses_of(tree.text(name), name, MAX_PLACES);
        !all || uses.into_iter().any(|node| {
            let up = tree.parent(node);
            tree.is(up, "return_statement") || is_function(tree.kind(up))
        })
    }
}

impl<'a, 'c, 'p, 's> Kept<'a, 'c, 'p, 's> {
    fn new(look: &'a given::Look<'c, 'p, 's>, left: usize) -> Self {
        Kept {
            look,
            left,
            seen: HashSet::new(),
            open: Vec::new(),
            fields: BTreeSet::new(),
            inside: BTreeSet::new(),
            is_open: false,
        }
    }

    fn follow(&mut self, rows: &mut Rows) {
        while let Some((at, holds)) = self.open.pop() {
            if self.is_open || self.seen.len() > MAX_PLACES {
                self.is_open = true;
                return;
            }
            if self.seen.insert((at, holds)) {
                self.used(at, holds, rows);
            }
        }
    }
}

impl Kept<'_, '_, '_, '_> {
    /// Every other place of the name at `at`.
    fn other_uses(&mut self, at: At, holds: Holds) {
        let Some(module) = self.look.code.program.module(at.file) else {
            self.is_open = true;
            return;
        };
        let tree = &module.tree;
        let is_name = matches!(
            tree.kind(at.node),
            "identifier" | "shorthand_property_identifier"
        );
        let is_exported =
            |node: NodeId| tree.is(tree.parent(tree.parent(node)), "export_statement");
        if !is_name {
            self.is_open = true;
            return;
        }
        let (uses, all) = module.uses_of(tree.text(at.node), at.node, MAX_PLACES);
        self.is_open |= !all;
        // The file that it stands in may change it, and so may every other one that imports it.
        let key = module.key_of(tree.text(at.node), at.node);
        let binding = key.and_then(|key| module.binding_at(key));
        self.is_open |= matches!(binding, Some(Binding::Import { .. }));
        for node in uses.into_iter().chain([at.node]) {
            let up = tree.parent(node);
            if tree.is(up, "variable_declarator") && tree.child(up, "name") == Some(node) {
                self.is_open |= is_exported(up);
            } else if !matches!(tree.kind(up), "required_parameter" | "formal_parameters")
                && tree.child(up, "parameter") != Some(node)
            {
                self.open.push((At { node, ..at }, holds));
            }
        }
    }

    /// The function that a list runs for each row.
    fn run_for_each(&mut self, call: At, method: &str) {
        let code = self.look.code;
        let places = rows_given(method);
        let Some(given) = code.argument(call, 0).filter(|_| !places.is_empty()) else {
            return;
        };
        let function = code.function(given);
        let function = function.filter(|f| is_function(code.program.kind(*f)));
        let module = function.and_then(|f| code.program.module(f.file));
        let (Some(function), Some(module)) = (function, module) else {
            self.is_open = true;
            return;
        };
        let all = parameters(module, function.node);
        for at in places {
            let Some(parameter) = all.get(*at) else {
                continue;
            };
            let tree = &module.tree;
            let name = tree.child(*parameter, "pattern").unwrap_or(*parameter);
            let at = At {
                node: name,
                ..function
            };
            self.named(at, Holds::Row);
        }
        // The rows themselves go on: `users.map((user) => user)`
        if matches!(method, "map" | "flatMap") {
            self.open.push((call, Holds::SameRows));
        }
    }

    /// A name, or fields that are taken out at once, that gets it.
    fn named(&mut self, name: At, holds: Holds) {
        match self.look.code.program.kind(name) {
            "identifier" => self.other_uses(name, holds),
            "object_pattern" | "array_pattern" => {}
            _ => self.is_open = true,
        }
    }

    fn used(&mut self, at: At, holds: Holds, rows: &mut Rows) {
        let look = self.look;
        let code = look.code;
        let Some(module) = code.program.module(at.file) else {
            self.is_open = true;
            return;
        };
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let up = tree.parent(at.node);
        let is = |field: &str| tree.child(up, field) == Some(at.node);
        let mut goes_on = |holds: Holds| self.open.push((here(up), holds));
        match tree.kind(up) {
            "parenthesized_expression"
            | "await_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression" => goes_on(holds),
            "ternary_expression" if !is("condition") => goes_on(holds),
            "ternary_expression" => {}
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                if matches!(operator, "||" | "??" | "&&") {
                    goes_on(holds);
                }
            }
            "subscript_expression" if is("index") => {}
            "member_expression" if holds == Holds::Map => {
                self.of_a_map(here(tree.parent(up)), here(up));
            }
            "member_expression" | "subscript_expression" if holds == Holds::Table => {
                let outer = tree.parent(up);
                let is_set = tree.is(outer, "assignment_expression")
                    && tree.child(outer, "left") == Some(up);
                let is_out = tree.text(outer).starts_with("delete ");
                if !is_set && !is_out {
                    self.open.push((here(up), Holds::Row));
                }
            }
            "for_in_statement" if is("right") && holds == Holds::Map => {
                self.pairs(tree.child(up, "left").map(here));
            }
            // `for (const id in users)`
            "for_in_statement" if is("right") && holds == Holds::Table => {}
            "member_expression" | "subscript_expression" if holds == Holds::Row => {
                self.field(here(up));
            }
            "subscript_expression" => {
                let outer = tree.parent(up);
                let is_set = tree.is(outer, "assignment_expression")
                    && tree.child(outer, "left") == Some(up);
                match is_set {
                    // `users[0] = { id }`
                    true => {
                        let row = tree.child(outer, "right");
                        let row = row.map(|row| look.shape(here(row), self.left));
                        add(rows, row.unwrap_or(Shape::Unknown));
                    }
                    false => goes_on(Holds::Row),
                }
            }
            "member_expression" => {
                let name = tree.child(up, "property").map_or("", |p| tree.text(p));
                let call = here(tree.parent(up));
                let is_called = code.method(call).is_some_and(|(of, _)| of == at);
                match name {
                    "push" | "unshift" if is_called => {
                        if holds == Holds::List {
                            self.pushed(call, rows);
                        }
                    }
                    "splice" if is_called => {
                        self.is_open |= code.arguments(call).len() > 2;
                        self.open.push((call, Holds::SameRows));
                    }
                    "find" | "findLast" | "pop" | "shift" | "at" if is_called => {
                        self.run_for_each(call, name);
                        self.open.push((call, Holds::Row));
                    }
                    "concat" | "toSpliced" if is_called => {
                        self.open.push((call, Holds::SameRows));
                    }
                    name if is_called && !rows_given(name).is_empty() => {
                        self.run_for_each(call, name);
                        if SAME_ROWS.contains(&name) {
                            self.open.push((call, Holds::SameRows));
                        }
                    }
                    name if is_called && SAME_ROWS.contains(&name) => {
                        self.open.push((call, Holds::SameRows));
                    }
                    name => self.is_open |= !ONLY_READS.contains(&name),
                }
            }
            "for_in_statement" if is("right") && holds != Holds::Row => {
                match tree.child(up, "left") {
                    Some(left) => self.named(here(left), Holds::Row),
                    None => self.is_open = true,
                }
            }
            "arguments" => {
                let call = here(tree.parent(up));
                match code.method(call) {
                    // `users.push(user)`: from there on it is a row of that list.
                    Some((list, "push" | "unshift")) if holds == Holds::Row => {
                        self.other_uses(list, Holds::SameRows);
                    }
                    Some((map, "set")) if holds == Holds::Row && self.is_a_map(map) => {
                        self.other_uses(map, Holds::Map);
                    }
                    _ => self.handed(at, call, holds),
                }
            }
            "variable_declarator" if is("value") => match tree.child(up, "name") {
                Some(name) => self.named(here(name), holds),
                None => self.is_open = true,
            },
            // `users = []` empties it, and `users = load()` is seen where it is sent.
            "assignment_expression" if is("left") => {}
            "assignment_expression" => match tree.child(up, "left") {
                // `users[id] = user`
                Some(left) if holds == Holds::Row && self.table_of(here(left)).is_some() => {
                    if let Some(table) = self.table_of(here(left)) {
                        self.other_uses(table, Holds::Table);
                    }
                }
                Some(name) => self.named(here(name), holds),
                None => self.is_open = true,
            },
            "return_statement" => self.given_back(at, holds),
            kind if is_function(kind) => self.given_back(at, holds),
            // `{ ...note, id }` is another object with the same values.
            "spread_element" if holds == Holds::Row => {}
            // `[...users.values()]`
            "spread_element" if holds == Holds::SameRows && tree.is(tree.parent(up), "array") => {
                self.open.push((here(tree.parent(up)), Holds::SameRows));
            }
            "pair" | "object" | "spread_element" | "array" => {
                let mut node = up;
                while matches!(
                    tree.kind(node),
                    "pair" | "object" | "spread_element" | "array" | "parenthesized_expression"
                ) {
                    node = tree.parent(node);
                }
                let is_sent = match tree.kind(node) {
                    "arguments" => self.only_reads(here(tree.parent(node))),
                    "return_statement" | "arrow_function" => true,
                    "variable_declarator" => {
                        let name = tree.child(node, "name");
                        name.is_some_and(|name| self.is_only_sent(here(name)))
                    }
                    _ => false,
                };
                self.is_open |= !is_sent;
            }
            "expression_statement"
            | "if_statement"
            | "unary_expression"
            | "for_in_statement"
            | "template_substitution" => {}
            _ => self.is_open = true,
        }
    }

    /// What is done with a `Map` that has it: `users.get(id)`.
    fn of_a_map(&mut self, call: At, member: At) {
        let code = self.look.code;
        let tree = code.program.module(member.file).map(|module| &module.tree);
        let name = tree.and_then(|tree| Some(tree.text(tree.child(member.node, "property")?)));
        let is_called = code.method(call).is_some();
        match name.unwrap_or_default() {
            "get" if is_called => self.open.push((call, Holds::Row)),
            "values" if is_called => self.open.push((call, Holds::SameRows)),
            "forEach" if is_called => self.run_for_each(call, "forEach"),
            "clear" | "delete" | "has" | "keys" | "set" | "size" => {}
            _ => self.is_open = true,
        }
    }

    /// `for (const [id, user] of users)`
    fn pairs(&mut self, left: Option<At>) {
        let second = left.and_then(|left| {
            let tree = &self.look.code.program.module(left.file)?.tree;
            let is_pair = tree.is(left.node, "array_pattern");
            let node = tree.children(left.node).nth(1).filter(|_| is_pair)?;
            Some(At { node, ..left })
        });
        match second {
            Some(name) => self.named(name, Holds::Row),
            None => self.is_open = true,
        }
    }

    fn is_a_map(&self, at: At) -> bool {
        let program = self.look.code.program;
        let Value::Code(made) = program.value(at) else {
            return false;
        };
        let from = self.look.code.called_from(made);
        program.kind(made) == "new_expression"
            && from.is_some_and(|(package, path)| {
                package.is_empty() && matches!(path.as_slice(), ["Map" | "WeakMap"])
            })
    }

    /// `users` of `users[id]`, when it is an object that the code writes out.
    fn table_of(&self, place: At) -> Option<At> {
        let tree = &self.look.code.program.module(place.file)?.tree;
        let is_it = matches!(
            tree.kind(place.node),
            "subscript_expression" | "member_expression"
        );
        let node = tree.child(place.node, "object").filter(|_| is_it)?;
        let table = At { node, ..place };
        let is_name = tree.is(node, "identifier");
        (is_name && self.look.code.object(table).is_some()).then_some(table)
    }

    /// `const message = { room, users }; io.emit("room", message)`
    fn is_only_sent(&self, name: At) -> bool {
        let Some(module) = self.look.code.program.module(name.file) else {
            return false;
        };
        let tree = &module.tree;
        let (uses, all) = module.uses_of(tree.text(name.node), name.node, MAX_PLACES);
        all && tree.is(name.node, "identifier")
            && uses.into_iter().all(|node| {
                let up = tree.parent(node);
                let call = At {
                    node: tree.parent(up),
                    ..name
                };
                tree.is(up, "arguments") && self.only_reads(call)
            })
    }

    fn pushed(&self, call: At, rows: &mut Rows) {
        let look = self.look;
        for item in look.code.arguments(call) {
            let given = given::Look {
                call,
                by: look.by.clone(),
                ..*look
            };
            let row = match look.code.program.kind(item) {
                "spread_element" => {
                    let module = look.code.program.module(item.file);
                    let of = module.and_then(|module| module.tree.children(item.node).next());
                    let of = of.map(|node| At { node, ..item });
                    of.map_or(Shape::Unknown, |of| given.row_in(of, self.left))
                }
                _ => given.shape(item, self.left),
            };
            add(rows, row);
        }
    }

    /// `user.nick = "a"`, `delete user.nick`, `user.at.day = 1`: which field of a row changes.
    fn field(&mut self, member: At) {
        let Some(module) = self.look.code.program.module(member.file) else {
            return;
        };
        let tree = &module.tree;
        let key = tree.child(member.node, "property").or_else(|| {
            let index = tree.child(member.node, "index")?;
            tree.is(index, "string").then_some(index)
        });
        let key = key.map(|key| plain_key(tree.text(key)).to_string());
        let mut node = member.node;
        let mut is_inside = false;
        loop {
            let up = tree.parent(node);
            let is = |field: &str| tree.child(up, field) == Some(node);
            match tree.kind(up) {
                "member_expression" | "subscript_expression" if is("object") => {
                    is_inside = true;
                    node = up;
                }
                "non_null_expression" | "parenthesized_expression" => node = up,
                "assignment_expression" | "augmented_assignment_expression" if is("left") => break,
                "update_expression" => break,
                "unary_expression" if tree.text(up).starts_with("delete") => break,
                // `note.tags.push(tag)`, `list.push(row)`
                "call_expression" if is("function") => {
                    let method = tree.child(node, "property").map_or("", |p| tree.text(p));
                    if !CHANGES.contains(&method) {
                        return;
                    }
                    self.is_open |= !is_inside;
                    break;
                }
                // `const author = note.author; author.nick = name`
                "variable_declarator" | "arguments" => {
                    let mut kept = Kept::new(self.look, self.left.saturating_sub(1));
                    kept.open.push((At { node, ..member }, Holds::Row));
                    if self.left > 0 {
                        kept.follow(&mut None);
                    }
                    if kept.fields.is_empty() && kept.inside.is_empty() {
                        return;
                    }
                    is_inside = true;
                    break;
                }
                _ => return,
            }
        }
        match key {
            Some(key) if is_inside => {
                self.inside.insert(key);
            }
            Some(key) => {
                self.fields.insert(key);
            }
            None => self.is_open = true,
        }
    }

    /// Whether a call leaves what it gets as it is. Any other place that sends it does so too.
    fn only_reads(&self, call: At) -> bool {
        let method = self.look.code.method(call);
        let is_sent = method.is_some_and(|(_, name)| {
            matches!(name, "emit" | "json" | "publish" | "send" | "write")
        });
        is_sent || self.look.only_reads(call)
    }

    /// `tell(user)`: what the function does with it, when the repository has it.
    fn handed(&mut self, at: At, call: At, holds: Holds) {
        let code = self.look.code;
        let given = code.arguments(call);
        let index = given.iter().position(|one| *one == at);
        let is_spread = |one: &At| code.program.kind(*one) == "spread_element";
        let function = code.callee(call).filter(|_| !given.iter().any(is_spread));
        let module = function.and_then(|function| code.program.module(function.file));
        let known = function.zip(module).zip(index);
        let known = known.filter(|((f, _), _)| is_function(code.program.kind(*f)));
        let Some(((function, module), index)) = known else {
            let of_language = code
                .called_from(call)
                .filter(|(package, _)| package.is_empty());
            let of_language = of_language.map(|(_, path)| path).unwrap_or_default();
            match (of_language.as_slice(), holds) {
                (["Object", "values"], Holds::Table)
                | (["Array", "from"], Holds::List | Holds::SameRows)
                    if given.len() == 1 =>
                {
                    return self.open.push((call, Holds::SameRows));
                }
                (["Object", "values" | "entries"], Holds::Row) => return,
                _ => {}
            }
            let fields = self.look.put_in_by_a_package(call, index);
            if let Some(fields) = fields.filter(|_| holds == Holds::Row) {
                self.fields.extend(fields.iter().map(ToString::to_string));
                return;
            }
            // `Object.assign(note, { at: now() })`, `Object.assign({}, note)`
            if let Some(more) = index.and_then(|index| self.look.puts_in(call, index)) {
                self.fields.extend(more);
                if index == Some(0) {
                    self.open.push((call, holds));
                }
                return;
            }
            self.is_open |= !self.only_reads(call);
            return;
        };
        if let Some(parameter) = parameters(module, function.node).get(index) {
            let pattern = module.tree.child(*parameter, "pattern");
            let name = At {
                node: pattern.unwrap_or(*parameter),
                ..function
            };
            self.named(name, holds);
        }
    }

    /// What a function gives back is there where it is called.
    fn given_back(&mut self, at: At, holds: Holds) {
        let code = self.look.code;
        let Some(module) = code.program.module(at.file) else {
            return;
        };
        let tree = &module.tree;
        let mut node = at.node;
        while !is_function(tree.kind(node)) || node == at.node {
            let up = tree.parent(node);
            if up == node {
                return;
            }
            node = up;
        }
        let function = At { node, ..at };
        // The function that a list runs for each row, or one that gets the message.
        if tree.is(tree.parent(node), "arguments") {
            let call = At {
                node: tree.parent(tree.parent(node)),
                ..at
            };
            // `ids.map((id) => users[id])`
            let is_made = code.method(call).is_some_and(|(_, name)| name == "map");
            if is_made && holds == Holds::Row {
                self.open.push((call, Holds::SameRows));
            }
            return;
        }
        match code.callers_of(function) {
            Some((calls, true)) => {
                let calls = calls.into_iter();
                self.open.extend(calls.map(|call| (call, holds)));
            }
            _ => self.is_open |= !code.is_never_called(function),
        }
    }
}
