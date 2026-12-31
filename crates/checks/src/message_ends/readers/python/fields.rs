//! What a message in Python carries: the values that `emit` gives, and what a handler takes out of
//! its parameters.

use super::callers::In;
use super::look::{From, Look};
use super::models::Dump;
use super::tasks::leaves_the_message;
use super::*;
use crate::message_ends::fields::got::Form;
use crate::message_ends::fields::{Body, Fields, Given, Need, Path, Shape, What};

/// Dictionaries in dictionaries, names for names, functions that give a value back.
pub(super) const MAX_DEPTH: usize = 12;
/// Of a function that more places run, the values of its callers aren't looked at.
const MAX_CALLERS: usize = 40;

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
            "set" => Shape::One(What::List),
            "list" | "tuple" | "list_comprehension" => self.list((at, node), by, left),
            "dictionary" => Shape::Fields(self.dictionary(at, node, by, left)),
            // `{...} | {...}`: what stands on the right counts.
            "binary_operator" if field("operator").is_some_and(|o| file.text(o) == "|") => {
                let side = |name: &str| field(name).map(|side| self.shape((at, side), by, left));
                match (side("left"), side("right")) {
                    (Some(Shape::Fields(mut fields)), Some(other)) => {
                        fields.spread(other);
                        Shape::Fields(fields)
                    }
                    (_, Some(Shape::Fields(fields))) => Shape::Fields(Fields {
                        open: true,
                        ..fields
                    }),
                    _ => Shape::Unknown,
                }
            }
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
            "await" => match named_children(node).as_slice() {
                [call] => {
                    let got = self.received((at, *call), left);
                    got.unwrap_or_else(|| self.given_back_by_call((at, *call), left))
                }
                _ => Shape::Unknown,
            },
            "call" => {
                if let Some(got) = self.received((at, node), left) {
                    return got;
                }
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
                    "list" | "sorted" => self.list((at, node), by, left),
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
            && (!of.text(function).starts_with("async")
                || self.files[at]
                    .up(call)
                    .is_some_and(|up| up.kind() == "await"));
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
                    [value] => self.shape((file, *value), Some((at, call)), left),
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
            if self.is_a_list((at, value)) {
                return self.list_by_name((at, node), value, by, left);
            }
            let shape = self.shape((at, value), by, left);
            return match shape {
                Shape::Fields(fields) => Shape::Fields(self.changed(at, node, value, fields)),
                Shape::Got(got) if got.form == Form::Parsed => self.after((at, node), value, got),
                other => other,
            };
        }
        if let Some(over) = self.looped_over(at, node) {
            if let Some(got) = self.received((at, over), left) {
                return got;
            }
        }
        if let Some(more) = self.named_by_caller((at, node), by, left) {
            return more;
        }
        if let Some(shape) = self.shape_set_anew((at, node), by, left) {
            return shape;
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
        if given.is_none() {
            return self.got((at, node)).unwrap_or(Shape::Unknown);
        }
        given.map_or(Shape::Unknown, |(value, call)| {
            let by = by.filter(|by| *by != call);
            let mut shape = self.shape(value, by, left);
            if self.is_looked_at(at, node) {
                shape = shape.or_not_sent();
            }
            match (shape, scope) {
                // `order["at"] = now()` before it is sent
                (Shape::Fields(fields), Some(function)) => {
                    Shape::Fields(self.changed(at, node, function, fields))
                }
                // `order = order or {}`, `if isinstance(order, str): order = {...}`
                (_, Some(_)) if self.is_set_before(at, node) => Shape::Unknown,
                (Shape::Got(got), Some(function)) => self.after((at, node), function, got),
                (other, _) => other,
            }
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
            open: given.has_list,
            ..Fields::default()
        };
        let by = Some(by).filter(|by| *by != call);
        for parts in given.spread.iter().filter(|_| !given.has_list) {
            fields.spread(self.shape((call.0, *parts), by, left));
        }
        fields.all.retain(|name, _| !own.contains(name.as_str()));
        for (name, value) in given.named {
            if !own.contains(name) {
                let shape = self.shape((call.0, value), by, left);
                fields.all.insert(name.to_string(), shape);
            }
        }
        // `data.setdefault("at", now())` before it is sent
        Some(Shape::Fields(self.changed(at, node, function, fields)))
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
        let mut given = self.given_by((at, data), by);
        let mut each = Vec::new();
        // The callers of a helper, and those who call them.
        let is_split = self.each_caller((at, data), by.unwrap_or((at, call)), by, 3, &mut each);
        if is_split {
            given.either = each;
        } else if let ("conditional_expression", [yes, _, no]) =
            (data.kind(), named_children(data).as_slice())
        {
            let each = [yes, no].map(|branch| Body::Given(self.given_by((at, *branch), by)));
            given.either = each.to_vec();
        }
        Body::Given(given)
    }

    /// The message as every caller gives it that leads to `from`, a call or the place that sends.
    fn each_caller(
        &self,
        data: In<'t>,
        from: In<'t>,
        by: Option<In<'t>>,
        left: usize,
        each: &mut Vec<Body>,
    ) -> bool {
        let left = left.checked_sub(1);
        // What stands in the call decides: `emit("paid", order)`, and then `tell(order)`.
        let looked = if by.is_none() { data } else { from };
        let Some((calls, is_all)) = left.and_then(|_| self.calls_that_give(looked)) else {
            return false;
        };
        if each.len() + calls.len() > MAX_CALLERS {
            return false;
        }
        for call in calls {
            if call == from {
                continue;
            }
            let next = Some(self.through(call, by));
            if !self.each_caller(data, call, next, left.unwrap_or(0), each) {
                each.push(Body::Given(self.given_by(data, next)));
            }
        }
        if !is_all {
            each.push(Body::Given(self.given_by(data, by)));
        }
        !each.is_empty()
    }

    /// The calls of the function around it, when `data` has one of its parameters in it:
    /// `async def tell(order): await sio.emit("paid", order)`. And whether these are all.
    fn calls_that_give(&self, (at, data): In<'t>) -> Option<(Vec<In<'t>>, bool)> {
        let file = &self.files[at];
        let function = file.above(data, &["function_definition", "lambda"])?;
        (function.kind() == "function_definition").then_some(())?;
        let parameters = named_children(function.child_by_field_name("parameters")?);
        let is_given = |node: &Node<'t>| {
            let name = file.text(*node);
            node.kind() == "identifier"
                && parameters
                    .iter()
                    .any(|p| file.name_of_parameter(*p) == Some(name))
                && file.scopes.around(*node, name) == Some(function)
        };
        descendants(data).iter().any(is_given).then_some(())?;
        let calls = self.calls_of(at, function)?;
        let is_fit = !calls.all.is_empty() && calls.all.len() <= MAX_CALLERS;
        is_fit.then_some((calls.all, calls.complete))
    }

    fn given_by(&self, (at, data): In<'t>, by: Option<In<'t>>) -> Given {
        let mut given = Given::default();
        match self.shape((at, data), by, MAX_DEPTH) {
            Shape::Nothing => {}
            Shape::One(What::List) | Shape::Rows(_) if data.kind() == "tuple" => {
                for value in named_children(data) {
                    given.open |= value.kind() == "list_splat";
                    given.values.push(self.shape((at, value), by, MAX_DEPTH));
                }
            }
            // It may be a tuple or nothing.
            Shape::Unknown => given.open = true,
            shape => given.values.push(shape),
        }
        given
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
                ..From::start()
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
