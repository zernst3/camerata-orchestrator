//! A message that goes on to code that no name leads to: a table of handlers that fills up later,
//! `getattr(self, "on_" + kind)`, a queue, a function that a caller gives, or a model that takes
//! the message over.

use super::callers::In;
use super::look::{From, Look};
use super::uses::last_key;
use super::*;
use crate::message_ends::fields::{Need, What};

/// Functions and queues that a message goes on to, one after the other.
const MAX_ONWARD: usize = 5;

/// One entry of a table: the name, and the function that stands there.
#[derive(Debug, Clone)]
pub(super) struct Entry<'t> {
    pub(super) key: Key<'t>,
    pub(super) value: In<'t>,
}

#[derive(Debug, Clone)]
pub(super) enum Key<'t> {
    At(In<'t>),
    /// `paid` of the method `on_paid`.
    Name(String),
}

pub(super) struct Entries<'t> {
    pub(super) all: Vec<Entry<'t>>,
    pub(super) complete: bool,
}

impl<'t> Walk<'t> {
    /// The same, also for one that stands in the function itself.
    pub(super) fn all_entries(&self, (at, table): In<'t>) -> Option<Entries<'t>> {
        if let Some(entries) = self.entries((at, table)) {
            return Some(entries);
        }
        let (at, table) = self.written_out((at, table))?;
        (table.kind() == "dictionary").then_some(())?;
        let pairs = named_children(table).into_iter();
        let pairs = pairs.filter(|pair| pair.kind() != "comment").map(|pair| {
            let name = pair.child_by_field_name("key")?;
            Some(Entry {
                key: Key::At((at, name)),
                value: (at, pair.child_by_field_name("value")?),
            })
        });
        Some(Entries {
            all: pairs.collect::<Option<Vec<_>>>()?,
            complete: true,
        })
    }

    /// The table and what it is asked for: `ON[kind]`, `ON.get(kind)`.
    pub(super) fn asks_a_table(&self, (at, node): In<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let file = &self.files[at];
        let field = |name: &str| node.child_by_field_name(name);
        if node.kind() == "subscript" {
            return Some((field("value")?, field("subscript")?));
        }
        let function = field("function").filter(|f| f.kind() == "attribute")?;
        let method = file.text(function.child_by_field_name("attribute")?);
        (method == "get").then_some(())?;
        let first = *Arguments::of(file, node).plain.first()?;
        Some((function.child_by_field_name("object")?, first))
    }

    /// What stands in a table: written out, or put there line by line.
    pub(super) fn entries(&self, (at, table): In<'t>) -> Option<Entries<'t>> {
        let mut found = Entries {
            all: Vec::new(),
            complete: true,
        };
        let file = &self.files[at];
        let (home, name, class) = match table.kind() {
            "attribute" => {
                let object = table.child_by_field_name("object")?;
                (file.text(object) == "self").then_some(())?;
                let class = file.above(table, &["class_definition"])?;
                let name = file.text(table.child_by_field_name("attribute")?);
                (at, name, Some(class))
            }
            "identifier" => {
                let (home, name) = self.names_in(at, table)?;
                (home, name, None)
            }
            _ => return None,
        };
        let of = &self.files[home];
        for node in of.names.get(name)? {
            let place = match class {
                None if of.is_name(*node) && of.scopes.around(*node, name).is_none() => *node,
                Some(class) => {
                    let member = of.up(*node).filter(|up| {
                        up.kind() == "attribute"
                            && up.child_by_field_name("attribute") == Some(*node)
                            && up.child_by_field_name("object").map(|o| of.text(o)) == Some("self")
                    });
                    let is_here = |m: &Node<'t>| of.above(*m, &["class_definition"]) == Some(class);
                    match member.filter(is_here) {
                        Some(member) => member,
                        None => continue,
                    }
                }
                None => continue,
            };
            self.fills((home, place), &mut found);
        }
        // `from app.table import ON` and `ON["paid"] = on_paid` in another file.
        let others = self.importers.get(&home).into_iter().flatten().copied();
        for other in others.filter(|other| class.is_none() && *other != home) {
            let of = &self.files[other];
            for node in of.names.get(name).into_iter().flatten() {
                let is_member = of.up(*node).filter(|up| {
                    up.kind() == "attribute" && up.child_by_field_name("attribute") == Some(*node)
                });
                let place = is_member.unwrap_or(*node);
                let is_it = is_member.is_some() || of.is_name(*node);
                if is_it && self.names_in(other, place) == Some((home, name)) {
                    self.fills((other, place), &mut found);
                }
            }
        }
        (!found.all.is_empty()).then_some(found)
    }

    /// What one place puts into the table.
    fn fills(&self, (at, place): In<'t>, found: &mut Entries<'t>) {
        let file = &self.files[at];
        let Some(up) = file.up(place) else {
            return;
        };
        let field = |node: Node<'t>, name: &str| node.child_by_field_name(name);
        match up.kind() {
            "assignment" if field(up, "left") == Some(place) => {
                let made = field(up, "right");
                self.written(at, made, found);
            }
            // `ON[kind] = f`, `ON[kind].append(f)`
            "subscript" if field(up, "value") == Some(place) => {
                let Some(key) = field(up, "subscript") else {
                    return;
                };
                let outer = file.up(up);
                let is_set =
                    outer.is_some_and(|o| o.kind() == "assignment" && field(o, "left") == Some(up));
                if is_set {
                    if let Some(value) = outer.and_then(|o| field(o, "right")) {
                        self.put_in((at, key), (at, value), found);
                    }
                    return;
                }
                self.added((at, up), key, found);
            }
            "attribute" if field(up, "object") == Some(place) => {
                let method = field(up, "attribute").map_or("", |m| file.text(m));
                let call = file.up(up).filter(|c| field(*c, "function") == Some(up));
                match (method, call) {
                    // `ON.setdefault(kind, []).append(f)`
                    ("setdefault", Some(call)) => {
                        if let Some(key) = Arguments::of(file, call).plain.first() {
                            self.added((at, call), *key, found);
                        }
                    }
                    ("update", Some(call)) => {
                        let first = Arguments::of(file, call).plain.first().copied();
                        self.written(at, first, found);
                    }
                    ("get" | "keys" | "items" | "values" | "pop" | "clear", _) => {}
                    _ => found.complete = false,
                }
            }
            "argument_list" => found.complete = false,
            _ => {}
        }
    }

    /// `{"paid": on_paid}`, `{}`, `dict()`, `defaultdict(list)`
    fn written(&self, at: usize, made: Option<Node<'t>>, found: &mut Entries<'t>) {
        let Some(made) = made else {
            found.complete = false;
            return;
        };
        let file = &self.files[at];
        let called = made.child_by_field_name("function");
        let is_empty = called.is_some_and(|called| {
            matches!(last_key(file.text(called)), "dict" | "defaultdict")
                && Arguments::of(file, made).named.is_empty()
        });
        if is_empty {
            return;
        }
        if made.kind() != "dictionary" {
            found.complete = false;
            return;
        }
        for pair in named_children(made) {
            let field = |name: &str| pair.child_by_field_name(name);
            match (field("key"), field("value")) {
                (Some(key), Some(value)) => found.all.push(Entry {
                    key: Key::At((at, key)),
                    value: (at, value),
                }),
                _ => found.complete &= pair.kind() == "comment",
            }
        }
    }

    /// `append(f)` on the list of one name.
    fn added(&self, (at, list): In<'t>, key: Node<'t>, found: &mut Entries<'t>) {
        let file = &self.files[at];
        let member = file.up(list).filter(|up| up.kind() == "attribute");
        let method = member.and_then(|member| member.child_by_field_name("attribute"));
        let is_it = method.is_some_and(|m| matches!(file.text(m), "append" | "add"));
        let call = member.and_then(|member| file.up(member)).filter(|_| is_it);
        if let Some(value) = call.and_then(|call| Arguments::of(file, call).plain.first().copied())
        {
            self.put_in((at, key), (at, value), found);
        }
    }

    /// `ON[kind] = f`: both may be what a caller gives, and `f` what a decorator stands on.
    fn put_in(&self, key: In<'t>, value: In<'t>, found: &mut Entries<'t>) {
        let (at, name) = key;
        let file = &self.files[at];
        let param_of = |node: Node<'t>| {
            let is_name = node.kind() == "identifier";
            let function = file
                .scopes
                .around(node, file.text(node))
                .filter(|_| is_name)?;
            let list = named_children(function.child_by_field_name("parameters")?);
            let mut names = list.iter().map(|p| file.name_of_parameter(*p));
            let index = names.position(|p| p == Some(file.text(node)))?;
            Some((function, index))
        };
        let (Some((maker, _)), of_value) = (param_of(name), param_of(value.1)) else {
            return found.all.push(Entry {
                key: Key::At(key),
                value,
            });
        };
        let Some(calls) = self.calls_of(at, maker) else {
            found.complete = false;
            return;
        };
        found.complete &= calls.complete;
        let keys = self.given_by_callers(at, name);
        let values = self.given_by_callers(at, value.1);
        for call in calls.all {
            let by = |given: &Option<super::callers::GivenBy<'t>>| {
                let all = given.as_ref().into_iter().flat_map(|given| &given.all);
                let mut all = all.filter(|(_, by)| *by == call);
                all.next().map(|(value, _)| *value)
            };
            let value = match of_value {
                None => Some(value),
                Some((function, _)) if function == maker => by(&values),
                // `@on("paid")` above a function
                Some(_) => self.decorated(call),
            };
            match (by(&keys), value) {
                (Some(key), Some(value)) => found.all.push(Entry {
                    key: Key::At(key),
                    value,
                }),
                _ => found.complete = false,
            }
        }
    }

    /// The function below `@on("paid")`, or `f` of `on("paid")(f)`.
    fn decorated(&self, (at, call): In<'t>) -> Option<In<'t>> {
        let file = &self.files[at];
        let up = file.up(call)?;
        if up.kind() == "call" {
            return Some((at, *Arguments::of(file, up).plain.first()?));
        }
        let whole = file.up(up).filter(|_| up.kind() == "decorator")?;
        Some((at, whole.child_by_field_name("definition")?))
    }

    /// `ON.get(kind, other)`, `ON.get(kind) or other`, `ON[kind] if kind in ON else other`: what
    /// is taken when the table has nothing. `is_it` says which part asks the table.
    pub(super) fn asked(
        &self,
        at: usize,
        node: Node<'t>,
        is_it: &dyn Fn(Node<'t>) -> bool,
    ) -> Option<Vec<Node<'t>>> {
        let file = &self.files[at];
        let parts = named_children(node);
        match node.kind() {
            "parenthesized_expression" | "await" => self.asked(at, *parts.first()?, is_it),
            "boolean_operator" | "conditional_expression" => {
                let parts: Vec<Node<'t>> = match parts.as_slice() {
                    [yes, _, no] => vec![*yes, *no],
                    _ => parts,
                };
                let index = parts
                    .iter()
                    .position(|part| self.asked(at, *part, is_it).is_some())?;
                let mut found = self.asked(at, parts[index], is_it)?;
                let others = parts.iter().enumerate().filter(|(at, _)| *at != index);
                found.extend(others.map(|(_, other)| *other));
                Some(found)
            }
            "subscript" | "call" if is_it(node) => {
                let called = node.child_by_field_name("function");
                let place = match called.map(|called| file.text(called)) {
                    Some("getattr") => 2,
                    _ => 1,
                };
                let given = called.map(|_| Arguments::of(file, node).plain);
                let other = given.and_then(|given| given.get(place).copied());
                Some(other.into_iter().collect())
            }
            _ => None,
        }
    }

    /// The function that a value stands for, and how many parameters come before its own values.
    pub(super) fn function_at(&self, (at, value): In<'t>) -> Option<(usize, Node<'t>, usize)> {
        let (target, function) = match value.kind() {
            "function_definition" | "lambda" => (at, value),
            "identifier" => match self.local_function(at, value) {
                Some(function) => (at, function),
                None => self.function_behind(at, value)?,
            },
            "attribute" => self.function_behind(at, value)?,
            _ => return None,
        };
        let list = function
            .child_by_field_name("parameters")
            .map(named_children);
        let first = list.and_then(|list| list.first().copied());
        let first = first.and_then(|p| self.files[target].name_of_parameter(p));
        let skip = usize::from(matches!(first, Some("self" | "cls")));
        Some((target, function, skip))
    }

    /// The names that a table is asked for with a fixed text: `ON["*"]`, `ON.get("default")`.
    /// They needn't be names of messages.
    pub(super) fn asked_by_name(&self, at: usize, table: Node<'t>) -> BTreeSet<String> {
        let file = &self.files[at];
        let name = last_key(file.text(table));
        let places = file.names.get(name).into_iter().flatten();
        let places = places.filter_map(|place| {
            let up = file.up(*place)?;
            let whole = match up.child_by_field_name("attribute") == Some(*place) {
                true => up,
                false => *place,
            };
            (file.text(whole) == file.text(table)).then_some(())?;
            let asks = file.up(whole)?;
            let outer = file.up(asks)?;
            match asks.kind() {
                "subscript" if asks.child_by_field_name("value") == Some(whole) => {
                    let is_set = outer.kind() == "assignment"
                        && outer.child_by_field_name("left") == Some(asks)
                        || outer.kind() == "attribute"
                        || outer.kind() == "delete_statement";
                    let key = asks.child_by_field_name("subscript").filter(|_| !is_set)?;
                    file.plain_text(key)
                }
                "attribute" if outer.kind() == "call" => {
                    let method = file.text(asks.child_by_field_name("attribute")?);
                    let first = *Arguments::of(file, outer).plain.first()?;
                    file.plain_text(first).filter(|_| method == "get")
                }
                _ => None,
            }
        });
        places.collect()
    }

    /// The methods that `getattr(self, "on_" + kind)` may give, and the expression of the kind.
    pub(super) fn by_its_name(&self, (at, call): In<'t>) -> Option<(Entries<'t>, Node<'t>)> {
        let file = &self.files[at];
        let called = call.child_by_field_name("function")?;
        (file.text(called) == "getattr").then_some(())?;
        let arguments = Arguments::of(file, call).plain;
        let [object, name, ..] = arguments.as_slice() else {
            return None;
        };
        (file.text(*object) == "self").then_some(())?;
        let mut name = *name;
        if name.kind() == "identifier" {
            let [value] = self.local_values(at, name)?[..] else {
                return None;
            };
            name = value;
        }
        let (prefix, kind) = match name.kind() {
            "binary_operator" => {
                let left = name.child_by_field_name("left")?;
                (file.plain_text(left)?, name.child_by_field_name("right")?)
            }
            // `f"on_{kind}"`
            "string" => {
                let parts = named_children(name);
                let is_text = |n: &&Node<'t>| n.kind() == "string_content";
                let [before] = parts.iter().filter(is_text).collect::<Vec<_>>()[..] else {
                    return None;
                };
                let mut all = parts.iter().filter(|n| n.kind() == "interpolation");
                let (only, None) = (all.next()?, all.next()) else {
                    return None;
                };
                (before.start_byte() < only.start_byte()).then_some(())?;
                let kind = *named_children(*only).first()?;
                (file.text(*before).to_string(), kind)
            }
            _ => return None,
        };
        let class = file.above(call, &["class_definition"])?;
        let body = named_children(class.child_by_field_name("body")?);
        let methods = body.into_iter().filter_map(|part| {
            let method = part.child_by_field_name("definition").unwrap_or(part);
            let own = method.child_by_field_name("name")?;
            let rest = file.text(own).strip_prefix(prefix.as_str())?;
            (method.kind() == "function_definition" && !rest.is_empty()).then(|| Entry {
                key: Key::Name(rest.to_string()),
                value: (at, method),
            })
        });
        let found = Entries {
            all: methods.collect(),
            // Another class may have more of them.
            complete: class.child_by_field_name("superclasses").is_none(),
        };
        (!found.all.is_empty() && !prefix.is_empty()).then_some((found, kind))
    }

    /// Whether an expression names a class of `Enum`.
    pub(super) fn is_an_enum(&self, at: usize, node: Node<'t>) -> bool {
        let is_name = matches!(node.kind(), "identifier" | "attribute");
        let class = is_name.then(|| self.class_named(at, node)).flatten();
        class.is_some_and(|(at, class)| {
            let bases = class.child_by_field_name("superclasses");
            bases.is_some_and(|bases| self.files[at].text(bases).contains("Enum"))
        })
    }

    /// Everything that comes out of the queue `name` of a file.
    fn taken_out_of(&self, at: usize, name: &str) -> Vec<Node<'t>> {
        let file = &self.files[at];
        let methods = ["get", "get_nowait", "popleft"].iter();
        let all = methods.flat_map(|method| file.names.get(*method).into_iter().flatten());
        let calls = all.filter_map(|node| file.up(file.up(*node)?));
        calls
            .filter(|call| call.kind() == "call" && self.queue_of(at, *call) == Some(name))
            .collect()
    }
}

impl<'t> Look<'_, 't> {
    /// Follows `call(message)` where nothing names the function. `false` when nothing is known.
    pub(super) fn onward(&mut self, (at, call): In<'t>, node: Node<'t>, from: &From<'t>) -> bool {
        let walk = self.walk;
        let file = &walk.files[at];
        let Some(called) = call.child_by_field_name("function") else {
            return false;
        };
        if from.calls >= MAX_ONWARD {
            return false;
        }
        let mut inner = from.clone();
        inner.calls += 1;
        // `Paid.model_validate(message)`, `adapter.validate_python(message)`
        let function = file.above(call, &["function_definition"]);
        let is_taken = walk.makes(at, call).is_some_and(|(_, of)| of == Some(node));
        if let Some(function) = function.filter(|_| is_taken) {
            if self.made_a_model((at, call), function, from) {
                return true;
            }
        }
        let method = called.child_by_field_name("attribute");
        let method = method.map_or("", |m| file.text(m));
        let object = called.child_by_field_name("object");
        if let Some(object) = object {
            // `queue.put(message)`
            if matches!(method, "put" | "put_nowait") {
                let name = last_key(file.text(object));
                let all = walk.taken_out_of(at, name);
                for one in &all {
                    match file.above(*one, &["function_definition"]) {
                        Some(function) => self.place((at, *one), function, &inner),
                        None => self.goes_on(from),
                    }
                }
                return !all.is_empty();
            }
        }
        // `take(message)` with a function that a caller gives.
        if called.kind() != "identifier" {
            return false;
        }
        let Some(given) = walk.given_by_callers(at, called) else {
            return false;
        };
        let index = Arguments::of(file, call)
            .plain
            .iter()
            .position(|a| *a == node);
        let functions: Vec<Option<(In<'t>, &'t str)>> = given
            .all
            .iter()
            .map(|((at, value), _)| walk.parameter_of((*at, *value), index?))
            .collect();
        if functions.iter().all(Option::is_none) {
            return false;
        }
        if !given.complete || functions.iter().any(Option::is_none) {
            self.goes_on(from);
        }
        for ((at, function), name) in functions.into_iter().flatten() {
            self.name(at, function, name, &inner);
        }
        true
    }

    /// What a function gives back goes to where it is called. `false` when nobody shows that.
    pub(super) fn given_back(&mut self, at: usize, function: Node<'t>, from: &From<'t>) -> bool {
        let Some(calls) = self.walk.calls_of(at, function) else {
            return false;
        };
        if from.calls >= MAX_ONWARD || calls.all.is_empty() {
            return false;
        }
        if !calls.complete {
            self.goes_on(from);
        }
        let mut inner = from.clone();
        inner.calls += 1;
        for (at, call) in calls.all {
            match self.walk.files[at].above(call, &["function_definition"]) {
                Some(function) => self.place((at, call), function, &inner),
                None => self.goes_on(from),
            }
        }
        true
    }

    /// `Paid(**message)`: the class says what has to be there.
    pub(super) fn taken_by_a_model(
        &mut self,
        class: In<'t>,
        place: In<'t>,
        from: &From<'t>,
    ) -> bool {
        let Some(needs) = self.walk.needs_of(class) else {
            return false;
        };
        // `Paid(**message, at=now())`: what stands beside it is given.
        let given = Arguments::of(&self.walk.files[place.0], place.1);
        let is_given = |fields: &[String]| {
            let mut names = given.named.iter();
            names.any(|(name, _)| fields.first().is_some_and(|field| field == name))
        };
        let around = self.around_now();
        for (fields, what) in needs.into_iter().filter(|(fields, _)| !is_given(fields)) {
            let mut inner = from.clone();
            for field in &fields {
                inner.path = inner.path.with(field);
            }
            self.read(place, &inner, Need::Needed, what, &around);
        }
        true
    }
}

/// The fields that a class needs: the way to each, and what it is.
pub(super) type Needs = Vec<(Vec<String>, Option<What>)>;

impl<'t> Walk<'t> {
    /// The parameter at `index` of the function that a value names.
    fn parameter_of(&self, (at, value): In<'t>, index: usize) -> Option<(In<'t>, &'t str)> {
        let (target, function) = match value.kind() {
            "identifier" if self.local_function(at, value).is_some() => {
                (at, self.local_function(at, value)?)
            }
            "identifier" | "attribute" => self.function_behind(at, value)?,
            _ => return None,
        };
        let of = &self.files[target];
        let list = named_children(function.child_by_field_name("parameters")?);
        let first = list.first().and_then(|p| of.name_of_parameter(*p));
        let skip = usize::from(matches!(first, Some("self" | "cls")));
        let name = of.name_of_parameter(*list.get(index + skip)?)?;
        Some(((target, function), name))
    }

    /// `take` of `async def take(m)` inside the function around it.
    fn local_function(&self, at: usize, name: Node<'t>) -> Option<Node<'t>> {
        let file = &self.files[at];
        let of = file.text(name);
        let around = file.scopes.around(name, of)?;
        let mut all = file.names.get(of)?.iter().filter_map(|node| {
            let function = file.up(*node)?;
            let is_it = function.kind() == "function_definition"
                && function.child_by_field_name("name") == Some(*node)
                && file.above(file.up(function)?, &["function_definition"]) == Some(around);
            is_it.then_some(function)
        });
        let (only, None) = (all.next()?, all.next()) else {
            return None;
        };
        Some(only)
    }
}
