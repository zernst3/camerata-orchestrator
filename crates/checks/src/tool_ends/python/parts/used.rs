//! Whether what is done with a description after it was written is understood.

use super::{
    bare, dict, first_argument, is_dict, is_function, members, outside, At, Entry, Level, Part,
    Parts, Syntax, Value, SAME, TOOLS,
};
use crate::tool_ends::parts::Opens;
use crate::tool_ends::python::dicts::is_log;
use crate::tool_ends::reasons::{description_goes_to, CHANGED, DESCRIPTION_USED};

/// Functions that only look at what they get.
const READS: &[&str] = &[
    "builtins.len",
    "builtins.print",
    "builtins.str",
    "builtins.repr",
    "builtins.bool",
    "builtins.type",
    "builtins.isinstance",
    "builtins.any",
    "builtins.all",
    "builtins.next",
    "builtins.filter",
    "builtins.dict",
    "json.dumps",
    "orjson.dumps",
    "yaml.dump",
    "yaml.safe_dump",
    "pprint.pformat",
    "itertools.chain",
    "pprint.pprint",
];

impl<'s> Parts<'_, 's> {
    /// What the use at `at` leaves open, with the reason. `None`: it was understood.
    pub(super) fn used(&self, tree: &Syntax<'s>, at: At, part: &Part) -> Option<(Opens, String)> {
        let level = part.level;
        let here = |node| At { node, ..at };
        let mut node = at.node;
        let mut up = tree.parent(node);
        while up != node && bare(self.program, here(up)) == at {
            node = up;
            up = tree.parent(node);
        }
        let field = tree.field(node);
        let changed = |opens: Option<Opens>| opens.map(|opens| (opens, CHANGED.to_string()));
        let lost = || Some((level.lost(), DESCRIPTION_USED.to_string()));
        if let Some(opens) = self.added(tree, at, level) {
            return changed(Some(opens));
        }
        let is_no_part = |node| self.of(here(node)).is_none();
        if self.is_picked(tree, at) {
            return None;
        }
        match tree.kind(up) {
            "attribute" if tree.is(tree.parent(up), "call") && tree.field(up) == "function" => {
                self.called_on(tree, here(tree.parent(up)), level)
            }
            "subscript" if field == "value" => {
                let index = here(tree.child(up, "subscript")?);
                let key = self.program.text(index);
                let around = tree.parent(up);
                let is_set = tree.field(up) == "left" && tree.kind(around).contains("assignment");
                // `TABLE[name] = tool` puts a described tool into it.
                let value = tree.child(around, "right").map(here);
                let is_known = value.is_some_and(|value| self.of(value).is_some());
                if is_set && level == Level::List && is_known {
                    return None;
                }
                if is_set {
                    return changed(self.named.opens(level, key.as_deref()));
                }
                if tree.is(around, "delete_statement") {
                    return changed(level.opens(key.as_deref()));
                }
                // `tool[key]` may be the schema.
                let is_hidden = key.is_none() && matches!(level, Level::Tool | Level::Schema);
                is_hidden.then(lost)?
            }
            // `properties |= more`.
            "augmented_assignment" if field == "left" => {
                let right = here(tree.child(up, "right")?);
                match level {
                    Level::List => None,
                    _ => changed(self.beside(right, &Entry::Spread, level)),
                }
            }
            "argument_list" => self.passed(tree, here(up), here(node), None, level),
            "keyword_argument" => {
                let name = tree.child(up, "name").map(|n| tree.text(n));
                self.passed(tree, here(tree.parent(up)), here(node), name, level)
            }
            "dictionary_splat" | "list_splat" if tree.is(tree.parent(up), "argument_list") => {
                // `create(**request)`, `dict(**tool)`.
                let call = here(tree.parent(tree.parent(up)));
                let is_known = is_dict(self.program, call)
                    || self.is_request(at)
                    || (level == Level::List && self.asks_a_model(call));
                (!is_known).then(lost)?
            }
            "dictionary_splat" | "list_splat" if is_no_part(tree.parent(up)) => lost(),
            // `{"schema": tool["input_schema"]}` for something else than a tool.
            "pair" if field == "value" && is_no_part(tree.parent(up)) => {
                (!self.is_answer(tree, here(tree.parent(up)))).then(lost)?
            }
            "list" | "tuple" | "set" | "list_comprehension" | "generator_expression"
                if is_no_part(up) =>
            {
                lost()
            }
            "return_statement" => self.returned(at).then(lost)?,
            "lambda" if field == "body" => self.returned(at).then(lost)?,
            "yield" | "expression_list" => lost(),
            "assignment" if field == "right" => {
                let left = here(tree.child(up, "left")?);
                let is_followed = match tree.kind(left.node) {
                    "identifier" => true,
                    "subscript" => {
                        let key = self.program.child(left, "subscript");
                        let key = key.and_then(|key| self.program.text(key));
                        key.is_some_and(|key| TOOLS.contains(&key.as_str()))
                            || self.of(left).is_some()
                    }
                    _ => self.of(left).is_some(),
                };
                (!is_followed).then(lost)?
            }
            "for_statement" | "for_in_clause" if field == "right" => {
                let is_name = tree.is(tree.child(up, "left")?, "identifier");
                (!is_name && level == Level::List).then(lost)?
            }
            // It is only read, takes a name, or is a part of what is looked at by itself.
            _ => None,
        }
    }

    /// The part that `entry.update(more)` at `at` changes: the tools that `more` is there for.
    pub(super) fn changed_there(&self, tree: &Syntax<'s>, at: At, part: Part) -> Part {
        let method = tree.parent(at.node);
        let call = At {
            node: tree.parent(method),
            ..at
        };
        let name = tree.child(method, "attribute").map(|n| tree.text(n));
        let is_update = name == Some("update") && tree.is(call.node, "call");
        let more = first_argument(self.program, call).filter(|_| is_update);
        match more.and_then(|more| self.only_for(more)) {
            Some(only) => Part {
                tools: part.tools.intersection(&only).copied().collect(),
                ..part
            },
            None => part,
        }
    }

    /// Whether the entries of the part at `at` are taken over into another dict.
    fn is_picked(&self, tree: &Syntax<'s>, at: At) -> bool {
        let mut node = at.node;
        for _ in 0..4 {
            node = tree.parent(node);
            if tree.is(node, "dictionary_comprehension") {
                return self.picked_from(tree, At { node, ..at }) == Some(at);
            }
        }
        false
    }

    /// What is written beside a copied part: `{**tool, "input_schema": more}`.
    fn added(&self, tree: &Syntax<'s>, at: At, level: Level) -> Option<Opens> {
        // More beside a list of tools changes none of them.
        if level == Level::List || self.written.contains_key(&at) {
            return None;
        }
        let here = |node| At { node, ..at };
        match tree.kind(at.node) {
            // `[*schema["required"], "reason"]`.
            "list" if level == Level::Fields => {
                let more = tree.children(at.node);
                let more = more.filter(|n| !tree.is(*n, "list_splat"));
                let texts = more.map(|n| self.program.text(here(n)));
                texts.for_each(|field| self.named.must_be_given(field));
                let is_more = |node| {
                    let from = tree
                        .children(node)
                        .next()
                        .filter(|_| tree.is(node, "list_splat"));
                    from.is_none_or(|from| self.of(here(from)).is_none())
                };
                tree.children(at.node).any(is_more).then_some(Opens::Fields)
            }
            "dictionary" => self.beside_all(at, level),
            "call" if is_dict(self.program, at) => self.beside_all(at, level),
            "binary_operator" => {
                let sides = ["left", "right"].map(|side| tree.child(at.node, side).map(here));
                let sides = sides.into_iter().flatten();
                let opens = sides.filter_map(|side| self.beside(side, &Entry::Spread, level));
                opens.max()
            }
            _ => None,
        }
    }

    fn beside_all(&self, at: At, level: Level) -> Option<Opens> {
        let entries = self.entries(at).into_iter();
        let opens = entries.filter_map(|(entry, value)| self.beside(value, &entry, level));
        opens.max()
    }

    /// What one entry of a copy opens.
    fn beside(&self, value: At, entry: &Entry, level: Level) -> Option<Opens> {
        let part = self.of(value);
        match entry {
            Entry::Spread => match (part, dict(self.program, value)) {
                (Some(part), _) if part.level == level => None,
                (_, Some(dict)) => {
                    let more = members(self.program, dict);
                    let hidden = (!more.whole).then_some(None);
                    let keys = more.list.iter().map(|(key, _)| Some(key.as_str()));
                    keys.chain(hidden)
                        .filter_map(|key| self.named.opens(level, key))
                        .max()
                }
                _ => level.opens(None),
            },
            Entry::Hidden => part.is_none().then(|| level.opens(None))?,
            Entry::Key(key) => {
                let is_same = part.is_some_and(|part| level.under(Some(key)) == Some(part.level))
                    || (key == "name" && self.of_name(value).is_some());
                (!is_same).then(|| self.named.opens(level, Some(key)))?
            }
        }
    }

    /// Something is called on a part.
    fn called_on(&self, tree: &Syntax<'s>, call: At, level: Level) -> Option<(Opens, String)> {
        let callee = tree.child(call.node, "function")?;
        let name = tree.text(tree.child(callee, "attribute")?);
        let arguments = self.program.arguments(call);
        let here = |node| At { node, ..call };
        let changed = |opens: Option<Opens>| opens.map(|opens| (opens, CHANGED.to_string()));
        let lost = || Some((level.lost(), description_goes_to(tree.text(callee))));
        let first = first_argument(self.program, call);
        let key = first.and_then(|at| self.program.text(at));
        match (name, level) {
            ("append" | "extend" | "insert", Level::List) => None,
            ("append" | "extend" | "insert" | "remove" | "clear", Level::Fields) => {
                let last = arguments
                    .last()
                    .filter(|_| matches!(name, "append" | "insert"));
                let field = last.and_then(|a| self.program.text(here(a.value)));
                self.named.must_be_given(field);
                changed(Some(Opens::Fields))
            }
            ("update", _) => {
                let opens = arguments.iter().filter_map(|a| match a.name {
                    Some(name) => self.beside(here(a.value), &Entry::Key(name.to_string()), level),
                    None => self.beside(here(a.value), &Entry::Spread, level),
                });
                changed(opens.max())
            }
            ("setdefault", _) => changed(self.named.opens(level, key.as_deref())),
            ("pop", _) => changed(level.opens(key.as_deref())),
            // `tool.get(key)` may be the schema.
            ("get", Level::Tool | Level::Schema) if key.is_none() => lost(),
            ("items", Level::List) => {
                let left = tree.child(tree.parent(call.node), "left");
                let is_pair = left.is_some_and(|left| tree.children(left).count() == 2);
                (!is_pair).then(lost)?
            }
            ("items" | "values", Level::Tool | Level::Schema) => lost(),
            ("get" | "keys" | "values" | "items" | "copy" | "index" | "count" | "__len__", _) => {
                None
            }
            _ => lost(),
        }
    }

    /// It is an argument, given by `name` or by its place.
    fn passed(
        &self,
        tree: &Syntax<'s>,
        list: At,
        at: At,
        name: Option<&str>,
        level: Level,
    ) -> Option<(Opens, String)> {
        let call = At {
            node: tree.parent(list.node),
            ..at
        };
        let callee = tree.child(call.node, "function")?;
        let text = tree.text(callee);
        let lost = || Some((level.lost(), description_goes_to(text)));
        if is_log(text) || is_dict(self.program, call) {
            return None;
        }
        let full = outside(self.program, call).unwrap_or_default();
        if READS.contains(&full.as_str()) || SAME.contains(&full.as_str()) || full == "typing.cast"
        {
            return None;
        }
        if full == "builtins.enumerate" {
            let left = tree.child(tree.parent(call.node), "left");
            let is_pair = left.is_some_and(|left| {
                tree.children(left).count() == 2
                    && tree.children(left).all(|n| tree.is(n, "identifier"))
            });
            return (!is_pair).then(lost)?;
        }
        if full == "builtins.map" {
            let function = first_argument(self.program, call).map(|at| self.program.value(at));
            let is_followed = matches!(function, Some(Value::Code(f))
                if is_function(self.program.kind(f)));
            return (!is_followed).then(lost)?;
        }
        if let Some(on) = tree.child(callee, "object") {
            // `tools.append(tool)`.
            let method = tree.child(callee, "attribute").map(|m| tree.text(m));
            let on = self.of(At { node: on, ..at });
            let is_list = on.is_some_and(|part| part.level == Level::List);
            if is_list
                && matches!(
                    method,
                    Some("append" | "extend" | "insert" | "index" | "count")
                )
            {
                return None;
            }
        }
        if let Some(function) = self.held.callee(self.program, call) {
            let mut given = self.program.given(call, function).into_iter();
            if given.any(|(_, given)| given == at) {
                return None;
            }
            return lost();
        }
        let is_known = name.is_some_and(|name| TOOLS.contains(&name))
            || self.is_request(at)
            || self.is_a_message(at)
            || self.goes_into_a_field(call, at);
        (!is_known).then(lost)?
    }

    /// `JSONResponse({"jsonrpc": "2.0", "id": id, "result": result})`: the answer of a server of
    /// the protocol.
    fn is_a_message(&self, at: At) -> bool {
        let message = dict(self.program, at);
        message.is_some_and(|at| members(self.program, at).get("jsonrpc").is_some())
    }

    /// `client.agents.create(**spec)` of a package: its tools go to a model.
    fn asks_a_model(&self, call: At) -> bool {
        let callee = self.program.child(call, "function");
        let method = callee.and_then(|callee| self.program.child(callee, "attribute"));
        let is_asked = method.is_some_and(|method| {
            matches!(self.program.source(method), "create" | "stream" | "parse")
        });
        is_asked && self.held.callee(self.program, call).is_none()
    }

    /// Whether the dict at `at` is what a function gives back that a decorator hands to a server,
    /// `@app.get("/tools")`: it goes out as a text.
    fn is_answer(&self, tree: &Syntax<'s>, at: At) -> bool {
        let function = self.program.function_of(at);
        tree.is(tree.parent(at.node), "return_statement")
            && function.is_some_and(|function| self.is_route(function))
    }

    fn is_route(&self, function: At) -> bool {
        const ASKED: &[&str] = &["get", "post", "put", "route", "api_route"];
        let mut decorators = self.program.decorators(function).into_iter();
        self.held.callers(self.program, function).is_empty()
            && decorators.any(|d| {
                let by = self.program.child(d, "function");
                let by = by.and_then(|by| self.program.child(by, "attribute"));
                by.is_some_and(|by| ASKED.contains(&self.program.source(by)))
            })
    }

    /// A function gives it back, and no code we see gets it.
    fn returned(&self, at: At) -> bool {
        let Some(function) = self.program.function_of(at) else {
            return true;
        };
        let decorators = self.program.decorators(function);
        let is_property = decorators.iter().any(|d| {
            let last = self.program.source(*d).rsplit('.').next();
            matches!(last, Some("property" | "cached_property"))
        });
        let name = self.program.child(function, "name");
        let is_called = name.is_some_and(|name| {
            let name = self.program.source(name);
            self.methods.contains_key(name) && self.called.contains(name)
        });
        !is_property
            && !self.answers.contains(&function)
            && !self.is_route(function)
            && !is_called
            && self.held.callers(self.program, function).is_empty()
            && !self.callbacks.contains_key(&function)
    }
}
