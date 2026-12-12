//! What both lowerings share.

use tree_sitter::Node;

use super::form::{Binding, Expr, FileForm, Function, Lines};

/// How deep an expression is lowered. Deeper parts read as [`super::form::Expr::Deep`], which
/// the trace treats as not followed, never as nothing.
pub(crate) const MAX_DEPTH: usize = 120;

/// The 1-based lines a node spans.
pub(crate) fn lines(node: Node<'_>) -> Lines {
    let line = |row: usize| u32::try_from(row + 1).unwrap_or(u32::MAX);
    Lines {
        start: line(node.start_position().row),
        end: line(node.end_position().row),
    }
}

/// Add a function to the form and return its index, noting a name declared twice.
pub(crate) fn push_function(form: &mut FileForm, function: Function) -> usize {
    if let Some(name) = &function.name {
        if form.functions.iter().any(|f| f.name.as_ref() == Some(name)) {
            form.ambiguous_functions.insert(name.clone());
        }
    }
    form.functions.push(function);
    form.functions.len() - 1
}

/// Methods that add to the list, dict or object they are called on (`messages.push(m)`,
/// `messages.append(m)`, `context.update(extra)`): their arguments are one more value of the
/// receiver's name, so a message added after the list is written is read (#459 round 1).
pub(crate) const MUTATING_METHODS: &[&str] = &[
    "push",
    "unshift",
    "splice",
    "append",
    "extend",
    "insert",
    "add",
    "update",
    "set",
    "setdefault",
];

/// The name at the root of a field chain (`messages[1]["content"]` gives `messages`).
pub(crate) fn root_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name { name, .. } => Some(name),
        Expr::Member { base, .. } => root_name(base),
        _ => None,
    }
}

/// A change written through a field of a name (`name.field = v`, `name[k] = v`,
/// `name[k].field = v`): one more value of the root name, declaring nothing.
pub(crate) fn field_write(target: &Expr, value: Expr) -> Option<(String, Binding)> {
    match target {
        Expr::Member { .. } => root_name(target).map(|name| {
            (
                name.to_string(),
                Binding {
                    value,
                    path: Vec::new(),
                    declares: false,
                },
            )
        }),
        _ => None,
    }
}

/// A call of a [`MUTATING_METHODS`] method on a name or a field of one: its arguments, as one
/// list, are one more value of the root name.
pub(crate) fn mutation(call: &Expr) -> Option<(String, Binding)> {
    let Expr::Call { callee, args, at } = call else {
        return None;
    };
    let Expr::Member {
        base,
        field: Some(method),
        ..
    } = callee.as_ref()
    else {
        return None;
    };
    if !MUTATING_METHODS.contains(&method.as_str()) {
        return None;
    }
    let name = root_name(base)?;
    Some((
        name.to_string(),
        Binding {
            value: Expr::Array {
                items: args.iter().map(|a| a.value.clone()).collect(),
                at: *at,
            },
            path: Vec::new(),
            declares: false,
        },
    ))
}

/// Move each change a function makes to a name it does not declare (an assignment in a
/// callback, a `list.append` in a nested function, a `global` name) to the function that
/// declares the name, or to the module. The trace reads a name's values in the function that
/// declares it, so a value added from a nested function is never lost. A name declared nowhere
/// in the file keeps its values where they are.
pub(crate) fn hoist_outer_writes(form: &mut FileForm) {
    for index in 0..form.functions.len() {
        let function = &form.functions[index];
        let moving: Vec<String> = function
            .bindings
            .iter()
            .filter(|(name, bindings)| {
                let outer = function.outer_names.contains(*name);
                let declared = !outer && bindings.iter().any(|b| b.declares);
                let param = function.params.iter().any(|p| &p.name == *name);
                !declared && !param
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in moving {
            let Some(owner) = declaring_scope(form, form.functions[index].parent, &name) else {
                continue;
            };
            let Some(mut moved) = form.functions[index].bindings.remove(&name) else {
                continue;
            };
            for binding in &mut moved {
                binding.declares = false;
            }
            let target = match owner {
                Some(f) => &mut form.functions[f].bindings,
                None => &mut form.module,
            };
            target.entry(name).or_default().extend(moved);
        }
    }
}

/// The nearest scope from `start` outwards that declares `name`: `Some(Some(function))`, the
/// module as `Some(None)`, or `None` when no scope of the file does.
fn declaring_scope(form: &FileForm, start: Option<usize>, name: &str) -> Option<Option<usize>> {
    let mut current = start;
    while let Some(index) = current {
        let function = &form.functions[index];
        let declared = !function.outer_names.contains(name)
            && function
                .bindings
                .get(name)
                .is_some_and(|b| b.iter().any(|b| b.declares));
        if declared || function.params.iter().any(|p| p.name == name) {
            return Some(Some(index));
        }
        current = function.parent;
    }
    form.module.contains_key(name).then_some(None)
}
