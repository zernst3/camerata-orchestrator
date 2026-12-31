//! Whether what is done with a description after it was written is understood.

use super::{
    entries, handed_to, is_collection, is_followed, is_function, key_of, members, method, object,
    At, Entry, Level, Module, NodeId, Part, Parts, Value, READS_LIST, TOOLS,
};
use crate::tool_ends::ecma::needs::is_log;
use crate::tool_ends::ecma::objects::constant;
use crate::tool_ends::parts::Opens;
use crate::tool_ends::reasons::{description_goes_to, CHANGED, DESCRIPTION_USED};

/// Those that change a list of fields.
const CHANGES_FIELDS: &[&str] = &["push", "unshift", "set"];
/// Functions of the language that change nothing.
const OF_OBJECT: &[&str] = &[
    "assign",
    "values",
    "entries",
    "keys",
    "freeze",
    "fromEntries",
];

impl<'s> Parts<'_, 's> {
    /// What the use at `at` leaves open, with the reason. `None`: it was understood.
    pub(super) fn used(&self, module: &Module<'s>, at: At, part: &Part) -> Option<(Opens, String)> {
        let tree = &module.tree;
        let level = part.level;
        let here = |node| At { node, ..at };
        let mut node = at.node;
        let mut up = tree.parent(node);
        while module.bare(up) == at.node && up != node {
            node = up;
            up = tree.parent(node);
        }
        let field = tree.field(node);
        let changed = |opens: Option<Opens>| opens.map(|opens| (opens, CHANGED.to_string()));
        let lost = || Some((level.lost(), DESCRIPTION_USED.to_string()));
        if let Some(found) = self.added(module, at, level) {
            return Some((found, CHANGED.to_string()));
        }
        match tree.kind(up) {
            "member_expression" | "subscript_expression" if field == "object" => {
                let around = tree.parent(up);
                let key = key_of(module, up);
                if tree.is(around, "call_expression") && tree.field(up) == "function" {
                    return self.called_on(module, here(around), key.unwrap_or_default(), level);
                }
                let is_set = tree.field(up) == "left" && tree.kind(around).contains("assignment");
                let is_gone =
                    tree.is(around, "unary_expression") && tree.text(around).starts_with("delete");
                // `table[name] = tool` puts a described tool into it.
                let value = tree.child(around, "right").map(here);
                let is_known = value.is_some_and(|value| self.of(value).is_some());
                if is_set && level == Level::List && is_known {
                    return None;
                }
                let is_set = is_set || tree.is(around, "update_expression");
                if is_gone {
                    return changed(level.opens(key));
                }
                changed(is_set.then(|| self.named.opens(level, key))?)
            }
            "arguments" => self.passed(module, here(node), level),
            "spread_element" if tree.is(tree.parent(up), "arguments") => {
                let call = tree.parent(tree.parent(up));
                match method(module, here(call)) {
                    Some((_, "push" | "unshift" | "concat")) => None,
                    _ => lost(),
                }
            }
            // `{ schema: tool.input_schema }` for something else than a tool.
            "pair" if self.of(here(tree.parent(up))).is_none() => lost(),
            "object" if self.of(here(up)).is_none() => lost(),
            "return_statement" => self.returned(module, at).then(lost)?,
            "arrow_function" if field == "body" => self.returned(module, at).then(lost)?,
            "variable_declarator" => {
                let pattern = tree.child(up, "name")?;
                (!is_followed(module, pattern)).then(lost)?
            }
            "assignment_expression" if field == "right" => {
                let left = tree.child(up, "left")?;
                let is_name = tree.is(left, "identifier");
                let is_export = tree.text(left).starts_with("module.exports")
                    || tree.text(left).starts_with("exports.");
                let is_request = key_of(module, left).is_some_and(|key| TOOLS.contains(&key));
                let is_known = is_name || is_export || is_request;
                (!is_known && self.of(here(left)).is_none()).then(lost)?
            }
            "for_in_statement" => {
                let pattern = tree.child(up, "left")?;
                (field == "right" && !is_followed(module, pattern)).then(lost)?
            }
            // It is only read, takes a name, or is a part of what is looked at by itself.
            _ => None,
        }
    }

    /// What is written beside a copied part: `{ ...tool, input_schema }`.
    fn added(&self, module: &Module<'s>, at: At, level: Level) -> Option<Opens> {
        // More beside a list of tools changes none of them.
        if level == Level::List || self.written.contains_key(&at) {
            return None;
        }
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        match tree.kind(at.node) {
            "array" if level == Level::Fields => {
                let more = tree.children(at.node);
                let more = more.filter(|n| !tree.is(*n, "spread_element"));
                let texts = more.map(|n| constant(self.program, here(n)));
                texts.for_each(|field| self.named.must_be_given(field));
                let mut items = tree.children(at.node);
                items
                    .any(|n| {
                        !tree.is(n, "spread_element")
                            || tree
                                .children(n)
                                .next()
                                .is_none_or(|n| self.of(here(n)).is_none())
                    })
                    .then_some(Opens::Fields)
            }
            "object" => {
                let parts = entries(module, at.node).into_iter();
                parts
                    .filter_map(|(key, value)| self.beside(here(value), &key, level))
                    .max()
            }
            _ => None,
        }
    }

    /// What one entry of a copy opens.
    fn beside(&self, value: At, key: &Entry<'_>, level: Level) -> Option<Opens> {
        let part = self.of(value);
        match key {
            Entry::Spread => match (part, object(self.program, value)) {
                (Some(part), _) if part.level == level => None,
                (_, Some(object)) => {
                    let more = members(self.program, object);
                    let hidden = (!more.whole).then_some(None);
                    let keys = more.list.iter().map(|(key, _)| Some(*key));
                    let opens = keys.chain(hidden);
                    opens.filter_map(|key| self.named.opens(level, key)).max()
                }
                _ => level.opens(None),
            },
            Entry::Hidden => part.is_none().then(|| level.opens(None))?,
            Entry::Key(key) => {
                let is_same = part.is_some_and(|part| level.under(Some(key)) == Some(part.level))
                    || (*key == "name" && self.of_name(value).is_some());
                (!is_same).then(|| self.named.opens(level, Some(key)))?
            }
        }
    }

    /// Something is called on a part.
    fn called_on(
        &self,
        module: &Module<'s>,
        call: At,
        name: &str,
        level: Level,
    ) -> Option<(Opens, String)> {
        let tree = &module.tree;
        let is_read = READS_LIST.contains(&name) || name == "reduce";
        match level {
            Level::Fields if CHANGES_FIELDS.contains(&name) => {
                let given = module.arguments(call.node).into_iter();
                let given = given.filter(|_| name != "set");
                let texts = given.map(|node| constant(self.program, At { node, ..call }));
                texts.for_each(|field| self.named.must_be_given(field));
                return Some((Opens::Fields, CHANGED.to_string()));
            }
            Level::Fields if is_read || name == "hasOwnProperty" => return None,
            Level::List if is_read => {
                // `Object.entries(tools).map(([key, tool]) => ..)` is not followed.
                let callback = module.arguments(call.node).first().copied();
                let gives = matches!(name, "map" | "flatMap" | "forEach" | "reduce");
                let is_shown = callback.is_some_and(|node| {
                    let function = self.program.value(At { node, ..call });
                    matches!(function, Value::Code(f) if is_function(self.program.kind(f)))
                });
                if gives && !is_shown {
                    let callee = tree.child(call.node, "function");
                    let callee = callee.map_or("", |callee| tree.text(callee));
                    return Some((level.lost(), description_goes_to(callee)));
                }
                let list = callback.and_then(|c| tree.child(c, "parameters"));
                let first = list.and_then(|list| tree.children(list).next());
                let pattern = first.map(|p| tree.child(p, "pattern").unwrap_or(p));
                if pattern.is_none_or(|p| is_followed(module, p)) {
                    return None;
                }
            }
            // The code of the tool itself, or a check of zod, which changes nothing.
            Level::Tool | Level::Schema => return None,
            _ => {}
        }
        let callee = tree
            .child(call.node, "function")
            .map_or("", |c| tree.text(c));
        Some((level.lost(), description_goes_to(callee)))
    }

    /// It is an argument.
    fn passed(&self, module: &Module<'s>, at: At, level: Level) -> Option<(Opens, String)> {
        let tree = &module.tree;
        let call = At {
            node: tree.parent(tree.parent(at.node)),
            ..at
        };
        let callee = tree
            .child(call.node, "function")
            .or_else(|| tree.child(call.node, "constructor"))?;
        let text = tree.text(callee);
        let arguments = module.arguments(call.node);
        if text == "Object.assign" {
            let mut others = arguments.iter().filter(|node| **node != at.node);
            let opens = others.find_map(|node| {
                let node = At { node: *node, ..at };
                self.beside(node, &Entry::Spread, level)
            });
            return opens.map(|opens| (opens, CHANGED.to_string()));
        }
        let copies = matches!(text, "structuredClone" | "Array.from" | "Array.isArray");
        if copies || is_log(text) || is_collection(module, call.node) {
            return None;
        }
        if let Some((on, name)) = method(module, call) {
            let is_language = match tree.text(on.node) {
                "Object" => OF_OBJECT.contains(&name),
                "JSON" => true,
                _ => false,
            };
            // `list.push(tool)`, `all.concat(tools)`, and `tools.includes(tool)`.
            let is_kept = matches!(
                name,
                "push" | "unshift" | "set" | "concat" | "includes" | "indexOf"
            );
            if is_language || (is_kept && self.of(on).is_some()) {
                return None;
            }
        }
        if let Some(function) = self.held.callee(self.program, call) {
            let index = arguments.iter().position(|node| *node == at.node);
            let inner = self.program.module(function.file)?;
            let list = inner.tree.child(function.node, "parameters");
            let one = inner.tree.child(function.node, "parameter");
            let parameter = match (list, index) {
                (Some(list), Some(index)) => inner.tree.children(list).nth(index),
                _ => one.filter(|_| index == Some(0)),
            };
            let pattern = parameter.map(|p| inner.tree.child(p, "pattern").unwrap_or(p));
            if pattern.is_none_or(|p| is_followed(inner, p)) {
                return None;
            }
        }
        if self.is_request(at) || self.is_a_message(at) || only_asks(module, call.node) {
            return None;
        }
        Some((level.lost(), description_goes_to(text)))
    }

    /// `res.json({ jsonrpc: "2.0", id, result })`: the answer of a server of the protocol.
    fn is_a_message(&self, at: At) -> bool {
        let message = object(self.program, at);
        message.is_some_and(|at| members(self.program, at).get("jsonrpc").is_some())
    }

    /// Whether an argument is a request that gives a model its tools.
    fn is_request(&self, at: At) -> bool {
        let Some(request) = object(self.program, at) else {
            return false;
        };
        let has_tools = |object| {
            let parts = members(self.program, object).list;
            parts.iter().any(|(key, _)| TOOLS.contains(key))
        };
        let parts = members(self.program, request);
        let inner = parts.get("config").and_then(|at| object(self.program, at));
        has_tools(request) || inner.is_some_and(has_tools)
    }

    /// A function gives it back, and no code we see gets it.
    fn returned(&self, module: &Module<'s>, at: At) -> bool {
        let Some(function) = module.function_of(at.node).map(|node| At { node, ..at }) else {
            return true;
        };
        self.held.callers_of(self.program, function).is_empty()
            && !self.callbacks.contains_key(&function)
            && !self.answers.contains(&function)
            && handed_to(module, function).is_none()
    }
}

/// Whether what a call gives back only decides something: `if (isEnabled(tool))`,
/// `tools.filter((tool) => isEnabled(tool))`.
fn only_asks(module: &Module<'_>, call: NodeId) -> bool {
    let tree = &module.tree;
    let mut node = call;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression" | "await_expression" | "unary_expression" => {}
            "binary_expression" => match tree.child(up, "operator").map(|o| tree.text(o)) {
                Some("===" | "==" | "!==" | "!=" | "<" | ">" | "<=" | ">=") => return true,
                Some("&&" | "||") => {}
                _ => return false,
            },
            "if_statement" => return true,
            "ternary_expression" => return tree.field(node) == "condition",
            "return_statement" | "arrow_function" => {
                let function = match tree.is(up, "arrow_function") {
                    true => Some(up),
                    false => module.function_of(up),
                };
                let call = function.map(|function| tree.parent(tree.parent(function)));
                let callee = call.and_then(|call| tree.child(call, "function"));
                let method = callee.and_then(|callee| tree.child(callee, "property"));
                let method = method.map(|method| tree.text(method));
                return matches!(
                    method,
                    Some("filter" | "some" | "every" | "find" | "findIndex")
                );
            }
            _ => return false,
        }
        node = up;
    }
}
