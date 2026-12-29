//! What a message in Python carries: the values that `emit` gives, and what a handler takes out of
//! its parameters.

use super::callers::In;
use super::*;
use crate::message_ends::fields::{
    Body, Fields, Given, Need, Path, Read as Reads, Shape, Taken, What, When,
};

/// Dictionaries in dictionaries, names for names, functions that give a value back.
const MAX_DEPTH: usize = 6;
/// Functions of the repository that a message goes on to, one after the other.
const MAX_CALLS: usize = 4;
/// Places looked at for one receiver. Past them the message goes on whole.
const MAX_STEPS: usize = 2000;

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
            "true" | "false" | "not_operator" | "comparison_operator" => Shape::One(What::Truth),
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
                    _ => self.given_back_by_call((at, node), left),
                }
            }
            "identifier" => self.shape_of_name((at, node), by, left),
            _ => Shape::Unknown,
        }
    }

    /// `build(order)` for a function of the repository with one `return`.
    fn given_back_by_call(&self, (at, call): In<'t>, left: usize) -> Shape {
        let known = call.child_by_field_name("function");
        let known = known.filter(|f| matches!(f.kind(), "identifier" | "attribute"));
        let Some((file, name)) = known.and_then(|f| self.names_in(at, f)) else {
            return Shape::Unknown;
        };
        let of = &self.files[file];
        let mut all = of.functions_called(name);
        let (Some(function), None) = (all.next(), all.next()) else {
            return Shape::Unknown;
        };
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
        // The helper around the call gets it from its caller.
        let given = by.and_then(|by| {
            let given = self.given_by_callers(at, node)?;
            let mut all = given.all.into_iter();
            all.find(|(_, call)| *call == by).map(|(value, _)| value)
        });
        given.map_or(Shape::Unknown, |value| self.shape(value, None, left))
    }

    /// `data["total"] = 5`, `data.update(...)` after the dictionary was made.
    fn changed(&self, at: usize, name: Node<'t>, made: Node<'t>, mut fields: Fields) -> Fields {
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
                "subscript" if up.child_by_field_name("value") == Some(*place) => {
                    if !is_outer("assignment", "left") && !is_outer("augmented_assignment", "left")
                    {
                        continue;
                    }
                    let key = up.child_by_field_name("subscript");
                    match key.and_then(|key| file.plain_text(key)) {
                        Some(key) => {
                            fields.all.insert(key, Shape::Unknown);
                        }
                        None => fields.open = true,
                    }
                }
                "attribute" => {
                    let key = up.child_by_field_name("attribute");
                    let key = key.map_or("", |k| file.text(k));
                    if !matches!(key, "get" | "items" | "keys" | "values" | "copy") {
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
                        "emit" | "send" | "call" | "dumps" | "print" | "len" | "info" | "debug"
                    );
                    fields.open |= !is_quiet;
                }
                _ => {}
            }
        }
        let _ = made;
        fields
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
        if let Some(end) = self.ends.last_mut() {
            end.body = body;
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

    /// What the handler of `sio.on(...)`, `@sio.on(...)` or `@sio.event` takes.
    pub(super) fn taken_by(
        &self,
        at: usize,
        member: Node<'t>,
        call: Option<Node<'t>>,
        part: Part,
    ) -> Body {
        let file = &self.files[at];
        let skip = self.values_before(part);
        let outer = file.up(call.unwrap_or(member));
        if let Some(decorator) = outer.filter(|outer| outer.kind() == "decorator") {
            let Some(whole) = file.up(decorator) else {
                return Body::NotShown;
            };
            // A decorator of our own may give the function other values.
            let is_ours = named_children(whole).into_iter().any(|other| {
                let of = named_children(other).first().copied();
                let of = of.filter(|_| other.kind() == "decorator" && other != decorator);
                let of = of.map(|of| of.child_by_field_name("function").unwrap_or(of));
                of.is_some_and(|of| {
                    self.names_in(at, of).is_some_and(|(file, name)| {
                        self.files[file].functions_called(name).next().is_some()
                    })
                })
            });
            let function = whole.child_by_field_name("definition");
            let function = function.filter(|_| !is_ours);
            return function.map_or(Body::NotShown, |f| self.taken(at, f, skip));
        }
        let handler = call.and_then(|call| Arguments::of(file, call).get(1, "handler"));
        if let Some(method) = handler.and_then(|h| self.own_method(at, h)) {
            return self.taken(at, method, skip);
        }
        let known = handler.filter(|h| h.kind() == "identifier");
        let known = known.and_then(|h| self.names_in(at, h));
        let function = known.and_then(|(file, name)| {
            let mut all = self.files[file].functions_called(name);
            let (function, None) = (all.next()?, all.next()) else {
                return None;
            };
            let up = self.files[file].up(function)?;
            (up.kind() != "decorated_definition").then_some((file, function))
        });
        function.map_or(Body::NotShown, |(file, f)| self.taken(file, f, skip))
    }

    /// `self.join`: the method of the class around it.
    fn own_method(&self, at: usize, node: Node<'t>) -> Option<Node<'t>> {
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
        let mut look = Look {
            walk: self,
            found: Taken {
                answers_itself: true,
                ..Taken::default()
            },
            names: HashSet::new(),
            raw: Vec::new(),
            left: MAX_STEPS,
        };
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

#[derive(Clone)]
struct From<'t> {
    path: Path,
    depends_on: Vec<Option<In<'t>>>,
    calls: usize,
}

struct Look<'w, 't> {
    walk: &'w Walk<'t>,
    found: Taken,
    names: HashSet<(usize, usize, &'t str)>,
    raw: Vec<(Reads, Vec<Option<In<'t>>>)>,
    left: usize,
}

impl<'t> Look<'_, 't> {
    fn read(
        &mut self,
        (at, node): In<'t>,
        from: &From<'t>,
        need: Need,
        what: Option<What>,
        around: &[Option<In<'t>>],
    ) {
        let read = Reads {
            path: from.path.clone(),
            need,
            what,
            when: When::Always,
            place: self.walk.place(at, node),
        };
        let depends_on = [from.depends_on.as_slice(), around].concat();
        self.raw.push((read, depends_on));
    }

    fn done(mut self) -> Taken {
        for (mut read, depends_on) in std::mem::take(&mut self.raw) {
            read.when = match depends_on.is_empty() {
                true => When::Always,
                false if depends_on.iter().any(|on| self.is_of_message(*on)) => When::ByMessage,
                false => When::Sometimes,
            };
            if !self.found.reads.contains(&read) {
                self.found.reads.push(read);
            }
        }
        self.found
    }

    fn is_of_message(&self, condition: Option<In<'t>>) -> bool {
        let Some((at, node)) = condition else {
            return false;
        };
        let file = &self.walk.files[at];
        descendants(node).into_iter().any(|node| {
            let name = file.text(node);
            let scope = (node.kind() == "identifier").then(|| file.scopes.around(node, name));
            let scope = scope.flatten().map(|scope| scope.start_byte());
            scope.is_some_and(|scope| self.names.contains(&(at, scope, name)))
        })
    }

    fn goes_on(&mut self, from: &From<'t>) {
        self.found.goes_on.insert(from.path.clone());
    }

    /// Every use of a name of `function` that holds the message or a part of it.
    fn name(&mut self, at: usize, function: Node<'t>, name: &'t str, from: &From<'t>) {
        let file = &self.walk.files[at];
        let scope = function.start_byte();
        if !self.names.insert((at, scope, name)) {
            return self.goes_on(from);
        }
        let places: Vec<Node<'t>> = file
            .names
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|place| {
                file.is_name(*place)
                    && file.scopes.around(*place, name).map(|s| s.start_byte()) == Some(scope)
            })
            .collect();
        let is_target = |place: &Node<'t>| {
            file.up(*place).is_some_and(|up| {
                matches!(up.kind(), "assignment" | "augmented_assignment")
                    && up.child_by_field_name("left") == Some(*place)
            })
        };
        // `data = data or {}`: what it holds changes on the way.
        let is_parameter = file.scopes.value_in(Some(scope), name).is_none();
        let mut others = places.iter().filter(|place| is_target(place));
        let last = others.nth(usize::from(!is_parameter));
        let last = last.and_then(|place| file.up(*place));
        if last.is_some() {
            self.goes_on(from);
        }
        for place in places {
            let Some(left) = self.left.checked_sub(1) else {
                return self.goes_on(from);
            };
            self.left = left;
            let is_declared = is_target(&place)
                || file
                    .above(place, &["parameters", "block"])
                    .is_some_and(|up| up.kind() == "parameters");
            let is_later = last.is_some_and(|last| place.start_byte() > last.end_byte());
            if !is_declared && !is_later {
                self.place((at, place), function, from);
            }
        }
    }

    fn place(&mut self, (at, node): In<'t>, function: Node<'t>, from: &From<'t>) {
        let file = &self.walk.files[at];
        let around = self.conditions(at, node, function);
        let mut from = from.clone();
        let mut node = node;
        loop {
            let Some(up) = file.up(node) else {
                return;
            };
            let is = |field: &str| up.child_by_field_name(field) == Some(node);
            match up.kind() {
                "parenthesized_expression" | "await" => {}
                "subscript" if is("value") => {
                    let what = |is_key: bool| is_key.then_some(What::Fields);
                    let key = up.child_by_field_name("subscript");
                    let key = key.and_then(|key| file.plain_text(key));
                    self.read((at, up), &from, Need::Needed, what(key.is_some()), &around);
                    let Some(key) = key else {
                        return self.goes_on(&from);
                    };
                    from.path = from.path.with(&key);
                    let is_written = file.up(up).is_some_and(|outer| {
                        outer.kind() == "assignment"
                            && outer.child_by_field_name("left") == Some(up)
                    });
                    let need = match is_written || self.is_tried(at, up, function) {
                        true => Need::Asked,
                        false => Need::Needed,
                    };
                    self.read((at, up), &from, need, None, &around);
                    if is_written {
                        return;
                    }
                }
                "attribute" if is("object") => {
                    let key = up.child_by_field_name("attribute");
                    let key = key.map_or("", |k| file.text(k));
                    let call = file
                        .up(up)
                        .filter(|call| call.child_by_field_name("function") == Some(up));
                    let first = call.and_then(|call| {
                        let arguments = Arguments::of(file, call);
                        arguments.plain.first().and_then(|a| file.plain_text(*a))
                    });
                    match (key, call, first) {
                        ("get" | "pop" | "setdefault", Some(call), Some(field)) => {
                            let what = Some(What::Fields);
                            self.read((at, up), &from, Need::Needed, what, &around);
                            from.path = from.path.with(&field);
                            self.read((at, up), &from, Need::Asked, None, &around);
                            node = call;
                            continue;
                        }
                        (key, Some(_), _) if text_has(key) => {
                            let what = Some(What::Text);
                            return self.read((at, up), &from, Need::Needed, what, &around);
                        }
                        ("append" | "extend" | "sort", Some(_), _) => {
                            let what = Some(What::List);
                            return self.read((at, up), &from, Need::Needed, what, &around);
                        }
                        _ => return self.goes_on(&from),
                    }
                }
                "comparison_operator" => {
                    let parts = named_children(up);
                    let is_in = file.text(up).contains(" in ");
                    if let ([first, _], true) = (parts.as_slice(), is_in) {
                        match file.plain_text(*first) {
                            Some(key) => {
                                from.path = from.path.with(&key);
                                self.read((at, up), &from, Need::Asked, None, &around);
                            }
                            None if *first != node => self.goes_on(&from),
                            None => {}
                        }
                    }
                    return;
                }
                // `user = data["user"]`
                "assignment" if is("right") => {
                    let left = up.child_by_field_name("left");
                    let left = left.filter(|left| left.kind() == "identifier");
                    let Some(name) = left.map(|left| file.text(left)) else {
                        return self.goes_on(&from);
                    };
                    let scope = left.and_then(|left| file.scopes.around(left, name));
                    let is_one = scope == Some(function)
                        && file
                            .scopes
                            .value_in(Some(function.start_byte()), name)
                            .is_some();
                    if !is_one {
                        return self.goes_on(&from);
                    }
                    let from = From {
                        depends_on: [from.depends_on.as_slice(), &around].concat(),
                        ..from
                    };
                    return self.name(at, function, name, &from);
                }
                "argument_list" => return self.argument(at, node, up, &from, &around),
                "for_statement" if is("right") => {
                    self.read((at, node), &from, Need::Needed, None, &around);
                    return self.goes_on(&from);
                }
                "expression_statement"
                | "if_statement"
                | "not_operator"
                | "elif_clause"
                | "interpolation" => return,
                "boolean_operator" => {}
                _ => return self.goes_on(&from),
            }
            node = up;
        }
    }

    /// `save(data)`: what the function does with it, when the repository has it.
    fn argument(
        &mut self,
        at: usize,
        node: Node<'t>,
        arguments: Node<'t>,
        from: &From<'t>,
        around: &[Option<In<'t>>],
    ) {
        let walk = self.walk;
        let file = &walk.files[at];
        let call = file.up(arguments);
        let called = call.and_then(|call| call.child_by_field_name("function"));
        let name = called.map_or("", |f| file.text(f));
        if name.ends_with("json.loads") {
            self.read((at, node), from, Need::Needed, Some(What::Text), around);
            return self.goes_on(from);
        }
        if matches!(name, "print" | "len" | "str" | "isinstance" | "bool") {
            return;
        }
        let index = named_children(arguments).iter().position(|a| *a == node);
        let known = called.filter(|f| f.kind() == "identifier");
        let known = known.and_then(|f| walk.names_in(at, f));
        let next = known.zip(index).and_then(|((target, name), index)| {
            let of = &walk.files[target];
            let mut all = of.functions_called(name);
            let (Some(function), None) = (all.next(), all.next()) else {
                return None;
            };
            let parameters = named_children(function.child_by_field_name("parameters")?);
            let name = of.name_of_parameter(*parameters.get(index)?)?;
            let is_plain = named_children(arguments)
                .iter()
                .all(|a| !matches!(a.kind(), "list_splat" | "dictionary_splat"));
            is_plain.then_some((target, function, name))
        });
        match next {
            Some((target, function, name)) if from.calls < MAX_CALLS => {
                let inner = From {
                    path: from.path.clone(),
                    depends_on: [from.depends_on.as_slice(), around].concat(),
                    calls: from.calls + 1,
                };
                self.name(target, function, name, &inner);
            }
            _ => self.goes_on(from),
        }
    }

    /// Whether the code around a place catches it when a key is missing.
    fn is_tried(&self, at: usize, node: Node<'t>, function: Node<'t>) -> bool {
        let file = &self.walk.files[at];
        let mut node = node;
        while let Some(up) = file.up(node) {
            if up == function {
                return false;
            }
            if up.kind() == "try_statement" && up.child_by_field_name("body") == Some(node) {
                return true;
            }
            node = up;
        }
        false
    }

    /// What decides whether `function` gets to a place.
    fn conditions(&self, at: usize, node: Node<'t>, function: Node<'t>) -> Vec<Option<In<'t>>> {
        let file = &self.walk.files[at];
        let mut found = Vec::new();
        let mut node = node;
        while let Some(up) = file.up(node) {
            let of = |name: &str| up.child_by_field_name(name);
            match up.kind() {
                "if_statement" | "elif_clause" | "while_statement"
                    if of("condition") != Some(node) =>
                {
                    found.push(of("condition").map(|c| (at, c)));
                }
                "conditional_expression" => {
                    if let [_, condition, _] = named_children(up).as_slice() {
                        if *condition != node {
                            found.push(Some((at, *condition)));
                        }
                    }
                }
                "boolean_operator" if of("right") == Some(node) => {
                    found.push(of("left").map(|c| (at, c)));
                }
                "for_statement" if of("right") != Some(node) => found.push(None),
                "except_clause" | "case_clause" => found.push(None),
                // `if "id" not in data: return` before it.
                "block" => {
                    for before in named_children(up).into_iter().take_while(|c| *c != node) {
                        let ends = before.kind() == "if_statement"
                            && descendants(before).iter().any(|n| {
                                matches!(
                                    n.kind(),
                                    "return_statement" | "raise_statement" | "continue_statement"
                                )
                            });
                        if ends {
                            found.push(before.child_by_field_name("condition").map(|c| (at, c)));
                        }
                    }
                }
                "function_definition" | "lambda" => {
                    if up == function {
                        return found;
                    }
                    found.push(None);
                }
                _ => {}
            }
            node = up;
        }
        found
    }
}

/// Methods that a text has and a dictionary doesn't.
fn text_has(method: &str) -> bool {
    matches!(
        method,
        "strip" | "split" | "lower" | "upper" | "startswith" | "endswith" | "encode" | "replace"
    )
}

impl<'t> File<'t> {
    /// A text without holes in it.
    pub(super) fn plain_text(&self, node: Node<'t>) -> Option<String> {
        if node.kind() != "string" {
            return None;
        }
        super::names::pieces(self, node)
            .plain()
            .map(ToString::to_string)
    }

    /// The functions of the file, not of a class or another function, that have this name.
    pub(super) fn functions_called(
        &self,
        name: &str,
    ) -> impl Iterator<Item = Node<'t>> + use<'_, 't> {
        let all = self.names.get(name).into_iter().flatten();
        all.filter_map(|node| {
            let up = self.up(*node)?;
            let is_it = up.kind() == "function_definition"
                && up.child_by_field_name("name") == Some(*node)
                && self.scopes.upward.scope(up).is_none();
            is_it.then_some(up)
        })
    }
}
