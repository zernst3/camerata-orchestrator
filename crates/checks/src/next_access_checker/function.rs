//! Reads one function of a file into a [`Func`]: its calls, its conditions, what it returns and
//! what each of them depends on. Names are followed inside the function, not by branch.

use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::facts::{
    bound_names, is_inline_action, offered_objects, param_dep, strip, Arg, Call, CallKind, Cond,
    Dep, Func, Refusal, Shape, Slot,
};
use crate::extract::ecma_walk::{
    descendants, function_name, is_function_like, line, named_children, text, unquote,
};

/// A longer chain of names (`a.b.c`) is cut; nobody writes one by hand.
const MAX_PATH: usize = 100;

/// Next.js functions that stop the request where they are called.
const INTERRUPTS: &[&str] = &[
    "redirect",
    "permanentRedirect",
    "notFound",
    "forbidden",
    "unauthorized",
];

/// The arguments' text is kept up to this many bytes.
const ARGS_TEXT_CAP: usize = 4_000;

/// The facts of the function (or the constant) `node`.
pub(super) fn build(name: &str, node: Node<'_>, source: &str) -> Func {
    Builder::build(name, node, source)
}

struct Builder<'t, 's> {
    source: &'s str,
    nodes: Vec<Node<'t>>,
    /// Node id to the node above it. `Node::parent` starts at the top of the file every time,
    /// which costs too much for a long chain of calls.
    above: HashMap<usize, Node<'t>>,
    /// Node id to call index.
    call_of: HashMap<usize, usize>,
    /// Name to what it depends on.
    vars: HashMap<String, BTreeSet<Dep>>,
    out: Func,
}

impl<'t, 's> Builder<'t, 's> {
    fn build(name: &str, node: Node<'t>, source: &'s str) -> Func {
        let nodes = walk_own(node, source);
        let mut above = HashMap::with_capacity(nodes.len());
        for n in &nodes {
            let mut cursor = n.walk();
            above.extend(n.children(&mut cursor).map(|c| (c.id(), *n)));
        }
        let mut b = Builder {
            source,
            nodes,
            above,
            call_of: HashMap::new(),
            vars: HashMap::new(),
            out: Func {
                name: name.to_string(),
                line: line(node),
                inline_action: is_function_like(node) && is_inline_action(node, source),
                damaged: node.has_error(),
                is_value: !is_function_like(node),
                alias: (node.kind() == "identifier").then(|| text(node, source).to_string()),
                ..Func::default()
            },
        };
        b.read_params(node);
        b.collect_calls();
        b.read_names();
        b.fill_calls(node);
        b.read_conditions();
        b.read_returns(node);
        b.out.catches = b.answers_no_when_it_fails();
        b.out
    }

    fn text(&self, node: Node<'_>) -> &'s str {
        text(node, self.source)
    }

    fn read_params(&mut self, node: Node<'t>) {
        if !is_function_like(node) {
            return;
        }
        for (position, target) in params_of(node).into_iter().enumerate() {
            for (key, name) in slots_of(target, self.source) {
                let slot = self.out.params.len();
                self.vars
                    .entry(name.clone())
                    .or_default()
                    .insert(param_dep(slot));
                self.out.locals.insert(name.clone());
                self.out.params.push(Slot {
                    position,
                    key,
                    name,
                });
            }
        }
    }

    fn collect_calls(&mut self) {
        for i in 0..self.nodes.len() {
            let node = self.nodes[i];
            let kind = match node.kind() {
                "call_expression" => CallKind::Call,
                "new_expression" => CallKind::New,
                "jsx_opening_element" | "jsx_self_closing_element" => CallKind::Jsx,
                "member_expression" | "subscript_expression" if self.reads_request(node) => {
                    self.push_call(node, CallKind::Call, line(node));
                    continue;
                }
                _ => continue,
            };
            let callee = match kind {
                CallKind::Call => node.child_by_field_name("function"),
                CallKind::New => node.child_by_field_name("constructor"),
                _ => node.child_by_field_name("name"),
            };
            let Some(callee) = callee else { continue };
            if kind == CallKind::Jsx
                && self
                    .text(callee)
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_ascii_lowercase())
            {
                continue;
            }
            self.push_call(node, kind, line(callee_end(callee)));
        }
    }

    fn push_call(&mut self, node: Node<'t>, kind: CallKind, line: usize) {
        self.call_of.insert(node.id(), self.out.calls.len());
        self.out.calls.push(Call {
            kind,
            path: Vec::new(),
            line,
            at: node.start_byte(),
            on: None,
            args: Vec::new(),
            strings: Vec::new(),
            first_text: String::new(),
            args_text: String::new(),
            arg_deps: BTreeSet::new(),
            inside: Vec::new(),
        });
    }

    /// `req.headers.authorization` and `req.cookies['session']`: read like `.get('...')`.
    fn reads_request(&self, node: Node<'t>) -> bool {
        let is_callee = self.above.get(&node.id()).is_some_and(|p| {
            p.child_by_field_name("function")
                .or_else(|| p.child_by_field_name("object"))
                .is_some_and(|f| f.id() == node.id())
                && matches!(p.kind(), "call_expression")
        });
        !is_callee
            && node
                .child_by_field_name("object")
                .filter(|o| o.kind() == "member_expression")
                .and_then(|o| o.child_by_field_name("property"))
                .is_some_and(|p| matches!(self.text(p), "headers" | "cookies"))
    }

    /// Follow names to what they were given, until nothing changes.
    fn read_names(&mut self) {
        let mut assigns: Vec<(Vec<String>, Node<'t>)> = Vec::new();
        for i in 0..self.nodes.len() {
            let node = self.nodes[i];
            match node.kind() {
                "variable_declarator" => {
                    if let (Some(n), Some(v)) = (
                        node.child_by_field_name("name"),
                        node.child_by_field_name("value"),
                    ) {
                        let names = bound_names(n, self.source);
                        self.out.locals.extend(names.iter().cloned());
                        if n.kind() == "identifier" {
                            self.remember_source(&names[0], v);
                        }
                        let value = strip(v);
                        if n.kind() == "object_pattern"
                            && value
                                .child_by_field_name("function")
                                .is_some_and(|f| f.kind() == "import")
                        {
                            self.out.dynamic_names.extend(
                                slots_of(n, self.source)
                                    .into_iter()
                                    .map(|(_, name)| (name, value.start_byte())),
                            );
                        }
                        assigns.push((names, v));
                    }
                }
                "assignment_expression" => {
                    if let (Some(l), Some(r)) = (
                        node.child_by_field_name("left"),
                        node.child_by_field_name("right"),
                    ) {
                        if l.kind() == "identifier" {
                            let name = self.text(l).to_string();
                            self.remember_source(&name, r);
                            assigns.push((vec![name], r));
                        }
                    }
                }
                _ if is_function_like(node) => {
                    // The parameters of a function handed to a call carry what the call gives:
                    // `auth((req) => ...)`, `getUser().then(({ data }) => ...)`.
                    let names: Vec<String> = params_of(node)
                        .into_iter()
                        .flat_map(|t| bound_names(t, self.source))
                        .collect();
                    self.out.locals.extend(names.iter().cloned());
                    if let Some(name) = function_name(node, self.source) {
                        if node.id() != self.nodes[0].id() {
                            self.out.locals.insert(name.to_string());
                        }
                    }
                    if let Some(host) = self.handed_to(node) {
                        for n in names {
                            self.vars.entry(n).or_default().insert(host);
                        }
                    }
                }
                _ => {}
            }
        }
        for _ in 0..6 {
            let mut changed = false;
            for (names, value) in &assigns {
                let deps = self.deps(*value);
                for n in names {
                    let slot = self.vars.entry(n.clone()).or_default();
                    let before = slot.len();
                    slot.extend(deps.iter().copied());
                    changed |= slot.len() != before;
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn remember_source(&mut self, name: &str, value: Node<'t>) {
        let value = strip(value);
        if let Some(&call) = self.call_of.get(&value.id()) {
            self.out.var_calls.insert(name.to_string(), call);
        } else if matches!(value.kind(), "member_expression" | "identifier") {
            let (path, _) = self.path_of(value);
            self.out.var_paths.insert(name.to_string(), path);
        }
    }

    /// The call a function expression is an argument of.
    fn handed_to(&self, node: Node<'t>) -> Option<usize> {
        let arguments = self.above.get(&node.id())?;
        if arguments.kind() != "arguments" {
            return None;
        }
        self.call_of
            .get(&self.above.get(&arguments.id())?.id())
            .copied()
    }

    /// What the value of `node` depends on. A nested function is not part of the value.
    fn deps(&self, node: Node<'t>) -> BTreeSet<Dep> {
        let mut out = BTreeSet::new();
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            if is_function_like(n) {
                continue;
            }
            if let Some(&call) = self.call_of.get(&n.id()) {
                out.insert(call);
            }
            if matches!(n.kind(), "identifier" | "shorthand_property_identifier") {
                if let Some(d) = self.vars.get(self.text(n)) {
                    out.extend(d.iter().copied());
                }
            }
            let mut cursor = n.walk();
            stack.extend(n.named_children(&mut cursor));
        }
        out
    }

    /// The dotted path of an expression, and the call it starts from when there is one.
    fn path_of(&self, node: Node<'t>) -> (Vec<String>, Option<usize>) {
        let mut parts: Vec<String> = Vec::new();
        let mut on = None;
        let mut n = strip(node);
        loop {
            if parts.len() >= MAX_PATH {
                parts.push("?".to_string());
                break;
            }
            match n.kind() {
                "identifier" | "this" | "import" | "super" | "nested_identifier" => {
                    parts.extend(self.text(n).split('.').rev().map(str::to_string));
                    break;
                }
                "member_expression" => {
                    if let Some(p) = n.child_by_field_name("property") {
                        parts.push(self.text(p).to_string());
                    }
                    match n.child_by_field_name("object") {
                        Some(o) => n = strip(o),
                        None => break,
                    }
                }
                "subscript_expression" => {
                    let key = n
                        .child_by_field_name("index")
                        .filter(|i| i.kind() == "string")
                        .map_or("[]", |i| unquote(self.text(i)));
                    parts.push(key.to_string());
                    match n.child_by_field_name("object") {
                        Some(o) => n = strip(o),
                        None => break,
                    }
                }
                "call_expression" | "new_expression" => {
                    if on.is_none() {
                        on = self.call_of.get(&n.id()).copied();
                    }
                    let f = n
                        .child_by_field_name("function")
                        .or_else(|| n.child_by_field_name("constructor"));
                    match f {
                        Some(f) => n = strip(f),
                        None => break,
                    }
                }
                _ => {
                    parts.push("?".to_string());
                    break;
                }
            }
        }
        parts.reverse();
        (parts, on)
    }

    fn fill_calls(&mut self, own: Node<'t>) {
        let mut passed: Vec<Call> = Vec::new();
        for i in 0..self.nodes.len() {
            let node = self.nodes[i];
            if matches!(
                node.kind(),
                "identifier" | "property_identifier" | "string_fragment"
            ) {
                let word = self.text(node);
                if says_key(word) {
                    self.out.key_words.insert(word.to_string());
                }
                if node.kind() == "identifier" && word.starts_with("use") && word.len() > 3 {
                    self.out.hooks.push(word.to_string());
                }
            }
            let Some(&id) = self.call_of.get(&node.id()) else {
                continue;
            };
            let kind = self.out.calls[id].kind;
            if matches!(node.kind(), "member_expression" | "subscript_expression") {
                let (mut path, _) = self.path_of(node);
                let read = path.pop().unwrap_or_default();
                path.push("get".to_string());
                let inside = self.enclosing(node, own);
                let call = &mut self.out.calls[id];
                call.path = path;
                call.strings = vec![read];
                call.inside = inside;
                continue;
            }
            let callee = match kind {
                CallKind::Call => node.child_by_field_name("function"),
                CallKind::New => node.child_by_field_name("constructor"),
                _ => node.child_by_field_name("name"),
            };
            let Some(callee) = callee else { continue };
            let (path, on) = self.path_of(callee);
            let inside = self.enclosing(node, own);
            let values: Vec<Node<'t>> = match kind {
                CallKind::Jsx => named_children(node)
                    .into_iter()
                    .filter(|c| matches!(c.kind(), "jsx_attribute" | "jsx_expression"))
                    .collect(),
                _ => node
                    .child_by_field_name("arguments")
                    .map(|a| {
                        if a.kind() == "arguments" {
                            named_children(a)
                        } else {
                            vec![a]
                        }
                    })
                    .unwrap_or_default(),
            };
            let mut arg_deps = BTreeSet::new();
            let mut strings = Vec::new();
            let mut args = Vec::new();
            for &v in &values {
                arg_deps.extend(self.deps(v));
                for n in walk_value(v) {
                    if n.kind() == "string" {
                        strings.push(unquote(self.text(n)).to_string());
                    }
                }
                args.push(if kind == CallKind::Jsx {
                    self.jsx_arg(v)
                } else {
                    self.arg(v)
                });
                if kind == CallKind::Call && strip(v).kind() == "identifier" {
                    let v = strip(v);
                    let name = self.text(v);
                    let mut within = inside.clone();
                    within.push(id);
                    passed.push(Call {
                        kind: CallKind::Passed,
                        path: vec![name.to_string()],
                        line: line(v),
                        at: v.start_byte(),
                        on: None,
                        args: Vec::new(),
                        strings: Vec::new(),
                        first_text: String::new(),
                        args_text: String::new(),
                        arg_deps: BTreeSet::new(),
                        inside: within,
                    });
                }
            }
            if kind == CallKind::Jsx {
                // Every attribute is one object of props.
                let props = args
                    .into_iter()
                    .flat_map(|a| match a.shape {
                        Shape::Object(p) => p,
                        _ => Vec::new(),
                    })
                    .collect();
                args = vec![Arg {
                    deps: arg_deps.clone(),
                    shape: Shape::Object(props),
                }];
            }
            let first_text = values
                .first()
                .filter(|v| matches!(v.kind(), "string" | "template_string"))
                .map(|v| cut(self.text(*v)))
                .unwrap_or_default();
            let args_text = match (values.first(), values.last()) {
                (Some(a), Some(b)) => cut(self
                    .source
                    .get(a.start_byte()..b.end_byte())
                    .unwrap_or_default()),
                _ => String::new(),
            };
            let call = &mut self.out.calls[id];
            call.path = path;
            call.on = on;
            call.inside = inside;
            call.arg_deps = arg_deps;
            call.strings = strings;
            call.args = args;
            call.first_text = first_text;
            call.args_text = args_text;
        }
        self.out.calls.extend(passed);
    }

    /// The calls `node` is written inside of, as code handed to them or as their JSX child.
    fn enclosing(&self, node: Node<'t>, own: Node<'t>) -> Vec<usize> {
        let mut out = Vec::new();
        let mut child = node;
        let mut in_function = false;
        while child.id() != own.id() {
            let Some(&parent) = self.above.get(&child.id()) else {
                break;
            };
            if is_function_like(child) {
                in_function = true;
            }
            if parent.kind() == "arguments" {
                if in_function {
                    let call = self.above.get(&parent.id());
                    if let Some(&c) = call.and_then(|p| self.call_of.get(&p.id())) {
                        out.push(c);
                    }
                }
            } else if parent.kind() == "jsx_element" {
                let open = parent.child_by_field_name("open_tag");
                if let Some(&c) = open
                    .filter(|o| o.id() != child.id())
                    .and_then(|o| self.call_of.get(&o.id()))
                {
                    out.push(c);
                }
            }
            child = parent;
        }
        out
    }

    fn arg(&self, node: Node<'t>) -> Arg {
        let node = strip(node);
        let shape = if let Some(&c) = self.call_of.get(&node.id()) {
            Shape::Call(c)
        } else {
            match node.kind() {
                "identifier" | "member_expression" => Shape::Path(self.path_of(node).0),
                "object" => Shape::Object(self.object_arg(node)),
                _ => Shape::Other,
            }
        };
        Arg {
            deps: self.deps(node),
            shape,
        }
    }

    fn object_arg(&self, node: Node<'t>) -> Vec<(String, Arg)> {
        named_children(node)
            .into_iter()
            .filter_map(|c| match c.kind() {
                "shorthand_property_identifier" => {
                    let name = self.text(c).to_string();
                    let arg = Arg {
                        deps: self.deps(c),
                        shape: Shape::Path(vec![name.clone()]),
                    };
                    Some((name, arg))
                }
                "pair" => Some((
                    unquote(self.text(c.child_by_field_name("key")?)).to_string(),
                    self.arg(c.child_by_field_name("value")?),
                )),
                _ => None,
            })
            .collect()
    }

    fn jsx_arg(&self, attribute: Node<'t>) -> Arg {
        let children = named_children(attribute);
        let shape = match (children.first(), children.get(1)) {
            (Some(name), Some(value)) => {
                let value = if value.kind() == "jsx_expression" {
                    value.named_child(0).unwrap_or(*value)
                } else {
                    *value
                };
                Shape::Object(vec![(self.text(*name).to_string(), self.arg(value))])
            }
            _ => Shape::Other,
        };
        Arg {
            deps: self.deps(attribute),
            shape,
        }
    }

    fn read_conditions(&mut self) {
        let mut out = Vec::new();
        for &node in &self.nodes {
            match node.kind() {
                "if_statement" | "ternary_expression" => {
                    let Some(condition) = node.child_by_field_name("condition") else {
                        continue;
                    };
                    let yes = node.child_by_field_name("consequence");
                    let no = node.child_by_field_name("alternative");
                    let is_if = node.kind() == "if_statement";
                    let end = |b: Option<Node<'t>>| b.and_then(|b| self.ends(b, is_if));
                    let mut refuses = end(yes).max(end(no));
                    // `if (session) redirect('/home')` sends the signed in away and lets
                    // everybody else on: that is no check.
                    if no.is_none() && is_plain_presence(condition)
                        || self.is_about_a_caught_error(condition)
                    {
                        refuses = None;
                    }
                    out.push(Cond {
                        deps: self.deps(condition),
                        refuses,
                        covers: [yes, no]
                            .into_iter()
                            .flatten()
                            .map(|b| b.byte_range())
                            .collect(),
                        compares: compares(condition, self.source),
                    });
                }
                "binary_expression" => {
                    let op = node
                        .child_by_field_name("operator")
                        .map_or("", |o| self.text(o));
                    if !matches!(op, "&&" | "||" | "??") {
                        continue;
                    }
                    let (Some(l), Some(r)) = (
                        node.child_by_field_name("left"),
                        node.child_by_field_name("right"),
                    ) else {
                        continue;
                    };
                    let refuses = if op == "&&" && is_plain_presence(l) {
                        None
                    } else {
                        self.ends(r, false)
                    };
                    out.push(Cond {
                        deps: self.deps(l),
                        refuses,
                        covers: vec![r.byte_range()],
                        compares: compares(l, self.source),
                    });
                }
                _ => {}
            }
        }
        self.out.conds = out;
    }

    fn answers_no_when_it_fails(&self) -> bool {
        let returns = |n: &Node<'t>| {
            let given = named_children(*n);
            n.kind() == "return_statement"
                && given
                    .first()
                    .is_none_or(|g| matches!(self.text(*g), "false" | "null" | "undefined"))
        };
        (self.nodes.iter())
            .filter(|n| returns(n))
            .any(|n| self.is_inside_a_catch(*n))
    }

    fn is_inside_a_catch(&self, node: Node<'t>) -> bool {
        std::iter::successors(self.above.get(&node.id()), |n| self.above.get(&n.id()))
            .any(|n| n.kind() == "catch_clause")
    }

    /// `catch (error) { if (!isExpected(error)) throw error; }` passes an error on. It says
    /// nothing about who is asking.
    fn is_about_a_caught_error(&self, condition: Node<'t>) -> bool {
        let mut at = condition;
        while let Some(&up) = self.above.get(&at.id()) {
            if up.kind() == "catch_clause" {
                let names = up
                    .child_by_field_name("parameter")
                    .map(|p| bound_names(p, self.source))
                    .unwrap_or_default();
                return walk_value(condition).into_iter().any(|n| {
                    n.kind() == "identifier" && names.iter().any(|name| name == self.text(n))
                });
            }
            at = up;
        }
        false
    }

    /// Whether a branch ends the function (or the request).
    fn ends(&self, branch: Node<'t>, is_statement: bool) -> Option<Refusal> {
        let mut best = None;
        for n in walk_value(branch) {
            let found = match n.kind() {
                "throw_statement" => Some(Refusal::Throw),
                "return_statement" if is_statement => Some(Refusal::Return),
                "call_expression" => n
                    .child_by_field_name("function")
                    .filter(|f| {
                        let name = self.text(*f);
                        INTERRUPTS.contains(&name.rsplit('.').next().unwrap_or(name))
                            && !name.contains("Response")
                    })
                    .map(|_| Refusal::Throw),
                _ => None,
            };
            best = best.max(found);
        }
        best
    }

    fn read_returns(&mut self, own: Node<'t>) {
        let mut out = BTreeSet::new();
        for &node in &self.nodes {
            if node.kind() == "return_statement" {
                out.extend(self.deps(node));
            } else if node.kind() == "arrow_function" {
                if let Some(body) = node.child_by_field_name("body") {
                    if body.kind() != "statement_block" {
                        out.extend(self.deps(body));
                    }
                }
            }
        }
        if !is_function_like(own) {
            out.extend(self.deps(own));
        }
        self.out.returns = out;
    }
}

/// The `(key, name)` pairs a parameter binds: `{ user: me }` gives `(Some("user"), "me")`.
fn slots_of(target: Node<'_>, source: &str) -> Vec<(Option<String>, String)> {
    if target.kind() != "object_pattern" {
        return bound_names(target, source)
            .into_iter()
            .map(|n| (None, n))
            .collect();
    }
    let mut out = Vec::new();
    for part in named_children(target) {
        let key = match part.kind() {
            "pair_pattern" => part.child_by_field_name("key"),
            "object_assignment_pattern" => part.child_by_field_name("left"),
            "shorthand_property_identifier_pattern" => Some(part),
            _ => None,
        }
        .map(|k| unquote(text(k, source)).to_string());
        let names = if part.kind() == "shorthand_property_identifier_pattern" {
            vec![text(part, source).to_string()]
        } else {
            let inner = if part.kind() == "pair_pattern" {
                part.child_by_field_name("value").unwrap_or(part)
            } else {
                part
            };
            bound_names(inner, source)
        };
        out.extend(names.into_iter().map(|n| (key.clone(), n)));
    }
    out
}

fn callee_end(callee: Node<'_>) -> Node<'_> {
    callee.child_by_field_name("property").unwrap_or(callee)
}

fn params_of(node: Node<'_>) -> Vec<Node<'_>> {
    if let Some(one) = node.child_by_field_name("parameter") {
        return vec![one];
    }
    node.child_by_field_name("parameters")
        .map(|p| {
            named_children(p)
                .into_iter()
                .map(|c| {
                    let target = c
                        .child_by_field_name("pattern")
                        .or_else(|| c.child_by_field_name("left"));
                    target.unwrap_or(c)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The nodes that belong to a function itself: not a server action written inside it (an address
/// of its own), not a class body and not the functions of an object it offers to its callers.
fn walk_own<'t>(own: Node<'t>, source: &str) -> Vec<Node<'t>> {
    let mut offered: HashSet<usize> = HashSet::new();
    for object in offered_objects(own) {
        for child in named_children(object) {
            match child.kind() {
                "method_definition" => {
                    offered.insert(child.id());
                }
                "pair" => {
                    if let Some(v) = child.child_by_field_name("value").map(strip) {
                        if is_function_like(v) {
                            offered.insert(v.id());
                        }
                    }
                }
                "shorthand_property_identifier" => {
                    let wanted = text(child, source);
                    offered.extend(
                        descendants(own)
                            .into_iter()
                            .filter(|n| {
                                is_function_like(*n) && function_name(*n, source) == Some(wanted)
                            })
                            .map(|n| n.id()),
                    );
                }
                _ => {}
            }
        }
    }
    offered.remove(&own.id());
    let mut out = Vec::new();
    let mut stack = vec![own];
    while let Some(n) = stack.pop() {
        let skipped = n.id() != own.id()
            && (offered.contains(&n.id())
                || n.kind() == "class_body"
                || (is_function_like(n) && is_inline_action(n, source)));
        if skipped {
            continue;
        }
        out.push(n);
        let mut cursor = n.walk();
        let children: Vec<Node<'_>> = n.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// Every node of a value, without the bodies of the functions in it.
fn walk_value(node: Node<'_>) -> Vec<Node<'_>> {
    let mut out = Vec::new();
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if is_function_like(n) {
            continue;
        }
        out.push(n);
        let mut cursor = n.walk();
        let children: Vec<Node<'_>> = n.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// `session` or `session.user`, with nothing said about it: true for the signed in.
fn is_plain_presence(condition: Node<'_>) -> bool {
    matches!(strip(condition).kind(), "identifier" | "member_expression")
}

fn compares(condition: Node<'_>, source: &str) -> bool {
    walk_value(condition).into_iter().any(|n| {
        n.kind() == "binary_expression"
            && n.child_by_field_name("operator")
                .is_some_and(|o| matches!(text(o, source), "==" | "===" | "!=" | "!=="))
            && ![
                n.child_by_field_name("left"),
                n.child_by_field_name("right"),
            ]
            .into_iter()
            .flatten()
            .any(|s| matches!(s.kind(), "null" | "undefined"))
    })
}

/// Whether a name says which kind of key it holds.
fn says_key(word: &str) -> bool {
    let w = word.to_ascii_lowercase().replace('_', "");
    [
        "servicerole",
        "secret",
        "servicekey",
        "anon",
        "publishable",
        "adminkey",
        "publickey",
        "authorization",
        "apikey",
        "apitoken",
        "accesstoken",
    ]
    .iter()
    .any(|k| w.contains(k))
}

fn cut(s: &str) -> String {
    if s.len() <= ARGS_TEXT_CAP {
        return s.to_string();
    }
    let mut end = ARGS_TEXT_CAP;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}
