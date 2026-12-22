//! The fields a FastAPI function needs and gives, from its parameters and its models.
//!
//! Read 2026-12-22 on https://fastapi.tiangolo.com/tutorial/body/,
//! https://fastapi.tiangolo.com/tutorial/body-multiple-params/ and
//! https://fastapi.tiangolo.com/tutorial/response-model/: one model takes the body whole, two
//! stand under their own names, and the answer holds what the declared model lets through.

use super::python::{Found, PyAt, PyModule, Python};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::tree::NodeId;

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
    let needs = needs(python, call, function, filled_above);
    (needs, gives(python, call, function))
}

/// How a parameter is filled.
enum Filled {
    /// From the body, by a model of the repository.
    Model(PyAt),
    /// A field of its own in the body, the form or the query.
    Field { needed: bool },
    /// A plain parameter without a default: the query, or a value of the address.
    Plain,
    /// A part of the address, a header, the request itself.
    Elsewhere,
    /// Not shown, or by a dependency.
    NotShown,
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

fn needs(python: &Python<'_>, call: PyAt, function: PyAt, filled_above: bool) -> Fields {
    let Some(module) = python.module(function.file) else {
        return Fields::not_shown();
    };
    let tree = &module.tree;
    let in_path = names_in_path(python, call);
    let mut fields = Fields::none();
    let mut models: Vec<(&str, PyAt)> = Vec::new();
    let mut own_body = false;
    let list = tree.child(function.node, "parameters");
    for parameter in list.into_iter().flat_map(|l| tree.children(l)) {
        let Some(name) = module.name_of_parameter(parameter) else {
            continue;
        };
        let name = tree.text(name);
        if in_path.iter().any(|p| p == name) {
            continue;
        }
        let at = PyAt {
            file: function.file,
            node: parameter,
        };
        match filled(python, module, at, &mut own_body) {
            Filled::Model(class) => models.push((name, class)),
            Filled::Field { needed: true } => fields.add(name),
            Filled::Plain if !filled_above => fields.add(name),
            Filled::Field { needed: false } | Filled::Elsewhere => {}
            Filled::Plain | Filled::NotShown => fields.complete = false,
        }
    }
    match models.as_slice() {
        [(_, only)] if !own_body => fields.extend(&required(python, *only)),
        all => {
            for (name, _) in all {
                fields.add(name);
            }
        }
    }
    fields
}

fn filled(
    python: &Python<'_>,
    module: &PyModule<'_>,
    parameter: PyAt,
    own_body: &mut bool,
) -> Filled {
    let tree = &module.tree;
    let here = |node| PyAt {
        file: parameter.file,
        node,
    };
    let mut kind = tree.child(parameter.node, "type");
    let value = tree.child(parameter.node, "value");
    // `Annotated[str, Query()]`: the second part says where it comes from.
    let mut source = value.filter(|v| tree.is(*v, "call")).map(here);
    if let Some(inner) = kind.and_then(|k| annotated(module, here(k))) {
        kind = Some(inner.0);
        source = inner.1.map(here).or(source);
    }
    let by_value = value.is_some_and(|v| source == Some(here(v)));
    let has_default = value.is_some() && !by_value;
    let from = source.and_then(|call| {
        let function = python
            .module(call.file)?
            .tree
            .child(call.node, "function")?;
        match python.value(PyAt {
            file: call.file,
            node: function,
        }) {
            Found::Package(package, path) if package.starts_with("fastapi") => {
                path.last().copied().map(|name| (name, call))
            }
            _ => Some(("", call)),
        }
    });
    let class = kind.and_then(|k| model(python, here(k)));
    match from {
        Some(("Query" | "Form" | "File", call)) => {
            if alias(module, call) {
                return Filled::NotShown;
            }
            // `Annotated[Filter, Query()]` spreads the model out: its names are the fields.
            match class {
                Some(_) => Filled::NotShown,
                None => Filled::Field {
                    needed: !has_default && no_default(module, call),
                },
            }
        }
        Some(("Body", call)) => {
            let embeds = module.keyword(call.node, "embed").is_some();
            if alias(module, call) {
                return Filled::NotShown;
            }
            let needed = !has_default && no_default(module, call);
            match class {
                Some(class) if needed && !embeds => Filled::Model(class),
                Some(_) | None if needed => {
                    *own_body = true;
                    Filled::Field { needed: true }
                }
                _ => Filled::Field { needed: false },
            }
        }
        Some(("Header" | "Cookie" | "Path", _)) => Filled::Elsewhere,
        Some(_) => Filled::NotShown,
        None => match (class, kind) {
            (Some(class), _) if !has_default => Filled::Model(class),
            _ if has_default => Filled::Field { needed: false },
            (_, Some(kind)) => by_type(python, here(kind), tree.text(kind)),
            _ => Filled::NotShown,
        },
    }
}

/// A parameter with a plain type and no default comes from the query.
fn by_type(python: &Python<'_>, kind: PyAt, written: &str) -> Filled {
    match written {
        "int" | "str" | "float" | "bool" | "UUID" | "uuid.UUID" | "date" | "datetime"
        | "datetime.date" | "datetime.datetime" | "Decimal" => Filled::Plain,
        "Request" | "Response" | "BackgroundTasks" | "WebSocket" | "HTTPConnection"
        | "SecurityScopes" | "fastapi.Request" | "fastapi.Response" => Filled::Elsewhere,
        _ => match python.value(kind) {
            // An `Enum` of the repository is a plain value too.
            Found::Code(class)
                if python
                    .bases(class)
                    .iter()
                    .any(|b| python.text(*b).ends_with("Enum")) =>
            {
                Filled::Plain
            }
            _ => Filled::NotShown,
        },
    }
}

/// The type and the call of `Annotated[type, call]`.
fn annotated(module: &PyModule<'_>, kind: PyAt) -> Option<(NodeId, Option<NodeId>)> {
    let tree = &module.tree;
    let mut node = kind.node;
    // `CurrentUser = Annotated[User, Depends(...)]` in one place: not followed, so not shown.
    while tree.is(node, "type") {
        node = tree.children(node).next()?;
    }
    let (name, inner) = match tree.kind(node) {
        "generic_type" => (
            tree.children(node).next()?,
            tree.child_of_kind(node, "type_parameter")?,
        ),
        "subscript" => (tree.child(node, "value")?, node),
        _ => return None,
    };
    if !tree.text(name).ends_with("Annotated") {
        return None;
    }
    let mut parts = tree.children(inner).filter(|n| *n != name).map(|mut n| {
        while tree.is(n, "type") {
            match tree.children(n).next() {
                Some(inner) => n = inner,
                None => break,
            }
        }
        n
    });
    let first = parts.next()?;
    let call = parts.find(|n| tree.is(*n, "call"));
    Some((first, call))
}

/// Whether `Query(...)` and its likes give no default: nothing or `...` stands first.
fn no_default(module: &PyModule<'_>, call: PyAt) -> bool {
    if module.takes_more(call.node) || module.keyword(call.node, "default_factory").is_some() {
        return false;
    }
    let first = module
        .keyword(call.node, "default")
        .or_else(|| module.arguments(call.node).first().copied());
    first.is_none_or(|f| module.tree.is(f, "ellipsis"))
}

fn alias(module: &PyModule<'_>, call: PyAt) -> bool {
    ["alias", "validation_alias", "serialization_alias"]
        .iter()
        .any(|name| module.keyword(call.node, name).is_some())
}

/// The model of the repository a type names.
fn model(python: &Python<'_>, kind: PyAt) -> Option<PyAt> {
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
fn required(python: &Python<'_>, class: PyAt) -> Fields {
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
    if let Some(fields) = declared(python, call) {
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
    if let Some(kind) = module.tree.child(function.node, "return_type") {
        if !off && model(python, here(kind)).is_some() {
            return of_type(python, here(kind));
        }
    }
    let returns = python.returns(function);
    if returns.is_empty() {
        return Fields::not_shown();
    }
    let mut fields = Fields::none();
    for returned in returns {
        fields.extend(&keys(python, returned));
    }
    fields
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
