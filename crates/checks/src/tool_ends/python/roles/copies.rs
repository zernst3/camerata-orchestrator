//! A copy of all fields of a dict under their own names, made field by field.

use super::super::dicts::bare;
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Bound, Name, PythonProgram};

/// All fields of `from` stand in the copy.
#[derive(Clone, Copy)]
pub(in crate::tool_ends::python) struct Copy {
    pub(in crate::tool_ends::python) from: At,
    /// Each has the value it had.
    pub(super) is_same: bool,
}

/// `for key, value in from.items()`, `for key in from` and `for key in from.keys()`.
struct Pass<'s> {
    from: At,
    key: &'s str,
    value: Option<&'s str>,
}

/// What the loop or the part of a comprehension at `each` goes through.
fn pass<'s>(program: &PythonProgram<'s>, each: At) -> Option<Pass<'s>> {
    let tree = program.tree(each.file)?;
    let left = tree.child(each.node, "left")?;
    let right = bare(program, program.child(each, "right")?);
    let all_of = |method: &str| {
        let callee = tree.child(right.node, "function")?;
        let is_it = tree.child(callee, "attribute").map(|name| tree.text(name)) == Some(method);
        let node = tree.child(callee, "object").filter(|_| is_it)?;
        Some(At { node, ..right })
    };
    if tree.is(left, "identifier") {
        let from = match tree.kind(right.node) {
            "call" => all_of("keys")?,
            _ => right,
        };
        let key = tree.text(left);
        return Some(Pass {
            from,
            key,
            value: None,
        });
    }
    let names: Vec<&str> = tree.children(left).map(|node| tree.text(node)).collect();
    match names.as_slice() {
        [key, value] => Some(Pass {
            from: all_of("items")?,
            key,
            value: Some(value),
        }),
        _ => None,
    }
}

impl Pass<'_> {
    /// Whether `value` is what the field has.
    fn has(&self, program: &PythonProgram<'_>, value: At) -> bool {
        let value = program.source(bare(program, value));
        match self.value {
            Some(own) => own == value,
            None => value == format!("{}[{}]", program.source(self.from), self.key),
        }
    }
}

/// `{key: value for key, value in from.items() if value is not None}`.
pub(super) fn comprehended(program: &PythonProgram<'_>, at: At) -> Option<Copy> {
    let tree = program.tree(at.file)?;
    let here = |node| At { node, ..at };
    let of_kind = |kind| {
        tree.children(at.node)
            .filter(move |node| tree.is(*node, kind))
    };
    let each = of_kind("for_in_clause").next()?;
    if of_kind("for_in_clause").count() != 1 {
        return None;
    }
    let pass = pass(program, here(each))?;
    let pair = tree.child(at.node, "body")?;
    let key = tree.child(pair, "key")?;
    // One that asks for a name may leave that field out.
    let mut asked = of_kind("if_clause").flat_map(|node| tree.subtree(node));
    let asks = asked.any(|node| tree.is(node, "identifier") && tree.text(node) == pass.key);
    if tree.text(key) != pass.key || asks {
        return None;
    }
    let is_same = pass.has(program, here(tree.child(pair, "value")?));
    Some(Copy {
        from: pass.from,
        is_same,
    })
}

/// `copy[key] = value` with the name of the copy at `place`.
pub(super) fn written(program: &PythonProgram<'_>, place: At) -> Option<Copy> {
    let tree = program.tree(place.file)?;
    let part = tree.parent(place.node);
    let set = tree.parent(part);
    let is_set = tree.is(part, "subscript")
        && tree.field(place.node) == "value"
        && tree.is(set, "assignment")
        && tree.field(part) == "left";
    if !is_set {
        return None;
    }
    let here = |node| At { node, ..place };
    let key = here(tree.child(part, "subscript")?);
    let pass = pass(program, loop_of(program, key)?)?;
    let is_same = pass.has(program, here(tree.child(set, "right")?));
    (tree.text(key.node) == pass.key).then_some(Copy {
        from: pass.from,
        is_same,
    })
}

/// The dict whose keys the name at `key` goes through.
pub(in crate::tool_ends::python) fn goes_through(
    program: &PythonProgram<'_>,
    key: At,
) -> Option<At> {
    let pass = pass(program, loop_of(program, key)?)?;
    (program.source(key) == pass.key).then_some(pass.from)
}

/// The loop that gives the name at `key` its values, and nothing else does.
fn loop_of(program: &PythonProgram<'_>, key: At) -> Option<At> {
    let tree = program.tree(key.file)?;
    let name = program.name_at(key)?;
    let [Bound::Other(node)] = program.bound(key.file, name) else {
        return None;
    };
    let mut node = *node;
    while !matches!(tree.kind(node), "for_statement" | "for_in_clause") {
        let up = tree.parent(node);
        if !matches!(
            tree.kind(up),
            "for_statement" | "for_in_clause" | "pattern_list" | "tuple_pattern"
        ) {
            return None;
        }
        node = up;
    }
    Some(At { node, ..key })
}

/// The dict whose fields fill the one that `name` holds, which was made empty or with keys of its
/// own at `made`.
pub(super) fn filled<'s>(program: &PythonProgram<'s>, name: Name<'s>, made: At) -> Option<Copy> {
    let made = bare(program, made);
    let is_dict = program.kind(made) == "dictionary" || program.source(made) == "dict()";
    let places = if is_dict {
        program.places(made.file, name).collect()
    } else {
        Vec::new()
    };
    places
        .into_iter()
        .find_map(|node| written(program, At { node, ..made }))
}

/// Whether the dict at `place` only gets there what fills it as a whole.
pub(super) fn is_filled_at(program: &PythonProgram<'_>, place: At) -> bool {
    let source = || {
        let copy = written(program, place).filter(|copy| copy.is_same)?;
        let name = program.name_at(place)?;
        let [Bound::Value(made)] = program.bound(place.file, name) else {
            return None;
        };
        let first = filled(
            program,
            name,
            At {
                node: *made,
                ..place
            },
        )?;
        Some(program.source(first.from) == program.source(copy.from))
    };
    source() == Some(true)
}

/// Whether the loop at `each` does nothing with the keys but copy each field under its own name.
/// `is_followed`: whether the reader knows the dict at a place.
pub(in crate::tool_ends::python) fn only_copies(
    program: &PythonProgram<'_>,
    each: At,
    is_followed: impl Fn(At) -> bool,
) -> bool {
    let Some((tree, pass)) = program.tree(each.file).zip(pass(program, each)) else {
        return false;
    };
    let here = |node| At { node, ..each };
    if tree.is(each.node, "for_in_clause") {
        let around = here(tree.parent(each.node));
        return comprehended(program, around).is_some() && is_followed(around);
    }
    let mut uses = key_uses(program, tree, each, pass.key)
        .into_iter()
        .peekable();
    uses.peek().is_some()
        && uses.all(|node| {
            let up = tree.parent(node);
            let on = tree.child(up, "value").map(here);
            tree.is(up, "subscript") && on.is_some_and(&is_followed)
        })
}

/// Where the key of a loop is used.
fn key_uses(program: &PythonProgram<'_>, tree: &Syntax<'_>, each: At, key: &str) -> Vec<NodeId> {
    let left = tree.child(each.node, "left");
    let inner = left.into_iter().flat_map(|left| tree.subtree(left));
    let declared: Vec<NodeId> = inner.collect();
    let named = declared
        .iter()
        .find(|node| tree.text(**node) == key && tree.is(**node, "identifier"));
    let name = named.and_then(|node| {
        program.name_at(At {
            node: *node,
            ..each
        })
    });
    let places = name.map(|name| program.places(each.file, name).collect::<Vec<_>>());
    let mut places = places.unwrap_or_default();
    places.retain(|place| !declared.contains(place));
    places
}
