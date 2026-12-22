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
//! holds the literal ([`function_declares`] finds the functions that shadow it).

use std::collections::{BTreeMap, HashMap};

use camerata_ai_detect::{may_name_provider_host, provider_host_of, ProviderHost, RUNTIME_PART};
use tree_sitter::Node;

use super::ecma::{function_declares, required_module, unwrap, Imports};
use super::ecma_values::{self as values, Names};
use super::http::{self, Reached, Use};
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
    if !may_name_provider_host(&source.to_ascii_lowercase()) {
        return Ok(Vec::new());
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
    };
    Ok(reader.read())
}

struct Reader<'r, 't> {
    source: &'r str,
    imports: &'r Imports,
    names: &'r Names<'t>,
    /// The values of the file's top-level `const` declarations.
    consts: HashMap<String, Node<'t>>,
    nodes: &'r [Node<'t>],
}

/// The calls the file's host literals reach, each with the hosts that reach it.
struct Reaching<'t> {
    call: Node<'t>,
    kind: Kind,
    hosts: Vec<ProviderHost>,
    /// A name the file writes more than once that a host reached the call through.
    unsettled: Option<String>,
}

impl<'r, 't> Reader<'r, 't> {
    fn read(&self) -> Vec<Recognized> {
        let mut reached: BTreeMap<(usize, usize), Reaching<'t>> = BTreeMap::new();
        let mut out = Vec::new();
        for literal in self.nodes.iter().copied() {
            let Some(host) = self.host_of(literal) else {
                continue;
            };
            let mut uses = Vec::new();
            self.uses_of(literal, 0, None, &mut uses);
            uses.retain(|u| !(u.kind == Kind::Unread && http::is_sink(&self.callee(u.call))));
            if uses.is_empty() {
                let (operation, model) = http::not_shown(std::slice::from_ref(&host));
                out.push(values::recognized(
                    literal,
                    self.source,
                    PLAIN_HTTP,
                    http::provider(std::slice::from_ref(&host)),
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
                entry.hosts.push(host.clone());
                entry.unsettled = entry.unsettled.take().or(unsettled);
            }
        }
        out.extend(reached.into_values().map(|r| self.entry(r)));
        out
    }

    /// The provider host a URL expression names: a string, a template (each substitution a part
    /// the code fills in when it runs) or a `+` of them (each operand that is not a string or a
    /// template such a part), read as a whole at its outermost `+`. A string that is a whole
    /// statement (a directive) or an import's module names no request.
    fn host_of(&self, node: Node<'_>) -> Option<ProviderHost> {
        let parent_kind = node.parent().map(|p| p.kind());
        if matches!(
            parent_kind,
            Some("expression_statement" | "import_statement" | "export_statement")
        ) {
            return None;
        }
        let is_url_part =
            matches!(node.kind(), "string" | "template_string") || is_plus(node, self.source);
        if !is_url_part || plus_parent(node, self.source).is_some() {
            return None;
        }
        let (url, has_text) = url_text(node, self.source);
        has_text.then(|| provider_host_of(&url)).flatten()
    }

    /// A call's callee as written, white space dropped.
    fn callee(&self, call: Node<'_>) -> String {
        call.child_by_field_name("function")
            .or_else(|| call.child_by_field_name("constructor"))
            .map(|c| compact(text(c, self.source)))
            .unwrap_or_default()
    }

    /// The calls a value reaches, from where it is written, through what builds a URL from it
    /// and the constants that hold it.
    fn uses_of(
        &self,
        value: Node<'t>,
        hops: usize,
        unsettled: Option<&str>,
        out: &mut Vec<Use<'t, Kind>>,
    ) {
        let top = climb(value, self.source);
        let Some(parent) = top.parent() else {
            return;
        };
        match parent.kind() {
            "arguments" => {
                if let Some(call) = parent.parent() {
                    let index = position_in(parent, top);
                    out.push(Use {
                        call,
                        kind: self.classify(call, Position::Arg(index)),
                        unsettled: unsettled.map(str::to_string),
                    });
                }
            }
            "pair" => {
                let is_value = parent
                    .child_by_field_name("value")
                    .is_some_and(|v| v.id() == top.id());
                let key = parent
                    .child_by_field_name("key")
                    .map(|k| unquote(text(k, self.source)))
                    .unwrap_or_default();
                if let (true, Some(key), Some(object)) = (
                    is_value,
                    URL_KEYS.iter().find(|k| **k == key),
                    parent.parent(),
                ) {
                    self.object_uses(object, key, hops, unsettled, out);
                }
            }
            "variable_declarator" => {
                let (references, rewritten) = self.references(parent, top, hops);
                let unsettled = unsettled.or(rewritten);
                for reference in references {
                    if reference.kind() == "shorthand_property_identifier" {
                        let name = text(reference, self.source);
                        if let (Some(key), Some(object)) =
                            (URL_KEYS.iter().find(|k| **k == name), reference.parent())
                        {
                            self.object_uses(object, key, hops + 1, unsettled, out);
                        }
                    } else {
                        self.uses_of(reference, hops + 1, unsettled, out);
                    }
                }
            }
            _ => {}
        }
    }

    /// The calls an options object holding a URL under `key` reaches: the call it is passed to,
    /// directly or through a constant.
    fn object_uses(
        &self,
        object: Node<'t>,
        key: &'static str,
        hops: usize,
        unsettled: Option<&str>,
        out: &mut Vec<Use<'t, Kind>>,
    ) {
        let top = climb(object, self.source);
        let Some(parent) = top.parent() else {
            return;
        };
        match parent.kind() {
            "arguments" => {
                if let Some(call) = parent.parent() {
                    let index = position_in(parent, top);
                    out.push(Use {
                        call,
                        kind: self.classify(call, Position::Key(index, key)),
                        unsettled: unsettled.map(str::to_string),
                    });
                }
            }
            "variable_declarator" => {
                let (references, rewritten) = self.references(parent, top, hops);
                let unsettled = unsettled.or(rewritten);
                for reference in references {
                    if reference.kind() == "identifier" {
                        self.object_uses(reference, key, hops + 1, unsettled, out);
                    }
                }
            }
            _ => {}
        }
    }

    /// The places in the file that read the name a declarator binds `value` to, within the hop
    /// limit, and the name when the file writes it again (`url = next`). A name bound by a
    /// pattern, or a value that is not the declarator's, has none. A read of the same name where
    /// another binding of it is in scope is not one of them.
    fn references(
        &self,
        declarator: Node<'t>,
        value: Node<'t>,
        hops: usize,
    ) -> (Vec<Node<'t>>, Option<&'r str>) {
        let holds = declarator
            .child_by_field_name("value")
            .is_some_and(|v| v.id() == value.id());
        let Some(name) = declarator
            .child_by_field_name("name")
            .filter(|n| holds && n.kind() == "identifier" && hops < MAX_CONSTANT_HOPS)
        else {
            return (Vec::new(), None);
        };
        let wanted = text(name, self.source);
        let reads = self
            .nodes
            .iter()
            .copied()
            .filter(|n| n.id() != name.id() && text(*n, self.source) == wanted)
            .filter(|n| match n.kind() {
                "identifier" => !is_binding_position(*n),
                "shorthand_property_identifier" => true,
                _ => false,
            })
            .filter(|n| self.resolves_to(*n, declarator, wanted))
            .collect();
        let rewritten = self.nodes.iter().any(|n| {
            matches!(
                n.kind(),
                "assignment_expression" | "augmented_assignment_expression"
            ) && n.child_by_field_name("left").is_some_and(|left| {
                left.kind() == "identifier"
                    && text(left, self.source) == wanted
                    && self.resolves_to(left, declarator, wanted)
            })
        });
        (reads, rewritten.then_some(wanted))
    }

    /// Whether `name` at `at` is the name `declarator` binds: `at` is inside the function that
    /// holds the declarator (or the declarator is at the top of the file), and no function
    /// between them declares the name again as a parameter or a local.
    fn resolves_to(&self, at: Node<'_>, declarator: Node<'_>, name: &str) -> bool {
        let home = enclosing_function(declarator);
        let mut node = at.parent();
        while let Some(current) = node {
            if home.is_some_and(|h| h.id() == current.id()) {
                return true;
            }
            if is_function_like(current) && function_declares(current, name, self.source) {
                return false;
            }
            node = current.parent();
        }
        home.is_none()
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
    fn entry(&self, reaching: Reaching<'t>) -> Recognized {
        let Reaching {
            call,
            kind,
            hosts,
            unsettled,
        } = reaching;
        let provider = match &unsettled {
            Some(name) => http::provider_rewritten(name),
            None => http::provider(&hosts),
        };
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
                let value = keys.iter().find_map(|key| {
                    members.iter().rev().find_map(|member| {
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
                    None if members.iter().any(|m| m.kind() == "spread_element") => {
                        resolve::request_built_elsewhere()
                    }
                    None => http::no_body(),
                }
            }
        }
    }

    /// An options argument as the object literal it is, directly or through a top-level
    /// constant; `None` when the code at the call does not show one.
    fn object_of(&self, arg: Node<'t>) -> Option<Node<'t>> {
        let arg = unwrap(arg);
        match arg.kind() {
            "object" => Some(arg),
            "identifier" => self
                .consts
                .get(text(arg, self.source))
                .map(|v| unwrap(*v))
                .filter(|v| v.kind() == "object"),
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
                match self
                    .consts
                    .get(text(value, self.source))
                    .map(|v| unwrap(*v))
                {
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

/// The function, method or arrow that holds `node`, or `None` at the top of the file.
fn enclosing_function(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node.parent();
    while let Some(n) = current {
        if is_function_like(n) {
            return Some(n);
        }
        current = n.parent();
    }
    None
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
