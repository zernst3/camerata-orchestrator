//! What the code asks about a response before it reads from it. A field that is read from an
//! error is no field of the good answer, so each condition between the call and the read counts.
//!
//! A condition is one of three things: a question about the response that is read (`res.ok`,
//! `status >= 400`), code that has nothing to do with the response, shown by every name in it, or
//! something else. Then the read is [`Branch::Perhaps`] and the list of fields is open.

mod about;
mod early;

use super::Reads;
use crate::client_server::app::kept::only_reads;
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES, MAX_USES};
use crate::client_server::syntax::module::{is_class, is_function, Binding};
use crate::client_server::syntax::tree::NodeId;

/// Which answer is read at one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Branch {
    /// The good one, or either.
    Good,
    /// The code asks something that may be about the response and is not read.
    Perhaps,
    Error,
}

/// What a condition says when it holds, and when it does not.
type When = (Branch, Branch);

const EITHER: When = (Branch::Good, Branch::Good);
const UNSURE: When = (Branch::Perhaps, Branch::Perhaps);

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
    pub(super) fn or(self, other: Branch) -> Branch {
        if self == other {
            self
        } else {
            Branch::Perhaps
        }
    }
}

/// A reader of conditions, with what is left of the work it may do.
struct Asking<'r, 'p, 's> {
    reads: &'r Reads<'p, 's>,
    /// The field that is read behind the condition.
    field: Option<&'s str>,
    /// A condition was passed that only a good answer passes.
    checked: bool,
    steps: usize,
}

impl<'s> Reads<'_, 's> {
    /// What the conditions between the call and `node` say about the answer that is read there.
    pub(super) fn branch(&self, node: NodeId, field: Option<&'s str>) -> Branch {
        self.judged(node, field).0
    }

    /// The same, and whether a condition that only the good answer passes stands before `node`.
    pub(super) fn judged(&self, node: NodeId, field: Option<&'s str>) -> (Branch, bool) {
        let mut asking = Asking {
            reads: self,
            field,
            checked: false,
            steps: MAX_USES,
        };
        (asking.at(node, MAX_FOLLOW), asking.checked)
    }

    /// The field of the data that is read where the data is at `node`.
    pub(super) fn key_read_at(&self, node: NodeId) -> Option<&'s str> {
        let tree = &self.module.tree;
        let mut node = node;
        for _ in 0..MAX_FOLLOW {
            let up = tree.parent(node);
            match tree.kind(up) {
                "parenthesized_expression" | "non_null_expression" | "as_expression" => node = up,
                "member_expression" if tree.child(up, "object") == Some(node) => {
                    return tree.child(up, "property").map(|p| tree.text(p));
                }
                _ => return None,
            }
        }
        None
    }

    /// Whether the call lies inside `node`: what stands around both says nothing about the answer.
    fn holds_the_call(&self, node: NodeId) -> bool {
        let (start, end) = self.module.tree.span(node);
        let (from, to) = self.module.tree.span(self.call.node);
        start <= from && to <= end
    }

    /// A name for a part of the response: every use of it has to be a question that is read.
    pub(super) fn asked_by_name(&mut self, pattern: NodeId) {
        let tree = &self.module.tree;
        if !matches!(
            tree.kind(pattern),
            "identifier" | "shorthand_property_identifier_pattern"
        ) {
            return self.lost();
        }
        for node in self.uses(pattern) {
            if self.branch(node, None) != Branch::Error && !self.stays_a_question(node) {
                self.lost();
            }
        }
    }

    /// Whether what the response says at `node` goes nowhere but into a condition, a name that is
    /// looked up from its conditions, or a text that is shown. Anywhere else it may come back as
    /// a question that is not known to be one.
    pub(super) fn stays_a_question(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut node = node;
        for _ in 0..MAX_SCOPES {
            let up = tree.parent(node);
            let is = |field: &str| tree.child(up, field) == Some(node);
            match tree.kind(up) {
                "parenthesized_expression"
                | "non_null_expression"
                | "as_expression"
                | "satisfies_expression"
                | "await_expression"
                | "unary_expression"
                | "binary_expression"
                | "sequence_expression"
                | "template_substitution"
                | "template_string"
                // `return { failed: error }`: a name for the object is looked up as well.
                | "pair"
                | "object"
                | "array" => {}
                "ternary_expression" if is("condition") => return true,
                "ternary_expression" => {}
                "member_expression" | "subscript_expression" if is("object") => {}
                "call_expression" if is("function") => {}
                "arguments" => {
                    let call = tree.parent(up);
                    let called = tree.child(call, "function").map_or("", |f| tree.text(f));
                    if called.starts_with("console.") {
                        return true;
                    }
                    let method = called.rsplit('.').next().unwrap_or_default();
                    let is_known = matches!(called, "String" | "Number" | "Boolean" | "parseInt")
                        || (called.contains('.') && only_reads(method));
                    if !is_known {
                        return self.is_thrown(call);
                    }
                    node = call;
                    continue;
                }
                "expression_statement" | "throw_statement" | "return_statement"
                | "jsx_expression" | "if_statement" | "while_statement" | "do_statement"
                | "for_statement" | "switch_statement" | "switch_case" => return true,
                "variable_declarator" => {
                    return tree
                        .child(up, "name")
                        .is_some_and(|n| tree.is(n, "identifier") && self.module.holds_one_value(n));
                }
                // `const failed = () => !res.ok;`
                "arrow_function" => return tree.is(tree.parent(up), "variable_declarator"),
                _ => return false,
            }
            node = up;
        }
        false
    }

    /// `throw new HttpError(res.status)`: the function ends there.
    fn is_thrown(&self, call: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut node = call;
        for _ in 0..MAX_FOLLOW {
            node = tree.parent(node);
            match tree.kind(node) {
                "throw_statement" => return true,
                "arguments"
                | "new_expression"
                | "call_expression"
                | "object"
                | "pair"
                | "parenthesized_expression"
                | "await_expression" => {}
                _ => return false,
            }
        }
        false
    }
}

impl<'s> Asking<'_, '_, 's> {
    fn step(&mut self) -> bool {
        self.steps = self.steps.saturating_sub(1);
        self.steps > 0
    }

    /// The side of a condition the code is on.
    fn side(&mut self, when: When, holds: bool) -> Branch {
        let (here, there) = if holds { when } else { (when.1, when.0) };
        self.checked |= here == Branch::Good && there == Branch::Error;
        here
    }

    fn at(&mut self, node: NodeId, left: usize) -> Branch {
        let tree = &self.reads.module.tree;
        let mut found = Branch::Good;
        // A function that runs later, until it is known where from.
        let mut runs_later = false;
        let mut inner = node;
        for _ in 0..MAX_SCOPES {
            let outer = tree.parent(inner);
            if outer == inner {
                return found;
            }
            if !self.step() {
                return found.and(Branch::Perhaps);
            }
            let around_both = self.reads.holds_the_call(outer);
            let kind = tree.kind(outer);
            if matches!(
                kind,
                "statement_block" | "program" | "switch_case" | "switch_default"
            ) {
                found = found.and(self.before(outer, inner));
            }
            if around_both {
                return found;
            }
            let is = |field: &str| tree.child(outer, field) == Some(inner);
            let says = match kind {
                kind if is_function(kind) => {
                    runs_later = true;
                    match self.declared_name(outer) {
                        Some(name) => {
                            runs_later = false;
                            self.where_used(name, left)
                        }
                        None => Branch::Good,
                    }
                }
                // What the function was given to may keep it: `const go = useCallback(() => ...)`.
                "variable_declarator" if runs_later => {
                    runs_later = false;
                    match tree.child(outer, "name") {
                        Some(name) if tree.is(name, "identifier") => self.where_used(name, left),
                        _ => Branch::Perhaps,
                    }
                }
                "assignment_expression" | "class_body" if runs_later => Branch::Perhaps,
                "if_statement" | "ternary_expression" | "while_statement" => {
                    match tree.child(outer, "condition") {
                        Some(condition) if condition != inner => {
                            let when = self.asks(condition, left);
                            self.side(when, is("consequence") || is("body"))
                        }
                        _ => Branch::Good,
                    }
                }
                "binary_expression" if is("right") => {
                    let operator = tree.child(outer, "operator").map_or("", |o| tree.text(o));
                    match (operator, tree.child(outer, "left")) {
                        ("&&" | "||", Some(first)) => {
                            let when = self.asks(first, left);
                            self.side(when, operator == "&&")
                        }
                        ("??", Some(first)) => self.unrelated(first, left),
                        _ => Branch::Good,
                    }
                }
                "augmented_assignment_expression" if is("right") => {
                    match tree.child(outer, "left") {
                        Some(first) => self.unrelated(first, left),
                        None => Branch::Perhaps,
                    }
                }
                "do_statement" | "for_statement" | "for_in_statement" => {
                    let is_name = |part| kind == "for_in_statement" && tree.field(part) == "left";
                    let heads: Vec<NodeId> = tree
                        .children(outer)
                        .filter(|part| *part != inner && !is_name(*part))
                        .collect();
                    heads
                        .into_iter()
                        .map(|head| self.unrelated(head, left))
                        .fold(Branch::Good, Branch::and)
                }
                "switch_case" | "switch_default" => self.case(outer, inner, left),
                // What was thrown may be about the response.
                "catch_clause" | "finally_clause" => Branch::Perhaps,
                kind if runs_with_what_is_around(kind) => Branch::Good,
                _ => Branch::Perhaps,
            };
            found = found.and(says);
            if found == Branch::Error {
                return found;
            }
            inner = outer;
        }
        Branch::Perhaps
    }

    /// The name of a function that is called by it.
    fn declared_name(&self, function: NodeId) -> Option<NodeId> {
        let tree = &self.reads.module.tree;
        tree.kind(function)
            .ends_with("_declaration")
            .then(|| tree.child(function, "name"))
            .flatten()
    }

    /// What is said wherever the name declared at `name` is used.
    fn where_used(&mut self, name: NodeId, left: usize) -> Branch {
        let module = self.reads.module;
        let Some(left) = left.checked_sub(1) else {
            return Branch::Perhaps;
        };
        let (uses, all) = module.uses_of(module.tree.text(name), name, MAX_USES);
        let mut found: Option<Branch> = (!all).then_some(Branch::Perhaps);
        for node in uses {
            if !self.step() {
                return Branch::Perhaps;
            }
            let one = self.at(node, left);
            found = Some(found.map_or(one, |f| f.or(one)));
        }
        found.unwrap_or(Branch::Good)
    }

    /// What the statements of `block` before the one that holds the read say: the code gets past
    /// them, `if (!res.ok) return;` only with a good answer.
    fn before(&mut self, block: NodeId, reading: NodeId) -> Branch {
        let tree = &self.reads.module.tree;
        let call = tree.span(self.reads.call.node).0;
        let value = tree.child(block, "value");
        let before: Vec<NodeId> = tree
            .children(block)
            .take_while(|n| *n != reading)
            .filter(|n| Some(*n) != value && tree.span(*n).1 > call)
            .collect();
        let mut found = Branch::Good;
        for statement in before {
            // Code behind a statement that always leaves does not run.
            let passed = self.passed(statement, MAX_FOLLOW).unwrap_or(Branch::Good);
            found = found.and(passed);
        }
        found
    }

    /// What is known once the code is past `statement`, or `None` when it never gets past it.
    fn passed(&mut self, statement: NodeId, left: usize) -> Option<Branch> {
        let tree = &self.reads.module.tree;
        let Some(deeper) = left.checked_sub(1).filter(|_| self.step()) else {
            return Some(Branch::Perhaps);
        };
        match tree.kind(statement) {
            "return_statement" | "throw_statement" | "continue_statement" | "break_statement" => {
                None
            }
            "expression_statement"
            | "lexical_declaration"
            | "variable_declaration"
            | "empty_statement"
            | "debugger_statement"
            | "import_statement"
            | "export_statement" => Some(Branch::Good),
            kind if is_function(kind) || is_class(kind) || declares_a_type(kind) => {
                Some(Branch::Good)
            }
            "statement_block" | "else_clause" => {
                let mut found = Branch::Good;
                for inner in tree.children(statement).collect::<Vec<_>>() {
                    found = found.and(self.passed(inner, deeper)?);
                }
                Some(found)
            }
            "if_statement" if self.leaves_somewhere(statement) => {
                let when = tree
                    .child(statement, "condition")
                    .map_or(UNSURE, |c| self.asks(c, MAX_FOLLOW));
                let first = tree
                    .child(statement, "consequence")
                    .and_then(|s| self.passed(s, deeper));
                let second = match tree.child(statement, "alternative") {
                    Some(other) => self.passed(other, deeper),
                    None => Some(Branch::Good),
                };
                match (first, second) {
                    (None, None) => None,
                    (Some(said), None) => Some(self.side(when, true).and(said)),
                    (None, Some(said)) => Some(self.side(when, false).and(said)),
                    // It leaves on one of several ways, and which one is about the response.
                    (Some(_), Some(_)) if when != EITHER => Some(Branch::Perhaps),
                    (Some(one), Some(other)) => Some(one.or(other)),
                }
            }
            // Whatever else holds statements: a way out of it may be about the response.
            _ if self.leaves_somewhere(statement) => Some(self.unrelated(statement, left)),
            _ => Some(Branch::Good),
        }
    }

    fn leaves_somewhere(&self, statement: NodeId) -> bool {
        let tree = &self.reads.module.tree;
        tree.subtree_without(statement, |k| is_function(k) || is_class(k))
            .any(|n| {
                matches!(
                    tree.kind(n),
                    "return_statement"
                        | "throw_statement"
                        | "continue_statement"
                        | "break_statement"
                )
            })
    }

    /// `case 200:` of `switch (res.status)`, with the cases above that fall into it.
    fn case(&mut self, case: NodeId, inner: NodeId, left: usize) -> Branch {
        let tree = &self.reads.module.tree;
        let value = tree.child(case, "value");
        if value == Some(inner) {
            return Branch::Good;
        }
        let body = tree.parent(case);
        let switch = tree.parent(body);
        let Some(asked) = tree.child(switch, "value") else {
            return Branch::Perhaps;
        };
        let cases: Vec<NodeId> = tree.children(body).collect();
        if self.part(asked, left) != Some("status") {
            let values = cases.iter().filter_map(|c| tree.child(*c, "value"));
            let all: Vec<NodeId> = values.chain([asked]).collect();
            return all
                .into_iter()
                .map(|part| self.unrelated(part, left))
                .fold(Branch::Good, Branch::and);
        }
        let mut found: Option<Branch> = None;
        for one in cases.into_iter().take_while(|c| *c != case).chain([case]) {
            let value = tree.child(one, "value");
            let number = value.and_then(|v| tree.text(v).parse::<u32>().ok());
            let says = match number {
                Some(200..=299) => Branch::Good,
                Some(300..) => Branch::Error,
                _ => Branch::Perhaps,
            };
            let above = found.map_or(says, |f| f.or(says));
            // Does the code of this case go on into the next one?
            let statements = tree.children(one).filter(|n| Some(*n) != value);
            let ends = statements
                .last()
                .is_some_and(|last| one != case && self.passed(last, MAX_FOLLOW).is_none());
            found = if ends { None } else { Some(above) };
        }
        self.checked |= found == Some(Branch::Good);
        found.unwrap_or(Branch::Perhaps)
    }

    /// Which part of the response an expression is: `status` for `res.status`, for the `code` of
    /// `const { status: code } = res` and for a constant made from one of the two.
    fn part(&mut self, node: NodeId, left: usize) -> Option<&'s str> {
        let module = self.reads.module;
        let tree = &module.tree;
        let left = left.checked_sub(1).filter(|_| self.step())?;
        let node = module.bare(node);
        if tree.is(node, "member_expression") {
            let object = tree.child(node, "object")?;
            let key = tree.child(node, "property").map(|p| tree.text(p))?;
            return self.is_response(object, left).then_some(key);
        }
        if !tree.is(node, "identifier") {
            return None;
        }
        match module.binding(tree.text(node), node)? {
            Binding::Value(made) => self.part(*made, left),
            Binding::Taken { from, path } => match path.as_slice() {
                [key] if self.is_response(*from, left) => Some(key),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether an expression is the response: the call, a name for it, a constant with it.
    fn is_response(&mut self, node: NodeId, left: usize) -> bool {
        let module = self.reads.module;
        let tree = &module.tree;
        let Some(left) = left.checked_sub(1).filter(|_| self.step()) else {
            return false;
        };
        let node = module.bare(node);
        if node == self.reads.call.node {
            return true;
        }
        if !tree.is(node, "identifier") {
            return false;
        }
        let name = tree.text(node);
        if module
            .key_of(name, node)
            .is_some_and(|key| self.reads.responses.contains(&key))
        {
            return true;
        }
        matches!(module.binding(name, node), Some(Binding::Value(made))
            if self.is_response(*made, left))
    }

    /// What a condition says about the answer.
    fn asks(&mut self, condition: NodeId, left: usize) -> When {
        let module = self.reads.module;
        let tree = &module.tree;
        let node = module.bare(condition);
        let Some(left) = left.checked_sub(1).filter(|_| self.step()) else {
            return UNSURE;
        };
        let good = (Branch::Good, Branch::Error);
        let bad = (Branch::Error, Branch::Good);
        match tree.kind(node) {
            "unary_expression" if tree.text(node).starts_with('!') => {
                if let Some(inner) = tree.child(node, "argument") {
                    let (holds, fails) = self.asks(inner, left);
                    return (fails, holds);
                }
            }
            "member_expression" | "identifier" => {
                match self.part(node, left) {
                    Some("ok") => return good,
                    // What is kept from before may still be there with an error.
                    Some("error") => return (Branch::Perhaps, Branch::Good),
                    _ => {}
                }
                // `const failed = !res.ok;`
                if let Some(Binding::Value(made)) = tree
                    .is(node, "identifier")
                    .then(|| module.binding(tree.text(node), node))
                    .flatten()
                {
                    let kind = tree.kind(module.bare(*made));
                    if matches!(
                        kind,
                        "unary_expression" | "binary_expression" | "identifier"
                    ) {
                        return self.asks(*made, left);
                    }
                }
            }
            "binary_expression" => {
                let sides = (tree.child(node, "left"), tree.child(node, "right"));
                let (Some(one), Some(other)) = sides else {
                    return UNSURE;
                };
                let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
                match operator {
                    "&&" => {
                        let (a, b) = (self.asks(one, left), self.asks(other, left));
                        return (a.0.and(b.0), a.1.or(b.1));
                    }
                    "||" => {
                        let (a, b) = (self.asks(one, left), self.asks(other, left));
                        return (a.0.or(b.0), a.1.and(b.1));
                    }
                    _ => {}
                }
                let text = tree.text(module.bare(other));
                let number = text.parse::<u32>().ok();
                let part = self.part(one, left);
                let says = match (part, operator, number) {
                    (Some("ok"), "===" | "==", _) if text == "true" => good,
                    (Some("ok"), "===" | "==", _) if text == "false" => bad,
                    (Some("ok"), "!==" | "!=", _) if text == "true" => bad,
                    (Some("ok"), "!==" | "!=", _) if text == "false" => good,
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
                    _ => UNSURE,
                };
                if part.is_some() {
                    return says;
                }
            }
            _ => {}
        }
        match self.unrelated(node, left) {
            Branch::Good => EITHER,
            _ => UNSURE,
        }
    }
}

/// Types say nothing about what runs.
fn declares_a_type(kind: &str) -> bool {
    matches!(
        kind,
        "type_alias_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "ambient_declaration"
    )
}

/// Code that runs whenever what stands around it does. Another kind may hold a condition.
fn runs_with_what_is_around(kind: &str) -> bool {
    kind.starts_with("jsx_")
        || matches!(
            kind,
            "statement_block"
                | "program"
                | "expression_statement"
                | "return_statement"
                | "throw_statement"
                | "lexical_declaration"
                | "variable_declaration"
                | "variable_declarator"
                | "assignment_expression"
                | "augmented_assignment_expression"
                | "else_clause"
                | "try_statement"
                | "labeled_statement"
                | "switch_statement"
                | "switch_body"
                | "export_statement"
                | "call_expression"
                | "new_expression"
                | "arguments"
                | "member_expression"
                | "subscript_expression"
                | "binary_expression"
                | "unary_expression"
                | "update_expression"
                | "await_expression"
                | "yield_expression"
                | "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "sequence_expression"
                | "template_string"
                | "template_substitution"
                | "spread_element"
                | "array"
                | "object"
                | "pair"
                | "computed_property_name"
                | "class_body"
                | "class_declaration"
                | "class"
                | "public_field_definition"
                | "field_definition"
                | "formal_parameters"
                | "required_parameter"
                | "optional_parameter"
        )
}
