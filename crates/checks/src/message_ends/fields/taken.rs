//! What a receiver in JavaScript or TypeScript takes out of a message.

use std::collections::HashSet;

use super::{Need, Path, Read, Taken, What, When};
use crate::client_server::syntax::module::{is_function, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId};
use crate::message_ends::code::Code;

/// Places looked at for one receiver. Past them the message goes on whole.
const MAX_STEPS: usize = 3000;
/// Functions of the repository that a message goes on to, one after the other.
const MAX_CALLS: usize = 4;

/// What the function `handler` takes out of its parameters. The first `skip` are no values of the
/// message. `None` when the code doesn't show the function.
pub(in crate::message_ends) fn taken(
    code: &Code<'_, '_>,
    handler: At,
    skip: usize,
) -> Option<Taken> {
    let function = code.function(handler)?;
    let module = code.program.module(function.file)?;
    let mut look = Look {
        code,
        found: Taken::default(),
        raw: Vec::new(),
        names: HashSet::new(),
        left: MAX_STEPS,
    };
    let home = From {
        path: Path::default(),
        depends_on: Vec::new(),
        calls: 0,
    };
    let parameters = parameters(module, function.node);
    for (index, parameter) in parameters.iter().enumerate().skip(skip) {
        let name = module.tree.text(*parameter);
        let is_name = module.tree.is(*parameter, "identifier");
        let name = if is_name { name } else { "" };
        look.found.names.push(name.to_string());
        let home = From {
            path: Path::of(index - skip),
            ..home.clone()
        };
        look.parameter(function, *parameter, &home);
    }
    // `arguments` holds every value.
    let tree = &module.tree;
    let is_all = |node: &NodeId| tree.is(*node, "identifier") && tree.text(*node) == "arguments";
    if tree.subtree(function.node).any(|node| is_all(&node)) {
        for value in 0..parameters.len().max(4) {
            look.found.goes_on.insert(Path::of(value));
        }
    }
    Some(look.done())
}

fn parameters(module: &Module<'_>, function: NodeId) -> Vec<NodeId> {
    let tree = &module.tree;
    if let Some(one) = tree.child(function, "parameter") {
        return vec![one];
    }
    let all = tree.child(function, "parameters");
    let all = all.into_iter().flat_map(|all| tree.children(all));
    // `this: Window` is no parameter.
    let is_real = |node: &NodeId| {
        !tree.is(*node, "comment")
            && tree
                .child(*node, "pattern")
                .is_none_or(|p| !tree.is(p, "this"))
    };
    all.filter(is_real).collect()
}

/// How a place came to hold a part of the message.
#[derive(Debug, Clone)]
struct From {
    path: Path,
    /// The conditions on the way to the call that leads here.
    depends_on: Vec<Condition>,
    calls: usize,
}

/// What decides whether a place is reached: the condition, or `None` for anything else.
type Condition = Option<At>;

struct Look<'c, 'p, 's> {
    code: &'c Code<'p, 's>,
    found: Taken,
    raw: Vec<(Read, Vec<Condition>)>,
    /// Every name that holds the message or a part of it.
    names: HashSet<(FileId, Scoped<'s>)>,
    left: usize,
}

impl<'p, 's> Look<'_, 'p, 's> {
    fn module(&self, file: FileId) -> Option<&'p Module<'s>> {
        self.code.program.module(file)
    }

    /// Which reads depend on the message is only known when all its names are.
    fn done(mut self) -> Taken {
        let raw = std::mem::take(&mut self.raw);
        for (mut read, depends_on) in raw {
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

    fn is_of_message(&self, condition: Condition) -> bool {
        let Some(at) = condition else {
            return false;
        };
        let Some(module) = self.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        tree.subtree(at.node).any(|node| {
            let is_name = matches!(
                tree.kind(node),
                "identifier" | "shorthand_property_identifier"
            );
            let key = is_name.then(|| module.key_of(tree.text(node), node));
            key.flatten()
                .is_some_and(|key| self.names.contains(&(at.file, key)))
        })
    }

    fn read(&mut self, at: At, from: &From, need: Need, what: Option<What>, around: &[Condition]) {
        let read = Read {
            path: from.path.clone(),
            need,
            what,
            when: When::Always,
            place: self.code.place(at),
        };
        let depends_on = [from.depends_on.as_slice(), around].concat();
        self.raw.push((read, depends_on));
    }

    fn goes_on(&mut self, from: &From) {
        self.found.goes_on.insert(from.path.clone());
    }

    fn parameter(&mut self, function: At, parameter: NodeId, from: &From) {
        let Some(module) = self.module(function.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: function.file,
            node,
        };
        match tree.kind(parameter) {
            "required_parameter" | "optional_parameter" => {
                let is_optional = tree.is(parameter, "optional_parameter")
                    || tree.child(parameter, "value").is_some();
                if is_optional {
                    self.read(here(parameter), from, Need::Asked, None, &[]);
                }
                if let Some(annotation) = tree.child(parameter, "type") {
                    self.typed(function.file, annotation, from, 3);
                }
                if let Some(pattern) = tree.child(parameter, "pattern") {
                    self.pattern(function.file, pattern, from);
                }
            }
            _ => self.pattern(function.file, parameter, from),
        }
    }

    /// `{ id: string; note?: string }`: the type says what may be missing.
    fn typed(&mut self, file: FileId, node: NodeId, from: &From, left: usize) {
        let (Some(module), Some(left)) = (self.module(file), left.checked_sub(1)) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At { file, node };
        match tree.kind(node) {
            "type_annotation" | "parenthesized_type" => {
                if let Some(inner) = tree.children(node).next() {
                    self.typed(file, inner, from, left + 1);
                }
            }
            // `Order | null`
            "union_type" => {
                let text = tree.text(node);
                if text.contains("null") || text.contains("undefined") {
                    self.read(here(node), from, Need::Asked, None, &[]);
                }
                for part in tree.children(node) {
                    self.typed(file, part, from, left);
                }
            }
            "type_identifier" => {
                let name = tree.text(node);
                let named = self.code.types_called(file, name);
                for At { file, node } in named {
                    self.typed(file, node, from, left);
                }
            }
            "interface_declaration" => {
                if let Some(body) = tree.child(node, "body") {
                    self.typed(file, body, from, left);
                }
            }
            "type_alias_declaration" => {
                if let Some(value) = tree.child(node, "value") {
                    self.typed(file, value, from, left);
                }
            }
            "object_type" | "interface_body" | "intersection_type" => {
                for member in tree.children(node) {
                    if !tree.is(member, "property_signature") {
                        if tree.is(node, "intersection_type") {
                            self.typed(file, member, from, left);
                        }
                        continue;
                    }
                    let Some(name) = tree.child(member, "name") else {
                        continue;
                    };
                    let inner = From {
                        path: from.path.with(plain_key(tree.text(name))),
                        ..from.clone()
                    };
                    let rest = tree.text(member);
                    let after = rest.strip_prefix("readonly ").unwrap_or(rest);
                    let after = after.strip_prefix(tree.text(name)).unwrap_or(after);
                    if after.trim_start().starts_with('?') {
                        self.read(here(member), &inner, Need::Asked, None, &[]);
                    }
                    if let Some(annotation) = tree.child(member, "type") {
                        self.typed(file, annotation, &inner, left);
                    }
                }
            }
            _ => {}
        }
    }

    /// What a parameter or a declaration binds: a name, or fields taken out at once.
    fn pattern(&mut self, file: FileId, node: NodeId, from: &From) {
        let Some(module) = self.module(file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At { file, node };
        match tree.kind(node) {
            "identifier" | "shorthand_property_identifier_pattern" => {
                let key = module.key_of(tree.text(node), node);
                match key {
                    Some(key) => self.name(file, key, from),
                    None => self.goes_on(from),
                }
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                self.read(here(node), from, Need::Asked, None, &[]);
                if let Some(inner) = tree.child(node, "left") {
                    self.pattern(file, inner, from);
                }
            }
            "object_pattern" => {
                let around = self.conditions(module, here(node));
                self.read(here(node), from, Need::Needed, Some(What::Fields), &around);
                for member in tree.children(node) {
                    let (key, value) = match tree.kind(member) {
                        "pair_pattern" => (tree.child(member, "key"), tree.child(member, "value")),
                        "shorthand_property_identifier_pattern" => (Some(member), Some(member)),
                        "object_assignment_pattern" => (tree.child(member, "left"), Some(member)),
                        "comment" => continue,
                        _ => (None, None),
                    };
                    let is_plain = |key: &NodeId| !tree.is(*key, "computed_property_name");
                    let (Some(key), Some(value)) = (key.filter(is_plain), value) else {
                        self.goes_on(from);
                        continue;
                    };
                    let inner = From {
                        path: from.path.with(plain_key(tree.text(key))),
                        ..from.clone()
                    };
                    self.pattern(file, value, &inner);
                }
            }
            "array_pattern" => {
                let around = self.conditions(module, here(node));
                self.read(here(node), from, Need::Needed, Some(What::List), &around);
            }
            _ => self.goes_on(from),
        }
    }

    /// Every use of a name that holds the message or a part of it.
    fn name(&mut self, file: FileId, name: Scoped<'s>, from: &From) {
        let Some(module) = self.module(file) else {
            return self.goes_on(from);
        };
        if !self.names.insert((file, name)) && from.calls > 0 {
            return self.goes_on(from);
        }
        let places = module.places_of(name);
        // `order = JSON.parse(order)`: from here on it holds something else.
        let last = places
            .iter()
            .find(|place| is_given_another(module, **place));
        let last = last.map(|place| module.tree.parent(*place));
        if last.is_some() {
            self.goes_on(from);
        }
        for place in places {
            let is_later =
                last.is_some_and(|last| *place > last && !module.tree.holds(last, *place));
            if is_later || is_given_another(module, *place) {
                continue;
            }
            let Some(left) = self.left.checked_sub(1) else {
                return self.goes_on(from);
            };
            self.left = left;
            if declares(module, *place) {
                continue;
            }
            self.place(At { file, node: *place }, from);
        }
    }

    fn place(&mut self, at: At, from: &From) {
        let Some(module) = self.module(at.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let around = self.conditions(module, at);
        let mut from = from.clone();
        let mut node = at.node;
        // `order?.total` asks for `order` only.
        loop {
            let up = tree.parent(node);
            if up == node {
                return;
            }
            let is = |field: &str| tree.child(up, field) == Some(node);
            let is_first = tree.children(up).next() == Some(node);
            match tree.kind(up) {
                "parenthesized_expression" | "non_null_expression" | "await_expression" => {}
                "as_expression" | "satisfies_expression" if is_first => {}
                "as_expression" | "satisfies_expression" => return,
                "member_expression" | "subscript_expression" if is("object") => {
                    let need = match tree.child_of_kind(up, "optional_chain") {
                        Some(_) => Need::Asked,
                        None => Need::Needed,
                    };
                    let key = tree.child(up, "property").or_else(|| {
                        let index = tree.child(up, "index")?;
                        tree.is(index, "string").then_some(index)
                    });
                    let Some(key) = key.map(|key| plain_key(tree.text(key))) else {
                        self.read(here(up), &from, need, None, &around);
                        return self.goes_on(&from);
                    };
                    let outer = tree.parent(up);
                    let is_called = tree.is(outer, "call_expression")
                        && tree.child(outer, "function") == Some(up);
                    if key == "length" || (is_called && method_of(key).is_some()) {
                        let what = method_of(key).flatten();
                        self.read(here(up), &from, need, what, &around);
                        if key == "hasOwnProperty" {
                            self.goes_on(&from);
                        }
                        return;
                    }
                    self.read(here(up), &from, need, Some(What::Fields), &around);
                    from.path = from.path.with(key);
                }
                "call_expression" if is("function") => {
                    let after = tree.text(up).strip_prefix(tree.text(node));
                    let is_asked = after.is_some_and(|a| a.trim_start().starts_with("?."));
                    let need = if is_asked { Need::Asked } else { Need::Needed };
                    let what = Some(What::Function);
                    return self.read(here(node), &from, need, what, &around);
                }
                "arguments" => return self.argument(here(node), here(up), &from, &around),
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    let other = match is("left") {
                        true => tree.child(up, "right"),
                        false => tree.child(up, "left"),
                    };
                    let other = other.map(|other| module.bare(other));
                    match operator {
                        "||" | "??" | "&&" if is("left") => {
                            self.read(here(node), &from, Need::Asked, None, &around);
                            if operator == "&&" {
                                return;
                            }
                        }
                        // It is what the whole gives.
                        "||" | "??" | "&&" => {}
                        "===" | "!==" | "==" | "!=" => {
                            let is_nothing =
                                other.is_some_and(|o| matches!(tree.text(o), "null" | "undefined"));
                            let need = if is_nothing { Need::Asked } else { Need::Used };
                            return self.read(here(node), &from, need, None, &around);
                        }
                        // `"total" in order`
                        "in" => {
                            let key = other.filter(|o| is("right") && tree.is(*o, "string"));
                            let Some(key) = key else {
                                return self.goes_on(&from);
                            };
                            from.path = from.path.with(plain_key(tree.text(key)));
                            return self.read(here(node), &from, Need::Asked, None, &around);
                        }
                        "instanceof" => {
                            return self.read(here(node), &from, Need::Asked, None, &around);
                        }
                        _ => return self.read(here(node), &from, Need::Used, None, &around),
                    }
                }
                "unary_expression" => {
                    return self.read(here(node), &from, Need::Asked, None, &around);
                }
                "if_statement" | "while_statement" | "do_statement" | "ternary_expression"
                    if is("condition") =>
                {
                    return self.read(here(node), &from, Need::Asked, None, &around);
                }
                "ternary_expression" => {}
                "variable_declarator" if is("value") => {
                    let Some(name) = tree.child(up, "name") else {
                        return self.goes_on(&from);
                    };
                    if !tree.is(name, "object_pattern") {
                        // What is done with the name says what is needed.
                        let depends_on = std::mem::take(&mut from.depends_on);
                        from.depends_on = depends_on;
                    }
                    return self.pattern(at.file, name, &from);
                }
                "assignment_expression" if is("left") => {
                    return self.read(here(node), &from, Need::Asked, None, &around);
                }
                "for_in_statement" if is("right") => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    if operator != "of" {
                        return self.goes_on(&from);
                    }
                    let what = Some(What::List);
                    return self.read(here(node), &from, Need::Needed, what, &around);
                }
                "spread_element" => {
                    let outer = tree.kind(tree.parent(up));
                    if outer == "object" {
                        self.read(here(node), &from, Need::Asked, None, &around);
                    } else {
                        let what = Some(What::List);
                        self.read(here(node), &from, Need::Needed, what, &around);
                    }
                    return self.goes_on(&from);
                }
                "expression_statement" => {
                    if !from.path.fields.is_empty() {
                        self.read(here(node), &from, Need::Asked, None, &around);
                    }
                    return;
                }
                "update_expression" | "switch_statement" | "augmented_assignment_expression" => {
                    return self.read(here(node), &from, Need::Used, None, &around);
                }
                "template_substitution" => {
                    return self.read(here(node), &from, Need::Used, None, &around);
                }
                _ => {
                    self.read(here(node), &from, Need::Used, None, &around);
                    return self.goes_on(&from);
                }
            }
            node = up;
        }
    }

    /// `save(order)`: what the function does with it, when the repository has it.
    fn argument(&mut self, at: At, arguments: At, from: &From, around: &[Condition]) {
        let Some(module) = self.module(at.file) else {
            return self.goes_on(from);
        };
        let tree = &module.tree;
        let call = At {
            file: at.file,
            node: tree.parent(arguments.node),
        };
        let called = tree.child(call.node, "function");
        match called.map_or("", |c| tree.text(c)) {
            "JSON.parse" => {
                self.read(at, from, Need::Needed, Some(What::Text), around);
                return self.goes_on(from);
            }
            name if name.starts_with("console.") => return,
            "String" | "Boolean" => return self.read(at, from, Need::Asked, None, around),
            _ => {}
        }
        let index = tree.children(arguments.node).position(|a| a == at.node);
        let before = tree.children(arguments.node).take(index.unwrap_or(0));
        let is_shifted = before.into_iter().any(|a| tree.is(a, "spread_element"));
        let function = self.code.program.callee(call).filter(|_| !is_shifted);
        let next = function.zip(index).and_then(|(function, index)| {
            let module = self.module(function.file)?;
            is_function(module.tree.kind(function.node)).then_some(())?;
            Some((
                function,
                parameters(module, function.node).get(index).copied(),
            ))
        });
        match next {
            Some((function, Some(parameter))) if from.calls < MAX_CALLS => {
                let inner = From {
                    path: from.path.clone(),
                    depends_on: [from.depends_on.as_slice(), around].concat(),
                    calls: from.calls + 1,
                };
                self.parameter(function, parameter, &inner);
            }
            // It has no parameter for it.
            Some((_, None)) => {}
            _ => {
                self.read(at, from, Need::Used, None, around);
                self.goes_on(from);
            }
        }
    }

    /// What decides whether the function around `at` gets there.
    fn conditions(&self, module: &Module<'s>, at: At) -> Vec<Condition> {
        let tree = &module.tree;
        let mut found = Vec::new();
        let mut node = at.node;
        loop {
            let up = tree.parent(node);
            if up == node {
                return found;
            }
            let of = |field: &str| tree.child(up, field);
            let on = |field: &str| {
                of(field).map(|node| At {
                    file: at.file,
                    node,
                })
            };
            match tree.kind(up) {
                "if_statement" | "ternary_expression" | "while_statement"
                    if of("condition") != Some(node) =>
                {
                    found.push(on("condition"));
                }
                "binary_expression" if of("right") == Some(node) => {
                    let operator = of("operator").map_or("", |o| tree.text(o));
                    if matches!(operator, "&&" | "||" | "??") {
                        found.push(on("left"));
                    }
                }
                "switch_case" if of("value") != Some(node) => {
                    let switch = tree.parent(tree.parent(up));
                    let value = tree.child(switch, "value");
                    found.push(value.map(|node| At {
                        file: at.file,
                        node,
                    }));
                }
                "switch_default" | "catch_clause" | "for_statement" | "for_in_statement"
                    if of("right") != Some(node) =>
                {
                    found.push(None);
                }
                "try_statement" => found.push(None),
                kind if is_function(kind) => {
                    let is_run = tree.is(tree.parent(up), "call_expression");
                    // The function itself is the one that gets the message, or one inside it.
                    let outer = tree.parent(up);
                    if outer == up || self.is_followed(module, up) || is_run {
                        return found;
                    }
                    found.push(None);
                }
                // `if (!order) return;` before it.
                "statement_block" | "program" => {
                    for before in tree.children(up).take_while(|c| *c != node) {
                        if !tree.is(before, "if_statement") {
                            continue;
                        }
                        let mut inside = tree.subtree_without(before, is_function);
                        if inside.any(|n| {
                            matches!(
                                tree.kind(n),
                                "return_statement" | "throw_statement" | "continue_statement"
                            )
                        }) {
                            found.push(tree.child(before, "condition").map(|node| At {
                                file: at.file,
                                node,
                            }));
                        }
                    }
                }
                _ => {}
            }
            node = up;
        }
    }

    /// Whether a function is one whose parameters hold the message.
    fn is_followed(&self, module: &Module<'s>, function: NodeId) -> bool {
        self.names.iter().any(|(file, (scope, _))| {
            *scope == function
                && self
                    .module(*file)
                    .is_some_and(|of| std::ptr::eq(of, module))
        })
    }
}

/// Whether a name gets another value here.
fn is_given_another(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    tree.child(up, "left") == Some(node)
        && matches!(
            tree.kind(up),
            "assignment_expression" | "augmented_assignment_expression"
        )
}

/// Whether a name stands where it is declared.
fn declares(module: &Module<'_>, node: NodeId) -> bool {
    let tree = &module.tree;
    let up = tree.parent(node);
    let is = |field: &str| tree.child(up, field) == Some(node);
    match tree.kind(up) {
        "variable_declarator" => is("name"),
        "required_parameter" | "optional_parameter" => is("pattern"),
        "formal_parameters" | "object_pattern" | "array_pattern" | "rest_pattern" => true,
        "pair_pattern" => is("value"),
        "assignment_pattern" | "object_assignment_pattern" => is("left"),
        kind if is_function(kind) => is("parameter") || is("name"),
        _ => tree.is(node, "shorthand_property_identifier_pattern"),
    }
}

/// What a value has to be for a method. `None` when no kind of value has it.
fn method_of(name: &str) -> Option<Option<What>> {
    let what = match name {
        "map" | "forEach" | "filter" | "reduce" | "push" | "pop" | "shift" | "unshift" | "find"
        | "findIndex" | "some" | "every" | "sort" | "join" | "flat" | "flatMap" | "splice"
        | "reverse" => Some(What::List),
        "toUpperCase" | "toLowerCase" | "trim" | "split" | "startsWith" | "endsWith"
        | "replace" | "replaceAll" | "charAt" | "charCodeAt" | "padStart" | "padEnd"
        | "substring" | "substr" | "match" | "localeCompare" | "repeat" => Some(What::Text),
        "toFixed" | "toPrecision" => Some(What::Number),
        "toString" | "slice" | "concat" | "includes" | "indexOf" | "lastIndexOf" | "at"
        | "valueOf" | "toLocaleString" | "length" | "hasOwnProperty" => None,
        _ => return None,
    };
    Some(what)
}
