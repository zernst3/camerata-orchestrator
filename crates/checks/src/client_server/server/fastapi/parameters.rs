//! The fields a FastAPI function needs, from its parameters.
//!
//! Read 2026-12-22 on https://fastapi.tiangolo.com/tutorial/body/ and
//! https://fastapi.tiangolo.com/tutorial/body-multiple-params/, and asked of FastAPI 0.168.4: one
//! model alone takes the body whole. As soon as there is a second parameter for the body, needed
//! or not, each stands under its own name. That second one may be in a dependency.

use std::collections::HashSet;

use super::middleware::{is_refusal, reads_no_field};
use super::python::{Found, PyAt, PyModule, Python};
use super::shape::{no_default, required};
use super::types::{annotated, sort, source_of, Annotated, Sort};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::refusals::{may_ask_for_more, Given, Listed};
use crate::client_server::syntax::tree::NodeId;

/// The functions looked at behind the dependencies of one handler, and the parameters of each.
const MAX_DEPENDENCIES: usize = 64;

/// How a parameter is filled.
enum Filled {
    Body(Body),
    /// A field of the query.
    Query {
        needed: bool,
    },
    /// The request itself.
    Request,
    /// A part of the address, a header or something FastAPI makes.
    Elsewhere,
    NotShown {
        may_be_body: bool,
    },
}

/// A parameter that is filled from the body.
struct Body {
    needed: bool,
    holds: Holds,
    /// It stands under its own name even when it is the only one. `None` when that is not shown.
    embeds: Option<bool>,
    /// `alias="..."`: its name is another one.
    is_renamed: bool,
}

/// What a parameter holds.
enum Holds {
    /// The fields of a model of the repository.
    Model(PyAt),
    /// One plain value.
    Value,
    /// A list, a `dict` or something that is not read.
    More,
}

/// The names in the signs of the addresses a function is registered with.
fn names_in_path(python: &Python<'_>, call: PyAt) -> Vec<String> {
    let Some(module) = python.module(call.file) else {
        return Vec::new();
    };
    let node = module
        .keyword(call.node, "path")
        .or_else(|| module.arguments(call.node).first().copied());
    let written = node.map(|node| {
        python.string(PyAt {
            file: call.file,
            node,
        })
    });
    written
        .into_iter()
        .flat_map(|t| {
            t.start
                .split('{')
                .skip(1)
                .filter_map(|p| p.split(['}', ':']).next().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The fields a request is refused without.
pub(super) fn needs(python: &Python<'_>, call: PyAt, function: PyAt, filled_above: bool) -> Fields {
    let Some(module) = python.module(function.file) else {
        return Fields::not_shown();
    };
    let tree = &module.tree;
    let in_path = names_in_path(python, call);
    let mut fields = Fields::none();
    let mut bodies: Vec<(NodeId, Body)> = Vec::new();
    let mut in_query: Vec<NodeId> = Vec::new();
    let mut may_have_more = false;
    let list = tree.child(function.node, "parameters");
    for parameter in list.into_iter().flat_map(|l| tree.children(l)) {
        let Some(name) = module.name_of_parameter(parameter) else {
            // FastAPI takes `*args` and `**kwargs` for fields of the query.
            let is_sign = matches!(
                tree.kind(parameter),
                "keyword_separator" | "positional_separator" | "comment"
            );
            fields.complete &= is_sign;
            continue;
        };
        if in_path.iter().any(|p| p == tree.text(name)) {
            continue;
        }
        let at = PyAt {
            file: function.file,
            node: parameter,
        };
        match filled(python, at, &mut HashSet::new()) {
            Filled::Body(body) => bodies.push((name, body)),
            // `prefix="/shops/{shop}"`: it may be filled from there.
            Filled::Query { needed: true } if filled_above => fields.complete = false,
            Filled::Query { needed } => {
                if needed {
                    fields.add(tree.text(name));
                }
                in_query.push(name);
            }
            Filled::Request => {
                fields.complete &= reads_no_field(module, function.node, tree.text(name));
            }
            Filled::Elsewhere => {}
            Filled::NotShown { may_be_body } => {
                fields.complete = false;
                may_have_more |= may_be_body;
            }
        }
    }
    fields.extend(&of_bodies(python, module, &bodies, may_have_more));
    if fields.complete {
        fields.complete = !refuses_more(python, module, function, &fields, &in_query, &bodies);
    }
    fields
}

/// The names in the body, from the parameters that are filled from it.
fn of_bodies(
    python: &Python<'_>,
    module: &PyModule<'_>,
    bodies: &[(NodeId, Body)],
    may_have_more: bool,
) -> Fields {
    let mut fields = Fields::none();
    let embeds = match bodies {
        [] => return fields,
        [(_, only)] if may_have_more => only.embeds.filter(|own| *own),
        [(_, only)] => only.embeds,
        _ => Some(true),
    };
    match (embeds, bodies) {
        (Some(true), all) => {
            for (name, body) in all {
                match (body.needed, body.is_renamed) {
                    (true, false) => fields.add(module.tree.text(*name)),
                    (true, true) => fields.complete = false,
                    (false, _) => {}
                }
            }
        }
        (Some(false), [(_, only)]) => match only.holds {
            Holds::Model(class) if only.needed => fields.extend(&required(python, class)),
            // Without a body it is fine, and with one it has needs of its own. A plain value is
            // the whole body.
            _ => fields.complete = false,
        },
        _ => fields.complete = false,
    }
    fields
}

/// Whether the function itself refuses a request without a field that is not in `fields`.
fn refuses_more(
    python: &Python<'_>,
    module: &PyModule<'_>,
    function: PyAt,
    fields: &Fields,
    in_query: &[NodeId],
    bodies: &[(NodeId, Body)],
) -> bool {
    let tree = &module.tree;
    let of_models: Vec<Option<Fields>> = bodies
        .iter()
        .map(|(_, body)| match body.holds {
            Holds::Model(class) if body.needed => Some(required(python, class)),
            _ => None,
        })
        .collect();
    let whole = |name: NodeId| {
        if fields.names.contains(tree.text(name)) {
            Listed::Whole
        } else {
            Listed::Nothing
        }
    };
    let mut given: Vec<Given<'_>> = in_query
        .iter()
        .map(|name| Given {
            pattern: *name,
            listed: whole(*name),
        })
        .collect();
    for ((name, body), needed) in bodies.iter().zip(&of_models) {
        let listed = match (&body.holds, needed) {
            (_, Some(needed)) => Listed::Names(&needed.names),
            (Holds::Value, _) => whole(*name),
            _ => Listed::Nothing,
        };
        given.push(Given {
            pattern: *name,
            listed,
        });
    }
    may_ask_for_more(tree, function.node, &given, |node| match tree.kind(node) {
        "raise_statement" | "assert_statement" => true,
        "call" => is_refusal(module, node),
        // `response.status_code = 400`.
        "assignment" => tree
            .child(node, "left")
            .is_some_and(|l| tree.text(l).ends_with(".status_code")),
        _ => false,
    })
}

fn filled(python: &Python<'_>, parameter: PyAt, seen: &mut HashSet<PyAt>) -> Filled {
    let not_shown = Filled::NotShown { may_be_body: true };
    let Some(module) = python.module(parameter.file) else {
        return not_shown;
    };
    let tree = &module.tree;
    let here = |node| PyAt {
        file: parameter.file,
        node,
    };
    let mut kind = tree.child(parameter.node, "type").map(here);
    let value = tree.child(parameter.node, "value").map(here);
    // `q: str = Query()`, and `q: str = PAGE` with `PAGE = Query()`.
    let by_value = value.and_then(|v| match python.value(v) {
        Found::Code(call) if python.kind(call) == "call" => Some(call),
        _ => (python.kind(v) == "call").then_some(v),
    });
    let mut source = by_value;
    // `Annotated[str, Query()]`: the second part says where it comes from.
    match kind.map(|k| annotated(python, k)) {
        Some(Annotated::No) | None => {}
        Some(Annotated::Yes(inner, call)) => {
            kind = Some(inner);
            source = call.or(source);
        }
        Some(Annotated::NotShown) => return not_shown,
    }
    let has_default = value.is_some() && by_value.is_none();
    let (sort, may_be_none) = kind.map_or((Sort::Plain, false), |k| sort(python, k, MAX_FOLLOW));
    let Some(call) = source else {
        return by_type(sort, may_be_none, has_default);
    };
    let Some(module) = python.module(call.file) else {
        return not_shown;
    };
    let needed = !has_default && no_default(module, call);
    let is_renamed = ["alias", "validation_alias", "serialization_alias"]
        .iter()
        .any(|name| module.keyword(call.node, name).is_some());
    let holds = match sort {
        Sort::Model(class) => Holds::Model(class),
        Sort::Plain => Holds::Value,
        _ => Holds::More,
    };
    match source_of(python, call) {
        // A model spreads its fields over the query.
        Some("Query") => match sort {
            Sort::Plain | Sort::Many if !is_renamed => Filled::Query { needed },
            _ => Filled::NotShown { may_be_body: false },
        },
        // A plain field of a form always has a name of its own.
        Some("Form" | "File") => Filled::Body(Body {
            needed,
            embeds: matches!(sort, Sort::Plain | Sort::Many | Sort::File).then_some(true),
            holds,
            is_renamed,
        }),
        Some("Body") => Filled::Body(Body {
            needed,
            embeds: match module
                .keyword(call.node, "embed")
                .map(|e| module.tree.kind(e))
            {
                _ if module.takes_more(call.node) => None,
                None | Some("false") => Some(false),
                Some("true") => Some(true),
                Some(_) => None,
            },
            holds,
            is_renamed,
        }),
        Some("Header" | "Cookie" | "Path") => Filled::Elsewhere,
        Some("Depends" | "Security") => Filled::NotShown {
            may_be_body: asks_for_body(python, call, seen),
        },
        _ => not_shown,
    }
}

/// A parameter with a type and no word about where it comes from.
fn by_type(sort: Sort, may_be_none: bool, has_default: bool) -> Filled {
    let body = |holds, embeds| {
        Filled::Body(Body {
            needed: !has_default,
            holds,
            // `Optional[User]` alone takes a request without a body as well.
            embeds: if may_be_none && embeds == Some(false) {
                None
            } else {
                embeds
            },
            is_renamed: false,
        })
    };
    match sort {
        Sort::Model(class) => body(Holds::Model(class), Some(false)),
        Sort::Many => body(Holds::More, Some(false)),
        Sort::File => body(Holds::More, Some(true)),
        // Version 1 of Pydantic gives `Optional[str]` a default and version 2 does not.
        Sort::Plain if may_be_none && !has_default => Filled::NotShown { may_be_body: false },
        Sort::Plain => Filled::Query {
            needed: !has_default,
        },
        Sort::Request => Filled::Request,
        Sort::Beside => Filled::Elsewhere,
        Sort::NotShown => Filled::NotShown { may_be_body: true },
    }
}

/// Whether one of `dependencies=[Depends(own)]` may take a field of the body.
pub(super) fn may_take_body(python: &Python<'_>, list: PyAt) -> bool {
    let Found::Code(list) = python.value(list) else {
        return true;
    };
    let Some(module) = python.module(list.file) else {
        return true;
    };
    if !matches!(module.tree.kind(list.node), "list" | "tuple") {
        return true;
    }
    let mut seen = HashSet::new();
    module.tree.children(list.node).any(|node| {
        let at = PyAt {
            file: list.file,
            node,
        };
        let call = match python.value(at) {
            Found::Code(call) => call,
            _ => at,
        };
        let is_known = matches!(source_of(python, call), Some("Depends" | "Security"));
        !is_known || asks_for_body(python, call, &mut seen)
    })
}

/// Whether the function behind `Depends(own)` may take a field of the body. Then a model beside it
/// no longer takes the body whole.
fn asks_for_body(python: &Python<'_>, call: PyAt, seen: &mut HashSet<PyAt>) -> bool {
    let Some(module) = python.module(call.file) else {
        return true;
    };
    let given = module
        .keyword(call.node, "dependency")
        .or_else(|| module.arguments(call.node).first().copied());
    let Some(node) = given else {
        return true;
    };
    let function = match python.value(PyAt {
        file: call.file,
        node,
    }) {
        Found::Code(at) => at,
        // `Own()` with a method `__call__`.
        Found::Instance(class) => match method(python, class, "__call__") {
            Some(called) => called,
            None => return true,
        },
        _ => return true,
    };
    // Looked at already, for this handler.
    if !seen.insert(function) {
        return false;
    }
    let Some(module) = python
        .module(function.file)
        .filter(|_| seen.len() <= MAX_DEPENDENCIES)
    else {
        return true;
    };
    let tree = &module.tree;
    match tree.kind(function.node) {
        "function_definition" => {}
        "call" => return !is_sign_in(python, function),
        _ => return true,
    }
    let list = tree.child(function.node, "parameters");
    let parameters: Vec<NodeId> = list
        .into_iter()
        .flat_map(|l| tree.children(l))
        .filter(|p| tree.text(*p) != "self")
        .collect();
    parameters.len() > MAX_DEPENDENCIES
        || parameters.into_iter().any(|node| {
            let at = PyAt {
                file: function.file,
                node,
            };
            match filled(python, at, seen) {
                Filled::Body(_) => true,
                Filled::NotShown { may_be_body } => may_be_body,
                Filled::Query { .. } | Filled::Request | Filled::Elsewhere => false,
            }
        })
}

/// The ready ways to sign in that read a header, a cookie or the query (read 2026-12-22 on
/// https://fastapi.tiangolo.com/reference/security/).
fn is_sign_in(python: &Python<'_>, made: PyAt) -> bool {
    matches!(
        source_of(python, made),
        Some(
            "OAuth2PasswordBearer"
                | "OAuth2AuthorizationCodeBearer"
                | "HTTPBearer"
                | "HTTPBasic"
                | "HTTPDigest"
                | "APIKeyHeader"
                | "APIKeyCookie"
                | "APIKeyQuery"
                | "OpenIdConnect"
        )
    )
}

fn method(python: &Python<'_>, class: PyAt, name: &str) -> Option<PyAt> {
    let tree = &python.module(class.file)?.tree;
    let body = tree.child(class.node, "body")?;
    let node = tree.children(body).find(|n| {
        tree.is(*n, "function_definition")
            && tree.child(*n, "name").is_some_and(|n| tree.text(n) == name)
    })?;
    Some(PyAt {
        file: class.file,
        node,
    })
}
