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
//!
//! An f-string field, a `.format` or `%` field and an operand of `+` that is not a string are
//! parts the code fills in when it runs ([`RUNTIME_PART`]), so a cloud deployment host written
//! with its region filled in is read. A name is followed only where it resolves to the
//! assignment that holds the literal ([`bound_names`] says which functions shadow it), and
//! never where it is a keyword argument's or an attribute's name.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use camerata_ai_detect::{may_name_provider_host, provider_host_of, ProviderHost, RUNTIME_PART};
use tree_sitter::Node;

use super::http::{self, Followed, Reached, Unsettled, Use};
use super::http_names::{enclosing, HostNames, NameId, Place, Seen, Syntax, Write};
use super::python::Imports;
use super::python_values::{self as values, assigned_key, unwrap, Names};
use super::python_writes::{bound_names, declared_global, record_writes};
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
    counted_calls(source).map(|(calls, _)| calls)
}

/// [`calls`], with the number of steps the reader took.
pub(super) fn counted_calls(source: &str) -> Result<(Vec<Recognized>, usize), Reason> {
    if !may_name_provider_host(&source.to_ascii_lowercase()) {
        return Ok((Vec::new(), 0));
    }
    let tree = crate::extract::python::parse(source).ok_or_else(resolve::too_nested)?;
    let root = tree.root_node();
    let nodes = descendants(root);
    let imports = Imports::of_nodes(&nodes, source);
    let names = Names::read(root, source, &imports);
    let mut reader = Reader {
        source,
        imports: &imports,
        nodes: &nodes,
        held: host_names(&nodes, &names, source),
        names: &names,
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
    let calls = reader.read();
    Ok((calls, reader.held.steps()))
}

/// Python, as [`HostNames`] reads it.
struct Python;

impl Syntax for Python {
    fn is_scope(node: Node<'_>) -> bool {
        matches!(
            node.kind(),
            "function_definition" | "lambda" | "class_definition"
        )
    }

    /// The names a function binds itself (a parameter, or a write not declared `global`). A
    /// class hides none.
    fn hides(node: Node<'_>, source: &str) -> HashSet<String> {
        if node.kind() == "class_definition" {
            return HashSet::new();
        }
        let mut names = bound_names(node, source);
        if let Some(body) = node.child_by_field_name("body") {
            for global in declared_global(body, source) {
                names.remove(&global);
            }
        }
        names
    }

    fn url_text(node: Node<'_>, source: &str) -> (String, bool) {
        url_text(node, source)
    }

    /// What [`climb`] follows.
    fn parts<'t>(node: Node<'t>, source: &str) -> Vec<Node<'t>> {
        match node.kind() {
            "parenthesized_expression"
            | "concatenated_string"
            | "await"
            | "string"
            | "interpolation" => named_children(node),
            "binary_operator" | "boolean_operator" | "conditional_expression" => branches(node),
            "call" if builds_url(node, source) => {
                let format_target = node
                    .child_by_field_name("function")
                    .and_then(|f| f.child_by_field_name("object"));
                node.child_by_field_name("arguments")
                    .map(named_children)
                    .unwrap_or_default()
                    .into_iter()
                    .chain(format_target)
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// The names the file's assignments give a value, with their reads. A name its scope writes more
/// than once is a rewritten one.
fn host_names<'r, 't>(
    nodes: &[Node<'t>],
    names: &Names<'t>,
    source: &'r str,
) -> HostNames<'r, 't, Python> {
    let targets: Vec<Write<'t>> = nodes
        .iter()
        .filter(|n| n.kind() == "assignment")
        .filter_map(|assignment| {
            Some(Write {
                name: assignment
                    .child_by_field_name("left")
                    .filter(|l| l.kind() == "identifier")?,
                value: assignment.child_by_field_name("right"),
            })
        })
        .collect();
    let written: Vec<Node<'t>> = targets.iter().map(|w| w.name).collect();
    let reads = nodes
        .iter()
        .copied()
        .filter(|n| n.kind() == "identifier" && is_read(*n));
    let mut held = HostNames::new(source, nodes.len(), targets, reads);
    let mut scopes: HashMap<usize, HashMap<String, usize>> = HashMap::new();
    let mut again: HashSet<NameId> = HashSet::new();
    for name in written {
        let Some(id) = held.written(name) else {
            continue;
        };
        let wanted = text(name, source);
        let writes = match enclosing::<Python>(name) {
            None => names.writes_of(wanted),
            Some(scope) => *scopes
                .entry(scope.id())
                .or_insert_with(|| {
                    held.step(scope.descendant_count());
                    let mut writes = HashMap::new();
                    if let Some(body) = scope.child_by_field_name("body") {
                        record_writes(body, source, &mut writes);
                    }
                    writes.into_iter().map(|(n, w)| (n, w.len())).collect()
                })
                .get(wanted)
                .unwrap_or(&0),
        };
        if writes > 1 {
            again.insert(id);
        }
    }
    held.mark_rewritten(|id| again.contains(&id));
    held
}

/// A value a host is in, on the way to a call.
struct Step<'t, 'r> {
    node: Node<'t>,
    hops: usize,
    unsettled: Option<Unsettled<'r>>,
}

struct Reader<'r, 't> {
    source: &'r str,
    imports: &'r Imports,
    names: &'r Names<'t>,
    nodes: &'r [Node<'t>],
    held: HostNames<'r, 't, Python>,
    /// The names (or `self.x` attributes) that hold an HTTP client instance, with its library.
    clients: HashMap<String, &'static str>,
}

struct Reaching<'r, 't> {
    call: Node<'t>,
    kind: Kind,
    hosts: Vec<ProviderHost>,
    /// Why a host that reaches the call is not settled there.
    unsettled: Option<Unsettled<'r>>,
}

impl<'r, 't> Reader<'r, 't> {
    fn read(&self) -> Vec<Recognized> {
        let mut reached: BTreeMap<(usize, usize), Reaching<'r, 't>> = BTreeMap::new();
        let mut out = Vec::new();
        for literal in self.nodes.iter().copied() {
            let Some(host) = self.host_of(literal) else {
                continue;
            };
            let Some(Followed {
                mut uses,
                replaceable,
            }) = self.uses_of(literal)
            else {
                let (provider, operation, model) = http::not_followed(&host);
                out.push(values::recognized(
                    literal,
                    self.source,
                    PLAIN_HTTP,
                    provider,
                    operation,
                    model,
                ));
                continue;
            };
            uses.retain(|u| !(u.kind == Kind::Unread && http::is_sink(&self.callee(u.call))));
            if uses.is_empty() {
                let hosts = std::slice::from_ref(&host);
                let (operation, model) = http::not_shown(hosts);
                out.push(values::recognized(
                    literal,
                    self.source,
                    PLAIN_HTTP,
                    http::provider_at(hosts, replaceable.then_some(Unsettled::Replaceable)),
                    operation,
                    model,
                ));
                continue;
            }
            for Use {
                call,
                kind,
                unsettled,
            } in uses
            {
                if kind == Kind::Sdk {
                    continue;
                }
                let entry = reached
                    .entry((call.start_byte(), call.end_byte()))
                    .or_insert_with(|| Reaching {
                        call,
                        kind,
                        hosts: Vec::new(),
                        unsettled: None,
                    });
                if matches!(kind, Kind::Request { .. }) {
                    entry.kind = kind;
                }
                if entry.hosts.last() != Some(&host) {
                    entry.hosts.push(host.clone());
                }
                entry.unsettled = entry.unsettled.or(unsettled);
            }
        }
        out.extend(reached.into_values().map(|r| self.entry(r)));
        out
    }

    /// The provider host a URL expression names: a string (each f-string field, and each field of
    /// a string `.format` or `%` fills, a part the code fills in when it runs), a concatenation
    /// of strings or a `+` of them (each operand that is not a string such a part), read as a
    /// whole at its outermost `+`. A string that is a whole statement (a docstring) names no
    /// request.
    fn host_of(&self, node: Node<'_>) -> Option<ProviderHost> {
        whole_url(node, self.source).and_then(|url| provider_host_of(&url))
    }

    /// A call's callee as written, white space dropped, cut at 80 characters.
    fn callee(&self, call: Node<'_>) -> String {
        call.child_by_field_name("function")
            .map(|c| text(c, self.source))
            .unwrap_or_default()
            .split_whitespace()
            .collect::<String>()
            .chars()
            .take(80)
            .collect()
    }

    /// The calls a literal reaches, through what builds a URL from it and the names that hold it.
    /// `None` when the file's steps are used up ([`super::http_names`]).
    fn uses_of(&self, literal: Node<'t>) -> Option<Followed<'t, 'r, Kind>> {
        let mut uses = Vec::new();
        let mut any_replaceable = false;
        let mut seen = Seen::default();
        let mut steps = VecDeque::from([Step {
            node: literal,
            hops: 0,
            unsettled: None,
        }]);
        while let Some(Step {
            node,
            hops,
            unsettled,
        }) = steps.pop_front()
        {
            self.held.step(1);
            if self.held.over_budget() {
                return None;
            }
            if !seen.is_new(Place::Value(node.id()), None, unsettled.is_some()) {
                continue;
            }
            let top = climb(node, self.source);
            let replaceable = self.replaceable(node, top);
            any_replaceable |= replaceable;
            let unsettled = unsettled.or(replaceable.then_some(Unsettled::Replaceable));
            let Some(parent) = top.parent() else {
                continue;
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
                        uses.push(Use {
                            call,
                            kind: self.classify(call, Position::Arg(index)),
                            unsettled,
                        });
                    }
                }
                "keyword_argument" => {
                    let is_value = parent
                        .child_by_field_name("value")
                        .is_some_and(|v| v.id() == top.id());
                    let name = parent
                        .child_by_field_name("name")
                        .map(|n| text(n, self.source))
                        .unwrap_or_default();
                    let call = parent.parent().and_then(|list| list.parent());
                    if let Some(call) = call.filter(|c| is_value && c.kind() == "call") {
                        uses.push(Use {
                            call,
                            kind: self.classify(call, Position::Keyword(name)),
                            unsettled,
                        });
                    }
                }
                "assignment" if hops < MAX_CONSTANT_HOPS => {
                    let holds = parent
                        .child_by_field_name("right")
                        .is_some_and(|r| r.id() == top.id());
                    let Some((name, id)) = parent
                        .child_by_field_name("left")
                        .filter(|l| holds && l.kind() == "identifier")
                        .and_then(|l| Some((l, self.held.written(l)?)))
                    else {
                        continue;
                    };
                    let unsettled = unsettled.or(self.held.rewritten(id, name));
                    if !seen.is_new(Place::Name(id), None, unsettled.is_some()) {
                        continue;
                    }
                    for read in self.held.reads(id).iter().copied() {
                        self.held.step(1);
                        steps.push_back(Step {
                            node: read,
                            hops: hops + 1,
                            unsettled,
                        });
                    }
                }
                _ => {}
            }
        }
        Some(Followed {
            uses,
            replaceable: any_replaceable,
        })
    }

    /// Whether another value can take the place of `from` on the way up to `top`: an `or`, an
    /// `and` or a conditional between them has another branch that names no provider host, or
    /// `from` is the default of an environment read.
    fn replaceable(&self, from: Node<'t>, top: Node<'t>) -> bool {
        self.held
            .replaceable(from, top, |parent, node, names_host| match parent.kind() {
                "boolean_operator" | "conditional_expression" => branches(parent)
                    .into_iter()
                    .any(|b| b.id() != node.id() && !names_host(b)),
                "argument_list" => parent
                    .parent()
                    .is_some_and(|call| environment_default(call, self.source).is_some()),
                _ => false,
            })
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

    fn entry(&self, reaching: Reaching<'r, 't>) -> Recognized {
        let Reaching {
            call,
            kind,
            hosts,
            unsettled,
        } = reaching;
        let provider = http::provider_at(&hosts, unsettled);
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
                let callee = self.callee(call);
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

/// Whether a node is a `+` and no part of a longer one.
pub(super) fn is_whole_plus(node: Node<'_>, source: &str) -> bool {
    is_plus(node, source) && plus_parent(node, source).is_none()
}

/// A URL expression's text, each part the code fills in a [`RUNTIME_PART`]: a string, a
/// concatenation of strings or a `+` of them, read as a whole at its outermost `+`. `None` for any
/// other node, for a part of a longer expression and for a string that is a whole statement (a
/// docstring).
pub(super) fn whole_url(node: Node<'_>, source: &str) -> Option<String> {
    let parent = node.parent().map(|p| p.kind());
    let is_url_part =
        matches!(node.kind(), "string" | "concatenated_string") || is_plus(node, source);
    if !is_url_part
        || matches!(parent, Some("expression_statement" | "concatenated_string"))
        || plus_parent(node, source).is_some()
    {
        return None;
    }
    let (url, has_text) = url_text(node, source);
    has_text.then_some(url)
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

/// A URL expression's text as the provider table reads it: a string's content with each part
/// the code fills in a [`RUNTIME_PART`], the parts of a concatenation or a `+` joined, and any
/// other value one [`RUNTIME_PART`]. The flag says whether any string text is in it.
fn url_text(node: Node<'_>, source: &str) -> (String, bool) {
    match node.kind() {
        "string" => (string_text(node, source), true),
        "concatenated_string" => named_children(node)
            .into_iter()
            .map(|part| url_text(part, source))
            .fold((String::new(), false), |(text, any), (part, has)| {
                (text + &part, any || has)
            }),
        "parenthesized_expression" => match named_children(node).as_slice() {
            [inner] => url_text(*inner, source),
            _ => (RUNTIME_PART.to_string(), false),
        },
        _ if is_plus(node, source) => {
            let (left, left_text) = node
                .child_by_field_name("left")
                .map(|l| url_text(l, source))
                .unwrap_or_default();
            let (right, right_text) = node
                .child_by_field_name("right")
                .map(|r| url_text(r, source))
                .unwrap_or_default();
            (left + &right, left_text || right_text)
        }
        _ => (RUNTIME_PART.to_string(), false),
    }
}

/// A string's content between its quotes, each f-string field a [`RUNTIME_PART`]. A string that
/// `.format(..)` or `%` fills has each of its fields (`{}`, `{name}`, `%s`, `%(name)s`) one too.
fn string_text(node: Node<'_>, source: &str) -> String {
    let raw = text(node, source);
    let start = node.start_byte();
    let children = named_children(node);
    let open = children
        .iter()
        .find(|c| c.kind() == "string_start")
        .map_or(0, |c| c.end_byte() - start);
    let close = children
        .iter()
        .find(|c| c.kind() == "string_end")
        .map_or(raw.len(), |c| c.start_byte() - start);
    let mut out = String::new();
    let mut from = open;
    for part in children.iter().filter(|c| c.kind() == "interpolation") {
        out.push_str(&raw[from..part.start_byte() - start]);
        out.push(RUNTIME_PART);
        from = part.end_byte() - start;
    }
    out.push_str(&raw[from..close.max(from)]);
    let parent = node.parent();
    let formatted = parent.is_some_and(|p| {
        p.kind() == "attribute"
            && p.child_by_field_name("attribute")
                .is_some_and(|a| text(a, source) == "format")
    });
    let percent = parent.is_some_and(|p| {
        p.kind() == "binary_operator"
            && p.child_by_field_name("operator")
                .is_some_and(|o| text(o, source) == "%")
            && p.child_by_field_name("left")
                .is_some_and(|l| l.id() == node.id())
    });
    if formatted {
        format_fields(&out)
    } else if percent {
        percent_fields(&out)
    } else {
        out
    }
}

/// A `.format` string with each `{..}` field a [`RUNTIME_PART`]; `{{` and `}}` stay braces.
fn format_fields(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                for inner in chars.by_ref() {
                    if inner == '}' {
                        break;
                    }
                }
                out.push(RUNTIME_PART);
            }
            _ => out.push(c),
        }
    }
    out
}

/// A `%` string with each `%s`, `%d` or `%(name)s` field a [`RUNTIME_PART`]; `%%` stays `%`.
fn percent_fields(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('%') => {
                chars.next();
                out.push('%');
            }
            Some(_) => {
                if chars.peek() == Some(&'(') {
                    for inner in chars.by_ref() {
                        if inner == ')' {
                            break;
                        }
                    }
                }
                // Flags, width and precision, then the conversion letter.
                while chars.peek().is_some_and(|n| !n.is_ascii_alphabetic()) {
                    chars.next();
                }
                chars.next();
                out.push(RUNTIME_PART);
            }
            None => out.push('%'),
        }
    }
    out
}

/// Whether `node` is a `+` expression.
fn is_plus(node: Node<'_>, source: &str) -> bool {
    node.kind() == "binary_operator"
        && node
            .child_by_field_name("operator")
            .is_some_and(|o| text(o, source) == "+")
}

/// The `+` expression `node` is an operand of, through parentheses.
fn plus_parent<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let mut current = node;
    loop {
        let parent = current.parent()?;
        if parent.kind() == "parenthesized_expression" {
            current = parent;
            continue;
        }
        return is_plus(parent, source).then_some(parent);
    }
}

/// Whether `call` builds a URL from its arguments: `urljoin(BASE, ...)` or
/// `"{}/messages".format(BASE)`.
fn builds_url(call: Node<'_>, source: &str) -> bool {
    call.child_by_field_name("function").is_some_and(|f| {
        let callee = text(f, source);
        let format = f.kind() == "attribute"
            && f.child_by_field_name("attribute")
                .is_some_and(|a| text(a, source) == "format");
        format || callee == "urljoin" || callee.ends_with(".urljoin")
    })
}

/// The default of an environment read, when `call` is one that has it
/// (`os.getenv("LLM_URL", "https://api.openai.com/v1")`, `os.environ.get(..)`).
fn environment_default<'t>(call: Node<'t>, source: &str) -> Option<Node<'t>> {
    let callee = text(call.child_by_field_name("function")?, source);
    let reads = ["getenv", "environ.get"].iter().any(|read| {
        callee
            .strip_suffix(read)
            .is_some_and(|p| matches!(p, "" | "os."))
    });
    if !reads {
        return None;
    }
    let args = named_children(call.child_by_field_name("arguments")?);
    let named = args.iter().find(|a| {
        a.kind() == "keyword_argument"
            && a.child_by_field_name("name")
                .is_some_and(|n| text(n, source) == "default")
    });
    match named {
        Some(default) => default.child_by_field_name("value"),
        None => args.get(1).copied(),
    }
}

/// The values an `or`, an `and`, a `+` or a conditional is made of, its condition left out.
fn branches(node: Node<'_>) -> Vec<Node<'_>> {
    if node.kind() == "conditional_expression" {
        return named_children(node).into_iter().step_by(2).collect();
    }
    ["left", "right"]
        .iter()
        .filter_map(|field| node.child_by_field_name(field))
        .collect()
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
            "argument_list" => parent.parent().filter(|call| {
                builds_url(*call, source)
                    || environment_default(*call, source).is_some_and(|d| d.id() == node.id())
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

/// Whether an identifier reads a variable: not the target of an assignment, a keyword argument's
/// name, an attribute's name, a parameter, the name a `def` or `class` binds or a name in an
/// import, `global` or `nonlocal` statement.
fn is_read(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let is_field = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|f| f.id() == node.id())
    };
    match parent.kind() {
        "assignment" | "augmented_assignment" => !is_field("left"),
        "keyword_argument"
        | "default_parameter"
        | "typed_default_parameter"
        | "function_definition"
        | "class_definition" => !is_field("name"),
        "attribute" => !is_field("attribute"),
        "parameters"
        | "lambda_parameters"
        | "typed_parameter"
        | "list_splat_pattern"
        | "dictionary_splat_pattern"
        | "dotted_name"
        | "aliased_import"
        | "import_from_statement"
        | "global_statement"
        | "nonlocal_statement" => false,
        _ => true,
    }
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
