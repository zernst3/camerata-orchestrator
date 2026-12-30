//! What a message in Python carries: the values that `emit` gives, and what a handler takes out of
//! its parameters.

use super::callers::In;
use super::models::Dump;
use super::tasks::leaves_the_message;
use super::*;
use crate::message_ends::fields::{
    Body, Fields, Given, Need, Path, Read as Reads, Shape, Taken, What, When,
};

/// Dictionaries in dictionaries, names for names, functions that give a value back.
pub(super) const MAX_DEPTH: usize = 12;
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
        all.iter().any(is_it).then_some(())?;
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
    fn method_of(&self, at: usize, node: Node<'t>) -> Option<In<'t>> {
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

/// What decides whether the code gets to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Condition<'t> {
    pub(super) on: Option<In<'t>>,
    pub(super) way: Way<'t>,
}

/// What has to become of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way<'t> {
    True,
    False,
    /// It is what this `case` names.
    Case(Node<'t>),
    NotKnown,
}

#[derive(Clone)]
pub(super) struct From<'t> {
    pub(super) path: Path,
    depends_on: Vec<Condition<'t>>,
    calls: usize,
}

/// A part of the message that goes on whole.
pub(super) struct Went<'t> {
    pub(super) path: Path,
    pub(super) depends_on: Vec<Condition<'t>>,
    /// The call that gets it.
    pub(super) to: Option<In<'t>>,
}

/// Everything that is done with a message, each with what decides about it.
pub(super) struct Look<'w, 't> {
    walk: &'w Walk<'t>,
    found: Taken,
    /// The names that hold the message or a part of it, by file and function.
    pub(super) names: HashMap<(usize, usize, &'t str), Path>,
    pub(super) raw: Vec<(Reads, Vec<Condition<'t>>)>,
    pub(super) went: Vec<Went<'t>>,
    around: Vec<Condition<'t>>,
    left: usize,
}

impl<'t> From<'t> {
    pub(super) fn start() -> Self {
        From {
            path: Path::of(0),
            depends_on: Vec::new(),
            calls: 0,
        }
    }
}

impl<'w, 't> Look<'w, 't> {
    pub(super) fn new(walk: &'w Walk<'t>) -> Self {
        Look {
            walk,
            found: Taken {
                answers_itself: true,
                ..Taken::default()
            },
            names: HashMap::new(),
            raw: Vec::new(),
            went: Vec::new(),
            around: Vec::new(),
            left: MAX_STEPS,
        }
    }

    fn read(
        &mut self,
        (at, node): In<'t>,
        from: &From<'t>,
        need: Need,
        what: Option<What>,
        around: &[Condition<'t>],
    ) {
        let read = Reads {
            under: Vec::new(),
            is_ahead: false,
            path: from.path.clone(),
            need,
            what,
            when: When::Always,
            place: self.walk.place(at, node),
        };
        let depends_on = [from.depends_on.as_slice(), around].concat();
        self.raw.push((read, depends_on));
    }

    pub(super) fn done(mut self) -> Taken {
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

    fn is_of_message(&self, condition: Condition<'t>) -> bool {
        let Some((at, node)) = condition.on else {
            return false;
        };
        let file = &self.walk.files[at];
        descendants(node).into_iter().any(|node| {
            let name = file.text(node);
            let scope = (node.kind() == "identifier").then(|| file.scopes.around(node, name));
            let scope = scope.flatten().map(|scope| scope.start_byte());
            scope.is_some_and(|scope| self.names.contains_key(&(at, scope, name)))
        })
    }

    fn goes_on(&mut self, from: &From<'t>) {
        self.goes_to(from, None);
    }

    fn goes_to(&mut self, from: &From<'t>, to: Option<In<'t>>) {
        self.found.goes_on.insert(from.path.clone());
        let depends_on = [from.depends_on.as_slice(), &self.around].concat();
        self.went.push(Went {
            path: from.path.clone(),
            depends_on,
            to,
        });
    }

    /// Every use of a name of `function` that holds the message or a part of it.
    pub(super) fn name(&mut self, at: usize, function: Node<'t>, name: &'t str, from: &From<'t>) {
        let file = &self.walk.files[at];
        let scope = function.start_byte();
        self.around.clear();
        let known = self.names.insert((at, scope, name), from.path.clone());
        if known.is_some() {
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

    pub(super) fn place(&mut self, (at, node): In<'t>, function: Node<'t>, from: &From<'t>) {
        let file = &self.walk.files[at];
        let around = self.conditions(at, node, function);
        self.around.clone_from(&around);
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
                    let need = match is_written {
                        true => Need::Asked,
                        false => self.without_the_key(at, up, function),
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
                "for_statement" if is("left") => return,
                "for_statement" if is("right") => {
                    self.read((at, node), &from, Need::Needed, None, &around);
                    return self.goes_on(&from);
                }
                // `match data["type"]:`
                "match_statement" => return,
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
        around: &[Condition<'t>],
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
        let is_quiet = matches!(
            name,
            "print" | "len" | "str" | "isinstance" | "bool" | "set" | "type" | "repr" | "id"
        );
        if is_quiet || is_log(name) {
            return;
        }
        let index = named_children(arguments).iter().position(|a| *a == node);
        let own = called.and_then(|f| walk.own_method(at, f));
        let own = own.map(|method| (at, method, 1));
        let own = own.or_else(|| {
            let (target, method) = walk.method_of(at, called?)?;
            Some((target, method, 1))
        });
        let known = called.filter(|f| f.kind() == "identifier");
        let known = known.and_then(|f| walk.names_in(at, f));
        let known = known.and_then(|(target, name)| {
            let mut all = walk.files[target].functions_called(name);
            let (Some(function), None) = (all.next(), all.next()) else {
                return None;
            };
            Some((target, function, 0))
        });
        let next = own
            .or(known)
            .zip(index)
            .and_then(|((target, function, skip), index)| {
                let index = index + skip;
                let of = &walk.files[target];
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
            _ => self.goes_to(from, call.map(|call| (at, call))),
        }
    }

    /// What becomes of `data["id"]` without an `id`: a `try` around it may have something else for
    /// it, or only say that it failed.
    fn without_the_key(&self, at: usize, node: Node<'t>, function: Node<'t>) -> Need {
        let file = &self.walk.files[at];
        let mut node = node;
        while let Some(up) = file.up(node).filter(|up| *up != function) {
            if up.kind() == "try_statement" && up.child_by_field_name("body") == Some(node) {
                let mut clauses = named_children(up).into_iter();
                let first = clauses.find_map(|c| of_a_missing_key(file, c, node));
                if let Some(need) = first {
                    return need;
                }
            }
            node = up;
        }
        Need::Needed
    }

    /// What decides whether `function` gets to a place.
    fn conditions(&self, at: usize, node: Node<'t>, function: Node<'t>) -> Vec<Condition<'t>> {
        let file = &self.walk.files[at];
        let mut found = Vec::new();
        let not_known = Condition {
            on: None,
            way: Way::NotKnown,
        };
        let on = |node: Option<Node<'t>>, way: Way<'t>| Condition {
            on: node.map(|node| (at, node)),
            way,
        };
        let mut node = node;
        while let Some(up) = file.up(node) {
            let of = |name: &str| up.child_by_field_name(name);
            let is = |name: &str| of(name) == Some(node);
            match up.kind() {
                "if_statement" if !is("condition") => {
                    if is("consequence") {
                        found.push(on(of("condition"), Way::True));
                    } else {
                        // `elif` and `else`: all before it are false.
                        found.push(on(of("condition"), Way::False));
                        let before = named_children(up).into_iter();
                        let before = before.take_while(|other| *other != node);
                        let before = before.filter(|other| other.kind() == "elif_clause");
                        let all = before.map(|b| b.child_by_field_name("condition"));
                        found.extend(all.map(|condition| on(condition, Way::False)));
                    }
                }
                "elif_clause" | "while_statement" if is("body") || is("consequence") => {
                    // `while True:`
                    let condition = of("condition");
                    let condition = condition.filter(|c| c.kind() != "true");
                    found.extend(condition.map(|c| on(Some(c), Way::True)));
                }
                "conditional_expression" => {
                    if let [yes, condition, no] = named_children(up).as_slice() {
                        if *yes == node {
                            found.push(on(Some(*condition), Way::True));
                        } else if *no == node {
                            found.push(on(Some(*condition), Way::False));
                        }
                    }
                }
                "boolean_operator" if is("right") => {
                    let is_and = up
                        .child_by_field_name("operator")
                        .is_some_and(|o| o.kind() == "and");
                    let way = if is_and { Way::True } else { Way::False };
                    found.push(on(of("left"), way));
                }
                "for_statement" if !is("right") => found.push(not_known),
                "except_clause" => found.push(not_known),
                "case_clause" if is("consequence") => {
                    let whole = file.above(up, &["match_statement"]);
                    let subject = whole.and_then(|w| w.child_by_field_name("subject"));
                    found.push(on(subject, Way::Case(up)));
                }
                // `if "id" not in data: return` before it.
                "block" => {
                    let before = named_children(up).into_iter();
                    let before = before.take_while(|c| *c != node);
                    for before in before.filter(|b| b.kind() == "if_statement") {
                        found.extend(self.passed_by(at, before));
                    }
                }
                "function_definition" | "lambda" => {
                    if up == function {
                        return found;
                    }
                    found.push(not_known);
                }
                _ => {}
            }
            node = up;
        }
        found
    }

    /// What is so after an `if`, because the function ends in some of its branches.
    fn passed_by(&self, at: usize, statement: Node<'t>) -> Vec<Condition<'t>> {
        let leaves = |node: &Node<'t>| {
            matches!(
                node.kind(),
                "return_statement" | "raise_statement" | "continue_statement" | "break_statement"
            )
        };
        let ends = |branch: Node<'t>| {
            let body = branch
                .child_by_field_name("consequence")
                .or_else(|| branch.child_by_field_name("body"));
            let parts = body.map(named_children).unwrap_or_default();
            let last = parts.into_iter().rfind(|part| part.kind() != "comment");
            last.is_some_and(|last| leaves(&last))
        };
        if !descendants(statement).iter().any(leaves) {
            return Vec::new();
        }
        let mut found = Vec::new();
        let others = named_children(statement).into_iter();
        let others = others.filter(|other| other.kind() == "elif_clause");
        for branch in std::iter::once(statement).chain(others) {
            // A branch that goes on says nothing of those after it.
            let is_end = ends(branch);
            found.push(Condition {
                on: branch
                    .child_by_field_name("condition")
                    .map(|condition| (at, condition)),
                way: if is_end { Way::False } else { Way::NotKnown },
            });
            if !is_end {
                break;
            }
        }
        found
    }
}

/// `log.debug(data)`: it is only written down.
fn is_log(name: &str) -> bool {
    let Some((object, method)) = name.rsplit_once('.') else {
        return false;
    };
    let object = object.rsplit('.').next().unwrap_or(object);
    object.trim_matches('_').to_lowercase().starts_with("log")
        && matches!(
            method,
            "debug" | "info" | "warning" | "warn" | "error" | "exception" | "critical" | "trace"
        )
}

/// What an `except` makes of a missing key in `body`. `None` when it doesn't catch that.
fn of_a_missing_key<'t>(file: &File<'t>, clause: Node<'t>, body: Node<'t>) -> Option<Need> {
    if !matches!(clause.kind(), "except_clause" | "except_group_clause") {
        return None;
    }
    let parts = named_children(clause);
    let (block, caught) = parts.split_last()?;
    let caught: Vec<&str> = caught
        .iter()
        .flat_map(|node| descendants(*node))
        .filter(|node| node.kind() == "identifier")
        .map(|node| file.text(node))
        .collect();
    let has = |names: &[&str]| caught.iter().any(|name| names.contains(name));
    if has(&["KeyError", "LookupError"]) {
        return Some(Need::Asked);
    }
    if !caught.is_empty() && !has(&["Exception", "BaseException"]) {
        return None;
    }
    // It catches everything. Does it have something else for the field, or go on without it?
    let set = |node: Node<'t>| -> Vec<&'t str> {
        let all = descendants(node).into_iter();
        let all = all.filter(|node| node.kind() == "assignment");
        all.filter_map(|node| Some(file.text(node.child_by_field_name("left")?)))
            .collect()
    };
    let known = set(body);
    let has_another = set(*block).iter().any(|name| known.contains(name));
    let is_quiet = named_children(*block).iter().all(|line| {
        let is_plain = |value: &Node<'t>| {
            matches!(
                value.kind(),
                "string" | "integer" | "float" | "true" | "false" | "dictionary" | "list" | "tuple"
            )
        };
        match line.kind() {
            "pass_statement" | "continue_statement" | "comment" => true,
            "return_statement" => named_children(*line).first().is_some_and(is_plain),
            _ => false,
        }
    });
    Some(match has_another || is_quiet {
        true => Need::Asked,
        false => Need::Used,
    })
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
