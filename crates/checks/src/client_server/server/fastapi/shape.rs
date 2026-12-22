//! The fields of the models of a FastAPI function, and what the function gives.
//!
//! Read 2026-12-22 on https://fastapi.tiangolo.com/tutorial/body/,
//! https://fastapi.tiangolo.com/tutorial/response-model/ and
//! https://fastapi.tiangolo.com/advanced/response-directly/: the answer holds what the declared
//! model lets through, unless the function gives back a response of its own.

use std::collections::HashSet;

use super::middleware::is_refusal;
use super::parameters;
use super::python::{Found, PyAt, PyModule, Python};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::tree::NodeId;

/// The expressions looked at for a response of the function's own.
const MAX_ANSWERS: usize = 200;

/// The fields a request is refused without, in its body or its query, and those of the answer.
pub(super) fn fields(
    python: &Python<'_>,
    call: PyAt,
    handler: Option<PyAt>,
    above: &Pattern,
) -> (Fields, Fields) {
    let Some(function) = handler else {
        return (
            Fields::not_shown(),
            declared(python, call).unwrap_or_else(Fields::not_shown),
        );
    };
    // `prefix="/shops/{shop}"`: a parameter may be filled from there.
    let filled_above = above.0.iter().any(|part| !matches!(part, Part::Text(_)));
    let needs = parameters::needs(python, call, function, filled_above);
    (needs, gives(python, call, function))
}

/// Whether `Query(...)` and its likes give no default: nothing or `...` stands first.
pub(super) fn no_default(module: &PyModule<'_>, call: PyAt) -> bool {
    if module.takes_more(call.node) || module.keyword(call.node, "default_factory").is_some() {
        return false;
    }
    let first = module
        .keyword(call.node, "default")
        .or_else(|| module.arguments(call.node).first().copied());
    first.is_none_or(|f| module.tree.is(f, "ellipsis"))
}

/// The model of the repository a type names.
pub(super) fn model(python: &Python<'_>, kind: PyAt) -> Option<PyAt> {
    match python.value(kind) {
        Found::Code(class) if python.kind(class) == "class_definition" => {
            chain(python, class).map(|_| class)
        }
        _ => None,
    }
}

/// The classes from `class` up to Pydantic's own, or `None` when the way there is not shown.
fn chain(python: &Python<'_>, class: PyAt) -> Option<Vec<PyAt>> {
    let mut all = Vec::new();
    let mut open = vec![class];
    let mut is_model = false;
    while let Some(at) = open.pop() {
        if all.contains(&at) {
            continue;
        }
        if all.len() >= MAX_FOLLOW {
            return None;
        }
        all.push(at);
        for base in python.bases(at) {
            match python.value(base) {
                Found::Code(b) if python.kind(b) == "class_definition" => open.push(b),
                Found::Package("pydantic" | "sqlmodel", path)
                    if matches!(path.last(), Some(&("BaseModel" | "SQLModel"))) =>
                {
                    is_model = true;
                }
                _ => return None,
            }
        }
    }
    is_model.then_some(all)
}

/// Whether a model is written in forms that keep the names of its attributes and fill none in.
/// The settings, validators and `Field` options below are those of Pydantic that do.
fn keeps_names(module: &PyModule<'_>, class: NodeId) -> bool {
    let tree = &module.tree;
    let named = |call: NodeId, known: &dyn Fn(&str) -> bool| {
        let list = tree.child(call, "arguments");
        list.is_some_and(|l| {
            tree.children(l).all(|n| match tree.kind(n) {
                "keyword_argument" => tree.child(n, "name").is_some_and(|n| known(tree.text(n))),
                "dictionary_splat" | "list_splat" => false,
                _ => true,
            })
        })
    };
    let in_heading = tree.child(class, "superclasses").is_none_or(|l| {
        tree.children(l).all(|n| {
            !tree.is(n, "keyword_argument")
                || tree
                    .child(n, "name")
                    .is_some_and(|n| is_setting(tree.text(n)))
        })
    });
    let Some(body) = tree.child(class, "body") else {
        return false;
    };
    in_heading
        && tree
            .children(body)
            .all(|statement| match tree.kind(statement) {
                "pass_statement" | "comment" => true,
                "function_definition" => {
                    // A method of its own, and none of those Pydantic calls.
                    let name = tree.child(statement, "name").map_or("", |n| tree.text(n));
                    !name.starts_with("__") && !name.starts_with("model_")
                }
                "decorated_definition" => tree
                    .children(statement)
                    .filter(|n| tree.is(*n, "decorator"))
                    .all(|d| {
                        let Some(written) = tree.children(d).next() else {
                            return false;
                        };
                        let (name, call) = match tree.child(written, "function") {
                            Some(function) => (tree.text(function), Some(written)),
                            None => (tree.text(written), None),
                        };
                        match (name, call) {
                            ("property" | "classmethod" | "staticmethod" | "computed_field", _) => {
                                true
                            }
                            ("field_validator", Some(call)) => {
                                let mode = module.keyword(call, "mode").map(|m| tree.text(m));
                                matches!(mode, None | Some("\"after\"" | "'after'"))
                                    && !module.takes_more(call)
                            }
                            ("validator", Some(call)) => {
                                named(call, &|n| matches!(n, "allow_reuse" | "each_item"))
                            }
                            _ => false,
                        }
                    }),
                "expression_statement" => {
                    tree.children(statement).all(|part| match tree.kind(part) {
                        "string" | "ellipsis" => true,
                        "assignment" => {
                            let left = tree.child(part, "left").map_or("", |l| tree.text(l));
                            let right = tree.child(part, "right");
                            if left == "model_config" {
                                return right
                                    .is_some_and(|r| tree.is(r, "call") && named(r, &is_setting));
                            }
                            // `a: str = Field(...)`.
                            right.is_none_or(|r| !tree.is(r, "call") || named(r, &is_option))
                        }
                        _ => false,
                    })
                }
                _ => false,
            })
}

/// Settings of a model that change no name and fill nothing in.
fn is_setting(name: &str) -> bool {
    matches!(
        name,
        "from_attributes"
            | "orm_mode"
            | "extra"
            | "frozen"
            | "title"
            | "strict"
            | "use_enum_values"
            | "validate_assignment"
            | "validate_default"
            | "arbitrary_types_allowed"
            | "str_strip_whitespace"
            | "json_schema_extra"
            | "protected_namespaces"
            | "table"
    )
}

/// Options of `Field` that change no name.
fn is_option(name: &str) -> bool {
    matches!(
        name,
        "default"
            | "default_factory"
            | "title"
            | "description"
            | "example"
            | "examples"
            | "gt"
            | "ge"
            | "lt"
            | "le"
            | "multiple_of"
            | "min_length"
            | "max_length"
            | "pattern"
            | "regex"
            | "min_items"
            | "max_items"
            | "max_digits"
            | "decimal_places"
            | "strict"
            | "frozen"
            | "json_schema_extra"
            | "primary_key"
            | "foreign_key"
            | "index"
            | "unique"
            | "nullable"
    )
}

/// The attributes of a model: the name and the parts of `name: type = value`.
fn attributes<'s>(python: &Python<'s>, class: PyAt) -> Option<Vec<(&'s str, PyAt)>> {
    let mut found: Vec<(&str, PyAt)> = Vec::new();
    for class in chain(python, class)? {
        let module = python.module(class.file)?;
        if !keeps_names(module, class.node) {
            return None;
        }
        let tree = &module.tree;
        let body = tree.child(class.node, "body")?;
        for statement in tree.children(body) {
            let Some(assignment) = tree.child_of_kind(statement, "assignment") else {
                continue;
            };
            let (Some(name), Some(kind)) = (
                tree.child(assignment, "left"),
                tree.child(assignment, "type"),
            ) else {
                continue;
            };
            let name = tree.text(name);
            let is_own = name.starts_with('_') || tree.text(kind).starts_with("ClassVar");
            // The nearest class wins.
            if !is_own && !found.iter().any(|(n, _)| *n == name) {
                found.push((
                    name,
                    PyAt {
                        file: class.file,
                        node: assignment,
                    },
                ));
            }
        }
    }
    Some(found)
}

/// The attributes a request is refused without.
pub(super) fn required(python: &Python<'_>, class: PyAt) -> Fields {
    let Some(attributes) = attributes(python, class) else {
        return Fields::not_shown();
    };
    let mut fields = Fields::none();
    for (name, at) in attributes {
        let Some(module) = python.module(at.file) else {
            return Fields::not_shown();
        };
        let tree = &module.tree;
        let kind = tree.child(at.node, "type").map_or("", |k| tree.text(k));
        let needed = match tree.child(at.node, "right") {
            None => true,
            Some(value) if tree.is(value, "ellipsis") => true,
            Some(value) if tree.is(value, "call") => {
                let is_field = tree
                    .child(value, "function")
                    .is_some_and(|f| tree.text(f).ends_with("Field"));
                let call = PyAt {
                    file: at.file,
                    node: value,
                };
                is_field && no_default(module, call)
            }
            Some(_) => false,
        };
        // Version 1 of Pydantic gives `Optional[str]` a default and version 2 does not.
        let may_be_none = kind.starts_with("Optional") || kind.contains("None");
        match (needed, may_be_none || kind.contains("Annotated")) {
            (true, false) => fields.add(name),
            (true, true) => fields.complete = false,
            (false, _) => {}
        }
    }
    fields
}

/// What `response_model` lets through, or `None` when the call names none.
fn declared(python: &Python<'_>, call: PyAt) -> Option<Fields> {
    let module = python.module(call.file)?;
    let changes = [
        "response_model_include",
        "response_model_exclude",
        "response_model_by_alias",
        "response_class",
    ];
    if module.takes_more(call.node)
        || changes
            .iter()
            .any(|k| module.keyword(call.node, k).is_some())
    {
        return Some(Fields::not_shown());
    }
    let given = module.keyword(call.node, "response_model")?;
    if module.tree.is(given, "none") {
        return None;
    }
    Some(of_type(
        python,
        PyAt {
            file: call.file,
            node: given,
        },
    ))
}

fn of_type(python: &Python<'_>, kind: PyAt) -> Fields {
    let class = model(python, kind).and_then(|class| {
        let extra = chain(python, class)?.iter().any(|c| {
            python.text(*c).contains("extra") || python.text(*c).contains("computed_field")
        });
        let mut fields: Fields = attributes(python, class)?
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect();
        fields.complete &= !extra;
        Some(fields)
    });
    class.unwrap_or_else(Fields::not_shown)
}

fn gives(python: &Python<'_>, call: PyAt, function: PyAt) -> Fields {
    if let Some(mut fields) = declared(python, call) {
        fields.complete = fields.complete && !answers_itself(python, function);
        return fields;
    }
    let Some(module) = python.module(function.file) else {
        return Fields::not_shown();
    };
    let here = |node| PyAt {
        file: function.file,
        node,
    };
    // `response_model=None` turns the filter by the return type off.
    let off = python
        .module(call.file)
        .is_some_and(|m| m.keyword(call.node, "response_model").is_some());
    let kind = module.tree.child(function.node, "return_type");
    let kind = kind.filter(|_| !off).map(here);
    if let Some(kind) = kind.filter(|k| model(python, *k).is_some()) {
        let mut fields = of_type(python, kind);
        fields.complete = fields.complete && !answers_itself(python, function);
        return fields;
    }
    let returns = python.returns(function);
    if returns.is_empty() {
        return Fields::not_shown();
    }
    let mut fields = Fields::none();
    for returned in returns {
        fields.extend(&keys(python, returned));
    }
    // Any other type may leave out what it does not name.
    fields.complete &= kind.is_none_or(|k| lets_all_through(python.text(k)));
    fields
}

/// Whether a return type keeps every key of a `dict`.
fn lets_all_through(written: &str) -> bool {
    let name = written.split('[').next().unwrap_or(written);
    let name = name.rsplit('.').next().unwrap_or(name);
    matches!(name.trim(), "dict" | "Dict" | "Mapping" | "Any")
}

/// Whether a function may give back a response of its own, which FastAPI sends as it is. One that
/// refuses the request is no answer to read fields of.
fn answers_itself(python: &Python<'_>, function: PyAt) -> bool {
    let mut open = python.returns(function);
    let mut seen: HashSet<PyAt> = HashSet::from([function]);
    while let Some(at) = open.pop() {
        if !seen.insert(at) {
            continue;
        }
        let Some(module) = python.module(at.file).filter(|_| seen.len() <= MAX_ANSWERS) else {
            return true;
        };
        let tree = &module.tree;
        let here = |node| PyAt {
            file: at.file,
            node,
        };
        match tree.kind(at.node) {
            "parenthesized_expression"
            | "await"
            | "boolean_operator"
            | "conditional_expression" => {
                open.extend(tree.children(at.node).map(here));
            }
            "call" if !is_refusal(module, at.node) => {
                let Some(called) = tree.child(at.node, "function").map(here) else {
                    continue;
                };
                if makes_response(python, called) {
                    return true;
                }
                // What a function of the repository gives back.
                match python.value(called) {
                    Found::Code(f) if python.kind(f) == "function_definition" && seen.insert(f) => {
                        open.extend(python.returns(f));
                    }
                    _ => {}
                }
            }
            "identifier" => match python.value(at) {
                Found::Code(value) => open.push(value),
                Found::Param(owner, index) => {
                    let list = python
                        .module(owner.file)
                        .and_then(|m| m.tree.child(owner.node, "parameters").map(|l| (m, l)));
                    let written = list
                        .and_then(|(m, l)| m.tree.children(l).nth(index).map(|p| m.tree.text(p)));
                    if written.is_none_or(|w| w.contains("Response")) {
                        return true;
                    }
                }
                // Given a value in more than one place.
                Found::Unknown => {
                    let name = tree.text(at.node);
                    let given = tree.subtree(tree.scope(at.node)).filter(|n| {
                        tree.is(*n, "assignment")
                            && tree.child(*n, "left").is_some_and(|l| tree.text(l) == name)
                    });
                    open.extend(given.filter_map(|n| tree.child(n, "right")).map(here));
                }
                _ => {}
            },
            _ => {}
        }
    }
    false
}

/// Whether a call of `called` makes a response: `JSONResponse(...)`.
fn makes_response(python: &Python<'_>, called: PyAt) -> bool {
    match python.value(called) {
        Found::Code(at) => match python.kind(at) {
            "class_definition" => is_response(python, at),
            _ => false,
        },
        Found::Package(_, path) => path.last().is_some_and(|name| name.ends_with("Response")),
        _ => python.text(called).ends_with("Response"),
    }
}

/// Whether a class of the repository is a response of FastAPI, or may be one.
fn is_response(python: &Python<'_>, class: PyAt) -> bool {
    let mut open = vec![class];
    for _ in 0..MAX_FOLLOW {
        let Some(class) = open.pop() else {
            return false;
        };
        for base in python.bases(class) {
            match python.value(base) {
                Found::Code(b) if python.kind(b) == "class_definition" => open.push(b),
                _ if python.text(base).ends_with("Response") => return true,
                _ => {}
            }
        }
    }
    true
}

/// The keys of a `dict` written on the spot or named before.
fn keys(python: &Python<'_>, at: PyAt) -> Fields {
    let Found::Code(value) = python.value(at) else {
        return Fields::not_shown();
    };
    let Some(module) = python.module(value.file) else {
        return Fields::not_shown();
    };
    let tree = &module.tree;
    if !tree.is(value.node, "dictionary") {
        return Fields::not_shown();
    }
    let mut fields = Fields::none();
    // One that is named may get more keys later.
    fields.complete = value == at;
    for member in tree.children(value.node) {
        let key = tree.child(member, "key").map(|node| {
            python.string(PyAt {
                file: value.file,
                node,
            })
        });
        match key {
            Some(key) if key.whole => fields.add(&key.start),
            _ => fields.complete = false,
        }
    }
    fields
}
