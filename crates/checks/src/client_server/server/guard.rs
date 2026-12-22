//! The methods a handler answers when one function gets every method: `if (req.method !==
//! "POST") return ...`, `switch (req.method)`, and what a condition says about the method.

use std::collections::BTreeSet;

use super::exits::{Exits, Refusal};
use super::reply::Style;
use super::Methods;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Some of the methods a request can have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    Only(BTreeSet<String>),
    AllBut(BTreeSet<String>),
}

/// The methods `function` answers: all of them, unless every way out for the others refuses.
pub(crate) fn methods(program: &Program<'_>, function: At, style: Style) -> Methods {
    let mut exits = Exits::new(program, function, style, Refusal::OfMethod);
    match exits.answered() {
        Asked::Only(names) if !names.is_empty() => Methods::Of(names),
        _ => Methods::Any,
    }
}

impl Asked {
    pub(crate) fn all() -> Self {
        Asked::AllBut(BTreeSet::new())
    }

    pub(crate) fn none() -> Self {
        Asked::Only(BTreeSet::new())
    }

    fn one(name: String) -> Self {
        Asked::Only(BTreeSet::from([name]))
    }

    pub(crate) fn is_none(&self) -> bool {
        matches!(self, Asked::Only(names) if names.is_empty())
    }

    pub(crate) fn others(&self) -> Self {
        match self {
            Asked::Only(names) => Asked::AllBut(names.clone()),
            Asked::AllBut(names) => Asked::Only(names.clone()),
        }
    }

    pub(crate) fn and(&self, other: &Self) -> Self {
        use Asked::{AllBut, Only};
        match (self, other) {
            (Only(a), Only(b)) => Only(a & b),
            (Only(a), AllBut(b)) | (AllBut(b), Only(a)) => Only(a - b),
            (AllBut(a), AllBut(b)) => AllBut(a | b),
        }
    }

    pub(crate) fn or(&self, other: &Self) -> Self {
        self.others().and(&other.others()).others()
    }
}

/// The methods a condition may be true for, and those it may be false for. A part that does not
/// ask for the method may be either.
pub(crate) fn asked(
    program: &Program<'_>,
    function: At,
    condition: At,
    left: usize,
) -> (Asked, Asked) {
    let either = (Asked::all(), Asked::all());
    let (Some(left), Some(module)) = (left.checked_sub(1), program.module(condition.file)) else {
        return either;
    };
    let tree = &module.tree;
    let node = module.bare(condition.node);
    let here = |node| At {
        file: condition.file,
        node,
    };
    let side = |field: &str| tree.child(node, field);
    match tree.kind(node) {
        "unary_expression" if side("operator").is_some_and(|o| tree.text(o) == "!") => {
            match side("argument") {
                Some(inner) => {
                    let (yes, no) = asked(program, function, here(inner), left);
                    (no, yes)
                }
                None => either,
            }
        }
        "binary_expression" => {
            let (Some(a), Some(b)) = (side("left"), side("right")) else {
                return either;
            };
            let operator = side("operator").map_or("", |o| tree.text(o));
            match operator {
                "&&" | "||" => {
                    let (a, b) = (
                        asked(program, function, here(a), left),
                        asked(program, function, here(b), left),
                    );
                    if operator == "&&" {
                        (a.0.and(&b.0), a.1.or(&b.1))
                    } else {
                        (a.0.or(&b.0), a.1.and(&b.1))
                    }
                }
                "===" | "==" | "!==" | "!=" => {
                    let named = if is_method(program, function, here(a)) {
                        method_name(module, b)
                    } else if is_method(program, function, here(b)) {
                        method_name(module, a)
                    } else {
                        None
                    };
                    match named.map(Asked::one) {
                        None => either,
                        Some(one) if operator.starts_with('!') => (one.others(), one),
                        Some(one) => (one.clone(), one.others()),
                    }
                }
                _ => either,
            }
        }
        // `["GET", "HEAD"].includes(req.method)`.
        "call_expression" => {
            let list = side("function")
                .filter(|f| {
                    tree.child(*f, "property")
                        .is_some_and(|p| tree.text(p) == "includes")
                })
                .and_then(|f| tree.child(f, "object"));
            let arguments = module.arguments(node);
            let (Some(list), [only]) = (list, arguments.as_slice()) else {
                return either;
            };
            if !is_method(program, function, here(*only)) {
                return either;
            }
            let Value::Code(list) = program.value(here(list)) else {
                return either;
            };
            let Some(module) = program
                .module(list.file)
                .filter(|m| m.tree.is(list.node, "array"))
            else {
                return either;
            };
            let names: Option<BTreeSet<String>> = module
                .tree
                .children(list.node)
                .map(|item| method_name(module, item))
                .collect();
            match names {
                Some(names) => (Asked::Only(names.clone()), Asked::AllBut(names)),
                None => either,
            }
        }
        _ => either,
    }
}

pub(crate) fn method_name(module: &Module<'_>, node: NodeId) -> Option<String> {
    let node = module.bare(node);
    module
        .tree
        .is(node, "string")
        .then(|| plain_key(module.tree.text(node)).to_ascii_uppercase())
}

/// Whether an expression is the method of the request `function` gets.
pub(crate) fn is_method(program: &Program<'_>, function: At, at: At) -> bool {
    match program.value(at) {
        Value::Param(file, param) => {
            file == function.file
                && param.function == function.node
                && param.index == 0
                && param.path == ["method"]
        }
        _ => false,
    }
}
