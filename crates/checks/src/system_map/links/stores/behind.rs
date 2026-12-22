//! Every model of Mongoose that a name or a document may stand for. A name can get one of two
//! values, and the first one alone would be a wrong answer that looks sure.

use std::collections::{BTreeSet, HashSet};

use super::models::{table_in, Table};
use super::*;
use crate::client_server::syntax::module::Binding;

/// Expressions that are looked at for one name.
const MAX_BEHIND: usize = 200;

#[derive(Debug, Default)]
pub(super) struct Models {
    pub names: BTreeSet<String>,
    /// Whether one of the values has no model that the code shows.
    pub open: bool,
}

/// Expressions still to look at. Each is looked at once, so names that are given to each other end.
struct Open {
    next: Vec<At>,
    seen: HashSet<At>,
}

impl Open {
    fn new(at: At) -> Self {
        Open {
            next: vec![at],
            seen: HashSet::new(),
        }
    }

    /// The next value that is no name, no choice and no call of a function of the app: these are
    /// followed to what they give. `None` for one that is not shown.
    fn value<'s>(&mut self, code: Code<'_, 's>, stops: impl Fn(At) -> bool) -> Option<Found<'s>> {
        while let Some(at) = self.next.pop() {
            let bare = code.bare(at);
            if !self.seen.insert(bare) {
                continue;
            }
            if self.seen.len() > MAX_BEHIND {
                self.next.clear();
                return Some(Found::NotShown);
            }
            if stops(bare) {
                return Some(Found::Value(Value::Code(bare)));
            }
            let value = code.program.value(bare);
            let Value::Code(made) = value else {
                let given = code.program.given(bare);
                if matches!(value, Value::Unknown | Value::Absent) && !given.is_empty() {
                    self.next.extend(given);
                    continue;
                }
                if matches!(&value, Value::Global(path) if path.as_slice() == ["undefined"]) {
                    continue;
                }
                let further = code.values(bare);
                let shown = further.iter().filter_map(|v| match v {
                    Value::Code(to) => Some(*to),
                    _ => None,
                });
                let shown: Vec<At> = shown.filter(|to| *to != bare).collect();
                if !shown.is_empty() && shown.len() == further.len() {
                    self.next.extend(shown);
                    continue;
                }
                return Some(Found::Value(value));
            };
            if made != bare {
                self.next.push(made);
                continue;
            }
            let side = |field: &str| code.child(made, field);
            match code.kind(made) {
                "ternary_expression" => {
                    self.next.extend(side("consequence"));
                    self.next.extend(side("alternative"));
                }
                "binary_expression" => {
                    // `x && y` gives nothing or `y`.
                    let sign = side("operator").map_or("", |o| code.text(o));
                    self.next.extend(side("left").filter(|_| sign != "&&"));
                    self.next.extend(side("right"));
                }
                "assignment_expression" | "augmented_assignment_expression" => {
                    self.next.extend(side("right"));
                }
                "null" | "undefined" | "false" => {}
                "call_expression" => match code.program.callee(made) {
                    Some(function) => {
                        let returns = code.program.returns(function);
                        if returns.is_empty() {
                            return Some(Found::NotShown);
                        }
                        self.next.extend(returns);
                    }
                    None => return Some(Found::Value(Value::Code(made))),
                },
                _ => return Some(Found::Value(Value::Code(made))),
            }
        }
        None
    }
}

enum Found<'s> {
    Value(Value<'s>),
    NotShown,
}

/// The models that an expression stands for: `Order` in `Order.find()`.
pub(super) fn models(code: Code<'_, '_>, at: At) -> Models {
    let mut out = Models::default();
    let mut open = Open::new(at);
    while let Some(found) = open.value(code, |_| false) {
        let table = match found {
            Found::Value(value) => table_in(code, value),
            Found::NotShown => None,
        };
        match table {
            Some(Table::Named(name, Some("MongoDB"))) => {
                out.names.insert(name);
            }
            _ => out.open = true,
        }
    }
    out
}

/// The models of the document, or of the documents, that an expression gives.
pub(super) fn models_of_document(code: Code<'_, '_>, at: At) -> Models {
    /// Methods of a list or a query that give some of the same documents.
    const KEEPS: &[&str] = &[
        "at",
        "concat",
        "exec",
        "filter",
        "find",
        "findLast",
        "limit",
        "pop",
        "populate",
        "reverse",
        "select",
        "session",
        "shift",
        "skip",
        "slice",
        "sort",
        "toReversed",
        "toSorted",
        "where",
    ];
    /// Methods that give something else.
    const TURNS: &[&str] = &[
        "entries",
        "flatMap",
        "keys",
        "map",
        "reduce",
        "reduceRight",
        "then",
        "transform",
    ];
    let mut out = Models::default();
    let mut open = Open::new(at);
    while let Some(found) = open.value(code, |at| list_behind(code, at).is_some()) {
        let Found::Value(Value::Code(made)) = found else {
            out.open = true;
            continue;
        };
        if let Some(list) = list_behind(code, made) {
            open.next.push(list);
            continue;
        }
        match code.kind(made) {
            "array" => open.next.extend(code.children(made)),
            "spread_element" => open.next.extend(code.children(made)),
            "new_expression" => {
                let of = code.child(made, "constructor").map(|c| models(code, c));
                add(&mut out, of.unwrap_or_default());
            }
            "call_expression" => {
                let Some((object, method)) = code.method(made) else {
                    out.open = true;
                    continue;
                };
                let of = models(code, object);
                // `Order.find().byOwner(id)` is one query, and `(await list).other()` is not.
                let is_chain = code.kind(object) == "call_expression" && !TURNS.contains(&method);
                if !of.names.is_empty() {
                    add(&mut out, of);
                } else if is_chain || KEEPS.contains(&method) {
                    open.next.push(object);
                    if method == "concat" {
                        open.next.extend(code.arguments(made));
                    }
                } else {
                    out.open = true;
                }
            }
            _ => out.open = true,
        }
    }
    out
}

fn add(out: &mut Models, more: Models) {
    out.open |= more.open || more.names.is_empty();
    out.names.extend(more.names);
}

/// The list that an expression is one of: `list` for `const [order] = list`,
/// `for (const order of list)`, `list.map((order) => ...)` and `list[0]`.
fn list_behind(code: Code<'_, '_>, at: At) -> Option<At> {
    code.program.list_of(at).or_else(|| match code.kind(at) {
        "identifier" => list_of_callback(code, at),
        "subscript_expression" => code.child(at, "object"),
        _ => None,
    })
}

/// `list` for the `order` of `list.map((order) => ...)`.
fn list_of_callback(code: Code<'_, '_>, name: At) -> Option<At> {
    const EACH: &[&str] = &[
        "every", "filter", "find", "flatMap", "forEach", "map", "some",
    ];
    let module = code.program.module(name.file)?;
    let binding = module.binding(module.tree.text(name.node), name.node)?;
    let Binding::Param(param) = binding else {
        return None;
    };
    if param.index != 0 || !param.path.is_empty() {
        return None;
    }
    let function = At {
        file: name.file,
        node: param.function,
    };
    let arguments = code.around(function)?;
    let call = code.around(arguments)?;
    let is_argument = code.kind(arguments) == "arguments";
    let (list, method) = code.method(call).filter(|_| is_argument)?;
    EACH.contains(&method).then_some(list)
}
