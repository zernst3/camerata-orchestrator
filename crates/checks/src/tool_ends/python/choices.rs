//! The values of an `Enum` class.

use std::collections::BTreeSet;

use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::form::{About, ValueKind};

/// What a field says whose type is written at `kind`, when that is an `Enum` whose values the code
/// shows: `Kind`, `Kind | None`, `Optional[Kind]`.
pub(super) fn with_choices(program: &PythonProgram<'_>, kind: At, mut about: About) -> About {
    if about.kind.is_some() || about.values.is_some() {
        return about;
    }
    let Some(tree) = program.tree(kind.file) else {
        return about;
    };
    let mut names = tree.subtree(kind.node).filter(|node| {
        tree.is(*node, "identifier") && !matches!(tree.text(*node), "Optional" | "None")
    });
    let (Some(only), None) = (names.next(), names.next()) else {
        return about;
    };
    // `list[Kind]` holds some of them.
    let around = tree.text(kind.node).replace(tree.text(only), "");
    if !matches!(
        around.replace(' ', "").as_str(),
        "" | "|None" | "None|" | "Optional[]"
    ) {
        return about;
    }
    if let Some((values, is_text)) = of_enum(program, At { node: only, ..kind }) {
        about.values = Some(values);
        about.kind = is_text.then_some(ValueKind::Text);
    }
    about
}

/// Every value of `class Kind(str, Enum)`, when all of them are texts that the code writes out, and
/// whether each is a text itself.
pub(super) fn of_enum(program: &PythonProgram<'_>, at: At) -> Option<(BTreeSet<String>, bool)> {
    let Value::Code(class) = program.value(at) else {
        return None;
    };
    let tree = program.tree(class.file)?;
    if !tree.is(class.node, "class_definition") {
        return None;
    }
    let bases = tree.children(tree.child(class.node, "superclasses")?);
    let bases: Vec<&str> = bases
        .map(|base| tree.text(base).rsplit('.').next().unwrap_or_default())
        .collect();
    let is_text = match bases.as_slice() {
        ["StrEnum"] | ["str", "Enum"] => true,
        ["Enum"] => false,
        _ => return None,
    };
    let mut values = BTreeSet::new();
    for line in tree.children(tree.child(class.node, "body")?) {
        let line = match tree.kind(line) {
            "expression_statement" => tree.children(line).next(),
            _ => None,
        };
        let Some(line) = line.filter(|n| tree.is(*n, "assignment")) else {
            continue;
        };
        let value = tree.child(line, "right")?;
        // `auto()` is worked out.
        values.insert(program.text(At {
            node: value,
            ..class
        })?);
    }
    (!values.is_empty()).then_some((values, is_text))
}

/// `[kind.value for kind in Kind]`.
pub(super) fn of_each(program: &PythonProgram<'_>, list: At) -> Option<BTreeSet<String>> {
    let tree = program.tree(list.file)?;
    let body = tree.child(list.node, "body")?;
    let mut clauses = tree.children(list.node).filter(|node| *node != body);
    let (Some(clause), None) = (clauses.next(), clauses.next()) else {
        return None;
    };
    let one = tree.text(tree.child(clause, "left")?);
    let over = tree.child(clause, "right")?;
    let is_it = tree.is(clause, "for_in_clause") && tree.text(body) == format!("{one}.value");
    let found = of_enum(program, At { node: over, ..list }).filter(|_| is_it)?;
    Some(found.0)
}
