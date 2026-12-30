//! What a message in Python carries: the values that `emit` gives, and what a handler takes out of
//! its parameters.

use super::callers::In;
use super::look::{From, Look};
use super::models::Dump;
use super::tasks::leaves_the_message;
use super::*;
use crate::message_ends::fields::{Body, Fields, Given, Need, Path, Shape, What};

/// Dictionaries in dictionaries, names for names, functions that give a value back.
pub(super) const MAX_DEPTH: usize = 12;

impl<'t> Walk<'t> {
    /// What one value is. `by` is the call of the helper around it that is looked at.
    pub(super) fn shape(&self, (at, node): In<'t>, by: Option<In<'t>>, left: usize) -> Shape {
        let Some(left) = left.checked_sub(1) else {
            return Shape::Unknown;
        };
        let file = &self.files[at];
        let field = |name: &str| node.child_by_field_name(name);
        match node.kind() {
            "string" | "concatenated_string" => Shape::One(What::Text),
            "integer" | "float" => Shape::One(What::Number),
            "true" => Shape::Is(true),
            "false" => Shape::Is(false),
            "not_operator" | "comparison_operator" => Shape::One(What::Truth),
            "none" => Shape::Nothing,
            "list" | "tuple" | "set" | "list_comprehension" => Shape::One(What::List),
            "dictionary" => Shape::Fields(self.dictionary(at, node, by, left)),
            "parenthesized_expression" => match named_children(node).as_slice() {
                [inner] => self.shape((at, *inner), by, left),
                _ => Shape::Unknown,
            },
            "conditional_expression" => match named_children(node).as_slice() {
                [yes, _, no] => {
                    let yes = self.shape((at, *yes), by, left);
                    yes.or(self.shape((at, *no), by, left))
                }
                _ => Shape::Unknown,
            },
            "call" => {
                let called = field("function").map_or("", |f| file.text(f));
                match called {
                    "dict" => {
                        let mut fields = Fields::default();
                        let arguments = Arguments::of(file, node);
                        fields.open = arguments.is_open || !arguments.plain.is_empty();
                        for (name, value) in arguments.named {
                            let shape = self.shape((at, value), by, left);
                            fields.all.insert(name.to_string(), shape);
                        }
                        Shape::Fields(fields)
                    }
                    "str" => Shape::One(What::Text),
                    "int" | "float" | "len" => Shape::One(What::Number),
                    "bool" => Shape::One(What::Truth),
                    "list" | "sorted" => Shape::One(What::List),
                    _ => self.shape_of_object((at, node), by, left),
                }
            }
            "identifier" => self.shape_of_name((at, node), by, left),
            "attribute" => match self.kept_model(at, node) {
                Some(made) => self.shape((at, made), None, left),
                None => Shape::Unknown,
            },
            _ => Shape::Unknown,
        }
    }

    /// `Paid(order=1)`, `paid.model_dump()`, or what a function gives back.
    fn shape_of_object(&self, (at, call): In<'t>, by: Option<In<'t>>, left: usize) -> Shape {
        if let Some((object, dump)) = self.dumped((at, call)) {
            return match (self.shape((at, object), by, left), dump) {
                // What is left out can't be missed for certain.
                (Shape::Fields(mut fields), Dump::Partly) => {
                    fields.open = true;
                    fields.all.clear();
                    Shape::Fields(fields)
                }
                (shape @ Shape::Fields(_), Dump::Whole) => shape,
                _ => Shape::Unknown,
            };
        }
        match self.shape_of_model((at, call), by, left) {
            Some(fields) => Shape::Fields(fields),
            None => self.given_back_by_call((at, call), left),
        }
    }

    /// `build(order)` for a function of the repository with one `return`.
    fn given_back_by_call(&self, (at, call): In<'t>, left: usize) -> Shape {
        let known = call.child_by_field_name("function");
        let known = known.filter(|f| matches!(f.kind(), "identifier" | "attribute"));
        let Some((file, function)) = known.and_then(|f| self.function_behind(at, f)) else {
            return Shape::Unknown;
        };
        let of = &self.files[file];
        let is_plain = of
            .up(function)
            .is_none_or(|up| up.kind() != "decorated_definition")
            && !of.text(function).starts_with("async");
        let inside = descendants(function).into_iter();
        let own =
            |node: &Node<'t>| of.above(*node, &["function_definition", "lambda"]) == Some(function);
        let returns: Vec<Node<'t>> = inside
            .filter(|node| node.kind() == "return_statement" || node.kind() == "yield")
            .filter(own)
            .collect();
        match returns.as_slice() {
            [only] if is_plain && only.kind() == "return_statement" => {
                match named_children(*only).as_slice() {
                    [value] => self.shape((file, *value), None, left),
                    _ => Shape::Unknown,
                }
            }
            _ => Shape::Unknown,
        }
    }

    fn shape_of_name(&self, (at, node): In<'t>, by: Option<In<'t>>, left: usize) -> Shape {
        let file = &self.files[at];
        let name = file.text(node);
        let scope = file.scopes.around(node, name);
        let start = scope.map(|scope| scope.start_byte());
        if let Some(value) = file.scopes.value_in(start, name) {
            let shape = self.shape((at, value), by, left);
            return match shape {
                Shape::Fields(fields) => Shape::Fields(self.changed(at, node, value, fields)),
                other => other,
            };
        }
        if let Some(more) = self.named_by_caller((at, node), by, left) {
            return more;
        }
        // The helper around the call gets it from its caller.
        let given = by.and_then(|by| {
            let given = self.given_by_callers(at, node)?;
            let all = given.all.into_iter();
            let mut all = all.filter(|(_, call)| self.is_on_the_way(*call, by));
            let (only, None) = (all.next()?, all.next()) else {
                return None;
            };
            Some(only)
        });
        given.map_or(Shape::Unknown, |(value, call)| {
            let by = by.filter(|by| *by != call);
            self.shape(value, by, left)
        })
    }

    /// `data` of `def tell(type, **data)`: everything the caller names that has no place of its own.
    fn named_by_caller(
        &self,
        (at, node): In<'t>,
        by: Option<In<'t>>,
        left: usize,
    ) -> Option<Shape> {
        let (function, all) = self.takes_all_names((at, node))?;
        let file = &self.files[at];
        let calls = self.calls_of(at, function)?.all.into_iter();
        let by = by?;
        let mut calls = calls.filter(|call| self.is_on_the_way(*call, by));
        let (call, None) = (calls.next()?, calls.next()) else {
            return None;
        };
        let own: HashSet<&str> = all
            .iter()
            .filter_map(|p| file.name_of_parameter(*p))
            .collect();
        let given = Arguments::of(&self.files[call.0], call.1);
        let mut fields = Fields {
            open: given.is_open,
            ..Fields::default()
        };
        let by = Some(by).filter(|by| *by != call);
        for (name, value) in given.named {
            if !own.contains(name) {
                let shape = self.shape((call.0, value), by, left);
                fields.all.insert(name.to_string(), shape);
            }
        }
        Some(Shape::Fields(fields))
    }

    /// The function whose `**data` this name is, and its parameters.
    pub(super) fn takes_all_names(&self, (at, node): In<'t>) -> Option<(Node<'t>, Vec<Node<'t>>)> {
        let file = &self.files[at];
        let name = file.text(node);
        let function = file.scopes.around(node, name)?;
        let all = named_children(function.child_by_field_name("parameters")?);
        let is_it = |parameter: &Node<'t>| {
            let kind = parameter.kind();
            // `**data: Any`
            let inner = match kind {
                "typed_parameter" => named_children(*parameter).first().copied(),
                _ => Some(*parameter),
            };
            inner.is_some_and(|inner| {
                inner.kind() == "dictionary_splat_pattern"
                    && file.text(inner).trim_start_matches('*').trim() == name
            })
        };
        let is_it = all.iter().any(is_it);
        is_it.then_some((function, all))
    }

    /// What is put under `key` after the message was made: `type` of `data["type"] = type`.
    pub(super) fn put_under(&self, (at, name): In<'t>, key: &str) -> Vec<In<'t>> {
        let file = &self.files[at];
        if name.kind() != "identifier" {
            return Vec::new();
        }
        let of = file.text(name);
        let scope = file.scopes.around(name, of);
        let places = file.names.get(of).into_iter().flatten();
        let found = places.filter_map(|place| {
            let up = file.up(*place).filter(|up| up.kind() == "subscript")?;
            let set = file.up(up).filter(|set| set.kind() == "assignment")?;
            let is_it = up.child_by_field_name("value") == Some(*place)
                && set.child_by_field_name("left") == Some(up)
                && file.scopes.around(*place, of) == scope
                && file.plain_text(up.child_by_field_name("subscript")?)? == key;
            is_it.then_some((at, set.child_by_field_name("right")?))
        });
        found.collect()
    }

    /// `data["total"] = 5`, `data.update(...)` after the dictionary was made.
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
        for place in file.names.get(of).into_iter().flatten() {
            if !file.is_name(*place) || file.scopes.around(*place, of) != scope {
                continue;
            }
            let Some(up) = file.up(*place) else {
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
                "subscript" if up.child_by_field_name("value") == Some(*place) => {
                    if !is_outer("assignment", "left") && !is_outer("augmented_assignment", "left")
                    {
                        continue;
                    }
                    let key = up.child_by_field_name("subscript");
                    match key.and_then(|key| file.plain_text(key)) {
                        Some(key) => {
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
                        let more = more.into_iter().map(|key| (key, Shape::Unknown));
                        fields.all.extend(more);
                    } else if !matches!(key, "get" | "items" | "keys" | "values" | "copy") {
                        fields.open = true;
                    }
                }
                "assignment" | "pair" | "subscript" | "comparison_operator" => {}
                "argument_list" => {
                    let called = outer.and_then(|call| call.child_by_field_name("function"));
                    let called = called.map_or("", |f| file.text(f));
                    let last = called.rsplit('.').next().unwrap_or(called);
                    let is_quiet = matches!(
                        last,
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
                            | "info"
                            | "debug"
                    );
                    // `safely(socket.send_json, message)`
                    let before = place.prev_named_sibling().map_or("", |b| file.text(b));
                    let is_sent = before.contains(".send");
                    fields.open |= !is_quiet && !is_sent;
                }
                _ => {}
            }
        }
        fields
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
    fn put_in_by(&self, at: usize, call: Node<'t>) -> Option<Vec<String>> {
        let file = &self.files[at];
        let given = Arguments::of(file, call);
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

    fn dictionary(&self, at: usize, node: Node<'t>, by: Option<In<'t>>, left: usize) -> Fields {
        let file = &self.files[at];
        let mut fields = Fields::default();
        for part in named_children(node) {
            match part.kind() {
                "pair" => {
                    let key = part.child_by_field_name("key");
                    let key = key.and_then(|key| file.plain_text(key));
                    match (key, part.child_by_field_name("value")) {
                        (Some(key), Some(value)) => {
                            let shape = self.shape((at, value), by, left);
                            fields.all.insert(key, shape);
                        }
                        _ => fields.open = true,
                    }
                }
                "dictionary_splat" => match named_children(part).as_slice() {
                    [from] => fields.spread(self.shape((at, *from), by, left)),
                    _ => fields.open = true,
                },
                "comment" => {}
                _ => fields.open = true,
            }
        }
        fields
    }

    /// `emit(event, data)`: a tuple is several values, and nothing is none.
    pub(super) fn given(
        &self,
        at: usize,
        call: Node<'t>,
        method: &str,
        by: Option<In<'t>>,
    ) -> Body {
        let file = &self.files[at];
        let arguments = Arguments::of(file, call);
        let index = usize::from(method != "send");
        let Some(data) = arguments.get(index, "data") else {
            let is_open = arguments.is_open || arguments.plain.len() > index;
            return Body::Given(Given {
                open: is_open,
                ..Given::default()
            });
        };
        self.about.set(Some(About::Message((at, data), by)));
        let mut given = Given::default();
        match self.shape((at, data), by, MAX_DEPTH) {
            Shape::Nothing => {}
            Shape::One(What::List) if data.kind() == "tuple" => {
                for value in named_children(data) {
                    given.open |= value.kind() == "list_splat";
                    given.values.push(self.shape((at, value), by, MAX_DEPTH));
                }
            }
            // It may be a tuple or nothing.
            Shape::Unknown => given.open = true,
            shape => given.values.push(shape),
        }
        Body::Given(given)
    }

    /// The end that was added last carries this.
    pub(super) fn carries(&mut self, body: Body) {
        let about = self.about.take();
        if !self.is_added {
            return;
        }
        if let Some(end) = self.ends.last_mut() {
            end.body = body;
        }
        if let Some(end) = self.ends.last().cloned() {
            self.types_of(&end, about);
        }
    }

    /// How many parameters of a handler stand before the values of the message. A server of
    /// `python-socketio` gives the id of the connection first, one in Flask doesn't.
    pub(super) fn values_before(&self, part: Part) -> usize {
        let is_flask = self.files.iter().any(|file| {
            let mut imports = file.scopes.imports();
            imports.any(|(_, _, (module, _))| module.starts_with("flask_socketio"))
        });
        usize::from(part == Part::Server && !is_flask)
    }

    /// The handler of `sio.on(...)`, `@sio.on(...)` or `@sio.event`.
    pub(super) fn handler_of(
        &self,
        at: usize,
        member: Node<'t>,
        call: Option<Node<'t>>,
    ) -> Option<In<'t>> {
        let file = &self.files[at];
        let outer = file.up(call.unwrap_or(member));
        if let Some(decorator) = outer.filter(|outer| outer.kind() == "decorator") {
            let whole = file.up(decorator)?;
            // A decorator of our own may give the function other values.
            let is_ours = named_children(whole).into_iter().any(|other| {
                let of = named_children(other).first().copied();
                let of = of.filter(|_| other.kind() == "decorator" && other != decorator);
                let of = of.map(|of| of.child_by_field_name("function").unwrap_or(of));
                of.is_some_and(|of| {
                    self.definition(at, of).is_some_and(|(file, name)| {
                        let of = &self.files[file];
                        of.functions_called(name)
                            .any(|function| !leaves_the_message(of, function))
                    })
                })
            });
            let function = whole.child_by_field_name("definition");
            return function.filter(|_| !is_ours).map(|function| (at, function));
        }
        let handler = call.and_then(|call| Arguments::of(file, call).get(1, "handler"))?;
        if let Some(method) = self.own_method(at, handler) {
            return Some((at, method));
        }
        (handler.kind() == "identifier").then_some(())?;
        let (file, name) = self.names_in(at, handler)?;
        let mut all = self.files[file].functions_called(name);
        let (function, None) = (all.next()?, all.next()) else {
            return None;
        };
        let up = self.files[file].up(function)?;
        (up.kind() != "decorated_definition").then_some((file, function))
    }

    /// What a handler answers with: each value that it returns.
    pub(super) fn answers_in(&self, handler: Option<In<'t>>) -> Vec<Body> {
        let Some((at, function)) = handler else {
            return vec![Body::NotShown];
        };
        let file = &self.files[at];
        let inside = descendants(function).into_iter();
        let returns = inside
            .filter(|node| node.kind() == "return_statement")
            .filter(|node| file.above(*node, &["function_definition", "lambda"]) == Some(function));
        let body = |of: Node<'t>| {
            let children = named_children(of);
            let value = children.first().filter(|value| value.kind() != "none")?;
            let mut given = Given::default();
            match value.kind() {
                // It is several values.
                "tuple" | "expression_list" => {
                    let all = named_children(*value).into_iter();
                    given
                        .values
                        .extend(all.map(|v| self.shape((at, v), None, MAX_DEPTH)));
                }
                _ => given.values.push(self.shape((at, *value), None, MAX_DEPTH)),
            }
            Some(Body::Given(given))
        };
        returns.filter_map(body).collect()
    }

    /// `self.join`: the method of the class around it.
    pub(super) fn own_method(&self, at: usize, node: Node<'t>) -> Option<Node<'t>> {
        let file = &self.files[at];
        let object = node.child_by_field_name("object")?;
        (node.kind() == "attribute" && file.text(object) == "self").then_some(())?;
        let name = file.text(node.child_by_field_name("attribute")?);
        let class = file.above(node, &["class_definition"])?;
        let mut all = file.names.get(name).into_iter().flatten().filter_map(|n| {
            let up = file.up(*n)?;
            let is_it = up.kind() == "function_definition"
                && up.child_by_field_name("name") == Some(*n)
                && file.above(file.up(up)?, &["class_definition", "function_definition"])
                    == Some(class)
                && file.up(up)?.kind() != "decorated_definition";
            is_it.then_some(up)
        });
        let (function, None) = (all.next()?, all.next()) else {
            return None;
        };
        Some(function)
    }

    /// The one function of the repository that `called` names: `build`, `order.to_dict`.
    pub(super) fn function_behind(&self, at: usize, called: Node<'t>) -> Option<In<'t>> {
        if let Some(method) = self.own_method(at, called) {
            return Some((at, method));
        }
        if let Some(method) = self.method_of(at, called) {
            return Some(method);
        }
        let (target, name) = self.names_in(at, called)?;
        let mut all = self.files[target].functions_called(name);
        let (function, None) = (all.next()?, all.next()) else {
            return None;
        };
        Some((target, function))
    }

    /// `protocol.command` after `protocol = Protocol(...)`: the method of that class.
    pub(super) fn method_of(&self, at: usize, node: Node<'t>) -> Option<In<'t>> {
        let file = &self.files[at];
        let object = node.child_by_field_name("object")?;
        let name = file.text(node.child_by_field_name("attribute")?);
        matches!(object.kind(), "identifier" | "call").then_some(())?;
        // `Paid(order).to_dict()`
        let values = match object.kind() {
            "call" => Some(vec![object]),
            _ => self.local_values(at, object),
        };
        let made = match values {
            Some(values) => match values.as_slice() {
                [only] => (at, *only),
                _ => return None,
            },
            None => {
                let (target, name) = self.names_in(at, object)?;
                let value = self.files[target].scopes.constant(None, name)?;
                (target, value)
            }
        };
        let class = made.1.child_by_field_name("function")?;
        let (target, class) = self.names_in(made.0, class)?;
        let of = &self.files[target];
        let named = of.names.get(name)?.iter().filter_map(|n| {
            let method = of.up(*n)?;
            let is_method = method.kind() == "function_definition"
                && method.child_by_field_name("name") == Some(*n)
                && of.up(method)?.kind() == "block";
            let around = of.above(of.up(method)?, &["class_definition", "function_definition"])?;
            let own = around.child_by_field_name("name")?;
            let is_it = is_method && around.kind() == "class_definition" && of.text(own) == class;
            is_it.then_some(method)
        });
        let mut named = named;
        let (method, None) = (named.next()?, named.next()) else {
            return None;
        };
        Some((target, method))
    }

    /// What the function at `node` takes out of its parameters. The first `skip` are no values of
    /// the message: the id of the connection.
    pub(super) fn taken(&self, at: usize, function: Node<'t>, skip: usize) -> Body {
        let file = &self.files[at];
        let Some(list) = function.child_by_field_name("parameters") else {
            return Body::NotShown;
        };
        let parameters: Vec<Node<'t>> = named_children(list)
            .into_iter()
            .filter(|p| p.kind() != "comment")
            .collect();
        let first = parameters.first().and_then(|p| file.name_of_parameter(*p));
        let skip = skip + usize::from(matches!(first, Some("self" | "cls")));
        self.about.set(Some(About::Handler(at, function, skip)));
        let mut look = Look::new(self);
        let is_open = parameters.iter().any(|p| {
            p.kind() == "list_splat_pattern"
                || p.kind() == "typed_parameter" && file.text(*p).starts_with('*')
        });
        let mut value = 0;
        let mut most = None;
        for parameter in parameters.iter().skip(skip) {
            let Some(name) = file.name_of_parameter(*parameter) else {
                match parameter.kind() {
                    "dictionary_splat_pattern" => look.found.any_name = true,
                    // `*values`, and `*` before those that are only given by name.
                    "list_splat_pattern" | "keyword_separator" => most = Some(value),
                    _ => {}
                }
                continue;
            };
            look.found.names.push(name.to_string());
            let from = From {
                path: Path::of(value),
                depends_on: Vec::new(),
                calls: 0,
            };
            value += 1;
            // Python fails without it, whatever the function does with it.
            let need = match parameter.child_by_field_name("value") {
                Some(_) => Need::Asked,
                None => Need::Needed,
            };
            look.read((at, *parameter), &from, need, None, &[]);
            look.name(at, function, name, &from);
        }
        if !is_open {
            look.found.most = Some(most.unwrap_or(value));
        }
        Body::Taken(look.done())
    }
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
