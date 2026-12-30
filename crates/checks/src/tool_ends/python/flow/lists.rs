//! Lists and tables that hold a tool for each name: which name leads to what.

use super::{operator, Flow};
use crate::client_server::syntax::tree::Syntax;
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::python::dicts::{dict, members, outside};
use crate::tool_ends::python::held::given_to_class;
use crate::tool_ends::python::roles::operands;

/// Lists put into one another.
const MAX_LISTS: usize = 8;

impl<'s> Flow<'_, '_, 's> {
    /// The texts in a list, a tuple, a set or the keys of a dict, when all are shown.
    pub(in crate::tool_ends::python) fn texts(&self, at: At) -> Option<Vec<String>> {
        let program = self.program;
        if let Some(table) = dict(program, at) {
            let found = members(program, table);
            let keys = found.list.into_iter().map(|(key, _)| key);
            return found.whole.then(|| keys.collect());
        }
        let Value::Code(list) = program.value(at) else {
            return None;
        };
        if !program.changes(list).is_empty() {
            return None;
        }
        let tree = program.tree(list.file)?;
        match tree.kind(list.node) {
            "list" | "tuple" | "set" | "binary_operator" => {
                let items = items(program, list, MAX_LISTS)?.into_iter();
                items.map(|item| program.text(item)).collect()
            }
            "list_comprehension" | "set_comprehension" | "generator_expression" => {
                self.texts_by(tree, list)
            }
            "call" => {
                let arguments = program.arguments(list);
                let is_keys = program
                    .child(list, "function")
                    .and_then(|f| {
                        Some((program.child(f, "object")?, program.child(f, "attribute")?))
                    })
                    .filter(|(_, method)| program.source(*method) == "keys");
                if let Some((on, _)) = is_keys {
                    return self.texts(on);
                }
                let makes = matches!(
                    outside(program, list)?.as_str(),
                    "builtins.set" | "builtins.frozenset" | "builtins.tuple" | "builtins.list"
                );
                let first = arguments.first().filter(|_| makes)?;
                self.texts(At {
                    node: first.value,
                    ..list
                })
            }
            _ => None,
        }
    }

    /// The items of the list in `(t for t in LIST if t["name"] == name)`.
    pub(super) fn found_in(
        &self,
        tree: &Syntax<'s>,
        generator: At,
    ) -> Option<Option<Vec<(String, At)>>> {
        let program = self.program;
        let here = |node| At { node, ..generator };
        if !tree.is(generator.node, "generator_expression") {
            return None;
        }
        let body = tree.child(generator.node, "body")?;
        let each = tree.child_of_kind(generator.node, "for_in_clause")?;
        let condition = tree.child_of_kind(generator.node, "if_clause");
        let each_is_all = condition.is_none();
        let asks = match condition {
            Some(condition) => tree.children(condition).next()?,
            None => body,
        };
        let item = tree.text(tree.child(each, "left")?);
        let sides = operands(tree, asks);
        let [one, other] = sides.as_slice() else {
            return None;
        };
        let other = if self.is_name(here(*one)) { other } else { one };
        let is_asked = operator(tree, asks) == "=="
            && (self.is_name(here(*one)) || sides.iter().any(|s| self.is_name(here(*s))));
        // `any(tool["name"] == name for tool in TOOLS)`.
        let is_kept = tree.text(body) == item || (asks == body && each_is_all);
        if !is_asked || !is_kept {
            return None;
        }
        let path = path_from(program, here(*other), item)?;
        Some(self.items_by(here(tree.child(each, "right")?), &path))
    }

    /// The items of a list, each with the text it has under `path`.
    fn items_by(&self, list: At, path: &[String]) -> Option<Vec<(String, At)>> {
        let items = items(self.program, list, MAX_LISTS)?.into_iter();
        items
            .map(|item| Some((text_under(self.program, item, path)?, item)))
            .collect()
    }

    /// `[tool["name"] for tool in TOOLS]`.
    fn texts_by(&self, tree: &Syntax<'s>, made: At) -> Option<Vec<String>> {
        let here = |node| At { node, ..made };
        if tree.child_of_kind(made.node, "if_clause").is_some() {
            return None;
        }
        let each = tree.child_of_kind(made.node, "for_in_clause")?;
        let item = tree.text(tree.child(each, "left")?);
        let path = path_from(self.program, here(tree.child(made.node, "body")?), item)?;
        let named = self.items_by(here(tree.child(each, "right")?), &path)?;
        Some(named.into_iter().map(|(name, _)| name).collect())
    }

    /// The entries of `{tool.name: tool for tool in TOOLS}`, also with `tool.run` as the value.
    pub(super) fn made_entries(&self, table: At) -> Option<Vec<(String, At)>> {
        let program = self.program;
        let Value::Code(made) = program.value(table) else {
            return None;
        };
        let tree = program.tree(made.file)?;
        let here = |node| At { node, ..made };
        let is_made = tree.is(made.node, "dictionary_comprehension")
            && tree.child_of_kind(made.node, "if_clause").is_none()
            && program.changes(made).is_empty();
        let pair = tree.child(made.node, "body").filter(|_| is_made)?;
        let each = tree.child_of_kind(made.node, "for_in_clause")?;
        let item = tree.text(tree.child(each, "left")?);
        let value = here(tree.child(pair, "value")?);
        let to = match program.source(value) == item {
            true => Vec::new(),
            false => path_from(program, value, item)?,
        };
        let path = path_from(program, here(tree.child(pair, "key")?), item)?;
        let named = self.items_by(here(tree.child(each, "right")?), &path)?;
        let values = named.into_iter();
        let values = values.map(|(name, item)| Some((name, under(program, item, &to)?)));
        values.collect()
    }
}

/// The items of a list, a tuple or a set, with those of the lists that are put into it. `None`
/// when not all of them are shown.
fn items(program: &PythonProgram<'_>, list: At, left: usize) -> Option<Vec<At>> {
    let left = left.checked_sub(1)?;
    let Value::Code(list) = program.value(list) else {
        return None;
    };
    let tree = program.tree(list.file)?;
    let here = |node| At { node, ..list };
    if !program.changes(list).is_empty() {
        return None;
    }
    let mut found = Vec::new();
    match tree.kind(list.node) {
        "list" | "tuple" | "set" => {
            for node in tree.children(list.node) {
                if tree.is(node, "list_splat") {
                    found.extend(items(program, here(tree.children(node).next()?), left)?);
                } else {
                    found.push(here(node));
                }
            }
        }
        "binary_operator" if tree.text(tree.child(list.node, "operator")?) == "+" => {
            for side in ["left", "right"] {
                found.extend(items(program, here(tree.child(list.node, side)?), left)?);
            }
        }
        _ => return None,
    }
    Some(found)
}

/// The text that `item` has under the keys of `path`.
fn text_under(program: &PythonProgram<'_>, item: At, path: &[String]) -> Option<String> {
    program.text(under(program, item, path)?)
}

/// What `item` has under the keys of `path`.
fn under(program: &PythonProgram<'_>, item: At, path: &[String]) -> Option<At> {
    let mut at = item;
    for key in path {
        at = match dict(program, at) {
            Some(dict) => members(program, dict).get(key)?,
            None => match program.attribute(at, key) {
                Value::Code(value) => value,
                _ => match program.value(at) {
                    Value::Code(made) => given_to_class(program, made, key)?,
                    _ => return None,
                },
            },
        };
    }
    Some(at)
}

/// The keys behind `item` in `item["function"]["name"]`.
fn path_from(program: &PythonProgram<'_>, at: At, item: &str) -> Option<Vec<String>> {
    let mut path = Vec::new();
    let mut on = at;
    while program.kind(on) != "identifier" {
        let (key, inner) = match program.kind(on) {
            "subscript" => (
                program.text(program.child(on, "subscript")?)?,
                program.child(on, "value")?,
            ),
            "attribute" => (
                program.source(program.child(on, "attribute")?).to_string(),
                program.child(on, "object")?,
            ),
            _ => return None,
        };
        path.push(key);
        on = inner;
    }
    path.reverse();
    (!path.is_empty() && program.source(on) == item).then_some(path)
}
