//! Python: plain HTTP calls to a model API with no SDK (#723), read from the syntax tree. The
//! shared rules are in [`super::http`].
//!
//! A literal is followed through what builds a URL from it (an f-string, `+`, `or`, a
//! conditional, `.format(..)`, `urljoin(..)`, string concatenation and parentheses) and through a
//! name it is assigned to, to the call it is an argument of or the `url` or `base_url` keyword of
//! one. The requests read: the `requests`, `httpx` and `urllib.request` functions and the
//! methods of a `requests.Session`, an `httpx.Client` or `AsyncClient` and an
//! `aiohttp.ClientSession` the file makes (assigned or bound by `with ... as`). The body is the
//! `json`, `data` or `content` keyword (through `json.dumps`) or the positional data argument of
//! `requests` and `urllib`.

use std::collections::{BTreeMap, HashMap};

use camerata_ai_detect::{may_name_provider_host, provider_host_of, ProviderHost};
use tree_sitter::Node;

use super::http::{self, Reached};
use super::python::Imports;
use super::python_values::{self as values, assigned_key, unwrap, Names};
use super::resolve::{self, MAX_CONSTANT_HOPS};
use super::table::{self, SdkLang};
use super::{Recognized, PLAIN_HTTP};
use crate::ai_app::inventory::{ModelId, Reason};
use crate::extract::ecma_walk::{descendants, named_children, text};

/// The HTTP methods of the request functions and client methods read.
const VERBS: &[&str] = &["get", "post", "put", "patch", "delete", "head", "options"];

/// The functions and methods that take the method first and the URL second.
const METHOD_FIRST: &[&str] = &["request", "stream"];

/// The classes whose instances make requests, by the library an entry shows.
const CLIENT_CLASSES: &[(&str, &str)] = &[
    ("requests.Session", "requests"),
    ("requests.sessions.Session", "requests"),
    ("httpx.Client", "httpx"),
    ("httpx.AsyncClient", "httpx"),
    ("aiohttp.ClientSession", "aiohttp"),
];

/// The request functions' modules, by the library an entry shows.
const MODULES: &[(&str, &str)] = &[("requests", "requests"), ("httpx", "httpx")];

/// Where a request carries its body: the keywords, and the positional data argument when the
/// function takes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Body {
    positional: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Request { library: &'static str, body: Body },
    Instance { library: &'static str },
    Sdk,
    Unread,
}

#[derive(Debug, Clone, Copy)]
enum Position<'k> {
    Arg(usize),
    Keyword(&'k str),
}

/// Every plain HTTP call to a model API in one Python file.
pub(super) fn calls(source: &str) -> Result<Vec<Recognized>, Reason> {
    if !may_name_provider_host(&source.to_ascii_lowercase()) {
        return Ok(Vec::new());
    }
    let tree = crate::extract::python::parse(source).ok_or_else(resolve::too_nested)?;
    let root = tree.root_node();
    let nodes = descendants(root);
    let imports = Imports::of_nodes(&nodes, source);
    let names = Names::read(root, source, &imports);
    let mut reader = Reader {
        source,
        imports: &imports,
        names: &names,
        nodes: &nodes,
        clients: HashMap::new(),
    };
    for node in &nodes {
        if node.kind() != "call" {
            continue;
        }
        let made = node
            .child_by_field_name("function")
            .and_then(|f| reader.full_path(f))
            .and_then(|path| CLIENT_CLASSES.iter().find(|(class, _)| *class == path));
        if let (Some((_, library)), Some(key)) = (made, assigned_key(*node, source)) {
            reader.clients.insert(key, library);
        }
    }
    Ok(reader.read())
}

struct Reader<'r, 't> {
    source: &'r str,
    imports: &'r Imports,
    names: &'r Names<'t>,
    nodes: &'r [Node<'t>],
    /// The names (or `self.x` attributes) that hold an HTTP client instance, with its library.
    clients: HashMap<String, &'static str>,
}

struct Reaching<'t> {
    call: Node<'t>,
    kind: Kind,
    hosts: Vec<ProviderHost>,
}

impl<'t> Reader<'_, 't> {
    fn read(&self) -> Vec<Recognized> {
        let mut reached: BTreeMap<(usize, usize), Reaching<'t>> = BTreeMap::new();
        let mut out = Vec::new();
        for literal in self.nodes.iter().copied() {
            let Some(host) = self.host_of(literal) else {
                continue;
            };
            let mut uses = Vec::new();
            self.uses_of(literal, 0, &mut uses);
            let known = uses.iter().any(|(_, kind)| *kind != Kind::Unread);
            uses.retain(|(_, kind)| known != (*kind == Kind::Unread));
            if uses.is_empty() {
                let hosts = std::slice::from_ref(&host);
                let (operation, model) = http::not_shown(hosts);
                out.push(values::recognized(
                    literal,
                    self.source,
                    PLAIN_HTTP,
                    http::provider(hosts),
                    operation,
                    model,
                ));
                continue;
            }
            for (call, kind) in uses {
                if kind == Kind::Sdk {
                    continue;
                }
                let entry = reached
                    .entry((call.start_byte(), call.end_byte()))
                    .or_insert_with(|| Reaching {
                        call,
                        kind,
                        hosts: Vec::new(),
                    });
                if matches!(kind, Kind::Request { .. }) {
                    entry.kind = kind;
                }
                entry.hosts.push(host.clone());
            }
        }
        out.extend(reached.into_values().map(|r| self.entry(r)));
        out
    }

    /// The provider host a string names outside its interpolations. A string that is a whole
    /// statement (a docstring) names no request, and a part of a concatenation is read as the
    /// whole.
    fn host_of(&self, node: Node<'_>) -> Option<ProviderHost> {
        let parent = node.parent().map(|p| p.kind());
        match node.kind() {
            "string" if !matches!(parent, Some("expression_statement" | "concatenated_string")) => {
                provider_host_of(&without_interpolations(node, self.source))
            }
            "concatenated_string" if parent != Some("expression_statement") => {
                let joined: String = named_children(node)
                    .into_iter()
                    .map(|part| without_interpolations(part, self.source))
                    .collect();
                provider_host_of(&joined)
            }
            _ => None,
        }
    }

    fn uses_of(&self, value: Node<'t>, hops: usize, out: &mut Vec<(Node<'t>, Kind)>) {
        let top = climb(value, self.source);
        let Some(parent) = top.parent() else {
            return;
        };
        match parent.kind() {
            "argument_list" => {
                if let Some(call) = parent.parent() {
                    let index = named_children(parent)
                        .into_iter()
                        .filter(|a| {
                            !matches!(
                                a.kind(),
                                "keyword_argument" | "list_splat" | "dictionary_splat"
                            )
                        })
                        .position(|a| a.id() == top.id())
                        .unwrap_or(usize::MAX);
                    out.push((call, self.classify(call, Position::Arg(index))));
                }
            }
            "keyword_argument" => {
                let name = parent
                    .child_by_field_name("name")
                    .map(|n| text(n, self.source))
                    .unwrap_or_default();
                let call = parent.parent().and_then(|list| list.parent());
                if let Some(call) = call.filter(|c| c.kind() == "call") {
                    out.push((call, self.classify(call, Position::Keyword(name))));
                }
            }
            "assignment" => {
                let holds = parent
                    .child_by_field_name("right")
                    .is_some_and(|r| r.id() == top.id());
                let Some(name) = parent
                    .child_by_field_name("left")
                    .filter(|l| holds && l.kind() == "identifier" && hops < MAX_CONSTANT_HOPS)
                else {
                    return;
                };
                let wanted = text(name, self.source);
                for reference in self.nodes.iter().copied().filter(|n| {
                    n.kind() == "identifier"
                        && n.id() != name.id()
                        && text(*n, self.source) == wanted
                }) {
                    if !is_written(reference) {
                        self.uses_of(reference, hops + 1, out);
                    }
                }
            }
            _ => {}
        }
    }

    /// The dotted path a callee stands for after imports (`requests.post`,
    /// `urllib.request.urlopen`), or `None` when its base is not an imported name.
    fn full_path(&self, callee: Node<'_>) -> Option<String> {
        let (base, props) = dotted(callee, self.source)?;
        let imported = self.imports.get(&base)?;
        let mut path = imported.to_string();
        for prop in props {
            path.push('.');
            path.push_str(&prop);
        }
        Some(path)
    }

    fn classify(&self, call: Node<'t>, position: Position<'_>) -> Kind {
        let Some(callee) = call.child_by_field_name("function") else {
            return Kind::Unread;
        };
        if let Some(path) = self.full_path(callee) {
            if is_sdk_path(&path) {
                return Kind::Sdk;
            }
            return module_shape(&path, position).unwrap_or(Kind::Unread);
        }
        // A method on a client instance the file makes.
        if callee.kind() == "attribute" {
            let receiver = callee
                .child_by_field_name("object")
                .map(|o| text(o, self.source).split_whitespace().collect::<String>());
            let method = callee
                .child_by_field_name("attribute")
                .map(|a| text(a, self.source))
                .unwrap_or_default();
            if let Some(library) = receiver.and_then(|r| self.clients.get(&r).copied()) {
                let url_at = if METHOD_FIRST.contains(&method) { 1 } else { 0 };
                let is_request = VERBS.contains(&method) || METHOD_FIRST.contains(&method);
                let positional = (library == "requests"
                    && matches!(method, "post" | "put" | "patch"))
                .then_some(1);
                return match position {
                    Position::Arg(i) if is_request && i == url_at => Kind::Request {
                        library,
                        body: Body { positional },
                    },
                    Position::Keyword("url") if is_request => Kind::Request {
                        library,
                        body: Body { positional },
                    },
                    _ => Kind::Unread,
                };
            }
        }
        Kind::Unread
    }

    fn entry(&self, reaching: Reaching<'t>) -> Recognized {
        let Reaching { call, kind, hosts } = reaching;
        let provider = http::provider(&hosts);
        match kind {
            Kind::Request { library, body } => values::recognized(
                call,
                self.source,
                library,
                provider,
                http::request_operation(&hosts),
                self.body_model(call, body),
            ),
            Kind::Instance { library } => {
                let (operation, model) = http::unfollowed(Reached::Instance, "", &hosts);
                values::recognized(call, self.source, library, provider, operation, model)
            }
            Kind::Sdk | Kind::Unread => {
                let callee: String = call
                    .child_by_field_name("function")
                    .map(|c| text(c, self.source))
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<String>()
                    .chars()
                    .take(80)
                    .collect();
                let (operation, model) = http::unfollowed(Reached::Unread, &callee, &hosts);
                values::recognized(call, self.source, PLAIN_HTTP, provider, operation, model)
            }
        }
    }

    fn body_model(&self, call: Node<'t>, body: Body) -> ModelId {
        let args = call
            .child_by_field_name("arguments")
            .map(named_children)
            .unwrap_or_default();
        let keyword = |name: &str| {
            args.iter().find_map(|a| {
                (a.kind() == "keyword_argument"
                    && a.child_by_field_name("name")
                        .is_some_and(|n| text(n, self.source) == name))
                .then(|| a.child_by_field_name("value"))
                .flatten()
            })
        };
        if let Some(json) = keyword("json") {
            return self.body_value(json);
        }
        let positional = body.positional.and_then(|at| {
            args.iter()
                .filter(|a| {
                    !matches!(
                        a.kind(),
                        "keyword_argument" | "list_splat" | "dictionary_splat"
                    )
                })
                .nth(at)
                .copied()
        });
        if let Some(data) = keyword("data")
            .or_else(|| keyword("content"))
            .or(positional)
        {
            return self.body_value(data);
        }
        if args
            .iter()
            .any(|a| matches!(a.kind(), "dictionary_splat" | "list_splat"))
        {
            return resolve::request_built_elsewhere();
        }
        http::no_body()
    }

    /// The model id in a body value: a dict (through `json.dumps(..)` and `.encode()`) or a name
    /// bound to one, or not determined.
    fn body_value(&self, value: Node<'t>) -> ModelId {
        let value = dumped(unwrap(value), self.source);
        match value.kind() {
            "dictionary" | "identifier" => values::model_in_body(value, self.names, self.source)
                .unwrap_or_else(http::no_model_key),
            "attribute" | "subscript" | "call" => resolve::request_built_elsewhere(),
            _ => http::body_not_shown(),
        }
    }
}

/// The request shape of a call to the function at `path` with the URL at `position`.
fn module_shape(path: &str, position: Position<'_>) -> Option<Kind> {
    if let Some((_, library)) = CLIENT_CLASSES.iter().find(|(class, _)| *class == path) {
        let base_url = matches!(position, Position::Keyword("base_url"))
            || (*library == "aiohttp" && matches!(position, Position::Arg(0)));
        return base_url.then_some(Kind::Instance { library });
    }
    if matches!(path, "urllib.request.urlopen" | "urllib.request.Request") {
        return matches!(position, Position::Arg(0) | Position::Keyword("url")).then_some(
            Kind::Request {
                library: "urllib",
                body: Body {
                    positional: Some(1),
                },
            },
        );
    }
    let (module, function) = path.rsplit_once('.')?;
    let (_, library) = MODULES.iter().find(|(m, _)| *m == module)?;
    let url_at = if METHOD_FIRST.contains(&function) {
        1
    } else if VERBS.contains(&function) {
        0
    } else {
        return None;
    };
    let positional =
        (*library == "requests" && matches!(function, "post" | "put" | "patch")).then_some(1);
    match position {
        Position::Arg(i) if i == url_at => Some(Kind::Request {
            library,
            body: Body { positional },
        }),
        Position::Keyword("url") => Some(Kind::Request {
            library,
            body: Body { positional },
        }),
        _ => None,
    }
}

/// Whether a dotted path is an SDK's: its module (or a module below it) is one the call table
/// reads.
fn is_sdk_path(path: &str) -> bool {
    table::sdks_for(SdkLang::Python).any(|sdk| {
        sdk.modules.iter().any(|m| {
            path == *m
                || path
                    .strip_prefix(m)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
    })
}

/// The argument of `json.dumps(..)` (with a trailing `.encode()`), or the value itself.
fn dumped<'t>(node: Node<'t>, source: &str) -> Node<'t> {
    let mut node = node;
    // `.encode()` on the dumped text.
    if node.kind() == "call" {
        if let Some(callee) = node.child_by_field_name("function").filter(|f| {
            f.kind() == "attribute"
                && f.child_by_field_name("attribute")
                    .is_some_and(|a| text(a, source) == "encode")
        }) {
            if let Some(object) = callee.child_by_field_name("object") {
                node = unwrap(object);
            }
        }
    }
    if node.kind() == "call" {
        let is_dumps = node
            .child_by_field_name("function")
            .is_some_and(|f| text(f, source) == "json.dumps");
        if is_dumps {
            if let Some(first) = node
                .child_by_field_name("arguments")
                .and_then(|a| named_children(a).into_iter().next())
            {
                return unwrap(first);
            }
        }
    }
    node
}

/// A string's text with each interpolation blanked, so a host is never read from code inside an
/// f-string.
fn without_interpolations(node: Node<'_>, source: &str) -> String {
    let mut raw = text(node, source).to_string();
    let start = node.start_byte();
    for part in named_children(node) {
        if part.kind() == "interpolation" {
            let range = part.start_byte() - start..part.end_byte() - start;
            raw.replace_range(range.clone(), &" ".repeat(range.len()));
        }
    }
    raw
}

/// The outermost expression that builds a URL from `node`.
fn climb<'t>(mut node: Node<'t>, source: &str) -> Node<'t> {
    while let Some(parent) = node.parent() {
        let next = match parent.kind() {
            "parenthesized_expression"
            | "concatenated_string"
            | "await"
            | "conditional_expression" => Some(parent),
            "interpolation" => parent.parent().filter(|s| s.kind() == "string"),
            "binary_operator" => parent
                .child_by_field_name("operator")
                .filter(|o| text(*o, source) == "+")
                .map(|_| parent),
            "boolean_operator" => Some(parent),
            // `urljoin(BASE, ...)` and `"{}/messages".format(BASE)`.
            "argument_list" => parent.parent().filter(|call| {
                call.child_by_field_name("function").is_some_and(|f| {
                    let callee = text(f, source);
                    let format = f.kind() == "attribute"
                        && f.child_by_field_name("attribute")
                            .is_some_and(|a| text(a, source) == "format");
                    format || callee == "urljoin" || callee.ends_with(".urljoin")
                })
            }),
            "attribute" => parent
                .child_by_field_name("attribute")
                .filter(|a| text(*a, source) == "format")
                .and_then(|_| parent.parent())
                .filter(|call| call.kind() == "call"),
            _ => None,
        };
        match next {
            Some(next) => node = next,
            None => break,
        }
    }
    node
}

/// Whether an identifier is written rather than read (the target of an assignment).
fn is_written(node: Node<'_>) -> bool {
    node.parent().is_some_and(|p| {
        matches!(p.kind(), "assignment" | "augmented_assignment")
            && p.child_by_field_name("left")
                .is_some_and(|l| l.id() == node.id())
    })
}

/// A callee as its base name and the attribute names after it.
fn dotted(node: Node<'_>, source: &str) -> Option<(String, Vec<String>)> {
    let node = unwrap(node);
    match node.kind() {
        "identifier" => Some((text(node, source).to_string(), Vec::new())),
        "attribute" => {
            let (base, mut props) = dotted(node.child_by_field_name("object")?, source)?;
            props.push(text(node.child_by_field_name("attribute")?, source).to_string());
            Some((base, props))
        }
        _ => None,
    }
}
