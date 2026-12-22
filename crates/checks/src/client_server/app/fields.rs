//! The fields a request sends and the fields the app reads from its answer.

use std::collections::{BTreeSet, HashSet};

use super::flow::{Act, ANY};
use super::kept::{is_changed, uses_of_made, uses_of_name};
use super::library::Answer;
use super::slot::Slot;
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::{is_function, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::Piece;

/// The keys of the object `at` stands for, and whether those are all.
pub(crate) fn keys(program: &Program<'_>, at: At) -> (BTreeSet<String>, bool) {
    let found = object_fields(program, at);
    (found.names, found.complete)
}

fn object_fields(program: &Program<'_>, at: At) -> Fields {
    let mut fields = Fields::none();
    let mut open = vec![at];
    let mut steps = MAX_USES;
    while let Some(at) = open.pop() {
        if is_changed(program, at, None) {
            fields.complete = false;
        }
        let Value::Code(object) = program.value(at) else {
            fields.complete = false;
            continue;
        };
        if program.kind(object) != "object" {
            fields.complete = false;
            continue;
        }
        let Some(module) = program.module(object.file) else {
            return Fields::not_shown();
        };
        let tree = &module.tree;
        for member in tree.children(object.node) {
            let Some(left) = steps.checked_sub(1) else {
                fields.complete = false;
                return fields;
            };
            steps = left;
            match tree.kind(member) {
                "pair" => match tree.child(member, "key") {
                    Some(key) if !tree.is(key, "computed_property_name") => {
                        fields.add(plain_key(tree.text(key)));
                    }
                    _ => fields.complete = false,
                },
                "shorthand_property_identifier" => fields.add(tree.text(member)),
                "spread_element" => match tree.children(member).next() {
                    Some(from) => open.push(At {
                        file: object.file,
                        node: from,
                    }),
                    None => fields.complete = false,
                },
                _ => fields.complete = false,
            }
        }
    }
    fields
}

/// The fields a body or a query holds.
pub(crate) fn sent(program: &Program<'_>, slot: &Slot<'_>) -> Fields {
    match slot {
        Slot::Absent => Fields::none(),
        Slot::Code(at) => sent_by(program, *at),
        Slot::Param(..) | Slot::Unknown | Slot::Fixed(_) => Fields::not_shown(),
    }
}

/// The names in the query that `at`, a `URLSearchParams` or a name for one, holds.
pub(crate) fn query(program: &Program<'_>, at: At) -> Piece<'static> {
    let found = sent_by(program, at);
    Piece::Query(found.names.into_iter().collect(), found.complete)
}

fn sent_by(program: &Program<'_>, at: At) -> Fields {
    let Value::Code(value) = program.value(at) else {
        return Fields::not_shown();
    };
    let Some(module) = program.module(value.file) else {
        return Fields::not_shown();
    };
    let tree = &module.tree;
    match tree.kind(value.node) {
        "object" => object_fields(program, at),
        "null" | "undefined" => Fields::none(),
        "call_expression" => {
            let stringifies = tree
                .child(value.node, "function")
                .is_some_and(|f| tree.text(f) == "JSON.stringify");
            let arguments = module.arguments(value.node);
            let here = |node| At {
                file: value.file,
                node,
            };
            match arguments.first() {
                Some(first) if stringifies => {
                    let fields = object_fields(program, here(*first));
                    picked(program, fields, arguments.get(1).map(|a| here(*a)))
                }
                _ => Fields::not_shown(),
            }
        }
        "new_expression" => {
            let class = tree
                .child(value.node, "constructor")
                .map_or("", |c| tree.text(c));
            let first = module.arguments(value.node).into_iter().next();
            match (class, first) {
                ("FormData", None) => appended(program, at),
                ("URLSearchParams", None) => appended(program, at),
                ("URLSearchParams", Some(first)) => {
                    let mut fields = object_fields(
                        program,
                        At {
                            file: value.file,
                            node: first,
                        },
                    );
                    fields.extend(&appended(program, at));
                    fields
                }
                _ => Fields::not_shown(),
            }
        }
        _ => Fields::not_shown(),
    }
}

/// What `JSON.stringify(value, only)` writes: a list keeps those names, and a function or a
/// `toJSON` of the value may write any other.
fn picked(program: &Program<'_>, mut fields: Fields, only: Option<At>) -> Fields {
    if fields.names.contains(TO_JSON) {
        return Fields::not_shown();
    }
    let Some(only) = only.map(|at| program.value(at)) else {
        return fields;
    };
    let Value::Code(only) = only else {
        return Fields::not_shown();
    };
    let names = match (program.kind(only), program.module(only.file)) {
        ("null" | "undefined", _) => return fields,
        ("array", Some(module)) => {
            let tree = &module.tree;
            let name = |n| tree.is(n, "string").then(|| plain_key(tree.text(n)));
            tree.children(only.node)
                .map(name)
                .collect::<Option<HashSet<&str>>>()
        }
        _ => None,
    };
    let Some(names) = names else {
        return Fields::not_shown();
    };
    fields.names.retain(|n| names.contains(n.as_str()));
    fields
}

/// The method that decides what `JSON.stringify` writes for an object.
const TO_JSON: &str = "toJSON";

/// The names given to `append` and `set` on the form behind the name at `at`.
fn appended(program: &Program<'_>, at: At) -> Fields {
    let Value::Code(made) = program.value(at) else {
        return Fields::not_shown();
    };
    let mut fields = Fields::none();
    for one in &uses_of_made(program, made).uses {
        match (one.path.as_slice(), one.act) {
            ([], Act::Copied) => {}
            ([_], Act::Called(call)) if one.path == ["append"] || one.path == ["set"] => {
                let first = program.module(call.file).and_then(|module| {
                    let first = module.arguments(call.node).first().copied()?;
                    let tree = &module.tree;
                    tree.is(first, "string")
                        .then(|| plain_key(tree.text(first)))
                });
                match first {
                    Some(name) => fields.add(name),
                    None => fields.complete = false,
                }
            }
            // `form.sort()` and what else a form or a query does leaves the names as they are.
            ([method], Act::Called(_)) if !matches!(*method, "delete" | ANY) => {}
            _ => fields.complete = false,
        }
    }
    fields
}

/// What the app does with an answer.
#[derive(Debug, Clone)]
pub(crate) struct Read {
    pub(crate) fields: Fields,
    /// The function the answer leaves as its result, and what the caller then holds.
    pub(crate) returned: Option<(At, Answer)>,
}

impl Read {
    /// The code does not show what the answer holds by the time the app gets it.
    pub(crate) fn not_shown() -> Self {
        Read {
            fields: Fields::not_shown(),
            returned: None,
        }
    }
}

struct Reads<'p, 's> {
    program: &'p Program<'s>,
    /// The names that hold the response: what `res.ok` is asked about.
    responses: HashSet<(FileId, Scoped<'s>)>,
    /// Keys the app writes to the answer itself: read back, they say nothing about the server.
    /// [`ANY`] when the key is not shown.
    written: HashSet<&'s str>,
    /// The function around the call.
    home: Option<At>,
    fields: Fields,
    returned: Option<(At, Answer)>,
    open: Vec<(At, Answer)>,
    seen: HashSet<(At, Answer)>,
}

/// Follow the answer of the call at `call` through the function it is in.
pub(crate) fn read(program: &Program<'_>, call: At, answer: Answer) -> Read {
    let home = program
        .module(call.file)
        .and_then(|m| m.function_of(call.node))
        .map(|node| At {
            file: call.file,
            node,
        });
    let mut reads = Reads {
        program,
        responses: HashSet::new(),
        written: HashSet::new(),
        home,
        fields: Fields::none(),
        returned: None,
        open: vec![(call, answer)],
        seen: HashSet::new(),
    };
    while let Some((at, answer)) = reads.open.pop() {
        if !reads.seen.insert((at, answer)) {
            continue;
        }
        if reads.seen.len() > MAX_USES {
            reads.fields.complete = false;
            break;
        }
        reads.step(at, answer);
    }
    if reads.written.contains(ANY) {
        return Read::not_shown();
    }
    if !reads.written.is_empty() {
        // Whoever gets the answer next reads what the app wrote to it.
        reads.returned = None;
        reads.lost();
        let written = &reads.written;
        reads.fields.names.retain(|n| !written.contains(n.as_str()));
    }
    Read {
        fields: reads.fields,
        returned: reads.returned,
    }
}

impl<'s> Reads<'_, 's> {
    /// Something the map does not follow: the data may be read there.
    fn lost(&mut self) {
        self.fields.complete = false;
    }

    fn step(&mut self, at: At, answer: Answer) {
        let Some(module) = self.program.module(at.file) else {
            return self.lost();
        };
        let tree = &module.tree;
        let node = at.node;
        let up = tree.parent(node);
        let here = |node| At {
            file: at.file,
            node,
        };
        match tree.kind(up) {
            "await_expression"
            | "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression" => self.open.push((here(up), answer)),
            "variable_declarator" => {
                if let Some(name) = tree.child(up, "name").filter(|n| *n != node) {
                    self.bind(at, name, answer);
                }
            }
            "assignment_expression" => match tree.child(up, "left") {
                Some(left) if left != node && tree.is(left, "identifier") => {
                    self.bind(at, left, answer);
                }
                Some(left) if left == node => {}
                _ => self.lost(),
            },
            "member_expression" => self.member(at, up, answer),
            "subscript_expression" => {
                let key = tree.child(up, "index").filter(|i| tree.is(*i, "string"));
                match (answer, key) {
                    (_, _) if tree.child(up, "object") != Some(node) => self.lost(),
                    (Answer::Parsed, Some(key)) => self.fields.add(plain_key(tree.text(key))),
                    _ => self.lost(),
                }
            }
            "return_statement" => self.leaves(at, answer),
            "arrow_function" if tree.child(up, "body") == Some(node) => self.leaves(at, answer),
            "expression_statement"
            | "unary_expression"
            | "if_statement"
            | "while_statement"
            | "sequence_expression" => {}
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "??" | "||" => self.open.push((here(up), answer)),
                    // `data && <List items={data} />`: the left side is only a question.
                    "&&" if tree.child(up, "right") == Some(node) => {
                        self.open.push((here(up), answer));
                    }
                    _ => {}
                }
            }
            "ternary_expression" if tree.child(up, "condition") != Some(node) => {
                self.open.push((here(up), answer));
            }
            "ternary_expression" => {}
            _ => self.lost(),
        }
    }

    /// The answer is given to the names of `pattern`.
    fn bind(&mut self, at: At, pattern: NodeId, answer: Answer) {
        let Some(module) = self.program.module(at.file) else {
            return self.lost();
        };
        let tree = &module.tree;
        if tree.is(pattern, "identifier") {
            self.follow_name(at, tree.text(pattern), pattern, answer);
            return;
        }
        if !tree.is(pattern, "object_pattern") {
            return self.lost();
        }
        for part in tree.children(pattern).collect::<Vec<_>>() {
            let part = match tree.kind(part) {
                "object_assignment_pattern" => tree.child(part, "left").unwrap_or(part),
                _ => part,
            };
            let (key, value) = match tree.kind(part) {
                "shorthand_property_identifier_pattern" => (tree.text(part), part),
                "pair_pattern" => match (tree.child(part, "key"), tree.child(part, "value")) {
                    (Some(key), Some(value)) => {
                        let value = match tree.kind(value) {
                            "assignment_pattern" => tree.child(value, "left").unwrap_or(value),
                            _ => value,
                        };
                        (plain_key(tree.text(key)), value)
                    }
                    _ => return self.lost(),
                },
                _ => {
                    self.lost();
                    continue;
                }
            };
            match answer {
                Answer::Parsed => self.fields.add(key),
                Answer::Data if key == "data" => {
                    if tree.is(value, "object_pattern") {
                        self.bind(at, value, Answer::Parsed);
                    } else {
                        self.follow_name(at, tree.text(value), value, Answer::Parsed);
                    }
                }
                Answer::Data | Answer::Response => {}
            }
        }
    }

    fn follow_name(&mut self, at: At, name: &str, declared: NodeId, answer: Answer) {
        let Some(module) = self.program.module(at.file) else {
            return self.lost();
        };
        if !module.holds_one_value(declared) {
            // What is read from the name may belong to another answer.
            return self.lost();
        }
        let (uses, all) = module.uses_of(name, declared, MAX_USES);
        if !all {
            self.lost();
        }
        if let Some(key) = module.key_of(module.tree.text(declared), declared) {
            if answer != Answer::Parsed {
                self.responses.insert((at.file, key));
            }
            self.changed_by_the_app(at.file, key, answer);
        }
        for node in uses {
            match self.branch(at, node) {
                Branch::Error => continue,
                Branch::Perhaps => self.lost(),
                Branch::Good => {}
            }
            let up = module.tree.parent(node);
            let assigned = module.tree.is(up, "assignment_expression")
                && module.tree.child(up, "left") == Some(node);
            if !assigned {
                self.open.push((
                    At {
                        file: at.file,
                        node,
                    },
                    answer,
                ));
            }
        }
    }

    /// Remember the keys of the answer the app writes itself.
    fn changed_by_the_app(&mut self, file: FileId, name: Scoped<'s>, answer: Answer) {
        for one in &uses_of_name(self.program, file, name).uses {
            if !matches!(one.act, Act::Written(_)) {
                continue;
            }
            let key = match (answer, one.path.as_slice()) {
                (Answer::Parsed, [key, ..]) | (Answer::Data, ["data", key, ..]) => key,
                (Answer::Data, ["data" | ANY, ..]) => ANY,
                _ => continue,
            };
            self.written.insert(key);
        }
    }

    /// What the conditions around `node` say about the answer that is read there. What is read
    /// from an error is no part of the good answer.
    fn branch(&self, at: At, node: NodeId) -> Branch {
        let Some(module) = self.program.module(at.file) else {
            return Branch::Perhaps;
        };
        let tree = &module.tree;
        let mut found = Branch::Good;
        let mut looked_at = 0;
        let mut inner = node;
        for _ in 0..MAX_SCOPES {
            let outer = tree.parent(inner);
            if outer == inner || is_function(tree.kind(outer)) {
                return found;
            }
            let condition = tree.child(outer, "condition").filter(|c| *c != inner);
            if let (Some(condition), "if_statement" | "ternary_expression") =
                (condition, tree.kind(outer))
            {
                let when = self.asks(module, at.file, condition, MAX_FOLLOW);
                let holds = tree.child(outer, "consequence") == Some(inner);
                found = found.and(if holds { when.0 } else { when.1 });
            }
            if matches!(tree.kind(outer), "statement_block" | "program") {
                // `if (res.ok) { return ...; }`: what follows is about an error.
                for before in tree.children(outer).take_while(|n| *n != inner) {
                    looked_at += 1;
                    if looked_at > MAX_SCOPES {
                        return found.and(Branch::Perhaps);
                    }
                    if tree.is(before, "if_statement")
                        && tree.child(before, "alternative").is_none()
                        && tree
                            .child(before, "consequence")
                            .is_some_and(|c| always_leaves(module, c))
                    {
                        if let Some(condition) = tree.child(before, "condition") {
                            let when = self.asks(module, at.file, condition, MAX_FOLLOW);
                            found = found.and(when.1);
                        }
                    }
                }
            }
            if found == Branch::Error {
                return found;
            }
            inner = outer;
        }
        Branch::Perhaps
    }

    /// What it says about the answer when a condition holds, and when it does not.
    fn asks(
        &self,
        module: &Module<'s>,
        file: FileId,
        condition: NodeId,
        left: usize,
    ) -> (Branch, Branch) {
        let tree = &module.tree;
        let node = module.bare(condition);
        let Some(left) = left.checked_sub(1) else {
            return (Branch::Perhaps, Branch::Perhaps);
        };
        let ask = |node| self.asks(module, file, node, left);
        let of_response = |node: NodeId| {
            tree.is(node, "identifier")
                && module
                    .key_of(tree.text(node), node)
                    .is_some_and(|key| self.responses.contains(&(file, key)))
        };
        // `res.ok` and `res.status` of the response that is read.
        let part = |node: NodeId| {
            let node = module.bare(node);
            let object = tree.child(node, "object").map(|o| module.bare(o));
            let key = tree.child(node, "property").map(|p| tree.text(p));
            object.filter(|o| of_response(*o)).and(key)
        };
        let good = (Branch::Good, Branch::Error);
        let bad = (Branch::Error, Branch::Good);
        match tree.kind(node) {
            "unary_expression" if tree.text(node).starts_with('!') => {
                if let Some(inner) = tree.child(node, "argument") {
                    let (holds, fails) = ask(inner);
                    return (fails, holds);
                }
            }
            "member_expression" if part(node) == Some("ok") => return good,
            "binary_expression" => {
                let sides = (tree.child(node, "left"), tree.child(node, "right"));
                let (Some(one), Some(other)) = sides else {
                    return (Branch::Perhaps, Branch::Perhaps);
                };
                let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "&&" => {
                        let (a, b) = (ask(one), ask(other));
                        return (a.0.and(b.0), a.1.or(b.1));
                    }
                    "||" => {
                        let (a, b) = (ask(one), ask(other));
                        return (a.0.or(b.0), a.1.and(b.1));
                    }
                    _ => {}
                }
                let number = tree.text(module.bare(other)).parse::<u32>().ok();
                let (holds, fails) = match (part(one), operator, number) {
                    (Some("ok"), "===" | "==", _) if tree.text(other) == "true" => good,
                    (Some("ok"), "===" | "==", _) if tree.text(other) == "false" => bad,
                    (Some("ok"), "!==" | "!=", _) if tree.text(other) == "true" => bad,
                    (Some("ok"), "!==" | "!=", _) if tree.text(other) == "false" => good,
                    (Some("status"), "===" | "==", Some(200)) => good,
                    (Some("status"), "!==" | "!=", Some(200)) => bad,
                    (Some("status"), "===" | "==", Some(400..)) => (Branch::Error, Branch::Perhaps),
                    (Some("status"), "!==" | "!=", Some(400..)) => (Branch::Perhaps, Branch::Error),
                    (Some("status"), ">=", Some(300..)) | (Some("status"), ">", Some(299..)) => bad,
                    (Some("status"), "<", Some(300..)) | (Some("status"), "<=", Some(299..)) => {
                        good
                    }
                    // Every good answer has 200 or more.
                    (Some("status"), ">=", Some(..=200)) | (Some("status"), ">", Some(..=199)) => {
                        good
                    }
                    _ => (Branch::Perhaps, Branch::Perhaps),
                };
                if part(one).is_some() {
                    return (holds, fails);
                }
            }
            _ => {}
        }
        // Another question. Only one about the response says that it may be an error.
        if tree.subtree(node).any(of_response) {
            (Branch::Perhaps, Branch::Perhaps)
        } else {
            (Branch::Good, Branch::Good)
        }
    }

    fn member(&mut self, at: At, member: NodeId, answer: Answer) {
        let Some(module) = self.program.module(at.file) else {
            return self.lost();
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        if tree.child(member, "object") != Some(at.node) {
            return self.lost();
        }
        let name = tree.child(member, "property").map_or("", |p| tree.text(p));
        let outer = tree.parent(member);
        let called =
            tree.is(outer, "call_expression") && tree.child(outer, "function") == Some(member);
        if called {
            match name {
                "then" => return self.then(here(outer), answer),
                "catch" | "finally" => return self.open.push((here(outer), answer)),
                _ => {}
            }
        }
        match (answer, name) {
            (Answer::Response, "json") if called => {
                self.open.push((here(outer), Answer::Parsed));
            }
            (Answer::Response, "text" | "blob" | "arrayBuffer" | "body" | "formData" | "clone") => {
                self.lost();
            }
            (Answer::Data, "data") => self.open.push((here(member), Answer::Parsed)),
            (Answer::Response | Answer::Data, _) => {}
            // `orders.map(...)`: a list, whose items are not followed.
            (Answer::Parsed, _) if called => self.lost(),
            (Answer::Parsed, "length") => self.lost(),
            (Answer::Parsed, name) => self.fields.add(name),
        }
    }

    /// `answer.then(handler)`.
    fn then(&mut self, call: At, answer: Answer) {
        let Some(module) = self.program.module(call.file) else {
            return self.lost();
        };
        let Some(handler) = module.arguments(call.node).into_iter().next() else {
            return;
        };
        let handler = module.bare(handler);
        let tree = &module.tree;
        if !is_function(tree.kind(handler)) {
            return self.lost();
        }
        let first = tree.child(handler, "parameter").or_else(|| {
            let list = tree.child(handler, "parameters")?;
            let first = tree.children(list).next()?;
            Some(tree.child(first, "pattern").unwrap_or(first))
        });
        if let Some(pattern) = first {
            let at = At {
                file: call.file,
                node: handler,
            };
            self.bind(at, pattern, answer);
        }
    }

    /// The answer is what a function gives back.
    fn leaves(&mut self, at: At, answer: Answer) {
        let Some(module) = self.program.module(at.file) else {
            return self.lost();
        };
        let tree = &module.tree;
        let up = tree.parent(at.node);
        let function = if tree.is(up, "arrow_function") {
            Some(up)
        } else {
            module.function_of(up)
        };
        let Some(function) = function else {
            return self.lost();
        };
        // The handler of a `then` gives its result to the `then`.
        let list = tree.parent(function);
        let call = tree.parent(list);
        let is_handler = tree.is(list, "arguments")
            && tree.child(call, "function").is_some_and(|f| {
                tree.child(f, "property")
                    .is_some_and(|p| tree.text(p) == "then")
            });
        let function = At {
            file: at.file,
            node: function,
        };
        if is_handler {
            self.open.push((
                At {
                    file: at.file,
                    node: call,
                },
                answer,
            ));
        } else if Some(function) == self.home
            && self.returned.is_none_or(|r| r == (function, answer))
        {
            self.returned = Some((function, answer));
        } else {
            self.lost();
        }
    }
}

/// Which answer is read at one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Branch {
    /// The good one, or either.
    Good,
    /// The code asks something about the response that is not read.
    Perhaps,
    Error,
}

impl Branch {
    /// Both hold.
    fn and(self, other: Branch) -> Branch {
        match (self, other) {
            (Branch::Error, _) | (_, Branch::Error) => Branch::Error,
            (Branch::Perhaps, _) | (_, Branch::Perhaps) => Branch::Perhaps,
            _ => Branch::Good,
        }
    }

    /// One of the two holds.
    fn or(self, other: Branch) -> Branch {
        if self == other {
            self
        } else {
            Branch::Perhaps
        }
    }
}

/// Whether nothing after the statement runs once it has.
fn always_leaves(module: &Module<'_>, statement: NodeId) -> bool {
    let tree = &module.tree;
    let last = if tree.is(statement, "statement_block") {
        tree.children(statement).last()
    } else {
        Some(statement)
    };
    last.is_some_and(|n| {
        matches!(
            tree.kind(n),
            "return_statement" | "throw_statement" | "continue_statement" | "break_statement"
        )
    })
}
