//! What the type of a FastAPI parameter says about where its value comes from: a model or a list
//! stands in the body and a plain value in the query (asked of FastAPI 0.168.4 on 2026-12-22).

use super::python::{Found, PyAt, PyModule, Python};
use super::shape::model;
use crate::client_server::syntax::tree::NodeId;

/// What a type stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sort {
    Model(PyAt),
    /// `List[...]`, `dict` and several models: always in the body.
    Many,
    File,
    Plain,
    Request,
    /// `Response`, `BackgroundTasks` and the like.
    Beside,
    NotShown,
}

/// What a type stands for, and whether it may be `None`.
pub(super) fn sort(python: &Python<'_>, kind: PyAt, left: usize) -> (Sort, bool) {
    let not_shown = (Sort::NotShown, false);
    let (Some(module), Some(left)) = (python.module(kind.file), left.checked_sub(1)) else {
        return not_shown;
    };
    let tree = &module.tree;
    let here = |node| PyAt {
        file: kind.file,
        node,
    };
    match tree.kind(kind.node) {
        "type" | "parenthesized_expression" => match tree.children(kind.node).next() {
            Some(inner) => sort(python, here(inner), left),
            None => not_shown,
        },
        "binary_operator" | "union_type" => {
            let parts = tree.children(kind.node);
            let parts: Vec<PyAt> = parts
                .filter(|n| tree.field(*n) != "operator")
                .map(here)
                .collect();
            one_of(python, &parts, left)
        }
        "generic_type" | "subscript" => {
            let (name, given) = parts_of(module, kind.node);
            let given: Vec<PyAt> = given.into_iter().map(here).collect();
            match name.rsplit('.').next().unwrap_or(name) {
                "Optional" => (one_of(python, &given, left).0, true),
                "Union" => one_of(python, &given, left),
                "Annotated" => given
                    .first()
                    .map_or(not_shown, |first| sort(python, *first, left)),
                "Literal" => (Sort::Plain, false),
                "List" | "list" | "Set" | "set" | "FrozenSet" | "frozenset" | "Tuple" | "tuple"
                | "Sequence" | "Dict" | "dict" | "Mapping" => {
                    let is_file = given
                        .first()
                        .is_some_and(|g| sort(python, *g, left).0 == Sort::File);
                    (if is_file { Sort::File } else { Sort::Many }, false)
                }
                _ => not_shown,
            }
        }
        "identifier" | "attribute" => (named(python, kind, left), false),
        _ => not_shown,
    }
}

/// The name of `Dict[str, int]` and what stands in its brackets.
fn parts_of<'s>(module: &PyModule<'s>, node: NodeId) -> (&'s str, Vec<NodeId>) {
    let tree = &module.tree;
    let name = tree.children(node).next();
    let list = tree.child_of_kind(node, "type_parameter").unwrap_or(node);
    let given = tree
        .children(list)
        .filter(|n| Some(*n) != name)
        .flat_map(|n| {
            if tree.is(n, "tuple") {
                tree.children(n).collect()
            } else {
                vec![n]
            }
        })
        .collect();
    (name.map_or("", |n| tree.text(n)), given)
}

/// One of several types.
fn one_of(python: &Python<'_>, parts: &[PyAt], left: usize) -> (Sort, bool) {
    let mut found: Vec<Sort> = Vec::new();
    let mut may_be_none = false;
    for part in parts {
        if python.text(*part) == "None" {
            may_be_none = true;
            continue;
        }
        let (one, none) = sort(python, *part, left);
        may_be_none |= none;
        found.push(one);
    }
    let sort = match found.as_slice() {
        [only] => *only,
        all if all.contains(&Sort::NotShown) => Sort::NotShown,
        [_, ..] if found.iter().all(|s| *s == Sort::Plain) => Sort::Plain,
        [_, ..] => Sort::Many,
        [] => Sort::NotShown,
    };
    (sort, may_be_none)
}

fn named(python: &Python<'_>, kind: PyAt, left: usize) -> Sort {
    let written = python.text(kind);
    match written {
        "int" | "str" | "float" | "bool" | "bytes" | "UUID" | "uuid.UUID" | "date" | "datetime"
        | "datetime.date" | "datetime.datetime" | "Decimal" | "decimal.Decimal" | "Any"
        | "typing.Any" => return Sort::Plain,
        "dict" => return Sort::Many,
        _ => {}
    }
    let of_fastapi = |name: &str| match name {
        "Request" | "HTTPConnection" => Sort::Request,
        "Response" | "BackgroundTasks" | "WebSocket" | "SecurityScopes" => Sort::Beside,
        "UploadFile" => Sort::File,
        _ => Sort::NotShown,
    };
    match python.value(kind) {
        Found::Package(package, path)
            if package.starts_with("fastapi") || package.starts_with("starlette") =>
        {
            path.last().map_or(Sort::NotShown, |name| of_fastapi(name))
        }
        Found::Package("pydantic", path)
            if matches!(path.last(), Some(&("EmailStr" | "HttpUrl" | "AnyUrl"))) =>
        {
            Sort::Plain
        }
        Found::Code(class) if python.kind(class) == "class_definition" => {
            // An `Enum` of the repository is a plain value too.
            let is_enum = python
                .bases(class)
                .iter()
                .any(|b| python.text(*b).ends_with("Enum"));
            if is_enum {
                Sort::Plain
            } else {
                model(python, class).map_or(Sort::NotShown, Sort::Model)
            }
        }
        // `Names = List[str]`.
        Found::Code(at) if at != kind => sort(python, at, left).0,
        Found::Unknown => of_fastapi(written.rsplit('.').next().unwrap_or(written)),
        _ => Sort::NotShown,
    }
}

pub(super) enum Annotated {
    No,
    /// The type, and the call that says where the value comes from.
    Yes(PyAt, Option<PyAt>),
    NotShown,
}

/// The parts of `Annotated[type, call]`, also behind a name: `Own = Annotated[User, Depends(own)]`.
pub(super) fn annotated(python: &Python<'_>, kind: PyAt) -> Annotated {
    let Found::Code(at) = python.value(kind) else {
        return Annotated::No;
    };
    let Some(module) = python.module(at.file) else {
        return Annotated::No;
    };
    if !matches!(module.tree.kind(at.node), "generic_type" | "subscript") {
        return Annotated::No;
    }
    let (name, given) = parts_of(module, at.node);
    if name.rsplit('.').next() != Some("Annotated") {
        return Annotated::No;
    }
    let here = |node| {
        let mut node = node;
        while module.tree.is(node, "type") {
            match module.tree.children(node).next() {
                Some(inner) => node = inner,
                None => break,
            }
        }
        PyAt {
            file: at.file,
            node,
        }
    };
    let mut given = given.into_iter().map(here);
    let Some(first) = given.next() else {
        return Annotated::NotShown;
    };
    let mut source = None;
    for part in given {
        let call = match python.value(part) {
            Found::Code(call) => call,
            _ if python.kind(part) == "call" => part,
            // `Annotated[int, Rule]`: it may say where the value comes from.
            _ => return Annotated::NotShown,
        };
        match python.kind(call) {
            "call" if source_of(python, call).is_some() || source.is_none() => source = Some(call),
            "call" | "string" => {}
            _ => return Annotated::NotShown,
        }
    }
    Annotated::Yes(first, source)
}

/// `Query` of `fastapi.Query(...)`.
pub(super) fn source_of<'s>(python: &Python<'s>, call: PyAt) -> Option<&'s str> {
    let function = python
        .module(call.file)?
        .tree
        .child(call.node, "function")?;
    match python.value(PyAt {
        file: call.file,
        node: function,
    }) {
        Found::Package(package, path) if package.starts_with("fastapi") => path.last().copied(),
        _ => None,
    }
}
