//! What looks like a model call and is none the map can read (PO, 2026-12-22 on #723): a request
//! to a host the provider table does not know, whose address ends like a model API's, and an app
//! builder's own model service. Each is named in the list of what was not checked
//! ([`crate::ai_app::inventory::AiInventory::unread`]), with its line. It is no entry of the map
//! and never a finding: the map does not know what the service is.
//!
//! An address is read as [`super::http`] reads one: a string, a template or a `+`, with each part
//! the code fills in as a [`camerata_ai_detect::RUNTIME_PART`]. One that starts with such a part
//! is only named in a file that names no known host: there the base may be that host, and the
//! plain HTTP reader has followed it. The address itself is never repeated.

use camerata_ai_detect::{
    looks_like_model_call, may_name_provider_host, may_use_unknown_service, GATEWAY_KEYS,
    RUNTIME_PART,
};
use tree_sitter::{Node, Tree};

use super::{http_ecma, http_python, resolve};
use crate::ai_app::inventory::{Language, Reason};
use crate::extract::ecma_walk::{descendants, line, parse_path, text, unquote};

/// The line Coverage shows for a request to a service the table does not know.
pub(crate) const UNKNOWN_SERVICE: &str =
    "This looks like a model call through a service that we don't know. It was not checked.";

/// Base44 apps call a model through the function of its SDK
/// (https://docs.base44.com/Integrations/built-in-integrations, opened 2026-12-22).
const BASE44_CALLS: &[&str] = &["InvokeLLM", "invokeLLM"];

/// What `source` shows and the map does not read. `has_entries`: the map lists a call of this
/// file, so a key beside it says nothing more.
pub(super) fn not_checked(
    language: Language,
    path: &str,
    source: &str,
    has_entries: bool,
) -> Result<Vec<Reason>, Reason> {
    let lc = source.to_ascii_lowercase();
    let builder = BASE44_CALLS.iter().any(|c| source.contains(c));
    if !may_use_unknown_service(&lc) && !builder {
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
    let known_host = may_name_provider_host(&lc);
    let mut out = Vec::new();
    for node in &nodes {
        let Some(url) = (if python {
            http_python::whole_url(*node, source)
        } else {
            http_ecma::whole_url(*node, source)
        }) else {
            continue;
        };
        if looks_like_model_call(&url) && !(known_host && url.starts_with(RUNTIME_PART)) {
            out.push(at(UNKNOWN_SERVICE, *node));
        }
    }
    for node in &nodes {
        if !python && is_base44_call(*node, source) {
            out.push(at(
                "This looks like a model call through Base44's own service, which is not read \
                 yet. It was not checked.",
                *node,
            ));
        }
    }
    if out.is_empty() && !has_entries {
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
