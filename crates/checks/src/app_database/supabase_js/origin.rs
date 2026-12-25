//! Where an object comes from: a package, the repository, or what the code does not show. Also for a
//! component that is kept (`memo()`) or loaded later (`lazy()`, `dynamic()`).

use std::cell::Cell;

use super::other_places::{bare, is_silent};
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Outside, Program, Value};

/// How often one lookup may look at one more value. What is left then is not shown.
const MOST_VALUES: usize = 200;

/// Where an object that is not made in the repository comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum From<'s> {
    Package(&'s str),
    /// It is loaded or kept by a call, and the code does not show what.
    NotShown,
}

/// The package an object comes from, or the one of the call that makes it.
pub(super) fn package<'s>(program: &Program<'s>, object: At) -> Option<&'s str> {
    match origin(program, object)? {
        From::Package(name) => Some(name),
        From::NotShown => None,
    }
}

/// `None` for an object of the repository, and for one that nothing is known of.
pub(super) fn origin<'s>(program: &Program<'s>, object: At) -> Option<From<'s>> {
    let left = Cell::new(MOST_VALUES);
    of_value(program, program.value(object), (false, 6), &left)
}

/// `is_wrapped`: whether it was reached through a call that keeps or loads it.
fn of_value<'s>(
    program: &Program<'s>,
    value: Value<'s>,
    (is_wrapped, deep): (bool, usize),
    left: &Cell<usize>,
) -> Option<From<'s>> {
    if left.get() == 0 {
        return Some(From::NotShown);
    }
    left.set(left.get() - 1);
    let deep = deep.checked_sub(1)?;
    let at = match value {
        Value::Outside(outside) => return Some(From::Package(outside.specifier)),
        Value::Code(at) => at,
        _ => return is_wrapped.then_some(From::NotShown),
    };
    let module: &Module<'s> = program.module(at.file)?;
    let node: NodeId = module.bare(at.node);
    let here = |node| At {
        file: at.file,
        node,
    };
    let made = module.tree.child(node, "function");
    let made = made.or_else(|| module.tree.child(node, "constructor"));
    let Some(made) = made else {
        // `memo(parts[kind])`
        let is_open = is_wrapped && module.tree.is(node, "subscript_expression");
        return is_open.then_some(From::NotShown);
    };
    let made = program.value(here(made));
    let first = module.arguments(node).first().map(|a| here(*a));
    match (wrapped(&made), first) {
        (None, _) => of_value(program, made, (is_wrapped, deep), left),
        (Some(_), None) => Some(From::NotShown),
        (Some(Wraps::Value), Some(first)) => {
            of_value(program, program.value(first), (true, deep), left)
        }
        (Some(Wraps::Import), Some(first)) => {
            let given = imported(program, first).into_iter();
            in_one(given.map(|one| of_value(program, one, (true, deep), left)))
        }
    }
}

/// Of the values that a loader may give, one is the component. When they come from a package and
/// from the repository, the code does not show which.
fn in_one<'s>(all: impl Iterator<Item = Option<From<'s>>>) -> Option<From<'s>> {
    let asks = |from: &From<'_>| match from {
        From::Package(name) => !is_silent(name),
        From::NotShown => true,
    };
    let (theirs, own): (Vec<_>, Vec<_>) = all.partition(|one| one.as_ref().is_some_and(asks));
    let theirs: Vec<From<'s>> = theirs.into_iter().flatten().collect();
    match theirs.first() {
        None if own.is_empty() => Some(From::NotShown),
        None => own.into_iter().flatten().next(),
        Some(_) if !own.is_empty() || theirs.contains(&From::NotShown) => Some(From::NotShown),
        Some(first) => Some(*first),
    }
}

/// What a call that only keeps or loads a component gets first.
enum Wraps {
    /// `memo(Grid)`
    Value,
    /// `lazy(() => import("./grid"))`
    Import,
}

fn wrapped(called: &Value<'_>) -> Option<Wraps> {
    let last = match called {
        Value::Outside(outside) if outside.specifier == "next/dynamic" => "dynamic",
        Value::Outside(outside)
            if matches!(bare(outside.specifier), "react" | "preact" | "solid-js") =>
        {
            outside.path.last()?
        }
        Value::Global(path) if path.first() == Some(&"React") => path.last()?,
        _ => return None,
    };
    match last {
        "memo" => Some(Wraps::Value),
        "lazy" | "dynamic" => Some(Wraps::Import),
        _ => None,
    }
}

/// What the imports in `loader`, or in the function it names, may give as the component.
fn imported<'s>(program: &Program<'s>, loader: At) -> Vec<Value<'s>> {
    let at = match program.value(loader) {
        Value::Code(at) => at,
        // `dynamic(import("./grid"))`
        _ => loader,
    };
    let Some(module) = program.module(at.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    // `.then((m) => m.Grid)`: any name that the loader takes may be the component.
    let mut names: Vec<&'s str> = Vec::new();
    for node in tree.subtree(at.node) {
        let is_taken = match tree.kind(node) {
            "shorthand_property_identifier_pattern" => true,
            // Not the key of `{ default: m.Grid }`, which calls the component so for `lazy()`.
            "property_identifier" => !tree.is(tree.parent(node), "pair"),
            _ => false,
        };
        let name = tree.text(node);
        let is_of_the_promise = matches!(name, "then" | "catch" | "finally");
        if is_taken && !is_of_the_promise && !names.contains(&name) {
            names.push(name);
        }
    }
    let mut given = Vec::new();
    for call in tree.subtree(at.node) {
        let called = tree.child(call, "function").map(|f| tree.text(f));
        if !tree.is(call, "call_expression") || !matches!(called, Some("import" | "require")) {
            continue;
        }
        let Some(specifier) = module.required(call) else {
            given.push(Value::Unknown);
            continue;
        };
        let Some(file) = program.import(at.file, specifier) else {
            let path = Vec::new();
            given.push(Value::Outside(Outside { specifier, path }));
            continue;
        };
        let before = given.len();
        let taken = names.iter().map(|name| program.exported(file, name));
        given.extend(taken.filter(|value| !matches!(value, Value::Absent)));
        if given.len() == before {
            given.push(program.exported(file, "default"));
        }
    }
    given
}
