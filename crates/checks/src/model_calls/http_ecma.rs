//! JavaScript and TypeScript: plain HTTP calls to a model API with no SDK (#723), read from the
//! syntax tree. The shared rules are in [`super::http`].
//!
//! A literal is followed through what builds a URL from it (a template, `+`, `??`, `||`, a
//! ternary, `new URL(..)`, parentheses and casts) and through a `const` or `let` that holds it, to
//! the call it is an argument of, or to the `url`, `baseURL` or `prefixUrl` key of an options
//! object passed to one. The requests read: `fetch` (on `window`, `globalThis` or `self` too, and
//! imported from `node-fetch`, `cross-fetch` or `undici`), `new Request(..)`, axios, ky, got and
//! ofetch (`$fetch`). The body is the `body` key of `fetch`'s options (through `JSON.stringify`),
//! axios's `data` argument or key and ky's and got's `json` or `body` key.
//!
//! A template's substitutions and the operands of a `+` that are not strings are parts the code
//! fills in when it runs ([`RUNTIME_PART`]), so a cloud deployment host written with its resource
//! filled in is read. A name is followed only where it resolves to the `const` or `let` that
//! holds the literal ([`declared_names`] says which functions shadow it), and no place is followed
//! from twice ([`super::http_names`]).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use camerata_ai_detect::{may_name_provider_host, provider_host_of, ProviderHost, RUNTIME_PART};
use tree_sitter::Node;

use super::ecma::{declared_names, required_module, unwrap, Imports};
use super::ecma_values::{self as values, Names};
use super::http::{self, Followed, Reached, Unsettled, Use};
use super::http_names::{HostNames, NameId, Place, Seen, Syntax, Write};
use super::resolve::{self, MAX_CONSTANT_HOPS};
use super::table::{self, SdkLang};
use super::{Recognized, PLAIN_HTTP};
use crate::ai_app::inventory::{ModelId, Reason};
use crate::extract::ecma_walk::{
    descendants, is_binding_position, is_function_like, named_children, parse_path, text, unquote,
};

/// The option keys that hold a request's URL or an instance's base URL.
const URL_KEYS: &[&str] = &["url", "baseURL", "baseUrl", "prefixUrl", "prefixURL"];

/// The HTTP client modules whose requests are read, by the library an entry shows.
const HTTP_MODULES: &[(&str, &str)] = &[
    ("axios", "axios"),
    ("ky", "ky"),
    ("got", "got"),
    ("ofetch", "ofetch"),
    ("node-fetch", "fetch"),
    ("cross-fetch", "fetch"),
    ("undici", "fetch"),
];

/// The HTTP functions a file can call with no import (a browser, Deno, Bun and Node.js 18 global,
/// or a client loaded from a CDN script).
const GLOBALS: &[(&str, &str)] = &[
    ("fetch", "fetch"),
    ("Request", "fetch"),
    ("axios", "axios"),
    ("ky", "ky"),
    ("got", "got"),
    ("ofetch", "ofetch"),
    ("$fetch", "ofetch"),
];

/// The exports of an HTTP client module that are the client function itself.
const OWN_FUNCTIONS: &[&str] = &["ofetch", "$fetch", "fetch"];

/// The global objects `fetch` is called on.
const GLOBAL_OBJECTS: &[&str] = &["window", "globalThis", "self"];

/// Where a request carries its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Body {
    /// The argument at this index is the body (axios's `post(url, data)`).
    Direct(usize),
    /// A key of the options object at this index (`fetch(url, { body })`).
    Key(usize, &'static [&'static str]),
}

/// What a call that a host literal reaches is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Request {
        library: &'static str,
        body: Body,
    },
    Instance {
        library: &'static str,
    },
    /// An SDK client or provider: the SDK table reads its calls.
    Sdk,
    Unread,
}

/// Where in a call the URL sits: an argument, or a URL key of the options object at an argument.
#[derive(Debug, Clone, Copy)]
enum Position<'k> {
    Arg(usize),
    Key(usize, &'k str),
}

/// Every plain HTTP call to a model API in one JavaScript or TypeScript file.
pub(super) fn calls(path: &str, source: &str) -> Result<Vec<Recognized>, Reason> {
    counted_calls(path, source).map(|(calls, _)| calls)
}

/// [`calls`], with the number of steps the reader took.
pub(super) fn counted_calls(path: &str, source: &str) -> Result<(Vec<Recognized>, usize), Reason> {
    if !may_name_provider_host(&source.to_ascii_lowercase()) {
        return Ok((Vec::new(), 0));
    }
    let tree = parse_path(path, source).ok_or_else(resolve::too_nested)?;
    let root = tree.root_node();
    let imports = Imports::of_tree(&tree, source);
    let names = Names::read(root, source, &imports);
    let nodes = descendants(root);
    let reader = Reader {
        source,
        imports: &imports,
        names: &names,
        consts: top_level_values(root, source),
        nodes: &nodes,
        held: host_names(&nodes, source),
    };
    let calls = reader.read();
    Ok((calls, reader.held.steps()))
}

/// JavaScript and TypeScript, as [`HostNames`] reads them.
struct Ecma;

impl Syntax for Ecma {
    fn is_scope(node: Node<'_>) -> bool {
        is_function_like(node)
    }

    fn hides(node: Node<'_>, source: &str) -> HashSet<String> {
        declared_names(node, source)
    }

    fn url_text(node: Node<'_>, source: &str) -> (String, bool) {
        url_text(node, source)
    }

    /// What [`climb`] follows, and the URL key of an options object.
    fn parts<'t>(node: Node<'t>, source: &str) -> Vec<Node<'t>> {
        match node.kind() {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "template_string"
            | "template_substitution" => named_children(node),
            "binary_expression" | "ternary_expression" => branches(node),
            "new_expression" => node
                .child_by_field_name("arguments")
                .map(named_children)
                .unwrap_or_default(),
            "object" => named_children(node)
                .into_iter()
                .filter(|pair| {
                    pair.child_by_field_name("key")
                        .is_some_and(|k| URL_KEYS.contains(&unquote(text(k, source))))
                })
                .filter_map(|pair| pair.child_by_field_name("value"))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// The names the file's declarators give a value, with their reads. A name the file assigns
/// again (`url = next`), or declares again with `var`, is one it writes more than once.
fn host_names<'r, 't>(nodes: &[Node<'t>], source: &'r str) -> HostNames<'r, 't, Ecma> {
    let writes = nodes
        .iter()
        .filter(|n| n.kind() == "variable_declarator")
        .filter_map(|declarator| {
            Some(Write {
                name: declarator
                    .child_by_field_name("name")
                    .filter(|n| n.kind() == "identifier")?,
                value: declarator.child_by_field_name("value"),
            })
        })
        .collect();
    let reads = nodes.iter().copied().filter(|n| match n.kind() {
        "identifier" => !is_binding_position(*n),
        "shorthand_property_identifier" => true,
        _ => false,
    });
    let mut names = HostNames::new(source, nodes.len(), writes, reads);
    let again: HashSet<NameId> = nodes
        .iter()
        .filter(|n| {
            matches!(
                n.kind(),
                "assignment_expression" | "augmented_assignment_expression"
            )
        })
        .filter_map(|n| n.child_by_field_name("left"))
        .filter(|left| left.kind() == "identifier")
        .flat_map(|left| names.at(left))
        .collect();
    let mut declared: HashMap<NameId, usize> = HashMap::new();
    for declarator in nodes.iter().filter(|n| {
        n.kind() == "variable_declarator"
            && n.parent()
                .is_some_and(|p| p.kind() == "variable_declaration")
    }) {
        let name = declarator.child_by_field_name("name");
        if let Some(id) = name.and_then(|n| names.written(n)) {
            *declared.entry(id).or_default() += 1;
        }
    }
    names.mark_rewritten(|id| {
        again.contains(&id) || declared.get(&id).is_some_and(|times| *times > 1)
    });
    names
}

/// A value a host is in, or an options object that holds it under `key`, on the way to a call.
struct Step<'t, 'r> {
    node: Node<'t>,
    key: Option<&'static str>,
    hops: usize,
    unsettled: Option<Unsettled<'r>>,
}

struct Reader<'r, 't> {
    source: &'r str,
    imports: &'r Imports,
    names: &'r Names<'t>,
    /// The values of the file's top-level `const` declarations.
    consts: HashMap<String, Node<'t>>,
    nodes: &'r [Node<'t>],
    held: HostNames<'r, 't, Ecma>,
}

/// The calls the file's host literals reach, each with the hosts that reach it.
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
                let (operation, model) = http::not_shown(std::slice::from_ref(&host));
                out.push(values::recognized(
                    literal,
                    self.source,
                    PLAIN_HTTP,
                    http::provider_at(
                        std::slice::from_ref(&host),
                        replaceable.then_some(Unsettled::Replaceable),
                    ),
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

    /// The provider host a URL expression names: a string, a template (each substitution a part
    /// the code fills in when it runs) or a `+` of them (each operand that is not a string or a
    /// template such a part), read as a whole at its outermost `+`. A string that is a whole
    /// statement (a directive) or the module an import or a re-export names is no request.
    fn host_of(&self, node: Node<'_>) -> Option<ProviderHost> {
        whole_url(node, self.source).and_then(|url| provider_host_of(&url))
    }

    /// A call's callee as written, white space dropped.
    fn callee(&self, call: Node<'_>) -> String {
        call.child_by_field_name("function")
            .or_else(|| call.child_by_field_name("constructor"))
            .map(|c| compact(text(c, self.source)))
            .unwrap_or_default()
    }

    /// The calls a literal reaches, through what builds a URL from it, the options object that
    /// holds it and the constants that hold either. `None` when the file's steps are used up
    /// ([`super::http_names`]).
    fn uses_of(&self, literal: Node<'t>) -> Option<Followed<'t, 'r, Kind>> {
        let mut uses = Vec::new();
        let mut any_replaceable = false;
        let mut seen = Seen::default();
        let mut steps = VecDeque::from([Step {
            node: literal,
            key: None,
            hops: 0,
            unsettled: None,
        }]);
        while let Some(Step {
            node,
            key,
            hops,
            unsettled,
        }) = steps.pop_front()
        {
            self.held.step(1);
            if self.held.over_budget() {
                return None;
            }
            if !seen.is_new(Place::Value(node.id()), key, unsettled.is_some()) {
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
                "arguments" => {
                    if let Some(call) = parent.parent() {
                        let index = position_in(parent, top);
                        let position = match key {
                            None => Position::Arg(index),
                            Some(key) => Position::Key(index, key),
                        };
                        uses.push(Use {
                            call,
                            kind: self.classify(call, position),
                            unsettled,
                        });
                    }
                }
                "pair" if key.is_none() => {
                    let is_value = parent
                        .child_by_field_name("value")
                        .is_some_and(|v| v.id() == top.id());
                    let name = parent
                        .child_by_field_name("key")
                        .map(|k| unquote(text(k, self.source)))
                        .unwrap_or_default();
                    if let (true, Some(key), Some(object)) = (
                        is_value,
                        URL_KEYS.iter().find(|k| **k == name),
                        parent.parent(),
                    ) {
                        steps.push_back(Step {
                            node: object,
                            key: Some(key),
                            hops,
                            unsettled,
                        });
                    }
                }
                "variable_declarator" if hops < MAX_CONSTANT_HOPS => {
                    let holds = parent
                        .child_by_field_name("value")
                        .is_some_and(|v| v.id() == top.id());
                    let Some((name, id)) = parent
                        .child_by_field_name("name")
                        .filter(|n| holds && n.kind() == "identifier")
                        .and_then(|n| Some((n, self.held.written(n)?)))
                    else {
                        continue;
                    };
                    let unsettled = unsettled.or(self.held.rewritten(id, name));
                    if !seen.is_new(Place::Name(id), key, unsettled.is_some()) {
                        continue;
                    }
                    for read in self.held.reads(id).iter().copied() {
                        self.held.step(1);
                        // `{ url }`: the object holds the name's value under the name itself.
                        let next = if read.kind() != "shorthand_property_identifier" {
                            Some((read, key))
                        } else if key.is_none() {
                            let name = text(read, self.source);
                            URL_KEYS
                                .iter()
                                .find(|k| **k == name)
                                .and_then(|k| Some((read.parent()?, Some(*k))))
                        } else {
                            None
                        };
                        if let Some((node, key)) = next {
                            steps.push_back(Step {
                                node,
                                key,
                                hops: hops + 1,
                                unsettled,
                            });
                        }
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

    /// Whether another value can take the place of `from` on the way up to `top`: a `??`, a `||`
    /// or a ternary between them has another branch that names no provider host.
    fn replaceable(&self, from: Node<'t>, top: Node<'t>) -> bool {
        self.held
            .replaceable(from, top, |parent, node, names_host| {
                let chooses = match parent.kind() {
                    "ternary_expression" => true,
                    "binary_expression" => !is_plus(parent, self.source),
                    _ => false,
                };
                chooses
                    && branches(parent)
                        .into_iter()
                        .any(|b| b.id() != node.id() && !names_host(b))
            })
    }

    /// What a call reached at `position` is.
    fn classify(&self, call: Node<'t>, position: Position<'_>) -> Kind {
        let callee = match call.kind() {
            "call_expression" => call.child_by_field_name("function"),
            "new_expression" => call.child_by_field_name("constructor"),
            _ => None,
        };
        let Some((base, props)) = callee.and_then(|c| chain(c, self.source)) else {
            return Kind::Unread;
        };
        // What the call's module and the name it exports are: an import, or a module loaded
        // inline with the first property read from it (`require("axios").post`, #1106).
        let (base, imported, props) = match base {
            Root::Name(name) => {
                let imported = self.imports.get(&name).cloned();
                (name, imported, props)
            }
            Root::Module(module) => {
                let exported = props
                    .first()
                    .is_some_and(|p| p == "default" || OWN_FUNCTIONS.contains(&p.as_str()));
                let (origin, rest) = props.split_at(usize::from(exported));
                (
                    String::new(),
                    Some((module, origin.to_vec())),
                    rest.to_vec(),
                )
            }
        };
        let (library, path) = match &imported {
            Some((module, _)) if is_sdk_module(module) => return Kind::Sdk,
            Some((module, origin)) => {
                let Some((_, library)) = HTTP_MODULES.iter().find(|(m, _)| m == module) else {
                    return Kind::Unread;
                };
                let mut path: Vec<String> = origin
                    .iter()
                    .filter(|o| o.as_str() != "default")
                    .cloned()
                    .collect();
                // A named import of a module's own function (`{ ofetch }`, `{ fetch }` from
                // undici) is that function.
                if path.len() == 1 && OWN_FUNCTIONS.contains(&path[0].as_str()) {
                    path.clear();
                }
                path.extend(props);
                (*library, path)
            }
            None if GLOBAL_OBJECTS.contains(&base.as_str())
                && props.first().is_some_and(|p| p == "fetch") =>
            {
                ("fetch", props[1..].to_vec())
            }
            None => match GLOBALS.iter().find(|(name, _)| *name == base) {
                Some((_, library)) => (*library, props),
                None => return Kind::Unread,
            },
        };
        shape(library, &path, position).unwrap_or(Kind::Unread)
    }

    /// The entry at a call the file's host literals reach.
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

    /// The model id a request's body names.
    fn body_model(&self, call: Node<'t>, body: Body) -> ModelId {
        let args = call
            .child_by_field_name("arguments")
            .map(named_children)
            .unwrap_or_default();
        match body {
            Body::Direct(index) => match args.get(index) {
                Some(value) => self.body_value(*value),
                None => http::no_body(),
            },
            Body::Key(index, keys) => {
                let Some(options) = args.get(index).map(|a| self.object_of(*a)) else {
                    return http::no_body();
                };
                let Some(options) = options else {
                    return resolve::request_built_elsewhere();
                };
                let members = named_children(options);
                // A spread after a key can replace its value, so only what follows the last
                // spread is what the code shows.
                let last_spread = members.iter().rposition(|m| m.kind() == "spread_element");
                let shown = &members[last_spread.map_or(0, |at| at + 1)..];
                let value = keys.iter().find_map(|key| {
                    shown.iter().rev().find_map(|member| {
                        let is_key = member.kind() == "pair"
                            && member
                                .child_by_field_name("key")
                                .is_some_and(|k| unquote(text(k, self.source)) == *key);
                        if is_key {
                            member.child_by_field_name("value")
                        } else if member.kind() == "shorthand_property_identifier"
                            && text(*member, self.source) == *key
                        {
                            Some(*member)
                        } else {
                            None
                        }
                    })
                });
                match value {
                    Some(value) => self.body_value(value),
                    None if last_spread.is_some() => resolve::request_built_elsewhere(),
                    None => http::no_body(),
                }
            }
        }
    }

    /// The value of the top-level constant `name` reads, when no function between them declares
    /// the name again (a parameter, a local).
    fn constant(&self, name: Node<'t>) -> Option<Node<'t>> {
        let value = *self.consts.get(text(name, self.source))?;
        let written = self
            .held
            .written(value.parent()?.child_by_field_name("name")?)?;
        self.held.at(name).contains(&written).then(|| unwrap(value))
    }

    /// An options argument as the object literal it is, directly or through a top-level
    /// constant; `None` when the code at the call does not show one.
    fn object_of(&self, arg: Node<'t>) -> Option<Node<'t>> {
        let arg = unwrap(arg);
        match arg.kind() {
            "object" => Some(arg),
            "identifier" => self.constant(arg).filter(|v| v.kind() == "object"),
            _ => None,
        }
    }

    /// The model id in a body value: an object (through `JSON.stringify` and a constant), or not
    /// determined.
    fn body_value(&self, value: Node<'t>) -> ModelId {
        let mut value = unwrap(value);
        for _ in 0..MAX_CONSTANT_HOPS {
            if let Some(inner) = stringified(value, self.source) {
                value = unwrap(inner);
                continue;
            }
            if value.kind() == "identifier" {
                match self.constant(value) {
                    Some(bound) if stringified(bound, self.source).is_some() => {
                        value = bound;
                        continue;
                    }
                    Some(bound) if bound.kind() == "object" => break,
                    _ => return http::body_not_shown(),
                }
            }
            break;
        }
        match value.kind() {
            "object" | "identifier" => values::model_in_body(value, self.names, self.source)
                .unwrap_or_else(http::no_model_key),
            "member_expression" | "subscript_expression" | "call_expression" => {
                resolve::request_built_elsewhere()
            }
            _ => http::body_not_shown(),
        }
    }
}

/// Whether a node is a `+` and no part of a longer one.
pub(super) fn is_whole_plus(node: Node<'_>, source: &str) -> bool {
    is_plus(node, source) && plus_parent(node, source).is_none()
}

/// A URL expression's text, each part the code fills in a [`RUNTIME_PART`]: a string, a template
/// or a `+` of them, read as a whole at its outermost `+`. `None` for any other node, for a part
/// of a longer expression, for a string that is a whole statement (a directive) and for the
/// module an import or a re-export names.
pub(super) fn whole_url(node: Node<'_>, source: &str) -> Option<String> {
    let names_no_request = node.parent().is_some_and(|parent| match parent.kind() {
        "expression_statement" => true,
        "import_statement" | "export_statement" => parent
            .child_by_field_name("source")
            .is_some_and(|s| s.id() == node.id()),
        _ => false,
    });
    if names_no_request {
        return None;
    }
    let is_url_part = matches!(node.kind(), "string" | "template_string") || is_plus(node, source);
    if !is_url_part || plus_parent(node, source).is_some() {
        return None;
    }
    let (url, has_text) = url_text(node, source);
    has_text.then_some(url)
}

/// The request shape of a call to `library`'s function at `path` (`[]` for the library itself,
/// `["post"]`), with the URL at `position`. `None` when it is not a request this reader reads.
fn shape(library: &'static str, path: &[String], position: Position<'_>) -> Option<Kind> {
    let request = |body| Some(Kind::Request { library, body });
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    match (library, path.as_slice(), position) {
        ("fetch" | "ofetch", [] | ["raw"] | ["request"], Position::Arg(0)) => {
            request(Body::Key(1, &["body"]))
        }
        ("axios", [], Position::Arg(0)) => request(Body::Key(1, &["data"])),
        ("axios", [] | ["request"], Position::Key(index, "url")) => {
            request(Body::Key(index, &["data"]))
        }
        (
            "axios",
            ["post" | "put" | "patch" | "postForm" | "putForm" | "patchForm"],
            Position::Arg(0),
        ) => request(Body::Direct(1)),
        ("axios", ["get" | "delete" | "head" | "options"], Position::Arg(0)) => {
            request(Body::Key(1, &["data"]))
        }
        ("axios", ["create"], Position::Key(0, "baseURL")) => Some(Kind::Instance { library }),
        (
            "ky" | "got",
            [] | ["get" | "post" | "put" | "patch" | "delete" | "head"],
            Position::Arg(0),
        ) => request(Body::Key(1, &["json", "body"])),
        ("ky" | "got", ["create" | "extend"], Position::Key(0, "prefixUrl" | "prefixURL")) => {
            Some(Kind::Instance { library })
        }
        _ => None,
    }
}

/// Whether `module` binds an SDK the call table reads.
fn is_sdk_module(module: &str) -> bool {
    table::sdks_for(SdkLang::Ecma).any(|sdk| sdk.modules.contains(&module))
}

/// The argument of `JSON.stringify(..)`, when `node` is that call.
fn stringified<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    if node.kind() != "call_expression" {
        return None;
    }
    let callee = node.child_by_field_name("function")?;
    if compact(text(callee, source)) != "JSON.stringify" {
        return None;
    }
    named_children(node.child_by_field_name("arguments")?)
        .into_iter()
        .next()
}

/// The outermost expression that builds a URL from `node`: a template it is substituted into,
/// `+`, `??` and `||`, a branch of a ternary, `new URL(..)`, `.href`, `.toString()`, parentheses,
/// `await` and casts.
fn climb<'t>(mut node: Node<'t>, source: &str) -> Node<'t> {
    while let Some(parent) = node.parent() {
        let next = match parent.kind() {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "template_string" => Some(parent),
            "template_substitution" => parent.parent(),
            "binary_expression" => parent
                .child_by_field_name("operator")
                .filter(|o| matches!(text(*o, source), "+" | "??" | "||"))
                .map(|_| parent),
            "ternary_expression" => parent
                .child_by_field_name("condition")
                .filter(|c| c.id() != node.id())
                .map(|_| parent),
            "arguments" => parent.parent().filter(|call| {
                call.kind() == "new_expression"
                    && call
                        .child_by_field_name("constructor")
                        .is_some_and(|c| text(c, source) == "URL")
            }),
            "member_expression" => {
                let property = parent
                    .child_by_field_name("property")
                    .map(|p| text(p, source))
                    .unwrap_or_default();
                match property {
                    "href" => Some(parent),
                    "toString" => parent.parent().filter(|call| {
                        call.kind() == "call_expression"
                            && call
                                .child_by_field_name("function")
                                .is_some_and(|f| f.id() == parent.id())
                    }),
                    _ => None,
                }
            }
            _ => None,
        };
        match next {
            Some(next) => node = next,
            None => break,
        }
    }
    node
}

/// The values a `??`, a `||`, a `+` or a ternary is made of, its condition left out.
fn branches(node: Node<'_>) -> Vec<Node<'_>> {
    ["left", "right", "consequence", "alternative"]
        .iter()
        .filter_map(|field| node.child_by_field_name(field))
        .collect()
}

/// The index of `arg` among a call's arguments.
fn position_in(arguments: Node<'_>, arg: Node<'_>) -> usize {
    named_children(arguments)
        .iter()
        .position(|a| a.id() == arg.id())
        .unwrap_or(usize::MAX)
}

/// The base of a callee: a name, or the module an inline loader loads.
enum Root {
    Name(String),
    Module(String),
}

/// A callee as its base and the property names after it (`axios.post` is `("axios", ["post"])`,
/// and so is `require("axios").post`); `None` when its base is neither a name nor a loader.
fn chain(node: Node<'_>, source: &str) -> Option<(Root, Vec<String>)> {
    let node = unwrap(node);
    match node.kind() {
        "identifier" => Some((Root::Name(text(node, source).to_string()), Vec::new())),
        "call_expression" => Some((Root::Module(required_module(node, source)?), Vec::new())),
        "member_expression" => {
            let (base, mut props) = chain(node.child_by_field_name("object")?, source)?;
            props.push(text(node.child_by_field_name("property")?, source).to_string());
            Some((base, props))
        }
        _ => None,
    }
}

/// The values of the file's top-level `const` declarations, exported or not.
fn top_level_values<'t>(root: Node<'t>, source: &str) -> HashMap<String, Node<'t>> {
    let mut out = HashMap::new();
    for statement in named_children(root) {
        let declaration = if statement.kind() == "export_statement" {
            match statement.child_by_field_name("declaration") {
                Some(d) => d,
                None => continue,
            }
        } else {
            statement
        };
        let is_const = declaration.kind() == "lexical_declaration"
            && declaration
                .child(0)
                .is_some_and(|keyword| text(keyword, source) == "const");
        if !is_const {
            continue;
        }
        for declarator in named_children(declaration) {
            if let (Some(name), Some(value)) = (
                declarator
                    .child_by_field_name("name")
                    .filter(|n| n.kind() == "identifier"),
                declarator.child_by_field_name("value"),
            ) {
                out.insert(text(name, source).to_string(), value);
            }
        }
    }
    out
}

/// A callee as a reason shows it: white space dropped, cut at 80 characters.
fn compact(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<String>()
        .chars()
        .take(80)
        .collect()
}

/// Whether `node` is a `+` expression.
fn is_plus(node: Node<'_>, source: &str) -> bool {
    node.kind() == "binary_expression"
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

/// A URL expression's text as the provider table reads it: a string's content, a template's with
/// each substitution a [`RUNTIME_PART`], the operands of a `+` joined, and any other value one
/// [`RUNTIME_PART`]. The flag says whether any string or template text is in it.
fn url_text(node: Node<'_>, source: &str) -> (String, bool) {
    match node.kind() {
        "string" => (unquote(text(node, source)).to_string(), true),
        "template_string" => {
            let start = node.start_byte();
            let raw = text(node, source);
            let mut out = String::new();
            let mut from = 0;
            for part in named_children(node) {
                if part.kind() == "template_substitution" {
                    out.push_str(&raw[from..part.start_byte() - start]);
                    out.push(RUNTIME_PART);
                    from = part.end_byte() - start;
                }
            }
            out.push_str(&raw[from..]);
            (out.trim_matches('`').to_string(), true)
        }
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
