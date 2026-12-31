//! What happens to a dictionary between the place that makes it and the one that sends it.

use super::callers::In;
use super::fields::MAX_DEPTH;
use super::*;
use crate::message_ends::fields::{Fields, Shape};

/// When a change of a message runs, seen from the place that sends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Runs {
    Always,
    Maybe,
    /// Never before it.
    After,
}

impl<'t> Walk<'t> {
    /// When the change at `place` runs, seen from `used`, that sends the message or hands it on.
    /// Both are places of its name in one file.
    pub(super) fn runs(&self, at: usize, place: Node<'t>, used: Node<'t>) -> Runs {
        let file = &self.files[at];
        const FUNCTIONS: &[&str] = &["function_definition", "lambda"];
        if file.above(place, FUNCTIONS) != file.above(used, FUNCTIONS) {
            return Runs::Maybe;
        }
        let holds = |around: Node<'t>, inner: Node<'t>| {
            around.start_byte() <= inner.start_byte() && inner.end_byte() <= around.end_byte()
        };
        let comes_back = self.comes_back(at, place, used);
        let never = if comes_back { Runs::Maybe } else { Runs::After };
        if place.start_byte() > used.start_byte() {
            return match is_gone_there(file, used) {
                true => never,
                false => Runs::Maybe,
            };
        }
        // Up to the block that holds both.
        let mut node = place;
        let mut found = Runs::Always;
        while let Some(up) = file.up(node) {
            if holds(up, used) {
                // `if late: ... else: ...` runs only one of them.
                let is_apart = up.kind() == "if_statement"
                    && up
                        .child_by_field_name("condition")
                        .is_none_or(|c| !holds(c, place))
                    && node.kind() != "if_statement";
                return if is_apart { never } else { found };
            }
            let is_a_part = matches!(
                up.kind(),
                "if_statement"
                    | "for_statement"
                    | "while_statement"
                    | "try_statement"
                    | "match_statement"
                    | "conditional_expression"
                    | "boolean_operator"
            );
            if is_a_part {
                found = Runs::Maybe;
            }
            if up.kind() == "block" {
                let after = named_children(up).into_iter();
                let mut after = after.filter(|one| one.start_byte() >= node.start_byte());
                let leaves = ["return_statement", "raise_statement", "continue_statement"];
                if after.any(|one| leaves.contains(&one.kind())) {
                    return never;
                }
            }
            node = up;
        }
        found
    }

    /// Whether a loop runs both again with the same message.
    fn comes_back(&self, at: usize, place: Node<'t>, used: Node<'t>) -> bool {
        let file = &self.files[at];
        let name = file.text(used);
        let holds = |around: Node<'t>, inner: Node<'t>| {
            around.start_byte() <= inner.start_byte() && inner.end_byte() <= around.end_byte()
        };
        const LOOPS: &[&str] = &["for_statement", "while_statement"];
        let mut around = file.above(place, LOOPS);
        while let Some(one) = around {
            let places = file.names.get(name).into_iter().flatten();
            let mut made = places.filter(|made| {
                let up = file.up(**made);
                holds(one, **made)
                    && up.is_some_and(|up| {
                        matches!(up.kind(), "assignment" | "for_statement")
                            && up.child_by_field_name("left") == Some(**made)
                    })
            });
            if holds(one, used) && made.next().is_none() {
                return true;
            }
            around = file.up(one).and_then(|up| file.above(up, LOOPS));
        }
        false
    }

    /// What is put under `key` after the message was made, and when: `type` of
    /// `data["type"] = type` and `data.update(type=type)`. In the order of the code.
    pub(super) fn put_under(&self, (at, name): In<'t>, key: &str) -> Vec<(In<'t>, Runs)> {
        let file = &self.files[at];
        if name.kind() != "identifier" {
            return Vec::new();
        }
        let of = file.text(name);
        let scope = file.scopes.around(name, of);
        let places = file.names.get(of).into_iter().flatten();
        let mut found: Vec<(In<'t>, Runs)> = Vec::new();
        for place in places.filter(|place| file.scopes.around(**place, of) == scope) {
            let Some(up) = file.up(*place) else {
                continue;
            };
            let Some(over) = file.up(up) else {
                continue;
            };
            let value = match up.kind() {
                "subscript" if up.child_by_field_name("value") == Some(*place) => {
                    let is_set =
                        over.kind() == "assignment" && over.child_by_field_name("left") == Some(up);
                    let of = up.child_by_field_name("subscript");
                    let of = of.filter(|_| is_set).and_then(|of| file.plain_text(of));
                    let right = over.child_by_field_name("right");
                    right.filter(|_| of.as_deref() == Some(key))
                }
                "attribute" if over.kind() == "call" => {
                    let method = up.child_by_field_name("attribute");
                    let is_update = method.is_some_and(|m| file.text(m) == "update");
                    let given = Arguments::of(file, over);
                    let named = given.named.iter().find(|(name, _)| *name == key);
                    let named = named.map(|(_, value)| *value);
                    let mut plain = given.plain.iter();
                    let value =
                        named.or_else(|| plain.find_map(|one| self.value_in((at, *one), key)));
                    value.filter(|_| is_update)
                }
                "augmented_assignment" if up.child_by_field_name("left") == Some(*place) => {
                    let right = up.child_by_field_name("right");
                    right.and_then(|right| self.value_in((at, right), key))
                }
                _ => None,
            };
            if let Some(value) = value {
                found.push(((at, value), self.runs(at, *place, name)));
            }
        }
        found.sort_by_key(|((_, value), _)| value.start_byte());
        found
    }

    /// The value under `key` in a dictionary that is written out, also in `one | other`, in
    /// `dict(type="paid")` and behind a name.
    pub(super) fn value_in(&self, (at, object): In<'t>, key: &str) -> Option<Node<'t>> {
        let file = &self.files[at];
        match object.kind() {
            "dictionary" => named_children(object).into_iter().find_map(|pair| {
                let name = pair.child_by_field_name("key")?;
                (file.plain_text(name)?.as_str() == key).then_some(())?;
                pair.child_by_field_name("value")
            }),
            "binary_operator" => {
                let side = |field: &str| object.child_by_field_name(field);
                let right = side("right").and_then(|side| self.value_in((at, side), key));
                right.or_else(|| self.value_in((at, side("left")?), key))
            }
            "identifier" => match self.local_values(at, object)?.as_slice() {
                [made] if matches!(made.kind(), "dictionary" | "call") => {
                    self.value_in((at, *made), key)
                }
                _ => None,
            },
            "call" => {
                let named = Arguments::of(file, object).named;
                let mut named = named.into_iter();
                named.find(|(name, _)| *name == key).map(|(_, value)| value)
            }
            _ => None,
        }
    }

    /// `data["total"] = 5`, `data.update(...)` after the dictionary was made.
    ///
    /// `name` is the place that sends it or hands it on. What comes after that no longer counts.
    pub(super) fn changed(
        &self,
        at: usize,
        name: Node<'t>,
        made: Node<'t>,
        mut fields: Fields,
    ) -> Fields {
        let file = &self.files[at];
        let of = file.text(name);
        let scope = file.scopes.around(name, of);
        let mut set: Vec<(String, Node<'t>)> = Vec::new();
        let mut gone: Vec<(Option<String>, Node<'t>)> = Vec::new();
        for place in file.names.get(of).into_iter().flatten() {
            if !file.is_name(*place) || file.scopes.around(*place, of) != scope {
                continue;
            }
            // `m` in `m = clean(m)` is the one before.
            let is_before = made.kind() != "function_definition"
                && made.start_byte() <= place.start_byte()
                && place.end_byte() <= made.end_byte();
            let Some(up) = file.up(*place).filter(|_| !is_before) else {
                continue;
            };
            let outer = file.up(up);
            let is_outer = |kind: &str, field: &str| {
                outer.is_some_and(|o| o.kind() == kind && o.child_by_field_name(field) == Some(up))
            };
            match up.kind() {
                "subscript" if self.is_changed_inside(at, up) => {
                    let mut way = Vec::new();
                    let mut part = up;
                    while let Some(key) = part
                        .child_by_field_name("subscript")
                        .filter(|_| part.kind() == "subscript")
                    {
                        way.push(file.plain_text(key));
                        match file.up(part) {
                            Some(up) => part = up,
                            None => break,
                        }
                    }
                    opened(&mut fields, &way);
                }
                "subscript" if is_deleted(file, up) => {
                    let key = up.child_by_field_name("subscript");
                    gone.push((key.and_then(|key| file.plain_text(key)), *place));
                }
                "subscript" if up.child_by_field_name("value") == Some(*place) => {
                    if !is_outer("assignment", "left") && !is_outer("augmented_assignment", "left")
                    {
                        continue;
                    }
                    let key = up.child_by_field_name("subscript");
                    match key.and_then(|key| file.plain_text(key)) {
                        Some(_) if self.runs(at, *place, name) == Runs::After => {}
                        Some(key) => {
                            set.push((key.clone(), *place));
                            let shape = self.set_beside(at, made, up).unwrap_or(Shape::Unknown);
                            fields.all.insert(key, shape);
                        }
                        None => fields.open = true,
                    }
                }
                "attribute" => {
                    let key = up.child_by_field_name("attribute");
                    let key = key.map_or("", |k| file.text(k));
                    let is_set =
                        is_outer("assignment", "left") || is_outer("augmented_assignment", "left");
                    if self.is_a_model(at, made) {
                        // A class says itself which fields there are.
                        if is_set {
                            fields.all.insert(key.to_string(), Shape::Unknown);
                        }
                    } else if let Some(more) = outer
                        .filter(|call| key == "update" && call.kind() == "call")
                        .and_then(|call| self.put_in_by(at, call))
                    {
                        if self.runs(at, *place, name) != Runs::After {
                            for key in more {
                                set.push((key.clone(), *place));
                                fields.all.insert(key, Shape::Unknown);
                            }
                        }
                    } else if let Some(call) = outer.filter(|call| {
                        call.kind() == "call" && matches!(key, "pop" | "popitem" | "clear")
                    }) {
                        let given = Arguments::of(file, call).plain;
                        let key = given.first().and_then(|key| file.plain_text(*key));
                        gone.push((key, *place));
                    } else if let Some(call) =
                        outer.filter(|call| key == "setdefault" && call.kind() == "call")
                    {
                        let given = Arguments::of(file, call).plain;
                        match given.first().and_then(|key| file.plain_text(*key)) {
                            Some(_) if self.runs(at, *place, name) == Runs::After => {}
                            Some(key) => {
                                set.push((key.clone(), *place));
                                fields.all.entry(key).or_insert(Shape::Unknown);
                            }
                            None => fields.open = true,
                        }
                    } else if !matches!(key, "get" | "items" | "keys" | "values" | "copy") {
                        fields.open = true;
                    }
                }
                // `data = {"at": now(), **data}` for the `**data` of a function
                "assignment"
                    if made.kind() == "function_definition"
                        && up.child_by_field_name("left") == Some(*place) =>
                {
                    let right = up.child_by_field_name("right");
                    let is_in_it = !self.is_set_before(at, name)
                        && up.start_byte() <= name.start_byte()
                        && name.end_byte() <= up.end_byte();
                    match right.and_then(|right| self.made_anew(at, right, of)) {
                        _ if is_in_it || self.runs(at, *place, name) == Runs::After => {}
                        Some(more) => {
                            let more = more.into_iter().map(|key| (key, Shape::Unknown));
                            fields.all.extend(more);
                        }
                        None => {
                            fields.all.clear();
                            fields.open = true;
                        }
                    }
                }
                // `data |= {"at": now()}`
                "augmented_assignment" if self.runs(at, *place, name) == Runs::After => {}
                "augmented_assignment" => match self.put_in_by(at, up) {
                    Some(more) => {
                        let more = more.into_iter().map(|key| (key, Shape::Unknown));
                        fields.all.extend(more);
                    }
                    None => fields.open = true,
                },
                // `kept[1] = data`, `known = data`
                "assignment"
                    if up.child_by_field_name("right") == Some(*place) && *place != name =>
                {
                    let is_before = self.runs(at, *place, name) != Runs::After;
                    match self.put_in_elsewhere(at, *place) {
                        Some(more) => {
                            let more = more.into_iter().map(|key| (key, Shape::Unknown));
                            fields.all.extend(more);
                        }
                        None => fields.open |= is_before,
                    }
                }
                // `run(fill, [data])`
                "list" | "tuple" | "set" | "list_splat" | "pair"
                    if *place != name && self.runs(at, *place, name) != Runs::After =>
                {
                    fields.open |= !self.is_in_a_quiet_call(at, up);
                }
                "assignment" | "pair" | "subscript" | "comparison_operator" => {}
                "keyword_argument" if up.child_by_field_name("value") != Some(*place) => {}
                "keyword_argument" if *place == name => {}
                "keyword_argument" if self.runs(at, *place, name) == Runs::After => {}
                "keyword_argument" => match self.put_in_elsewhere(at, *place) {
                    Some(more) => {
                        let more = more.into_iter().map(|key| (key, Shape::Unknown));
                        fields.all.extend(more);
                    }
                    None => fields.open = true,
                },
                // It is handed to something else after it was sent, or in another branch.
                // The helper that sends it is looked at by itself.
                "argument_list" if *place == name => {}
                "argument_list" if self.runs(at, *place, name) == Runs::After => {}
                "argument_list" if self.put_in_elsewhere(at, *place).is_some() => {
                    let more = self.put_in_elsewhere(at, *place).into_iter().flatten();
                    fields.all.extend(more.map(|key| (key, Shape::Unknown)));
                }
                "argument_list" => {
                    let called = outer.and_then(|call| call.child_by_field_name("function"));
                    let called = called.map_or("", |f| file.text(f));
                    let last = called.rsplit('.').next().unwrap_or(called);
                    let is_quiet = is_quiet(last);
                    // `safely(socket.send_json, message)`
                    let before = place.prev_named_sibling().map_or("", |b| file.text(b));
                    let is_sent = before.contains(".send");
                    fields.open |= !is_quiet && !is_sent;
                }
                _ => {}
            }
        }
        for (key, place) in gone {
            let when = self.runs(at, place, name);
            if when == Runs::After {
                continue;
            }
            // `data["nick"] = data.pop("nick").strip()`
            let again = set.iter().filter(|(other, at)| {
                Some(other) == key.as_ref() && at.end_byte() > place.start_byte()
            });
            let again: Vec<Runs> = again.map(|(_, one)| self.runs(at, *one, name)).collect();
            let is_beside = set.iter().any(|(other, one)| {
                Some(other) == key.as_ref() && statement(file, *one) == statement(file, place)
            });
            if is_beside || again.contains(&Runs::Always) {
                continue;
            }
            match &key {
                Some(key) => {
                    fields.all.remove(key);
                    fields.is_gone(key);
                }
                None => fields.all.clear(),
            }
            fields.open |= key.is_none() || when == Runs::Maybe || !again.is_empty();
        }
        fields
    }

    /// `emit("said", [data])`, `json.dumps({"note": data})`: what holds it goes out and is gone.
    fn is_in_a_quiet_call(&self, at: usize, held: Node<'t>) -> bool {
        let file = &self.files[at];
        let mut node = held;
        while matches!(
            node.kind(),
            "list" | "tuple" | "set" | "pair" | "dictionary" | "parenthesized_expression"
        ) {
            match file.up(node) {
                Some(up) => node = up,
                None => return false,
            }
        }
        if node.kind() == "return_statement" {
            return true;
        }
        if node.kind() == "keyword_argument" {
            node = file.up(node).unwrap_or(node);
        }
        let call = file.up(node).filter(|_| node.kind() == "argument_list");
        let called = call.and_then(|call| call.child_by_field_name("function"));
        let is_quiet = |node: Option<Node<'t>>| {
            let name = node.map_or("", |node| file.text(node));
            is_quiet(name.rsplit('.').next().unwrap_or(name))
        };
        // `loop.call_soon_threadsafe(queue.put_nowait, (kind, data))`
        let first = call.and_then(|call| call.child_by_field_name("arguments"));
        is_quiet(called) || is_quiet(first.and_then(|all| all.named_child(0)))
    }

    /// Whether a part of `data["order"]` is set or put in: `data["order"]["nick"] = name`,
    /// `data["order"].update(more)`, `order = data["order"]` and then `order["nick"] = name`.
    fn is_changed_inside(&self, at: usize, part: Node<'t>) -> bool {
        let file = &self.files[at];
        let mut part = part;
        let mut is_inside = false;
        while let Some(up) = file.up(part) {
            let is = |field: &str| up.child_by_field_name(field) == Some(part);
            match up.kind() {
                "subscript" if is("value") => is_inside = true,
                "assignment" | "augmented_assignment" if is("left") => return is_inside,
                "attribute" if is("object") => {
                    let method = up.child_by_field_name("attribute");
                    let method = method.map_or("", |m| file.text(m));
                    return matches!(method, "update" | "setdefault" | "pop" | "clear");
                }
                "assignment" if is("right") => {
                    let name = up.child_by_field_name("left");
                    let name = name.filter(|name| name.kind() == "identifier");
                    return name.is_some_and(|name| {
                        let same = file.names.get(file.text(name)).into_iter().flatten();
                        let around = |n: Node<'t>| file.scopes.around(n, file.text(n));
                        let mut same = same.filter(|other| around(**other) == around(name));
                        same.any(|other| {
                            let up = file.up(*other);
                            up.is_some_and(|up| match up.kind() {
                                "subscript" => file.up(up).is_some_and(|outer| {
                                    outer.kind() == "assignment"
                                        && outer.child_by_field_name("left") == Some(up)
                                }),
                                "attribute" => {
                                    let method = up.child_by_field_name("attribute");
                                    let method = method.map_or("", |m| file.text(m));
                                    matches!(method, "update" | "setdefault" | "pop" | "clear")
                                }
                                _ => false,
                            })
                        })
                    });
                }
                _ => return false,
            }
            part = up;
        }
        false
    }

    /// The fields of `data.update({"at": now()})` and `data.update(at=now())`. `None` when the
    /// code doesn't show them.
    pub(super) fn put_in_by(&self, at: usize, call: Node<'t>) -> Option<Vec<String>> {
        let file = &self.files[at];
        let mut given = Arguments::of(file, call);
        // `data |= {"at": now()}`
        given.plain.extend(call.child_by_field_name("right"));
        let mut found: Vec<String> = Vec::new();
        found.extend(given.named.iter().map(|(name, _)| name.to_string()));
        for table in &given.plain {
            (table.kind() == "dictionary").then_some(())?;
            for pair in named_children(*table) {
                found.push(file.plain_text(pair.child_by_field_name("key")?)?);
            }
        }
        (!given.is_open).then_some(found)
    }

    /// The keys that `{"at": now(), **data}` and `dict(data, at=now())` have beside those of
    /// `data`. `None` for anything else.
    fn made_anew(&self, at: usize, node: Node<'t>, data: &str) -> Option<Vec<String>> {
        let file = &self.files[at];
        let mut found = Vec::new();
        let mut has_data = false;
        match node.kind() {
            "dictionary" => {
                for part in named_children(node) {
                    match part.kind() {
                        "pair" => {
                            found.push(file.plain_text(part.child_by_field_name("key")?)?);
                        }
                        "comment" => {}
                        _ => {
                            let of = named_children(part);
                            (file.text(*of.first()?) == data).then_some(())?;
                            has_data = true;
                        }
                    }
                }
            }
            "call" => {
                let called = file.text(node.child_by_field_name("function")?);
                let given = Arguments::of(file, node);
                (called == "dict" && !given.is_open).then_some(())?;
                has_data = matches!(given.plain.as_slice(), [one] if file.text(*one) == data);
                found.extend(given.named.iter().map(|(name, _)| name.to_string()));
            }
            _ => {}
        }
        has_data.then_some(found)
    }

    /// What `data["order"] = {...}` gives, when it stands beside the line that made `data`, so
    /// that it always runs. `target` is `data["order"]`, and it is the only one with that key.
    fn set_beside(&self, at: usize, made: Node<'t>, target: Node<'t>) -> Option<Shape> {
        let file = &self.files[at];
        let assignment = file.up(target).filter(|up| up.kind() == "assignment")?;
        let block = file.up(file.up(assignment)?)?;
        let maker = file.above(made, &["assignment"])?;
        let is_beside = file.up(file.up(maker)?) == Some(block);
        let same = descendants(block)
            .into_iter()
            .filter(|node| node.kind() == "subscript" && file.text(*node) == file.text(target));
        let is_only = same.count() == 1;
        let value = assignment.child_by_field_name("right")?;
        (is_beside && is_only).then(|| self.shape((at, value), None, MAX_DEPTH / 2))
    }
}

/// The statement around a node.
fn statement<'t>(file: &File<'t>, node: Node<'t>) -> Node<'t> {
    let mut node = node;
    while let Some(up) = file
        .up(node)
        .filter(|up| !matches!(up.kind(), "block" | "module"))
    {
        node = up;
    }
    node
}

/// Whether a message is sent there, or handed to what sends it. `last = data` keeps it, and so does
/// `waiting.append(data)`, so a change after that still counts.
fn is_gone_there<'t>(file: &File<'t>, used: Node<'t>) -> bool {
    let mut node = used;
    while let Some(up) = file.up(node) {
        match up.kind() {
            "expression_statement" | "return_statement" => return node.kind() != "assignment",
            "block" | "module" | "assignment" | "lambda" => return false,
            "call" => {
                let called = up
                    .child_by_field_name("function")
                    .map_or("", |f| file.text(f));
                let method = called.rsplit('.').next().unwrap_or(called);
                const KEEPS: &[&str] = &[
                    "append",
                    "appendleft",
                    "add",
                    "insert",
                    "extend",
                    "put",
                    "put_nowait",
                    "set",
                    "setdefault",
                    "create_task",
                    "call_later",
                    "call_soon",
                    "Thread",
                    "Timer",
                ];
                if KEEPS.contains(&method) {
                    return false;
                }
            }
            _ => {}
        }
        node = up;
    }
    false
}

/// `del data["nick"]`
fn is_deleted<'t>(file: &File<'t>, part: Node<'t>) -> bool {
    let up = file.up(part);
    let up = up
        .filter(|up| up.kind() == "expression_list")
        .and_then(|up| file.up(up))
        .or(up);
    up.is_some_and(|up| up.kind() == "delete_statement")
}

/// Something may be put in at the end of the way: the last field on it that is known is open.
fn opened(fields: &mut Fields, way: &[Option<String>]) {
    let [first, rest @ ..] = way else {
        fields.open = true;
        return;
    };
    let Some(first) = first else {
        fields.open = true;
        return;
    };
    match fields.all.get_mut(first) {
        Some(Shape::Fields(inner)) if rest.len() > 1 => opened(inner, rest),
        Some(Shape::Fields(inner)) => inner.open = true,
        _ => {}
    }
}

/// Functions that leave what they get as it is.
pub(super) fn is_quiet(name: &str) -> bool {
    matches!(
        name,
        "emit"
            | "send"
            | "send_json"
            | "send_text"
            | "send_str"
            | "put"
            | "put_nowait"
            | "write_message"
            | "call"
            | "dumps"
            | "to_json"
            | "json_encode"
            | "jsonable_encoder"
            | "print"
            | "len"
            | "isinstance"
            | "str"
            | "repr"
            | "bool"
            | "type"
            | "info"
            | "debug"
    )
}
