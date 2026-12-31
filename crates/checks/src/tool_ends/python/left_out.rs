//! What a function gives that takes one field out by its name, where the model left it out, see
//! [`LeftOut`].

use super::flow::operator;
use super::roles::operands;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, PythonProgram};
use crate::tool_ends::left_out::{Is, LeftOut};

/// Expressions and statements inside one another that are followed.
const MAX_INNER: usize = 40;

/// What `call` of `function` gives when `args[key]` or `args.get(key)`, which stands at `read`,
/// finds no value. `None`: that is not shown.
pub(super) fn left_out(
    program: &PythonProgram<'_>,
    call: At,
    function: At,
    read: At,
) -> Option<LeftOut> {
    let tree = program.tree(function.file)?;
    let (on, key) = match tree.is(read.node, "subscript") {
        true => (
            tree.child(read.node, "value")?,
            tree.child(read.node, "subscript")?,
        ),
        false => (
            tree.child(tree.child(read.node, "function")?, "object")?,
            program.arguments(read).first()?.value,
        ),
    };
    let looks = Looks {
        program,
        tree,
        read,
        on: tree.text(on),
        key: tree.text(key),
        function,
        call,
    };
    let is = looks.block(tree.child(function.node, "body")?, MAX_INNER)?;
    LeftOut::of(is.unwrap_or(Is::Null))
}

struct Looks<'p, 's> {
    program: &'p PythonProgram<'s>,
    tree: &'p Syntax<'s>,
    read: At,
    /// The variable that holds the arguments, and the one that holds the name of the field.
    on: &'s str,
    key: &'s str,
    function: At,
    call: At,
}

impl Looks<'_, '_> {
    fn here(&self, node: NodeId) -> At {
        At { node, ..self.read }
    }

    /// What the statements of a block give back. The inner `None`: they come to their end.
    fn block(&self, node: NodeId, left: usize) -> Option<Option<Is>> {
        let left = left.checked_sub(1)?;
        for one in self.tree.children(node) {
            if let Some(given) = self.statement(one, left)? {
                return Some(Some(given));
            }
        }
        Some(None)
    }

    fn statement(&self, node: NodeId, left: usize) -> Option<Option<Is>> {
        let tree = self.tree;
        match tree.kind(node) {
            "return_statement" => match tree.children(node).next() {
                Some(value) => Some(Some(self.value(value, left)?)),
                None => Some(Some(Is::Null)),
            },
            "raise_statement" => Some(Some(Is::Refuses)),
            "assert_statement" => {
                let is = self.value(tree.children(node).next()?, left)?;
                Some(match is {
                    is if is.is_end() => Some(is),
                    is if is.holds() => None,
                    _ => Some(Is::Refuses),
                })
            }
            "if_statement" => self.either(node, left),
            // What a name holds is looked at where it is used, and a missing key fails here.
            "expression_statement" => {
                let inner = tree.children(node).next()?;
                match tree.kind(inner) {
                    "string" => Some(None),
                    "assignment" => {
                        let is = self.value(tree.child(inner, "right")?, left);
                        Some(is.filter(|is| is.is_end()))
                    }
                    _ => None,
                }
            }
            "comment" | "pass_statement" => Some(None),
            _ => None,
        }
    }

    /// `if`, each `elif` after it, and `else`.
    fn either(&self, node: NodeId, left: usize) -> Option<Option<Is>> {
        let tree = self.tree;
        let others = tree.children(node).filter(|n| tree.is(*n, "elif_clause"));
        for one in std::iter::once(node).chain(others) {
            let is = self.value(tree.child(one, "condition")?, left)?;
            if is.is_end() {
                return Some(Some(is));
            }
            if is.holds() {
                return self.block(tree.child(one, "consequence")?, left);
            }
        }
        match tree.child_of_kind(node, "else_clause") {
            Some(other) => self.block(tree.child_of_kind(other, "block")?, left),
            None => Some(None),
        }
    }

    fn value(&self, node: NodeId, left: usize) -> Option<Is> {
        let left = left.checked_sub(1)?;
        let tree = self.tree;
        if self.is_read(node) {
            return self.missing(node, left);
        }
        let child = |field| tree.child(node, field);
        match tree.kind(node) {
            "parenthesized_expression" => self.value(tree.children(node).next()?, left),
            "named_expression" => self.value(child("value")?, left),
            "none" => Some(Is::Null),
            "true" => Some(Is::Filled),
            "false" => Some(Is::Empty),
            "integer" | "float" => Some(Is::truth(!matches!(tree.text(node), "0" | "0.0"))),
            "string" => Some(Is::truth(
                !tree.text(node).trim_matches(['"', '\'']).is_empty(),
            )),
            "list" | "dictionary" | "tuple" => {
                Some(Is::truth(tree.children(node).next().is_some()))
            }
            "identifier" => self.name(node, left),
            "not_operator" => match self.value(child("argument")?, left)? {
                is if is.is_end() => Some(is),
                is => Some(Is::truth(!is.holds())),
            },
            "boolean_operator" => {
                let is = self.value(child("left")?, left)?;
                let is_and = tree.text(child("operator")?) == "and";
                match is.is_end() || is.holds() != is_and {
                    true => Some(is),
                    false => self.value(child("right")?, left),
                }
            }
            "conditional_expression" => {
                let mut parts = tree.children(node);
                let (then, asked, other) = (parts.next()?, parts.next()?, parts.next()?);
                match self.value(asked, left)? {
                    is if is.is_end() => Some(is),
                    is if is.holds() => self.value(then, left),
                    _ => self.value(other, left),
                }
            }
            "comparison_operator" => self.comparison(node, left),
            "attribute" | "subscript" => {
                let on = child("object").or_else(|| child("value"))?;
                match self.value(on, left)? {
                    is if is.is_none() => Some(Is::Breaks),
                    is if is.is_end() => Some(is),
                    _ => None,
                }
            }
            "call" => self.call(node, left),
            _ => None,
        }
    }

    /// `args[key]` or `args.get(key)`, here or once more.
    fn is_read(&self, node: NodeId) -> bool {
        node == self.read.node
            || (self.tree.is(node, "subscript") || self.tree.is(node, "call"))
                && self.tree.text(node) == self.tree.text(self.read.node)
    }

    /// What reading a key gives that is not there.
    fn missing(&self, node: NodeId, left: usize) -> Option<Is> {
        if self.tree.is(node, "subscript") {
            return Some(Is::Breaks);
        }
        match self.program.arguments(self.here(node)).get(1) {
            Some(other) => self.value(other.value, left),
            None => Some(Is::Null),
        }
    }

    fn name(&self, node: NodeId, left: usize) -> Option<Is> {
        let text = self.tree.text(node);
        if text == self.on {
            return Some(Is::Object);
        }
        if text == self.key {
            return Some(Is::Filled);
        }
        let name = self.program.name_at(self.here(node))?;
        match self.program.bound(self.read.file, name) {
            [Bound::Value(value)] => self.value(*value, left),
            [Bound::Param { function, index }] if *function == self.function.node => {
                let given = self.program.given(self.call, self.function).into_iter();
                let mut given = given.filter(|(own, _)| own == index);
                match given.next() {
                    // Only what is written out there says something.
                    Some((_, at)) => match self.program.source(at) {
                        "True" => Some(Is::Filled),
                        "False" | "\"\"" | "0" => Some(Is::Empty),
                        "None" => Some(Is::Null),
                        _ => self
                            .program
                            .text(at)
                            .map(|text| Is::truth(!text.is_empty())),
                    },
                    None => {
                        let all = self.program.parameters(self.function);
                        self.value(all.get(*index)?.default?, left)
                    }
                }
            }
            _ => None,
        }
    }

    fn comparison(&self, node: NodeId, left: usize) -> Option<Is> {
        let sides = operands(self.tree, node);
        let [one, other] = sides.as_slice() else {
            return None;
        };
        let word = operator(self.tree, node);
        if matches!(word.as_str(), "in" | "not in") {
            let is_it = self.tree.text(*one) == self.key && self.tree.text(*other) == self.on;
            return is_it.then(|| Is::truth(word == "not in"));
        }
        let (one, other) = (self.value(*one, left)?, self.value(*other, left)?);
        if one.is_end() {
            return Some(one);
        }
        let same = match (one, other) {
            (Is::Null, Is::Null) => true,
            (Is::Null, _) | (_, Is::Null) => false,
            _ => return None,
        };
        match word.as_str() {
            "is" | "==" => Some(Is::truth(same)),
            "is not" | "!=" => Some(Is::truth(!same)),
            _ => None,
        }
    }

    fn call(&self, node: NodeId, left: usize) -> Option<Is> {
        let tree = self.tree;
        let callee = tree.child(node, "function")?;
        if tree.is(callee, "attribute") {
            let method = tree.text(tree.child(callee, "attribute")?);
            return match self.value(tree.child(callee, "object")?, left)? {
                is if is.is_none() => Some(Is::Breaks),
                is if is.is_end() => Some(is),
                Is::Empty if matches!(method, "strip" | "lower" | "upper") => Some(Is::Empty),
                _ => None,
            };
        }
        let arguments = self.program.arguments(self.here(node));
        let is = self.value(arguments.first()?.value, left)?;
        if is.is_end() {
            return Some(is);
        }
        match (tree.text(callee), is) {
            ("isinstance", Is::Null) => {
                let kinds = tree.text(arguments.get(1)?.value);
                (!kinds.contains("None")).then_some(Is::Empty)
            }
            ("bool", is) => Some(Is::truth(is.holds())),
            ("str", Is::Null) => Some(Is::Filled),
            ("int" | "float" | "len", Is::Null) => Some(Is::Breaks),
            _ => None,
        }
    }
}
