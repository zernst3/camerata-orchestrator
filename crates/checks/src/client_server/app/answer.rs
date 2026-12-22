//! The fields the app reads from an answer.
//!
//! The answer is followed from the call to every place that has it. The list is whole only when
//! each of those places is one of the forms below, when what the code asks about the response is
//! read ([`asked`]), and when nothing else gets the answer. Any other step leaves the list open.

mod asked;
mod known;

use std::collections::HashSet;

use self::asked::Branch;
use self::known::{is_beside, only_compares, Beside};
use super::flow::{Act, ANY};
use super::kept::uses_of_name;
use super::library::Answer;
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_USES;
use crate::client_server::syntax::module::{is_function, Export, Module, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program};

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
    module: &'p Module<'s>,
    call: At,
    /// The function around the call.
    home: Option<NodeId>,
    /// The names that hold the response, and those that hold its data.
    responses: HashSet<Scoped<'s>>,
    data: HashSet<Scoped<'s>>,
    /// Keys the app writes to the answer itself: read back, they say nothing about the server.
    /// [`ANY`] when the key is not shown.
    written: HashSet<&'s str>,
    fields: Fields,
    /// The places a field is read at with no check of the response before, one list a field.
    early: Vec<Vec<NodeId>>,
    returned: Option<(At, Answer)>,
    open: Vec<(NodeId, Answer)>,
    seen: HashSet<(NodeId, Answer)>,
}

/// Follow the answer of the call at `call` through the function it is in.
pub(crate) fn read(program: &Program<'_>, call: At, answer: Answer) -> Read {
    let Some(module) = program.module(call.file) else {
        return Read::not_shown();
    };
    let mut reads = Reads {
        program,
        module,
        call,
        home: module.function_of(call.node),
        responses: HashSet::new(),
        data: HashSet::new(),
        written: HashSet::new(),
        fields: Fields::none(),
        early: Vec::new(),
        returned: None,
        open: vec![(call.node, answer)],
        seen: HashSet::new(),
    };
    while let Some((node, answer)) = reads.open.pop() {
        if !reads.seen.insert((node, answer)) {
            continue;
        }
        if reads.seen.len() > MAX_USES {
            reads.lost();
            break;
        }
        reads.step(node, answer);
    }
    reads.finish()
}

impl<'s> Reads<'_, 's> {
    fn finish(mut self) -> Read {
        if self.written.contains(ANY) {
            return Read::not_shown();
        }
        if self.reads_too_early() {
            self.lost();
        }
        if !self.written.is_empty() {
            // Whoever gets the answer next reads what the app wrote to it.
            self.returned = None;
            self.lost();
            let written = &self.written;
            self.fields.names.retain(|n| !written.contains(n.as_str()));
        }
        Read {
            fields: self.fields,
            returned: self.returned,
        }
    }

    /// Something the map does not follow: the data may be read there.
    fn lost(&mut self) {
        self.fields.complete = false;
    }

    fn step(&mut self, node: NodeId, answer: Answer) {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        let is = |field: &str| tree.child(up, field) == Some(node);
        match tree.kind(up) {
            "await_expression" | "parenthesized_expression" | "non_null_expression" => {
                self.open.push((up, answer));
            }
            "as_expression" | "satisfies_expression" => self.open.push((up, answer)),
            "variable_declarator" => match tree.child(up, "name") {
                Some(name) if name != node => self.bind(name, answer),
                Some(_) => {}
                None => self.lost(),
            },
            "assignment_expression" => match tree.child(up, "left") {
                Some(left) if left != node && tree.is(left, "identifier") => {
                    self.bind(left, answer);
                    self.open.push((up, answer));
                }
                Some(left) if left == node => {}
                _ => self.lost(),
            },
            "member_expression" => self.member(node, up, answer),
            "subscript_expression" => {
                let key = tree.child(up, "index").filter(|i| tree.is(*i, "string"));
                match (answer, key) {
                    (_, _) if !is("object") => self.lost(),
                    (Answer::Parsed, Some(key)) => self.field(up, plain_key(tree.text(key))),
                    _ => self.lost(),
                }
            }
            "return_statement" => self.leaves(node, answer),
            "arrow_function" if is("body") => self.leaves(node, answer),
            // The value is not used, or only looked at.
            "expression_statement"
            | "unary_expression"
            | "if_statement"
            | "while_statement"
            | "do_statement"
            | "switch_statement" => {}
            "sequence_expression" => {
                if tree.children(up).last() == Some(node) {
                    self.open.push((up, answer));
                }
            }
            "binary_expression" => {
                match tree.child(up, "operator").map_or("", |o| tree.text(o)) {
                    "??" | "||" => self.open.push((up, answer)),
                    // `data && <List items={data} />`: the left side is only a question.
                    "&&" if is("right") => self.open.push((up, answer)),
                    "&&" => {}
                    // `"error" in data`: the app doesn't expect it in every answer.
                    "in" if is("right") => self.lost(),
                    operator if only_compares(operator) => {}
                    _ => self.lost(),
                }
            }
            "ternary_expression" if is("condition") => {}
            "ternary_expression" => self.open.push((up, answer)),
            _ => self.lost(),
        }
    }

    /// The answer is given to the names of `pattern`.
    fn bind(&mut self, pattern: NodeId, answer: Answer) {
        let tree = &self.module.tree;
        if tree.is(pattern, "identifier") {
            return self.follow_name(pattern, answer);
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
                    (Some(key), Some(value)) if !tree.is(key, "computed_property_name") => {
                        let value = match tree.kind(value) {
                            "assignment_pattern" => tree.child(value, "left").unwrap_or(value),
                            _ => value,
                        };
                        (plain_key(tree.text(key)), value)
                    }
                    _ => {
                        self.lost();
                        continue;
                    }
                },
                _ => {
                    self.lost();
                    continue;
                }
            };
            match answer {
                Answer::Parsed => self.named_field(key, value),
                Answer::Data if matches!(key, "data" | "_data") => {
                    if tree.is(value, "shorthand_property_identifier_pattern") {
                        self.follow_name(value, Answer::Parsed);
                    } else {
                        self.bind(value, Answer::Parsed);
                    }
                }
                Answer::Data | Answer::Response => match is_beside(answer, key) {
                    Beside::Nothing => {}
                    Beside::Question => self.asked_by_name(value),
                    Beside::AsksAgain | Beside::Sends
                        if tree.is(value, "shorthand_property_identifier_pattern")
                            || tree.is(value, "identifier") =>
                    {
                        for node in self.uses(value) {
                            self.asks_the_server(node, key);
                        }
                    }
                    Beside::AsksAgain | Beside::Sends => self.lost(),
                    Beside::NotKnown => self.lost(),
                },
            }
        }
    }

    /// The uses of the name declared or given at `declared`, its declaration left out. The list
    /// is open when the name may stand for something else or be read where the map does not look.
    fn uses(&mut self, declared: NodeId) -> Vec<NodeId> {
        let module = self.module;
        let tree = &module.tree;
        let name = tree.text(declared);
        if !module.holds_one_value(declared) {
            // What is read from the name may belong to another answer.
            self.lost();
            return Vec::new();
        }
        let (mut uses, all) = module.uses_of(name, declared, MAX_USES);
        let is_exported = module.is_top_level(name, declared)
            && module
                .exports
                .values()
                .any(|e| matches!(e, Export::Local(local) if *local == name));
        if !all || is_exported {
            self.lost();
        }
        uses.retain(|node| {
            let up = tree.parent(*node);
            !(tree.is(up, "assignment_expression") && tree.child(up, "left") == Some(*node))
        });
        uses
    }

    fn follow_name(&mut self, declared: NodeId, answer: Answer) {
        let module = self.module;
        let uses = self.uses(declared);
        if let Some(key) = module.key_of(module.tree.text(declared), declared) {
            if answer == Answer::Parsed {
                self.data.insert(key);
            } else {
                self.responses.insert(key);
            }
            self.changed_by_the_app(key, answer);
        }
        for node in uses {
            match self.branch(node, self.key_read_at(node)) {
                Branch::Error => continue,
                // A question about the response is no read, wherever it is asked.
                Branch::Perhaps if answer != Answer::Parsed && self.is_only_asked(node, answer) => {
                }
                Branch::Perhaps => self.lost(),
                Branch::Good => {}
            }
            self.open.push((node, answer));
        }
    }

    fn is_only_asked(&self, response: NodeId, answer: Answer) -> bool {
        self.key_read_at(response)
            .is_some_and(|key| is_beside(answer, key) != Beside::NotKnown)
    }

    /// The field `key` is given to the names of `pattern`: what counts is where those are used.
    /// `const { items, message } = data; if (!res.ok) throw new Error(message);`
    fn named_field(&mut self, key: &'s str, pattern: NodeId) {
        let tree = &self.module.tree;
        let names: Vec<NodeId> = tree
            .subtree(pattern)
            .filter(|n| {
                matches!(
                    tree.kind(*n),
                    "identifier" | "shorthand_property_identifier_pattern"
                )
            })
            .take(MAX_USES)
            .collect();
        let mut found: Option<Branch> = None;
        let mut early = Vec::new();
        let mut is_known = false;
        for name in names {
            for node in self.uses(name) {
                let (one, checked) = self.judged(node, Some(key));
                if one == Branch::Good {
                    is_known |= checked;
                    early.push(node);
                }
                found = Some(match found {
                    // Read from the good answer once is read from it.
                    Some(Branch::Good) => Branch::Good,
                    Some(before) if one != Branch::Good => before.or(one),
                    _ => one,
                });
            }
        }
        match found {
            Some(Branch::Error) => return,
            Some(Branch::Perhaps) => self.lost(),
            Some(Branch::Good) if is_known => {}
            Some(Branch::Good) => self.early.push(early),
            None => self.early.push(vec![pattern]),
        }
        self.fields.add(key);
    }

    /// The field `key` is read at `place`.
    fn field(&mut self, place: NodeId, key: &'s str) {
        let tree = &self.module.tree;
        let mut value = place;
        // `const text = data.message || "Something went wrong";` and other texts made of it.
        while matches!(
            tree.kind(tree.parent(value)),
            "parenthesized_expression"
                | "non_null_expression"
                | "as_expression"
                | "satisfies_expression"
                | "member_expression"
                | "binary_expression"
                | "ternary_expression"
                | "template_substitution"
                | "template_string"
        ) {
            value = tree.parent(value);
        }
        let up = tree.parent(value);
        let name = tree
            .child(up, "name")
            .filter(|n| tree.is(up, "variable_declarator") && *n != value);
        match name {
            Some(name) => self.named_field(key, name),
            None => {
                if !self.judged(place, Some(key)).1 {
                    self.early.push(vec![place]);
                }
                self.fields.add(key);
            }
        }
    }

    /// Remember the keys of the answer the app writes itself.
    fn changed_by_the_app(&mut self, name: Scoped<'s>, answer: Answer) {
        for one in &uses_of_name(self.program, self.call.file, name).uses {
            if !matches!(one.act, Act::Written(_)) {
                continue;
            }
            let key = match (answer, one.path.as_slice()) {
                (Answer::Parsed, [key, ..]) | (Answer::Data, ["data", key, ..]) => key,
                (Answer::Data, [key, ..]) if is_beside(answer, key) == Beside::Nothing => continue,
                // Another part of the response is what the app made of it.
                _ => ANY,
            };
            self.written.insert(key);
        }
    }

    fn member(&mut self, node: NodeId, member: NodeId, answer: Answer) {
        let module = self.module;
        let tree = &module.tree;
        if tree.child(member, "object") != Some(node) {
            return self.lost();
        }
        let name = tree.child(member, "property").map_or("", |p| tree.text(p));
        let outer = tree.parent(member);
        let called =
            tree.is(outer, "call_expression") && tree.child(outer, "function") == Some(member);
        if called {
            match name {
                "then" => return self.then(outer, answer),
                "catch" | "finally" => return self.open.push((outer, answer)),
                _ => {}
            }
        }
        match (answer, name) {
            (Answer::Response, "json") if called => self.open.push((outer, Answer::Parsed)),
            (Answer::Data, "data" | "_data") => self.open.push((member, Answer::Parsed)),
            (Answer::Response | Answer::Data, _) => match is_beside(answer, name) {
                Beside::Nothing => {}
                Beside::Question if self.stays_a_question(member) => {}
                Beside::AsksAgain | Beside::Sends => self.asks_the_server(member, name),
                Beside::Question | Beside::NotKnown => self.lost(),
            },
            // `orders.map(...)`: a list, whose items are not followed.
            (Answer::Parsed, _) if called => self.lost(),
            (Answer::Parsed, "length") => self.lost(),
            (Answer::Parsed, name) => self.field(member, name),
        }
    }

    /// `mutate()` and `trigger(values)` of SWR, with the method at `node`.
    fn asks_the_server(&mut self, node: NodeId, name: &str) {
        let module = self.module;
        let tree = &module.tree;
        let mut call = tree.parent(node);
        if !tree.is(call, "call_expression") || tree.child(call, "function") != Some(node) {
            return self.lost();
        }
        match (name, module.arguments(call).len()) {
            // The new answer comes back, too, and is data that is kept already.
            ("mutate", 0) => {
                while tree.is(tree.parent(call), "await_expression") {
                    call = tree.parent(call);
                }
                let up = tree.parent(call);
                let is_dropped = tree.is(up, "expression_statement")
                    || (tree.is(up, "arrow_function")
                        && tree.is(tree.parent(up), "jsx_expression"));
                if !is_dropped {
                    self.lost();
                }
            }
            ("trigger", 0 | 1) => self.open.push((call, Answer::Parsed)),
            _ => self.lost(),
        }
    }

    /// `answer.then(handler)`.
    fn then(&mut self, call: NodeId, answer: Answer) {
        let module = self.module;
        let tree = &module.tree;
        let handler = module.arguments(call).first().map(|h| module.bare(*h));
        let Some(handler) = handler.filter(|h| {
            // `then()` and `then(null, onError)` give the same answer on.
            !matches!(tree.kind(*h), "null" | "undefined")
        }) else {
            return self.open.push((call, answer));
        };
        if !is_function(tree.kind(handler)) {
            return self.lost();
        }
        let first = tree.child(handler, "parameter").or_else(|| {
            let list = tree.child(handler, "parameters")?;
            let first = tree.children(list).next()?;
            Some(tree.child(first, "pattern").unwrap_or(first))
        });
        match first {
            Some(pattern) => self.bind(pattern, answer),
            None => {
                let takes_all = tree
                    .subtree(handler)
                    .any(|n| tree.is(n, "identifier") && tree.text(n) == "arguments");
                if takes_all {
                    self.lost();
                }
            }
        }
    }

    /// The answer is what a function gives back.
    fn leaves(&mut self, node: NodeId, answer: Answer) {
        let module = self.module;
        let tree = &module.tree;
        let up = tree.parent(node);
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
        let given = (
            At {
                file: self.call.file,
                node: function,
            },
            answer,
        );
        if is_handler {
            self.open.push((call, answer));
        } else if Some(function) == self.home && self.returned.is_none_or(|r| r == given) {
            self.returned = Some(given);
        } else {
            self.lost();
        }
    }
}
