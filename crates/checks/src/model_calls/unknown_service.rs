//! What looks like a model call and is none the map can read (PO, 2026-12-22 on #723): a request
//! to a host the provider table does not know, whose address ends like a model API's, and an app
//! builder's own model service. Each is named in the list of what was not checked
//! ([`crate::ai_app::inventory::AiInventory::unread`]), with its line. It is no entry of the map
//! and never a finding: the map does not know what the service is.
//!
//! An address is a string, a template or a `+`, and also one in two parts: a client with a base
//! (`axios.create({ baseURL })`, `httpx.Client(base_url=..)`), `new URL(path, base)` and
//! `urljoin(base, path)`. A name the file gives one value is that value, and every other part is one
//! the code fills in ([`camerata_ai_detect::RUNTIME_PART`]). A call the map lists is left out, and
//! so is an address with a part whose value names a known host, which the plain HTTP reader
//! follows. The address itself is never repeated.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use camerata_ai_detect::{
    looks_like_model_call, may_use_unknown_service, provider_host_in, GATEWAY_KEYS, RUNTIME_PART,
};
use tree_sitter::{Node, Tree};

use super::{http_ecma, http_python, resolve, Recognized};
use crate::ai_app::inventory::{Language, Reason};
use crate::extract::ecma_walk::{
    descendants, import_bindings, line, named_children, namespace_imports, parse_path, text,
    unquote,
};

/// The line Coverage shows for a request to a service the table does not know.
pub(crate) const UNKNOWN_SERVICE: &str =
    "This looks like a model call through a service that we don't know. It was not checked.";

/// Base44 apps call a model through the function of its SDK
/// (https://docs.base44.com/Integrations/built-in-integrations, opened 2026-12-22).
const BASE44_CALLS: &[&str] = &["InvokeLLM", "invokeLLM"];

/// The functions of TanStack AI that call a model through an adapter
/// (https://tanstack.com/ai/latest/docs/adapters/lovable, opened 2026-12-22).
const TANSTACK: &str = "@tanstack/ai";
const TANSTACK_CALLS: &[&str] = &[
    "chat",
    "generateImage",
    "generateVideo",
    "embed",
    "generateSpeech",
    "generateTranscription",
    "summarize",
];

/// The keys that give a client the first part of its addresses.
const BASE_KEYS: &[&str] = &["baseURL", "baseUrl", "prefixUrl", "base_url"];

/// The most parts read for one address: the file decides how its constants build on each other.
const MAX_PARTS: usize = 64;

/// What `source` shows and the map does not read. `listed`: the calls of this file the map lists.
pub(super) fn not_checked(
    language: Language,
    path: &str,
    source: &str,
    listed: &[Recognized],
) -> Result<Vec<Reason>, Reason> {
    let lc = source.to_ascii_lowercase();
    let may_call = BASE44_CALLS.iter().any(|c| source.contains(c)) || source.contains(TANSTACK);
    // An address in two parts may hold only the end of the path in one string.
    let may_join = BASE_KEYS.iter().any(|k| source.contains(k))
        && ["messages", "responses", "completions"]
            .iter()
            .any(|w| lc.contains(w));
    if !may_use_unknown_service(&lc) && !may_call && !may_join {
        return Ok(Vec::new());
    }
    let python = language == Language::Python;
    let tree: Option<Tree> = if python {
        crate::extract::python::parse(source)
    } else {
        parse_path(path, source)
    };
    let tree = tree.ok_or_else(resolve::too_nested)?;
    let nodes = descendants(tree.root_node());
    let mut out = Addresses::new(python, source, &nodes, listed).unknown(&nodes);
    if !python {
        let tanstack = tanstack_names(&tree, source);
        for node in &nodes {
            if is_base44_call(*node, source) {
                out.push(at(
                    "This looks like a model call through Base44's own service, which is not \
                     read yet. It was not checked.",
                    *node,
                ));
            } else if is_tanstack_call(*node, &tanstack, source) {
                out.push(at(
                    "This calls a model through TanStack AI, which is not read yet. It was not \
                     checked.",
                    *node,
                ));
            }
        }
    }
    if out.is_empty() && listed.is_empty() {
        if let Some(node) = nodes.iter().find(|n| is_gateway_key(**n, source)) {
            out.push(at(
                "This file reads the key that Lovable makes for an app's model calls, and no \
                 model call was found in it. It was not checked.",
                *node,
            ));
        }
    }
    Ok(out)
}

/// Reads the addresses of one file.
struct Addresses<'s, 't> {
    python: bool,
    source: &'s str,
    /// The value of each name the file writes once and binds nowhere else.
    values: HashMap<&'s str, Node<'t>>,
    /// The line and column of each call the map lists.
    listed: Vec<(u32, u32)>,
    parts: Cell<usize>,
    /// The base of each client read so far, by the value that makes it.
    bases: RefCell<HashMap<usize, Option<Node<'t>>>>,
}

impl<'s, 't> Addresses<'s, 't> {
    fn new(python: bool, source: &'s str, nodes: &[Node<'t>], listed: &[Recognized]) -> Self {
        // Every place that gives a name something: a second one leaves the name open.
        let mut writes: HashMap<&'s str, Vec<Option<Node<'t>>>> = HashMap::new();
        for node in nodes {
            let (name, value) = match node.kind() {
                "variable_declarator" => ("name", "value"),
                "assignment_expression"
                | "assignment"
                | "augmented_assignment_expression"
                | "augmented_assignment" => ("left", "right"),
                "formal_parameters" | "parameters" | "lambda_parameters" => {
                    for part in descendants(*node) {
                        if part.kind() == "identifier" {
                            writes.entry(text(part, source)).or_default().push(None);
                        }
                    }
                    continue;
                }
                // `base => ..`
                "arrow_function" => {
                    if let Some(one) = node.child_by_field_name("parameter") {
                        writes.entry(text(one, source)).or_default().push(None);
                    }
                    continue;
                }
                _ => continue,
            };
            let Some(name) = node.child_by_field_name(name) else {
                continue;
            };
            if name.kind() == "identifier" {
                let plain = !node.kind().starts_with("augmented");
                let value = node.child_by_field_name(value).filter(|_| plain);
                writes.entry(text(name, source)).or_default().push(value);
            }
        }
        let values = writes
            .into_iter()
            .filter_map(|(name, given)| match given.as_slice() {
                [Some(value)] => Some((name, *value)),
                _ => None,
            })
            .collect();
        Addresses {
            python,
            source,
            values,
            listed: listed.iter().map(|r| (r.line, r.column)).collect(),
            parts: Cell::new(0),
            bases: RefCell::new(HashMap::new()),
        }
    }

    /// Each place with an address of a service the table does not know.
    fn unknown(&self, nodes: &[Node<'t>]) -> Vec<Reason> {
        let mut found: Vec<(Node<'t>, Vec<&'s str>)> = Vec::new();
        for node in nodes {
            let Some(url) = self.address(*node) else {
                continue;
            };
            if !looks_like_model_call(&url) || self.is_listed(*node) {
                continue;
            }
            let mut names = Vec::new();
            self.names_in(*node, &mut names);
            if !names.iter().any(|name| self.names_known_host(name)) {
                found.push((*node, names));
            }
        }
        // `const U = "https://.."; fetch(U + q)`: one place, where the address is used.
        let used: Vec<&str> = found.iter().flat_map(|(_, names)| names.clone()).collect();
        found
            .iter()
            .filter(|(node, _)| {
                !self
                    .values
                    .iter()
                    .any(|(name, value)| value.id() == node.id() && used.contains(name))
            })
            .map(|(node, _)| at(UNKNOWN_SERVICE, *node))
            .collect()
    }

    /// The address at a node: a whole string expression, joined with the base of the client it is
    /// sent through, or an address made of two arguments. `None` for any other node.
    fn address(&self, node: Node<'t>) -> Option<String> {
        self.parts.set(0);
        if let Some((path, base)) = self.two_arguments(node) {
            return Some(join(&self.read(base), &self.read(path)));
        }
        let (whole, plus) = if self.python {
            (
                http_python::whole_url(node, self.source),
                http_python::is_whole_plus(node, self.source),
            )
        } else {
            (
                http_ecma::whole_url(node, self.source),
                http_ecma::is_whole_plus(node, self.source),
            )
        };
        if whole.is_none() && !plus {
            return None;
        }
        let url = self.read(node);
        let settled = url.starts_with("http") || url.starts_with(RUNTIME_PART);
        if settled {
            return Some(url);
        }
        match self.base_of(node) {
            Some(base) => Some(join(&self.read(base), &url)),
            // Python's `"{}/v1/messages".format(base)`.
            None if self.python => whole.filter(|w| !w.starts_with('/')),
            None => None,
        }
    }

    /// `new URL(path, base)` and `urljoin(base, path)`, as (path, base).
    fn two_arguments(&self, node: Node<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let (callee, base_first) = match node.kind() {
            "new_expression" => (node.child_by_field_name("constructor")?, false),
            "call" => (node.child_by_field_name("function")?, true),
            _ => return None,
        };
        let name = text(callee, self.source);
        let named = if base_first {
            name.rsplit('.').next() == Some("urljoin")
        } else {
            name == "URL"
        };
        let arguments = arguments(node);
        match arguments.as_slice() {
            [base, path] if named && base_first => Some((*path, *base)),
            [path, base] if named => Some((*path, *base)),
            _ => None,
        }
    }

    /// The base the request at a path is sent to: the one in the options of the call itself, or in
    /// those the client was made with.
    fn base_of(&self, path: Node<'t>) -> Option<Node<'t>> {
        let call = path
            .parent()
            .filter(|p| matches!(p.kind(), "arguments" | "argument_list"))?
            .parent()?;
        if arguments(call).first().map(Node::id) != Some(path.id()) {
            return None;
        }
        if let Some(base) = self.base_in(call) {
            return Some(base);
        }
        let callee = call.child_by_field_name("function")?;
        let client = callee.child_by_field_name("object").unwrap_or(callee);
        let made = self.values.get(text(client, self.source))?;
        // Each client is read once, however many requests it sends.
        if let Some(known) = self.bases.borrow().get(&made.id()) {
            return *known;
        }
        let base = descendants(*made)
            .into_iter()
            .filter(|n| matches!(n.kind(), "call_expression" | "new_expression" | "call"))
            .find_map(|n| self.base_in(n));
        self.bases.borrow_mut().insert(made.id(), base);
        base
    }

    /// The base among the options of one call.
    fn base_in(&self, call: Node<'t>) -> Option<Node<'t>> {
        arguments(call)
            .into_iter()
            .flat_map(|argument| match argument.kind() {
                "object" => named_children(argument),
                _ => vec![argument],
            })
            .find_map(|option| {
                let key = option
                    .child_by_field_name("key")
                    .or_else(|| option.child_by_field_name("name"))?;
                BASE_KEYS
                    .contains(&unquote(text(key, self.source)))
                    .then(|| option.child_by_field_name("value"))
                    .flatten()
            })
    }

    /// The text of an address, with each part the file does not show as one the code fills in.
    fn read(&self, node: Node<'t>) -> String {
        self.parts.set(self.parts.get() + 1);
        if self.parts.get() > MAX_PARTS {
            return RUNTIME_PART.to_string();
        }
        match node.kind() {
            "string" if !self.python => unquote(text(node, self.source)).to_string(),
            "string" | "template_string" => self.pieces(node),
            "concatenated_string" => named_children(node).iter().map(|n| self.read(*n)).collect(),
            "parenthesized_expression"
            | "as_expression"
            | "non_null_expression"
            | "template_substitution" => match named_children(node).first() {
                Some(inner) => self.read(*inner),
                None => RUNTIME_PART.to_string(),
            },
            "interpolation" => match node.child_by_field_name("expression") {
                Some(inner) => self.read(inner),
                None => RUNTIME_PART.to_string(),
            },
            "binary_expression" | "binary_operator"
                if node
                    .child_by_field_name("operator")
                    .is_some_and(|o| text(o, self.source) == "+") =>
            {
                ["left", "right"]
                    .iter()
                    .filter_map(|side| node.child_by_field_name(side))
                    .map(|side| self.read(side))
                    .collect()
            }
            "identifier" => match self.values.get(text(node, self.source)) {
                Some(value) => self.read(*value),
                None => RUNTIME_PART.to_string(),
            },
            // The page's own server.
            "member_expression" if text(node, self.source).ends_with("location.origin") => {
                String::new()
            }
            _ => RUNTIME_PART.to_string(),
        }
    }

    /// A template or a Python string: its text, with what it fills in read in its place.
    fn pieces(&self, node: Node<'t>) -> String {
        let filled: Vec<Node<'t>> = named_children(node)
            .into_iter()
            .filter(|n| matches!(n.kind(), "template_substitution" | "interpolation"))
            .collect();
        let (mut from, mut to) = (node.start_byte() + 1, node.end_byte().saturating_sub(1));
        for part in named_children(node) {
            match part.kind() {
                "string_start" => from = part.end_byte(),
                "string_end" => to = part.start_byte(),
                _ => {}
            }
        }
        let mut out = String::new();
        for part in filled {
            out.push_str(self.source.get(from..part.start_byte()).unwrap_or_default());
            out.push_str(&self.read(part));
            from = part.end_byte();
        }
        out.push_str(self.source.get(from..to).unwrap_or_default());
        out
    }

    /// The names an address is made of, those of its base included.
    fn names_in(&self, node: Node<'t>, out: &mut Vec<&'s str>) {
        let base = self.base_of(node);
        for part in [Some(node), base].into_iter().flatten() {
            for n in descendants(part) {
                let name = text(n, self.source);
                let is_new = n.kind() == "identifier" && !out.contains(&name);
                if is_new && out.len() < MAX_PARTS {
                    out.push(name);
                    if let Some(value) = self.values.get(name) {
                        self.names_in(*value, out);
                    }
                }
            }
        }
    }

    /// Whether the value of a name mentions a known host: `process.env.X ?? "https://.."`.
    fn names_known_host(&self, name: &str) -> bool {
        self.values
            .get(name)
            .is_some_and(|value| provider_host_in(text(*value, self.source)).is_some())
    }

    /// Whether the map lists the call an address is given to.
    fn is_listed(&self, node: Node<'t>) -> bool {
        let mut current = Some(node);
        while let Some(n) = current {
            let start = n.start_position();
            let here = (line(n) as u32, start.column as u32 + 1);
            let is_call = matches!(n.kind(), "call_expression" | "new_expression" | "call");
            if is_call && self.listed.contains(&here) {
                return true;
            }
            if n.kind().contains("statement") || n.kind().contains("function") {
                return false;
            }
            current = n.parent();
        }
        false
    }
}

fn arguments(call: Node<'_>) -> Vec<Node<'_>> {
    call.child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.kind() != "comment")
        .collect()
}

fn join(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

/// The local names of TanStack AI's model functions, and of the whole package.
fn tanstack_names(tree: &Tree, source: &str) -> (Vec<String>, Vec<String>) {
    let is_package = |module: &str| {
        let module = module.strip_prefix("npm:").unwrap_or(module);
        module == TANSTACK
            || module
                .strip_prefix(TANSTACK)
                .is_some_and(|r| r.starts_with('@'))
    };
    if !source.contains(TANSTACK) {
        return Default::default();
    }
    (
        import_bindings(tree, source)
            .into_iter()
            .filter(|(_, b)| {
                is_package(&b.specifier) && TANSTACK_CALLS.contains(&b.origin.as_str())
            })
            .map(|(local, _)| local)
            .collect(),
        namespace_imports(tree, source)
            .into_iter()
            .filter(|(_, module)| is_package(module))
            .map(|(local, _)| local)
            .collect(),
    )
}

/// `chat(..)` or `ai.chat(..)` of TanStack AI.
fn is_tanstack_call(
    node: Node<'_>,
    (functions, packages): &(Vec<String>, Vec<String>),
    source: &str,
) -> bool {
    if node.kind() != "call_expression" {
        return false;
    }
    let Some(callee) = node.child_by_field_name("function") else {
        return false;
    };
    match callee.kind() {
        "identifier" => functions.iter().any(|f| f == text(callee, source)),
        "member_expression" => {
            let part = |field| callee.child_by_field_name(field).map(|n| text(n, source));
            part("object").is_some_and(|o| packages.iter().any(|p| p == o))
                && part("property").is_some_and(|p| TANSTACK_CALLS.contains(&p))
        }
        _ => false,
    }
}

fn at(what: &str, node: Node<'_>) -> Reason {
    resolve::because(format!("{what} (line {})", line(node)))
}

/// `base44.integrations.Core.InvokeLLM(..)`.
fn is_base44_call(node: Node<'_>, source: &str) -> bool {
    if node.kind() != "call_expression" {
        return false;
    }
    let callee = node.child_by_field_name("function");
    let name = callee.and_then(|c| match c.kind() {
        "member_expression" => c.child_by_field_name("property"),
        "identifier" => Some(c),
        _ => None,
    });
    name.is_some_and(|n| BASE44_CALLS.contains(&text(n, source)))
}

/// A gateway's key read by its name: a string, or a member of the environment.
fn is_gateway_key(node: Node<'_>, source: &str) -> bool {
    match node.kind() {
        "string" => GATEWAY_KEYS.contains(&unquote(text(node, source))),
        "property_identifier" => GATEWAY_KEYS.contains(&text(node, source)),
        _ => false,
    }
}
