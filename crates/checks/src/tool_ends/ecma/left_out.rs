//! What a function gives that takes one field out by its name, where the model left the field out:
//! `text(args, "berth")` may give `undefined`, and `needed(args, "berth")` throws.

use crate::client_server::syntax::module::{Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};

/// Expressions and statements inside one another that are followed.
const MAX_INNER: usize = 40;

/// What comes of a call for a field that is not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LeftOut {
    /// The function gives up itself.
    Fails,
    /// It gives `undefined` or `null`.
    Nothing,
    /// It gives an empty text, `0` or `false`.
    Empty,
}

/// What a value is, as far as it matters here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    Undefined,
    Null,
    Empty,
    Object,
    /// Some other value that is not empty.
    Filled,
    Fails,
}

impl Is {
    fn holds(self) -> bool {
        matches!(self, Is::Object | Is::Filled)
    }

    fn truth(holds: bool) -> Is {
        if holds {
            Is::Filled
        } else {
            Is::Empty
        }
    }
}

/// What `call` of `function` gives when `args[key]`, which stands at `read`, has no value. `None`:
/// that is not shown.
pub(super) fn left_out(program: &Program<'_>, call: At, function: At, read: At) -> Option<LeftOut> {
    let module = program.module(function.file)?;
    let on = module.tree.child(read.node, "object")?;
    let looks = Looks {
        module,
        read: read.node,
        on: module.key_of(module.tree.text(on), on),
        key: module.tree.child(read.node, "index")?,
        function: function.node,
        given: given(program.module(call.file)?, call.node),
    };
    let body = module.tree.child(function.node, "body")?;
    let is = if module.tree.is(body, "statement_block") {
        match looks.block(body, MAX_INNER)? {
            Some(is) => is,
            None => Is::Undefined,
        }
    } else {
        looks.value(body, MAX_INNER)?
    };
    match is {
        Is::Undefined | Is::Null => Some(LeftOut::Nothing),
        Is::Empty => Some(LeftOut::Empty),
        Is::Fails => Some(LeftOut::Fails),
        Is::Object | Is::Filled => None,
    }
}

/// What a call gives for each parameter, where it is written out: `text(args, "berth", true)`.
fn given(module: &Module<'_>, call: NodeId) -> Vec<Option<Is>> {
    let tree = &module.tree;
    let arguments = module.arguments(call).into_iter();
    let is = arguments.map(|node| written(tree.kind(node), tree.text(node)));
    is.collect()
}

/// A value that is written out.
fn written(kind: &str, text: &str) -> Option<Is> {
    match kind {
        "string" => Some(Is::truth(text.len() > 2)),
        "number" => Some(Is::truth(!matches!(text, "0" | "0.0"))),
        "true" => Some(Is::Filled),
        "false" => Some(Is::Empty),
        "null" => Some(Is::Null),
        "undefined" => Some(Is::Undefined),
        "array" | "object" => Some(Is::Object),
        _ => None,
    }
}

struct Looks<'m, 's> {
    module: &'m Module<'s>,
    read: NodeId,
    /// The variable that holds the arguments.
    on: Option<(NodeId, &'s str)>,
    /// The name of the field.
    key: NodeId,
    function: NodeId,
    /// What the call gives for each parameter. The inner `None`: that is not shown.
    given: Vec<Option<Is>>,
}

impl Looks<'_, '_> {
    /// What the statements of a block give back. The inner `None`: they come to their end.
    fn block(&self, node: NodeId, left: usize) -> Option<Option<Is>> {
        let left = left.checked_sub(1)?;
        let tree = &self.module.tree;
        if !tree.is(node, "statement_block") {
            return self.statement(node, left);
        }
        for one in tree.children(node) {
            if let Some(given) = self.statement(one, left)? {
                return Some(Some(given));
            }
        }
        Some(None)
    }

    fn statement(&self, node: NodeId, left: usize) -> Option<Option<Is>> {
        let tree = &self.module.tree;
        match tree.kind(node) {
            "return_statement" => match tree.children(node).next() {
                Some(value) => Some(Some(self.value(value, left)?)),
                None => Some(Some(Is::Undefined)),
            },
            "throw_statement" => Some(Some(Is::Fails)),
            "if_statement" => {
                let is = self.value(tree.child(node, "condition")?, left)?;
                if is == Is::Fails {
                    return Some(Some(is));
                }
                let then = match is.holds() {
                    true => tree.child(node, "consequence"),
                    false => tree.child(node, "alternative"),
                };
                let then = then.and_then(|then| match tree.is(then, "else_clause") {
                    true => tree.children(then).next(),
                    false => Some(then),
                });
                then.map_or(Some(None), |then| self.block(then, left))
            }
            // What it holds is looked at where the name is used.
            "lexical_declaration" | "variable_declaration" | "comment" | "empty_statement" => {
                Some(None)
            }
            _ => None,
        }
    }

    fn value(&self, node: NodeId, left: usize) -> Option<Is> {
        let left = left.checked_sub(1)?;
        let tree = &self.module.tree;
        let node = self.module.bare(node);
        if node == self.read || self.is_read(node) {
            return Some(Is::Undefined);
        }
        let child = |field| tree.child(node, field);
        let operator = child("operator").map_or("", |o| tree.text(o));
        match tree.kind(node) {
            "identifier" => self.name(node, left),
            "unary_expression" if operator == "!" => match self.value(child("argument")?, left)? {
                Is::Fails => Some(Is::Fails),
                is => Some(Is::truth(!is.holds())),
            },
            "unary_expression" if operator == "void" => Some(Is::Undefined),
            "ternary_expression" => match self.value(child("condition")?, left)? {
                Is::Fails => Some(Is::Fails),
                is if is.holds() => self.value(child("consequence")?, left),
                _ => self.value(child("alternative")?, left),
            },
            "binary_expression" => self.binary(operator, child("left")?, child("right")?, left),
            "member_expression" => match self.value(child("object")?, left)? {
                Is::Undefined | Is::Null if child("optional_chain").is_some() => {
                    Some(Is::Undefined)
                }
                Is::Undefined | Is::Null | Is::Fails => Some(Is::Fails),
                // `"".length`
                Is::Empty if tree.text(child("property")?) == "length" => Some(Is::Empty),
                _ => None,
            },
            "call_expression" => self.call(node, child("function")?, left),
            kind => written(kind, tree.text(node)),
        }
    }

    /// `args[key]` once more.
    fn is_read(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let part = |of, field| tree.child(of, field).map(|part| tree.text(part));
        tree.is(node, "subscript_expression")
            && ["object", "index"]
                .iter()
                .all(|field| part(node, field) == part(self.read, field))
    }

    fn name(&self, node: NodeId, left: usize) -> Option<Is> {
        let tree = &self.module.tree;
        let name = tree.text(node);
        if name == "undefined" {
            return Some(Is::Undefined);
        }
        let key = self.module.key_of(name, node)?;
        if self.on == Some(key) {
            return Some(Is::Object);
        }
        if name == tree.text(self.key) {
            return Some(Is::Filled);
        }
        match self.module.binding_at(key)? {
            Binding::Value(value) => self.value(*value, left),
            Binding::Param(param) if param.function == self.function && param.path.is_empty() => {
                let given = self.given.get(param.index).copied();
                match (given.unwrap_or(Some(Is::Undefined))?, param.default) {
                    (Is::Undefined, Some(default)) => self.value(default, left),
                    (is, _) => Some(is),
                }
            }
            _ => None,
        }
    }

    fn binary(&self, operator: &str, one: NodeId, other: NodeId, left: usize) -> Option<Is> {
        let tree = &self.module.tree;
        if matches!(operator, "===" | "==" | "!==" | "!=") {
            let same = self.are_same(operator.len() < 3, one, other, left)?;
            return Some(Is::truth(same != operator.starts_with('!')));
        }
        if operator == "in" {
            let is_it = tree.text(one) == tree.text(self.key)
                && self.value(other, left) == Some(Is::Object);
            return is_it.then_some(Is::Empty);
        }
        let is = self.value(one, left)?;
        let goes_on = match operator {
            "&&" => is.holds(),
            "||" => !is.holds(),
            "??" => matches!(is, Is::Undefined | Is::Null),
            _ => return None,
        };
        if goes_on && is != Is::Fails {
            self.value(other, left)
        } else {
            Some(is)
        }
    }

    fn are_same(&self, loose: bool, one: NodeId, other: NodeId, left: usize) -> Option<bool> {
        let tree = &self.module.tree;
        let (one, other) = (self.module.bare(one), self.module.bare(other));
        if tree.is(one, "unary_expression") && tree.text(one).starts_with("typeof") {
            let said = tree.text(other).trim_matches(['"', '\'']);
            return match self.value(tree.child(one, "argument")?, left)? {
                Is::Undefined => Some(said == "undefined"),
                Is::Null | Is::Object => Some(said == "object"),
                _ => None,
            };
        }
        let sides = [self.value(one, left)?, self.value(other, left)?];
        let is_none = |is| matches!(is, Is::Undefined | Is::Null);
        match sides {
            [one, other] if is_none(one) && is_none(other) => Some(loose || one == other),
            [one, other] if is_none(one) || is_none(other) => Some(false),
            _ => None,
        }
    }

    fn call(&self, node: NodeId, callee: NodeId, left: usize) -> Option<Is> {
        let tree = &self.module.tree;
        let first = || self.value(*self.module.arguments(node).first()?, left);
        match tree.text(callee) {
            "Array.isArray" => match first()? {
                Is::Object => None,
                is => Some(if is == Is::Fails { is } else { Is::Empty }),
            },
            "Boolean" => match first()? {
                Is::Fails => Some(Is::Fails),
                is => Some(Is::truth(is.holds())),
            },
            "String" => match first()? {
                // `String(undefined)` is a text.
                Is::Undefined | Is::Null => Some(Is::Filled),
                _ => None,
            },
            "Number.isFinite" | "Number.isInteger" => match first()? {
                Is::Undefined | Is::Null => Some(Is::Empty),
                _ => None,
            },
            _ if tree.is(callee, "member_expression") => {
                let on = self.value(tree.child(callee, "object")?, left)?;
                let method = tree.text(tree.child(callee, "property")?);
                match on {
                    Is::Undefined | Is::Null if tree.child(callee, "optional_chain").is_some() => {
                        Some(Is::Undefined)
                    }
                    Is::Undefined | Is::Null | Is::Fails => Some(Is::Fails),
                    Is::Empty if matches!(method, "trim" | "toLowerCase" | "toUpperCase") => {
                        Some(Is::Empty)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}
