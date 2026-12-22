//! The fields a request sends and the fields the app reads from its answer.

use std::collections::{BTreeSet, HashSet};

use super::kept::{is_changed, may_change};
use super::library::Answer;
use super::slot::Slot;
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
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
            match module.arguments(value.node).first() {
                Some(first) if stringifies => object_fields(
                    program,
                    At {
                        file: value.file,
                        node: *first,
                    },
                ),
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

/// The names given to `append` and `set` on the form behind the name at `at`.
fn appended(program: &Program<'_>, at: At) -> Fields {
    let Some(module) = program.module(at.file) else {
        return Fields::not_shown();
    };
    let tree = &module.tree;
    let name = module.bare(at.node);
    if !matches!(
        tree.kind(name),
        "identifier" | "shorthand_property_identifier"
    ) {
        return Fields::none();
    }
    let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
    let mut fields = Fields::none();
    fields.complete = all;
    for used in uses {
        let member = tree.parent(used);
        let call = tree.parent(member);
        let is_call = tree.is(member, "member_expression") && tree.is(call, "call_expression");
        if !is_call {
            // The declaration itself is no use, and a text of it adds nothing. Anything else may
            // add a name.
            let adds = match tree.kind(member) {
                "variable_declarator" | "template_substitution" | "binary_expression" => false,
                "arguments" => {
                    let index = module.arguments(call).iter().position(|a| *a == used);
                    let call = At {
                        file: at.file,
                        node: call,
                    };
                    index.is_none_or(|index| may_change(program, call, index))
                }
                _ => true,
            };
            fields.complete &= !adds;
            continue;
        }
        let method = tree.child(member, "property").map_or("", |p| tree.text(p));
        if method == "delete" {
            fields.complete = false;
        }
        if !matches!(method, "append" | "set") {
            continue;
        }
        match module.arguments(call).first() {
            Some(first) if tree.is(*first, "string") => {
                fields.add(plain_key(tree.text(*first)));
            }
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
    Read {
        fields: reads.fields,
        returned: reads.returned,
    }
}

impl Reads<'_, '_> {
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
        for node in uses {
            if self.in_error_branch(at, node) {
                continue;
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

    /// Whether `node` lies in the branch of `if (!res.ok)`: what is read there belongs to the
    /// error answer.
    fn in_error_branch(&self, at: At, node: NodeId) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let mut inner = node;
        for _ in 0..MAX_SCOPES {
            let outer = tree.parent(inner);
            if outer == inner || is_function(tree.kind(outer)) {
                return false;
            }
            if tree.is(outer, "if_statement") && tree.child(outer, "consequence") == Some(inner) {
                let condition = tree.child(outer, "condition").map_or("", |c| tree.text(c));
                let failed = (condition.contains('!') && condition.contains(".ok"))
                    || condition.contains(".ok === false")
                    || condition.contains(".status >=")
                    || condition.contains(".status !==");
                if failed {
                    return true;
                }
            }
            inner = outer;
        }
        false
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
