//! What is done with an app or a router beside the calls that register addresses. A use that is
//! not known may add addresses, so it opens the server.

use std::collections::HashMap;

use super::parameters;
use super::python::{Found, PyAt};
use super::{Key, Reading, Registration, What};
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::Changes;
use crate::client_server::syntax::tree::NodeId;

/// What the settings of an app, a router or a route may change.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Set {
    /// It may add or move addresses.
    pub(super) opens: bool,
    pub(super) changes: Changes,
    /// A function in front of the handler may ask for more fields.
    pub(super) asks_more: bool,
}

/// A function that takes an app and adds no address to it, known by its package.
fn only_takes(package: &str, name: &str) -> bool {
    let top = package.split('.').next().unwrap_or(package);
    match top {
        "uvicorn" | "hypercorn" | "granian" | "gunicorn" | "httpx" | "mangum" | "asgi_lifespan"
        | "opentelemetry" | "sentry_sdk" | "fastapi_pagination" => true,
        "prometheus_fastapi_instrumentator" => name != "expose",
        "logfire" => name == "instrument_fastapi",
        "fastapi" | "starlette" => {
            package.ends_with("testclient") || matches!(name, "TestClient" | "get_openapi")
        }
        _ => false,
    }
}

impl<'s> Reading<'_, 's> {
    /// The package a called function comes from, and its name:
    /// `Instrumentator().instrument(app)`.
    fn package_of(&self, function: PyAt) -> Option<(&'s str, &'s str)> {
        let module = self.python.module(function.file)?;
        let tree = &module.tree;
        let name = tree
            .child(function.node, "attribute")
            .map_or(tree.text(function.node), |a| tree.text(a));
        let mut at = function;
        for _ in 0..MAX_FOLLOW {
            match self.python.value(at) {
                Found::Package(package, path) => {
                    return Some((package, path.last().copied().unwrap_or(name)))
                        .map(|(p, last)| (p, if at == function { last } else { name }))
                }
                Found::Code(call) if call != at => at = call,
                _ => {
                    let tree = &self.python.module(at.file)?.tree;
                    let inner = match tree.kind(at.node) {
                        "attribute" => tree.child(at.node, "object")?,
                        "call" => tree.child(at.node, "function")?,
                        _ => return None,
                    };
                    at = PyAt {
                        file: at.file,
                        node: inner,
                    };
                }
            }
        }
        None
    }

    /// What a call that gets a router does with it. `None` when it does nothing.
    pub(super) fn taken(&self, function: PyAt) -> Option<What<'s>> {
        let tree = &self.python.module(function.file)?.tree;
        match self.package_of(function) {
            Some(("prometheus_fastapi_instrumentator", "expose")) => Some(What::Metrics),
            Some((package, name)) if only_takes(package, name) => None,
            Some(_) => Some(What::Lost),
            None => {
                let is_print = tree.is(function.node, "identifier")
                    && matches!(tree.text(function.node), "print" | "isinstance" | "hasattr");
                (!is_print).then_some(What::Lost)
            }
        }
    }

    /// Every place a router stands that is no call `read_call` knows.
    pub(super) fn audit(&mut self) {
        let mut lost: Vec<(Key, PyAt)> = Vec::new();
        for (file, module) in self.python.files() {
            let tree = &module.tree;
            let mut known: HashMap<(NodeId, &str), Option<Key>> = HashMap::new();
            for node in tree.subtree(tree.root()) {
                if !matches!(tree.kind(node), "identifier" | "attribute")
                    || tree.field(node) == "attribute"
                {
                    continue;
                }
                let up = tree.parent(node);
                if is_only_a_name(tree.kind(up), tree.field(node)) {
                    continue;
                }
                let at = PyAt { file, node };
                let key = *known
                    .entry((tree.scope(node), tree.text(node)))
                    .or_insert_with(|| match self.python.value(at) {
                        Found::Code(call) if self.made.contains_key(&call) => Some((call, None)),
                        _ => None,
                    });
                if let Some(key) = key.filter(|_| !self.is_read(at)) {
                    lost.push((key, at));
                }
            }
        }
        for (key, call) in lost {
            self.calls.entry(key).or_default().push(Registration {
                call,
                what: What::Lost,
            });
        }
    }

    /// Whether the use of a router at `at` is one that is read elsewhere or does nothing.
    fn is_read(&self, at: PyAt) -> bool {
        let Some(module) = self.python.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let up = tree.parent(at.node);
        match tree.kind(up) {
            // `hand_on` reads the arguments of a call.
            "argument_list" => tree.is(tree.parent(up), "call"),
            "keyword_argument" => true,
            // Another name for it, which is followed.
            "assignment" => {
                let left = tree.child(up, "left");
                left.is_some_and(|l| tree.is(l, "identifier") || tree.text(l).starts_with("self."))
            }
            "return_statement"
            | "expression_statement"
            | "comparison_operator"
            | "not_operator"
            | "if_statement"
            | "assert_statement" => true,
            "attribute" => {
                let key = tree.child(up, "attribute").map_or("", |a| tree.text(a));
                self.is_known_key(PyAt { node: up, ..at }, key)
            }
            _ => false,
        }
    }

    /// `app.title`, `app.state.x = 1` and `for route in app.routes`.
    fn is_known_key(&self, at: PyAt, key: &str) -> bool {
        let Some(module) = self.python.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let up = tree.parent(at.node);
        // `read_call` reads every call on the router itself.
        if tree.is(up, "call") && tree.field(at.node) == "function" {
            return true;
        }
        match key {
            "state"
            | "title"
            | "version"
            | "description"
            | "summary"
            | "debug"
            | "extra"
            | "openapi"
            | "openapi_schema"
            | "openapi_url"
            | "openapi_tags"
            | "openapi_version"
            | "docs_url"
            | "redoc_url"
            | "dependency_overrides"
            | "servers"
            | "tags"
            | "prefix"
            | "lifespan_context"
            | "on_startup"
            | "on_shutdown" => true,
            // Reading the list adds nothing to it.
            "routes" => {
                matches!(tree.kind(up), "for_statement" | "for_in_clause")
                    && tree.field(at.node) == "right"
            }
            "router" => match tree.kind(up) {
                "attribute" => {
                    let key = tree.child(up, "attribute").map_or("", |a| tree.text(a));
                    self.is_known_key(PyAt { node: up, ..at }, key)
                }
                "argument_list" | "keyword_argument" => true,
                _ => false,
            },
            _ => false,
        }
    }

    /// The names a call gives its settings by.
    fn keywords(&self, call: PyAt) -> Vec<(&'s str, PyAt)> {
        let Some(module) = self.python.module(call.file) else {
            return Vec::new();
        };
        let tree = &module.tree;
        let list = tree.child(call.node, "arguments");
        list.into_iter()
            .flat_map(|l| tree.children(l).collect::<Vec<_>>())
            .filter(|n| tree.is(*n, "keyword_argument"))
            .filter_map(|n| {
                let value = PyAt {
                    file: call.file,
                    node: tree.child(n, "value")?,
                };
                Some((tree.text(tree.child(n, "name")?), value))
            })
            .collect()
    }

    /// What the settings of `call` change: `FastAPI(...)`, `APIRouter(...)`, `include_router(...)`
    /// and `@app.get(...)`.
    pub(super) fn set(&self, call: PyAt) -> Set {
        let mut set = Set::default();
        if self.hides(call) {
            set.opens = true;
            set.changes = Changes::ALL;
        }
        for (name, value) in self.keywords(call) {
            match name {
                "title"
                | "summary"
                | "description"
                | "version"
                | "openapi_url"
                | "openapi_tags"
                | "openapi_prefix"
                | "openapi_extra"
                | "openapi_external_docs"
                | "servers"
                | "redirect_slashes"
                | "strict_content_type"
                | "docs_url"
                | "redoc_url"
                | "swagger_ui_oauth2_redirect_url"
                | "swagger_ui_init_oauth"
                | "swagger_ui_parameters"
                | "exception_handlers"
                | "on_startup"
                | "on_shutdown"
                | "lifespan"
                | "terms_of_service"
                | "contact"
                | "license_info"
                | "root_path"
                | "root_path_in_servers"
                | "responses"
                | "callbacks"
                | "webhooks"
                | "deprecated"
                | "include_in_schema"
                | "debug"
                | "generate_unique_id_function"
                | "separate_input_output_schemas"
                | "prefix"
                | "tags"
                | "router"
                | "path"
                | "methods"
                | "name"
                | "endpoint"
                | "status_code"
                | "operation_id"
                | "response_description"
                | "response_model"
                | "response_model_include"
                | "response_model_exclude"
                | "response_model_exclude_unset"
                | "response_model_exclude_defaults"
                | "response_model_exclude_none" => {}
                // It may ask for a field of its own.
                "dependencies" => {
                    set.asks_more = true;
                    set.changes.needs |= parameters::may_take_body(self.python, value);
                }
                "default_response_class" | "response_class" => {
                    let is_json = matches!(self.python.value(value), Found::Package(p, path)
                        if p.starts_with("fastapi") && matches!(path.last(),
                            Some(&("JSONResponse" | "ORJSONResponse" | "UJSONResponse"))));
                    set.changes.gives |= !is_json;
                }
                "response_model_by_alias" => set.changes.gives = true,
                // `middleware`, `routes`, `route_class` and one that is not known.
                _ => {
                    set.opens = true;
                    set.changes = Changes::ALL;
                }
            }
        }
        set
    }

    /// Whether a function has a decorator beside the ones that register it.
    pub(super) fn is_wrapped(&self, function: PyAt) -> bool {
        let Some(module) = self.python.module(function.file) else {
            return true;
        };
        let tree = &module.tree;
        let up = tree.parent(function.node);
        if !tree.is(up, "decorated_definition") {
            return false;
        }
        let known = |decorator: NodeId| {
            let call = tree.children(decorator).next()?;
            let called = tree.child(call, "function")?;
            let object = tree.child(called, "object")?;
            self.view(PyAt {
                file: function.file,
                node: object,
            })
        };
        tree.children(up)
            .filter(|n| tree.is(*n, "decorator"))
            .any(|d| known(d).is_none())
    }
}

/// Whether an identifier in this place names something and is no use of a value.
fn is_only_a_name(parent: &str, field: &str) -> bool {
    matches!(
        (parent, field),
        ("assignment" | "augmented_assignment", "left")
            | (
                "keyword_argument" | "function_definition" | "class_definition",
                "name"
            )
            | ("default_parameter" | "typed_default_parameter", "name")
    ) || matches!(
        parent,
        "dotted_name" | "aliased_import" | "parameters" | "typed_parameter" | "global_statement"
    )
}
