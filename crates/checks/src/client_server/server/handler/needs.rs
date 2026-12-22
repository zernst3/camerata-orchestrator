//! The fields a handler refuses a request without.
//!
//! A field counts only when every request without it is refused: the question stands on its own,
//! in a statement every request gets to, before anything gave the field another value. A field
//! that is asked for in any other way is left out, and the list says that it may hold more.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::schema::required_by;
use crate::client_server::app::flow::{uses, Act, Reach, Start, ANY};
use crate::client_server::app::kept::only_reads;
use crate::client_server::app::request::member_call;
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES, MAX_USES};
use crate::client_server::server::exits::{Exits, Refusal};
use crate::client_server::server::guard::Asked;
use crate::client_server::server::middleware::front::{
    leaves_requests_alone, part_of_request, uses_of_parameter, PartOfRequest,
};
use crate::client_server::server::reply::Style;
use crate::client_server::syntax::module::{is_function, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

const REACH: Reach = Reach {
    everywhere: false,
    copies: false,
    steps: MAX_USES,
};

type Names = BTreeSet<String>;

pub(super) fn needed(program: &Program<'_>, function: At, style: Style) -> Fields {
    let Some(module) = program.module(function.file) else {
        return Fields::not_shown();
    };
    let mut body = Body {
        program,
        module,
        function,
        style,
        whole: Vec::new(),
        single: HashMap::new(),
        checked: HashMap::new(),
        made_of_body: HashSet::new(),
        written: Vec::new(),
        fields: Fields::none(),
    };
    body.read_names();
    body.read_uses();
    body.read_changes();
    let Some(block) = module.tree.child(function.node, "body") else {
        return body.fields;
    };
    if module.tree.is(block, "statement_block") {
        body.in_order(
            block,
            &mut Exits::new(program, function, style, Refusal::OfRequest),
        );
    } else {
        body.schemas_in(block);
    }
    body.fields
}

struct Body<'p, 's> {
    program: &'p Program<'s>,
    module: &'p Module<'s>,
    function: At,
    style: Style,
    /// The names that hold the body whole.
    whole: Vec<Scoped<'s>>,
    /// The names that hold one field, each with the field.
    single: HashMap<Scoped<'s>, &'s str>,
    /// `const result = schema.safeParse(body)`.
    checked: HashMap<Scoped<'s>, At>,
    /// Every other name that is made of the body.
    made_of_body: HashSet<Scoped<'s>>,
    /// Where a field, or any field (`None`), may have got another value.
    written: Vec<(usize, Option<&'s str>)>,
    fields: Fields,
}

impl<'s> Body<'_, 's> {
    fn at(&self, node: NodeId) -> At {
        At {
            file: self.function.file,
            node,
        }
    }

    fn start(&self, node: NodeId) -> usize {
        self.module.tree.span(node).0
    }

    /// Whether `node` is the parsed body of the request: `req.body`, `await request.json()`,
    /// `c.req.valid("json")`, or a name for it.
    fn is_body(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        let of_request = |at: At, path: &[&str]| self.is_of_request(at, path);
        match tree.kind(node) {
            "identifier" => {
                self.module
                    .key_of(tree.text(node), node)
                    .is_some_and(|key| self.whole.contains(&key))
                    || (matches!(self.style, Style::Express | Style::Fastify)
                        && of_request(self.at(node), &["body"]))
            }
            // By its own key: a body that is written to has no one value any more.
            "member_expression" => {
                let of_body = tree
                    .child(node, "property")
                    .is_some_and(|p| tree.text(p) == "body");
                matches!(self.style, Style::Express | Style::Fastify)
                    && (of_request(self.at(node), &["body"])
                        || of_body
                            && tree
                                .child(node, "object")
                                .is_some_and(|o| of_request(self.at(o), &[])))
            }
            "call_expression" => {
                let Some((object, member)) = member_call(self.program, self.at(node)) else {
                    return false;
                };
                let arguments = self.module.arguments(node);
                match self.style {
                    Style::Web => {
                        member == "json" && arguments.is_empty() && of_request(object, &[])
                    }
                    Style::Hono => {
                        let is_read = matches!(member, "json" | "parseBody") || {
                            member == "valid"
                                && arguments.first().is_some_and(|a| {
                                    matches!(plain_key(tree.text(*a)), "json" | "form")
                                })
                        };
                        is_read && of_request(object, &["req"])
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn is_of_request(&self, at: At, path: &[&str]) -> bool {
        matches!(self.program.value(at), Value::Param(file, p)
            if file == self.function.file && p.function == self.function.node
                && p.index == 0 && p.path == path)
    }

    /// Follow the request and the body to every place that has them: whatever is written there,
    /// or goes to code that is not read, may fill in a field that is asked for later.
    fn read_changes(&mut self) {
        let program = self.program;
        let mut starts = vec![Start::Param(self.function, 0)];
        // `const body = await request.json()` and `c.req.valid("json")`.
        let tree = &self.module.tree;
        starts.extend(
            tree.subtree(self.function.node)
                .filter(|n| tree.is(*n, "call_expression") && self.is_body(*n))
                .take(MAX_FOLLOW)
                .map(|n| Start::Made(self.at(n))),
        );
        for start in starts {
            let of_request = matches!(start, Start::Param(..));
            let found = match start {
                Start::Made(at) => {
                    program.walked_once(at, "body", || uses(program, &[start], REACH))
                }
                _ => uses_of_parameter(program, self.function, 0),
            };
            for one in &found.uses {
                // `req.setDefaults(...)`: a function that is not the framework's.
                if let (true, [name] | ["req", name], Act::Called(call)) =
                    (of_request, one.path.as_slice(), one.act)
                {
                    if part_of_request(name) == PartOfRequest::Own {
                        self.changed_at(&[], Act::Written(Some(call)), true);
                    }
                    continue;
                }
                let inside = match (of_request, self.style, one.path.as_slice()) {
                    (false, _, path) => Some(path),
                    (true, Style::Express | Style::Fastify, ["body", path @ ..]) => Some(path),
                    // The whole request.
                    (true, _, [] | [ANY, ..]) => Some(&[] as &[&str]),
                    (true, Style::Hono, ["req"]) => Some(&[] as &[&str]),
                    _ => None,
                };
                let Some(inside) = inside else { continue };
                self.changed_at(inside, one.act, of_request && one.path.is_empty());
            }
        }
    }

    fn changed_at(&mut self, path: &[&'s str], act: Act, is_request: bool) {
        let field = path.first().copied().filter(|key| *key != ANY);
        let at = match act {
            // A name that is given something else changes no body.
            Act::Copied | Act::Replaced(_) => return,
            Act::Written(at) => at,
            // The value of one field goes somewhere: the field is there or not all the same.
            Act::Called(_) | Act::Leaves(_) if field.is_some() && path.len() > 1 => return,
            Act::Leaves(_) if field.is_some() => return,
            Act::Called(call) => {
                let known = path.last().is_none_or(|m| only_reads(m)) || is_request;
                if known {
                    return;
                }
                Some(call)
            }
            Act::Leaves(call) => {
                if call.is_some_and(|c| leaves_requests_alone(self.program, c)) {
                    return;
                }
                call
            }
        };
        let field = field.filter(|_| matches!(act, Act::Written(_)));
        // In a function of its own, or where the place is not shown, it may run before anything.
        let place = at
            .filter(|at| {
                at.file == self.function.file
                    && self.module.function_of(at.node) == Some(self.function.node)
            })
            .map_or(0, |at| self.start(at.node));
        self.written.push((place, field));
    }

    fn read_names(&mut self) {
        let tree = &self.module.tree;
        let declared: Vec<(NodeId, NodeId)> = tree
            .subtree(self.function.node)
            .filter(|n| tree.is(*n, "variable_declarator"))
            .filter_map(|n| Some((tree.child(n, "name")?, tree.child(n, "value")?)))
            .collect();
        for (name, value) in declared {
            if self.is_body(value) {
                if tree.is(name, "identifier") {
                    self.whole.extend(self.module.key_of(tree.text(name), name));
                } else {
                    self.taken_out(name);
                }
                continue;
            }
            let is_part = tree.subtree(value).any(|n| self.is_body(n));
            if is_part || self.is_made_of_body(self.module.bare(value)) {
                let names: Vec<_> = tree
                    .subtree(name)
                    .filter_map(|n| self.module.key_of(tree.text(n), n))
                    .collect();
                self.made_of_body.extend(names);
            }
            // `const email = body.email`.
            let value = self.module.bare(value);
            if tree.is(value, "member_expression") && tree.is(name, "identifier") {
                let key = tree.child(value, "property").map(|p| tree.text(p));
                if let (Some(object), Some(key)) = (tree.child(value, "object"), key) {
                    if self.is_body(object) {
                        let name = self.module.key_of(tree.text(name), name);
                        self.single.extend(name.map(|name| (name, key)));
                    }
                }
            }
            if let Some((schema, "safeParse" | "safeParseAsync")) =
                member_call(self.program, self.at(value))
            {
                let first = self.module.arguments(value).first().copied();
                if first.is_some_and(|a| self.is_body(a)) && tree.is(name, "identifier") {
                    let name = self.module.key_of(tree.text(name), name);
                    self.checked.extend(name.map(|name| (name, schema)));
                }
            }
        }
    }

    /// `const { a, b: other, c = 1, ...rest } = body`.
    fn taken_out(&mut self, pattern: NodeId) {
        let tree = &self.module.tree;
        for part in tree.children(pattern) {
            let taken = match tree.kind(part) {
                "shorthand_property_identifier_pattern" => Some((part, tree.text(part))),
                "pair_pattern" => match (tree.child(part, "key"), tree.child(part, "value")) {
                    (Some(key), Some(value)) if tree.is(value, "identifier") => {
                        Some((value, plain_key(tree.text(key))))
                    }
                    _ => None,
                },
                // One with a default of its own is never missing.
                "object_assignment_pattern" => continue,
                _ => None,
            };
            match taken.and_then(|(n, key)| Some((self.module.key_of(tree.text(n), n)?, key))) {
                Some((name, key)) => {
                    self.single.insert(name, key);
                }
                None => self.fields.complete = false,
            }
        }
    }

    /// The field an expression reads.
    fn field(&self, node: NodeId) -> Option<&'s str> {
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        match tree.kind(node) {
            "identifier" => {
                let name = self.module.key_of(tree.text(node), node)?;
                self.single.get(&name).copied()
            }
            "member_expression" => {
                let object = tree.child(node, "object")?;
                let key = tree.child(node, "property")?;
                self.is_body(object).then(|| tree.text(key))
            }
            "subscript_expression" => {
                let object = tree.child(node, "object")?;
                let key = tree.child(node, "index")?;
                (self.is_body(object) && tree.is(key, "string")).then(|| plain_key(tree.text(key)))
            }
            _ => None,
        }
    }

    /// Where the body or a field of it is written to or handed to other code.
    fn read_uses(&mut self) {
        let tree = &self.module.tree;
        let mut left = MAX_USES;
        for node in tree.subtree(self.function.node) {
            let target = match tree.kind(node) {
                "assignment_expression" | "augmented_assignment_expression" => {
                    tree.child(node, "left")
                }
                "update_expression" => tree.child(node, "argument"),
                "unary_expression" if tree.text(node).starts_with("delete") => {
                    tree.child(node, "argument")
                }
                "call_expression" | "new_expression" => {
                    self.handed_on(node);
                    continue;
                }
                "spread_element" => {
                    let inner = tree.children(node).next();
                    if inner.is_some_and(|i| self.is_body(i)) {
                        self.fields.complete = false;
                    }
                    continue;
                }
                _ => continue,
            };
            let Some(target) = target else { continue };
            left = left.saturating_sub(1);
            if let Some(field) = self.field(target) {
                self.written.push((self.start(node), Some(field)));
            } else if left == 0 || self.is_body(target) || self.is_inside_body(target) {
                self.written.push((self.start(node), None));
            }
        }
    }

    /// `body.a.b` and `body[key]`.
    fn is_inside_body(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut node = self.module.bare(node);
        for _ in 0..MAX_SCOPES {
            let Some(object) = tree.child(node, "object") else {
                return matches!(tree.kind(node), "object_pattern" | "array_pattern")
                    && tree.subtree(node).any(|n| self.field(n).is_some());
            };
            node = self.module.bare(object);
            if self.is_body(node) {
                return true;
            }
        }
        true
    }

    fn handed_on(&mut self, call: NodeId) {
        let arguments = self.module.arguments(call);
        if !arguments.iter().any(|a| self.is_body(*a)) {
            return;
        }
        let member = member_call(self.program, self.at(call)).map(|(_, m)| m);
        if matches!(
            member,
            Some("parse" | "safeParse" | "parseAsync" | "safeParseAsync")
        ) {
            return;
        }
        // `log(body)`, `save(body)`: what it needs is not shown, and it may fill in what is
        // missing.
        self.fields.complete = false;
        let called = self
            .module
            .tree
            .child(call, "function")
            .map_or("", |f| self.module.tree.text(f));
        if !called.starts_with("console.") && !called.starts_with("JSON.") {
            self.written.push((self.start(call), None));
        }
    }

    /// The statements every request gets to, in their order. False when one of them may be the
    /// last for a request that is not refused.
    fn in_order(&mut self, block: NodeId, exits: &mut Exits<'_, '_>) -> bool {
        let tree = &self.module.tree;
        let mut statements = tree.children(block).peekable();
        while let Some(statement) = statements.next() {
            if !self.one_in_order(statement, exits) {
                // What comes after may ask for more.
                self.fields.complete &= statements.peek().is_none();
                return false;
            }
        }
        true
    }

    fn one_in_order(&mut self, statement: NodeId, exits: &mut Exits<'_, '_>) -> bool {
        let tree = &self.module.tree;
        let mut refuses = |node| exits.of_statement(node, Asked::all(), true);
        match tree.kind(statement) {
            "statement_block" => self.in_order(statement, exits),
            "try_statement" => {
                let handler = tree
                    .child(statement, "handler")
                    .and_then(|h| tree.child(h, "body"));
                if !handler.is_none_or(|h| refuses(h).only_refuse()) {
                    // What is wrong with the request may be put right there.
                    self.fields.complete = false;
                    return false;
                }
                let answered = !refuses(statement).answered.is_none();
                let goes_on = tree
                    .child(statement, "body")
                    .is_some_and(|body| self.in_order(body, exits));
                goes_on && !answered
            }
            "if_statement" => {
                let refused = tree
                    .child(statement, "consequence")
                    .is_some_and(|b| refuses(b).only_refuse());
                let answered = !refuses(statement).answered.is_none();
                if let (true, Some(condition)) = (refused, tree.child(statement, "condition")) {
                    let (names, whole) = self.sure(condition, true, MAX_SCOPES);
                    for name in names {
                        self.need(&name, statement);
                    }
                    self.fields.complete &= whole;
                }
                if answered {
                    self.fields.complete = false;
                }
                !answered
            }
            kind if is_function(kind) => true,
            "return_statement" => {
                self.schemas_in(statement);
                false
            }
            _ => {
                let answered = !refuses(statement).answered.is_none();
                self.schemas_in(statement);
                !answered
            }
        }
    }

    fn need(&mut self, name: &str, at: NodeId) {
        let here = self.start(at);
        let is_filled = self
            .written
            .iter()
            .any(|(place, field)| *place < here && field.is_none_or(|f| f == name));
        if is_filled {
            self.fields.complete = false;
        } else {
            self.fields.add(name);
        }
    }

    /// `schema.parse(body)` in a statement every request gets to.
    fn schemas_in(&mut self, statement: NodeId) {
        let tree = &self.module.tree;
        let calls: Vec<NodeId> = tree
            .subtree_without(statement, |kind| {
                is_function(kind)
                    || matches!(
                        kind,
                        "ternary_expression"
                            | "binary_expression"
                            | "for_statement"
                            | "for_in_statement"
                            | "while_statement"
                            | "switch_statement"
                    )
            })
            .filter(|n| tree.is(*n, "call_expression"))
            .collect();
        for call in calls {
            let Some((schema, "parse" | "parseAsync")) = member_call(self.program, self.at(call))
            else {
                continue;
            };
            let first = self.module.arguments(call).first().copied();
            if first.is_some_and(|a| self.is_body(a)) {
                self.need_all_of(schema, call);
            }
        }
    }

    fn need_all_of(&mut self, schema: At, at: NodeId) {
        let required = required_by(self.program, schema);
        for name in &required.names {
            self.need(name, at);
        }
        self.fields.complete &= required.complete;
    }

    /// The fields without which a condition is `is` for sure, and whether it asks for nothing
    /// else of the body.
    fn sure(&mut self, node: NodeId, is: bool, left: usize) -> (Names, bool) {
        let Some(left) = left.checked_sub(1) else {
            return (Names::new(), false);
        };
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        let side = |field: &str| tree.child(node, field);
        let one = |name: &str| (Names::from([name.to_string()]), true);
        if let Some(name) = self.field(node) {
            return if is { (Names::new(), false) } else { one(name) };
        }
        let operator = side("operator").map_or("", |o| tree.text(o));
        match (tree.kind(node), operator) {
            ("unary_expression", "!") => match side("argument") {
                Some(inner) => {
                    if let Some(schema) = self.result_of(inner, "success") {
                        if is {
                            self.need_all_of(schema, node);
                            return (Names::new(), true);
                        }
                    }
                    self.sure(inner, !is, left)
                }
                None => (Names::new(), false),
            },
            ("binary_expression", "&&" | "||") => {
                let (Some(a), Some(b)) = (side("left"), side("right")) else {
                    return (Names::new(), false);
                };
                // `a || b` is true when one of them is, `a && b` false when one of them is.
                let one_is_enough = (operator == "||") == is;
                if !one_is_enough && self.asks_result(node) {
                    return (Names::new(), false);
                }
                let (a, b) = (self.sure(a, is, left), self.sure(b, is, left));
                if one_is_enough {
                    (&a.0 | &b.0, a.1 && b.1)
                } else {
                    let both = &a.0 & &b.0;
                    let whole = a.0 == b.0 && a.1 && b.1;
                    (both, whole)
                }
            }
            // `email === undefined`, `email == null`.
            ("binary_expression", "===" | "==") if is => {
                let (Some(a), Some(b)) = (side("left"), side("right")) else {
                    return (Names::new(), false);
                };
                let is_nothing = match tree.text(self.module.bare(b)) {
                    "undefined" => true,
                    "null" => operator == "==",
                    _ => false,
                };
                match self.field(a) {
                    Some(name) if is_nothing => one(name),
                    _ => (Names::new(), !self.asks_body(node)),
                }
            }
            // `typeof email !== "string"`.
            ("binary_expression", "!==" | "!=") if is => {
                let (Some(a), Some(b)) = (side("left"), side("right")) else {
                    return (Names::new(), false);
                };
                let a = self.module.bare(a);
                let asked = tree
                    .child(a, "argument")
                    .filter(|_| tree.text(a).starts_with("typeof"))
                    .and_then(|inner| self.field(inner));
                let other = tree.is(b, "string") && plain_key(tree.text(b)) != "undefined";
                match asked {
                    Some(name) if other => one(name),
                    _ => (Names::new(), !self.asks_body(node)),
                }
            }
            // `!Array.isArray(items)`.
            ("call_expression", _) if !is => {
                let is_list = side("function").is_some_and(|f| tree.text(f) == "Array.isArray");
                let first = self.module.arguments(node).first().copied();
                match first.and_then(|a| self.field(a)) {
                    Some(name) if is_list => one(name),
                    _ => (Names::new(), !self.asks_body(node)),
                }
            }
            _ => {
                if let Some(schema) = self.result_of(node, "error").filter(|_| is) {
                    self.need_all_of(schema, node);
                    return (Names::new(), true);
                }
                (Names::new(), !self.asks_body(node))
            }
        }
    }

    /// The schema behind `result.success`, where `result` is what `safeParse` gave.
    fn result_of(&self, node: NodeId, key: &str) -> Option<At> {
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        let object = tree.child(node, "object")?;
        if tree.text(tree.child(node, "property")?) != key {
            return None;
        }
        let name = self.module.key_of(tree.text(object), object)?;
        self.checked.get(&name).copied()
    }

    /// Whether a name stands for something that was made of the body: `const n = body.a.b;`.
    fn is_made_of_body(&self, node: NodeId) -> bool {
        self.module.tree.is(node, "identifier")
            && self
                .module
                .key_of(self.module.tree.text(node), node)
                .is_some_and(|key| self.made_of_body.contains(&key))
    }

    fn asks_result(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        tree.subtree(node)
            .any(|n| self.result_of(n, "success").is_some() || self.result_of(n, "error").is_some())
    }

    fn asks_body(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        tree.subtree(node).any(|n| {
            self.field(n).is_some()
                || self.is_body(n)
                || self.result_of(n, "success").is_some()
                || self.is_made_of_body(n)
        })
    }
}
