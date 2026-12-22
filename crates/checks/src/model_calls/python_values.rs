//! Python: the values around a recognized call. Where the model id sits in the arguments, what
//! it resolves to (literal, same-file constant, environment default or not determined with the
//! reason) and the scope the call sits in.

use std::collections::HashMap;

use tree_sitter::Node;

use super::python::Imports;
use super::python_writes::{
    declared_global, has_parameter, record_member_writes, record_writes, MemberWrite,
};
use super::receiver::BaseUrl;
use super::resolve::{self, MAX_CONSTANT_HOPS};
use super::table::LANGCHAIN_PROVIDER_KEYS;
use super::Recognized;
use crate::ai_app::inventory::{Fact, ModelId, Operation, Scope, ANONYMOUS};
use crate::extract::ecma_walk::{descendants, named_children, text};

/// The names a file binds at module level and the writes that can change them.
pub(super) struct Names<'t> {
    /// Every write of each module-level name, anywhere at module scope (inside `if`, `try`,
    /// `with`, `for` and `while` blocks too) and through `global` in a function. Each write is
    /// the value written when it is one plain value (`NAME = value`), a `class` or `def` node for
    /// those statements, or the statement itself (a tuple target, a `for` or `with` target, an
    /// augmented assignment), which no value resolves from. A name with two writes or more is
    /// not a constant.
    assigned: HashMap<String, Vec<Node<'t>>>,
    /// Writes into the keys or attributes of a name, anywhere in the file
    /// (`SETTINGS["chat_model"] = ...`, `Config.MODEL = ...`, `SETTINGS.update(...)`).
    member_writes: Vec<MemberWrite<'t>>,
    imported: HashMap<String, String>,
}

impl<'t> Names<'t> {
    pub(super) fn read(root: Node<'t>, source: &str, imports: &Imports) -> Self {
        let mut names = Names {
            assigned: HashMap::new(),
            member_writes: Vec::new(),
            imported: imports
                .all()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        record_writes(root, source, &mut names.assigned);
        let nodes = descendants(root);
        for function in nodes.iter().filter(|n| n.kind() == "function_definition") {
            let Some(body) = function.child_by_field_name("body") else {
                continue;
            };
            let globals = declared_global(body, source);
            if globals.is_empty() {
                continue;
            }
            let mut writes = HashMap::new();
            record_writes(body, source, &mut writes);
            for name in globals {
                if let Some(found) = writes.remove(&name) {
                    names.assigned.entry(name).or_default().extend(found);
                }
            }
        }
        // `from x import *` can rebind any module name, so no name is written only once.
        if nodes.iter().any(|n| n.kind() == "wildcard_import") {
            for writes in names.assigned.values_mut() {
                writes.push(root);
            }
        }
        // A name the file imports and also assigns is written twice.
        for name in names.imported.keys() {
            if let Some(writes) = names.assigned.get_mut(name) {
                writes.push(root);
            }
        }
        for node in &nodes {
            record_member_writes(*node, source, &mut names.member_writes);
        }
        names
    }

    /// Whether the file writes into `base` (as it is visible at the write) at `keys`, a prefix of
    /// them or a key inside them.
    fn written_into(&self, base: &str, keys: &[&str], source: &str) -> bool {
        self.member_writes.iter().any(|write| {
            text(write.base, source) == base
                && parameter_owner(write.base, base, source).is_none()
                && !assigned_locally(write.base, base, source)
                && write
                    .keys
                    .iter()
                    .zip(keys)
                    .all(|(written, key)| written.as_deref().is_none_or(|w| w == *key))
        })
    }
}

/// Strip parentheses and `await`.
pub(super) fn unwrap(mut node: Node<'_>) -> Node<'_> {
    while matches!(node.kind(), "parenthesized_expression" | "await") {
        match named_children(node).into_iter().next() {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// The expression a construction is stored in: `client` for `client = X()`, `self.client` for
/// `self.client = X()` and the target of `with X() as client`.
pub(super) fn assigned_key(call: Node<'_>, source: &str) -> Option<String> {
    let mut value = call;
    let mut parent = value.parent()?;
    while matches!(parent.kind(), "await" | "parenthesized_expression")
        || result_branch(parent, value)
    {
        value = parent;
        parent = value.parent()?;
    }
    match parent.kind() {
        "assignment"
            if parent
                .child_by_field_name("right")
                .is_some_and(|r| r.id() == value.id()) =>
        {
            parent
                .child_by_field_name("left")
                .filter(|l| matches!(l.kind(), "identifier" | "attribute"))
                .map(|l| text(l, source).split_whitespace().collect())
        }
        "as_pattern" => parent
            .child_by_field_name("alias")
            .map(|a| text(a, source).split_whitespace().collect()),
        _ => None,
    }
}

/// Whether `value` is one of the result branches of a conditional expression or a boolean
/// operator (`and`, `or`), which an assignment can take as its value.
fn result_branch(parent: Node<'_>, value: Node<'_>) -> bool {
    let is_field = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|f| f.id() == value.id())
    };
    match parent.kind() {
        "conditional_expression" => {
            let children: Vec<Node<'_>> = named_children(parent)
                .into_iter()
                .filter(|c| c.kind() != "comment")
                .collect();
            children.first().is_some_and(|c| c.id() == value.id())
                || children.last().is_some_and(|c| c.id() == value.id())
        }
        "boolean_operator" => is_field("left") || is_field("right"),
        _ => false,
    }
}

/// The branch of each conditional expression or boolean operator that `node` is not, along the
/// walk from the call to the name it is stored in.
pub(super) fn conditional_siblings<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut siblings = Vec::new();
    let mut value = node;
    let mut parent = value.parent();
    while let Some(p) = parent {
        if result_branch(p, value) {
            if let Some(sibling) = result_sibling(p, value) {
                siblings.push(sibling);
            }
        } else if !matches!(p.kind(), "await" | "parenthesized_expression") {
            break;
        }
        value = p;
        parent = value.parent();
    }
    siblings
}

/// The other result branch of a conditional expression or a boolean operator.
fn result_sibling<'t>(parent: Node<'t>, value: Node<'t>) -> Option<Node<'t>> {
    let is = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|f| f.id() == value.id())
    };
    match parent.kind() {
        "conditional_expression" => {
            let children: Vec<Node<'_>> = named_children(parent)
                .into_iter()
                .filter(|c| c.kind() != "comment")
                .collect();
            if children.first().is_some_and(|c| c.id() == value.id()) {
                children.last().copied()
            } else if children.last().is_some_and(|c| c.id() == value.id()) {
                children.first().copied()
            } else {
                None
            }
        }
        "boolean_operator" if is("left") => parent.child_by_field_name("right"),
        "boolean_operator" if is("right") => parent.child_by_field_name("left"),
        _ => None,
    }
}

/// The address a construction's `base_url` keyword gives: a literal or a module-level constant
/// that names a host, or one the code does not settle.
pub(super) fn base_url(construction: Node<'_>, names: &Names<'_>, source: &str) -> BaseUrl {
    let Some(value) = keyword(construction, "base_url", source) else {
        return BaseUrl::Own;
    };
    match (Ctx { names, source }).value(value, 0) {
        ModelId::Literal { value } | ModelId::FromConstant { value, .. } => BaseUrl::of(&value),
        _ => BaseUrl::NotShown,
    }
}

/// Whether a call passes the keyword `name`.
pub(super) fn has_keyword(call: Node<'_>, name: &str, source: &str) -> bool {
    keyword(call, name, source).is_some()
}

fn keyword<'t>(call: Node<'t>, name: &str, source: &str) -> Option<Node<'t>> {
    let args = call.child_by_field_name("arguments")?;
    named_children(args).into_iter().find_map(|arg| {
        (arg.kind() == "keyword_argument"
            && arg
                .child_by_field_name("name")
                .is_some_and(|n| text(n, source) == name))
        .then(|| arg.child_by_field_name("value"))
        .flatten()
    })
}

/// What the extractor found in a call's model position.
pub(super) struct Resolution {
    /// `None` when the call names no model at all.
    pub(super) model: Option<ModelId>,
    /// Whether the model position is in the code at the call.
    pub(super) visible: bool,
}

/// The model id of `call`, whose model sits at `position` under one of `keys`.
pub(super) fn model_of_call(
    call: Node<'_>,
    keys: &[&str],
    position: Option<usize>,
    names: &Names<'_>,
    source: &str,
) -> Resolution {
    let ctx = Ctx { names, source };
    for key in keys {
        if let Some(value) = keyword(call, key, source) {
            return Resolution {
                model: Some(ctx.value(value, 0)),
                visible: true,
            };
        }
    }
    let args = call
        .child_by_field_name("arguments")
        .map(named_children)
        .unwrap_or_default();
    if let Some(position) = position {
        let positional = args.iter().filter(|a| {
            !matches!(
                a.kind(),
                "keyword_argument" | "list_splat" | "dictionary_splat"
            )
        });
        if let Some(value) = positional.clone().nth(position) {
            return Resolution {
                model: Some(ctx.value(*value, 0)),
                visible: true,
            };
        }
    }
    if args
        .iter()
        .any(|a| matches!(a.kind(), "dictionary_splat" | "list_splat"))
    {
        return Resolution {
            model: Some(resolve::request_built_elsewhere()),
            visible: false,
        };
    }
    Resolution {
        model: None,
        visible: false,
    }
}

/// The provider of a provider-neutral call (LangChain's `init_chat_model`): the
/// `model_provider` keyword, or else the `key:` prefix of the model id, each only when it is a
/// key of LangChain's provider list ([`LANGCHAIN_PROVIDER_KEYS`]). LangChain reads the keyword
/// with `-` as `_` and in lowercase, and the prefix exactly as written. A key the table maps
/// gives its provider; any other key leaves the provider not determined and is named in the
/// reason.
pub(super) fn named_provider(
    call: Node<'_>,
    model: Option<&ModelId>,
    source: &str,
) -> Fact<String> {
    let listed = |key: &str| LANGCHAIN_PROVIDER_KEYS.keys.iter().find(|(k, _)| *k == key);
    if let Some(value) = keyword(call, "model_provider", source) {
        let Some(key) = plain_string(value, source) else {
            return resolve::provider_not_determined(
                "the `model_provider` keyword is not a literal, so the provider is chosen at \
                 runtime",
            );
        };
        let key = key.replace('-', "_").to_ascii_lowercase();
        return match listed(&key) {
            Some((_, Some(provider))) => resolve::provider(provider),
            Some((listed_key, None)) => resolve::unmapped_provider_key(listed_key),
            None => resolve::unknown_provider_key(),
        };
    }
    let prefix = model
        .and_then(ModelId::value)
        .and_then(|v| v.split_once(':'))
        .map(|(prefix, _)| prefix);
    match prefix.and_then(listed) {
        Some((_, Some(provider))) => resolve::provider(provider),
        Some((listed_key, None)) => resolve::unmapped_provider_key(listed_key),
        None => resolve::provider_not_determined(
            "the call names no provider key LangChain lists, so the library infers the provider \
             from the model name at runtime",
        ),
    }
}

/// The text of a string literal with no interpolation, or `None`.
pub(super) fn plain_string(node: Node<'_>, source: &str) -> Option<String> {
    let node = unwrap(node);
    if node.kind() != "string" {
        return None;
    }
    let parts = named_children(node);
    if parts.iter().any(|p| p.kind() == "interpolation") {
        return None;
    }
    Some(
        parts
            .iter()
            .filter(|p| matches!(p.kind(), "string_content" | "escape_sequence"))
            .map(|p| text(*p, source))
            .collect(),
    )
}

struct Ctx<'n, 't> {
    names: &'n Names<'t>,
    source: &'n str,
}

impl Ctx<'_, '_> {
    fn value(&self, node: Node<'_>, hops: usize) -> ModelId {
        if hops > MAX_CONSTANT_HOPS {
            return resolve::too_many_hops();
        }
        let node = unwrap(node);
        match node.kind() {
            "string" => match plain_string(node, self.source) {
                Some(value) => resolve::literal(&value),
                None => resolve::template(),
            },
            "identifier" => self.name(text(node, self.source), node, hops),
            "attribute" | "subscript" => {
                if let Some(variable) = env_lookup(node, self.source).map(|(v, _)| v) {
                    return resolve::env_without_default(&variable);
                }
                self.property(node, hops)
            }
            "call" => match env_lookup(node, self.source) {
                Some((variable, Some(default))) => match plain_string(default, self.source) {
                    Some(default) => resolve::environment_default(&variable, &default),
                    None => match self.value(default, hops + 1).value() {
                        Some(default) => resolve::environment_default(&variable, default),
                        None => resolve::env_without_default(&variable),
                    },
                },
                Some((variable, None)) => resolve::env_without_default(&variable),
                None => resolve::computed(),
            },
            "boolean_operator" => self.with_default(node, hops),
            _ => resolve::computed(),
        }
    }

    /// `os.getenv("X") or "default"`.
    fn with_default(&self, node: Node<'_>, hops: usize) -> ModelId {
        let operator = node
            .child_by_field_name("operator")
            .map(|o| text(o, self.source))
            .unwrap_or_default();
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return resolve::computed();
        };
        let Some((variable, None)) = env_lookup(unwrap(left), self.source) else {
            return resolve::computed();
        };
        if operator != "or" {
            return resolve::computed();
        }
        match self.value(right, hops + 1).value() {
            Some(default) => resolve::environment_default(&variable, default),
            None => resolve::env_without_default(&variable),
        }
    }

    fn name(&self, name: &str, at: Node<'_>, hops: usize) -> ModelId {
        if let Some(function) = parameter_owner(at, name, self.source) {
            return resolve::parameter(name, &function);
        }
        if assigned_locally(at, name, self.source) {
            return resolve::local_variable(name);
        }
        if let Some(values) = self.names.assigned.get(name) {
            return match values.as_slice() {
                [only] => resolve::through_constant(name, self.value(*only, hops + 1)),
                _ => resolve::reassigned(name),
            };
        }
        if let Some(module) = self.names.imported.get(name) {
            let module = module
                .strip_suffix(name)
                .map(|m| m.trim_end_matches('.'))
                .filter(|m| !m.is_empty())
                .unwrap_or(module);
            return resolve::imported(name, module);
        }
        resolve::undefined_name(name)
    }

    /// `CONFIG["model"]` on a module-level dict, or `Config.MODEL` on a module-level class.
    fn property(&self, node: Node<'_>, hops: usize) -> ModelId {
        let mut steps: Vec<(String, bool)> = Vec::new();
        let mut current = node;
        loop {
            match current.kind() {
                "attribute" => {
                    let (Some(object), Some(attribute)) = (
                        current.child_by_field_name("object"),
                        current.child_by_field_name("attribute"),
                    ) else {
                        return resolve::computed();
                    };
                    steps.push((text(attribute, self.source).to_string(), false));
                    current = unwrap(object);
                }
                "subscript" => {
                    let (Some(value), Some(key)) = (
                        current.child_by_field_name("value"),
                        current.child_by_field_name("subscript"),
                    ) else {
                        return resolve::computed();
                    };
                    let Some(key) = plain_string(key, self.source) else {
                        return resolve::computed();
                    };
                    steps.push((key, true));
                    current = unwrap(value);
                }
                "identifier" => break,
                _ => return resolve::computed(),
            }
        }
        steps.reverse();
        let base = text(current, self.source);
        let shadowed = parameter_owner(current, base, self.source).is_some()
            || assigned_locally(current, base, self.source);
        let start = if shadowed {
            None
        } else {
            match self.names.assigned.get(base).map(Vec::as_slice) {
                Some([only]) => Some(unwrap(*only)),
                _ => None,
            }
        };
        let Some(mut value) = start else {
            return self.name(base, current, hops);
        };
        let keys: Vec<&str> = steps.iter().map(|(key, _)| key.as_str()).collect();
        let written_into = self.names.written_into(base, &keys, self.source);
        let mut path = base.to_string();
        for (key, subscript) in &steps {
            let next = match (value.kind(), subscript) {
                ("dictionary", true) => match dict_value(value, key, self.source) {
                    DictEntry::Found(node) => Some(node),
                    DictEntry::Replaced => return resolve::overridden_by_spread(base, key),
                    DictEntry::ComputedKey => return resolve::computed_key(),
                    DictEntry::Missing => None,
                },
                ("class_definition", false) => class_attribute(value, key, self.source),
                _ => None,
            };
            let Some(next) = next else {
                return resolve::computed();
            };
            value = unwrap(next);
            if *subscript {
                path.push_str(&format!("[\"{key}\"]"));
            } else {
                path.push('.');
                path.push_str(key);
            }
        }
        if written_into {
            return resolve::reassigned(&path);
        }
        resolve::through_constant(&path, self.value(value, hops + 1))
    }
}

/// What a dict literal holds under a key.
enum DictEntry<'t> {
    Found(Node<'t>),
    /// A `**` after the key can replace its value.
    Replaced,
    /// A pair whose key the code computes follows the key and can replace its value (#872).
    ComputedKey,
    Missing,
}

/// The value under `key`: the last pair with it wins, as in a dict, and a `**` after it can
/// replace it. A later pair whose key is not a literal (`KEY: ...`, `f"{a}": ...`) can be the
/// same key, so the value is not settled; a number, `True`, `False` or `None` key never is.
fn dict_value<'t>(dict: Node<'t>, key: &str, source: &str) -> DictEntry<'t> {
    let members = named_children(dict);
    let found = members.iter().enumerate().rev().find_map(|(at, pair)| {
        if pair.kind() != "pair" {
            return None;
        }
        let pair_key = pair.child_by_field_name("key")?;
        match plain_string(pair_key, source) {
            Some(k) if k == key => pair
                .child_by_field_name("value")
                .map(|v| (at, DictEntry::Found(v))),
            Some(_) => None,
            None if matches!(
                unwrap(pair_key).kind(),
                "integer" | "float" | "true" | "false" | "none"
            ) =>
            {
                None
            }
            None => Some((at, DictEntry::ComputedKey)),
        }
    });
    match found {
        // A computed key with no pair of `key` before it is no later key, and a `**` after it
        // replaces no `key`: the key is missing, as it was before #872. Tried before the splat
        // arm so the reason does not name a `key` the dict lacks (round 2 review of PR 961).
        Some((at, DictEntry::ComputedKey)) if !names_key_before(&members[..at], key, source) => {
            DictEntry::Missing
        }
        Some((at, _))
            if members[at + 1..]
                .iter()
                .any(|m| m.kind() == "dictionary_splat") =>
        {
            DictEntry::Replaced
        }
        Some((_, entry)) => entry,
        None => DictEntry::Missing,
    }
}

/// Whether a pair in `members` has the plain string key `key`.
fn names_key_before(members: &[Node<'_>], key: &str, source: &str) -> bool {
    members.iter().any(|pair| {
        pair.kind() == "pair"
            && pair
                .child_by_field_name("key")
                .and_then(|k| plain_string(k, source))
                .is_some_and(|k| k == key)
    })
}

/// A class attribute written once: in the class body at any depth (an `if` or `try` block in it
/// counts) and through `cls.KEY = ...` in a method, which counts as another write.
fn class_attribute<'t>(class: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    let body = class.child_by_field_name("body")?;
    let mut found: HashMap<String, Vec<Node<'t>>> = HashMap::new();
    record_writes(body, source, &mut found);
    for write in descendants(body) {
        if !matches!(write.kind(), "assignment" | "augmented_assignment") {
            continue;
        }
        let Some(target) = write
            .child_by_field_name("left")
            .filter(|l| l.kind() == "attribute")
        else {
            continue;
        };
        let (Some(object), Some(attribute)) = (
            target.child_by_field_name("object"),
            target.child_by_field_name("attribute"),
        ) else {
            continue;
        };
        if text(object, source) == "cls" {
            found
                .entry(text(attribute, source).to_string())
                .or_default()
                .push(write);
        }
    }
    match found.get(key).map(Vec::as_slice) {
        Some([only]) => Some(*only),
        _ => None,
    }
}

/// An environment lookup: the variable, and the default node when the call passes one.
/// `os.getenv("X", d)`, `os.environ.get("X", d)`, `getenv`, `environ.get`, `os.environ["X"]`.
fn env_lookup<'t>(node: Node<'t>, source: &str) -> Option<(String, Option<Node<'t>>)> {
    let compact = |n: Node<'_>| text(n, source).split_whitespace().collect::<String>();
    match node.kind() {
        "call" => {
            let callee = compact(node.child_by_field_name("function")?);
            if !matches!(
                callee.as_str(),
                "os.getenv" | "os.environ.get" | "getenv" | "environ.get"
            ) {
                return None;
            }
            let args = named_children(node.child_by_field_name("arguments")?);
            let mut positional = args.iter().filter(|a| a.kind() != "keyword_argument");
            let variable = plain_string(*positional.next()?, source)?;
            let default = positional
                .next()
                .copied()
                .or_else(|| keyword(node, "default", source));
            Some((variable, default))
        }
        "subscript" => {
            let value = node.child_by_field_name("value")?;
            let key = node.child_by_field_name("subscript")?;
            (matches!(compact(value).as_str(), "os.environ" | "environ"))
                .then(|| plain_string(key, source))
                .flatten()
                .map(|v| (v, None))
        }
        _ => None,
    }
}

fn is_function(node: Node<'_>) -> bool {
    matches!(node.kind(), "function_definition" | "lambda")
}

/// The function whose parameter `name` is, when it is one of an enclosing function.
fn parameter_owner(at: Node<'_>, name: &str, source: &str) -> Option<String> {
    let mut node = at.parent();
    while let Some(current) = node {
        if is_function(current) && has_parameter(current, name, source) {
            return Some(segment(current, source));
        }
        node = current.parent();
    }
    None
}

/// Whether `name` is assigned inside a function enclosing `at`.
fn assigned_locally(at: Node<'_>, name: &str, source: &str) -> bool {
    let mut node = at.parent();
    while let Some(current) = node {
        if current.kind() == "function_definition" {
            if let Some(body) = current.child_by_field_name("body") {
                let assigned = descendants(body).into_iter().any(|n| {
                    matches!(n.kind(), "assignment" | "augmented_assignment")
                        && n.child_by_field_name("left")
                            .is_some_and(|l| l.kind() == "identifier" && text(l, source) == name)
                });
                if assigned {
                    return true;
                }
            }
        }
        node = current.parent();
    }
    false
}

/// A recognized call at `node`, with its position and scope.
pub(super) fn recognized(
    node: Node<'_>,
    source: &str,
    library: &str,
    provider: Fact<String>,
    operation: Fact<Operation>,
    model: ModelId,
) -> Recognized {
    let start = node.start_position();
    Recognized {
        line: u32::try_from(start.row + 1).unwrap_or(u32::MAX),
        column: u32::try_from(start.column + 1).unwrap_or(u32::MAX),
        scope: scope_of(node, source),
        library: library.to_string(),
        provider,
        operation,
        model,
    }
}

/// The scope of a call: the enclosing classes and functions, outermost first.
pub(super) fn scope_of(node: Node<'_>, source: &str) -> Scope {
    let mut segments = Vec::new();
    let mut current = node.parent();
    while let Some(n) = current {
        if is_function(n) {
            segments.push(segment(n, source));
        } else if n.kind() == "class_definition" {
            if let Some(name) = n.child_by_field_name("name") {
                segments.push(text(name, source).to_string());
            }
        }
        current = n.parent();
    }
    segments.reverse();
    Scope::function(segments)
}

/// The scope segment of a `def` (its name) or a `lambda` (the name it is bound to, or the call
/// it is passed to).
fn segment(function: Node<'_>, source: &str) -> String {
    if let Some(name) = function.child_by_field_name("name") {
        return text(name, source).to_string();
    }
    let Some(parent) = function.parent() else {
        return ANONYMOUS.to_string();
    };
    match parent.kind() {
        "assignment" => parent
            .child_by_field_name("left")
            .map(|l| text(l, source).to_string())
            .unwrap_or_else(|| ANONYMOUS.to_string()),
        "keyword_argument" | "argument_list" => {
            let list = if parent.kind() == "argument_list" {
                Some(parent)
            } else {
                parent.parent()
            };
            let Some(call) = list.and_then(|l| l.parent()) else {
                return ANONYMOUS.to_string();
            };
            let callee = call
                .child_by_field_name("function")
                .map(|c| text(c, source))
                .unwrap_or_default();
            let first_string = list
                .map(named_children)
                .unwrap_or_default()
                .into_iter()
                .find_map(|a| plain_string(a, source));
            Scope::callback_segment(callee, first_string.as_deref())
        }
        _ => ANONYMOUS.to_string(),
    }
}

/// The model id a request body names under `"model"` (#723's plain HTTP calls): a dict literal
/// or a module-level name written once to one, read by the same rules as an SDK call's values.
/// `None` when the body names no `"model"` key; not determined when the body is built some other
/// way.
pub(super) fn model_in_body(body: Node<'_>, names: &Names<'_>, source: &str) -> Option<ModelId> {
    let ctx = Ctx { names, source };
    let body = unwrap(body);
    let (dict, path) = match body.kind() {
        "dictionary" => (body, None),
        "identifier" => {
            let name = text(body, source);
            let shadowed = parameter_owner(body, name, source).is_some()
                || assigned_locally(body, name, source);
            match names.assigned.get(name).map(Vec::as_slice) {
                Some([only]) if !shadowed && unwrap(*only).kind() == "dictionary" => {
                    if names.written_into(name, &["model"], source) {
                        return Some(resolve::reassigned(&format!("{name}[\"model\"]")));
                    }
                    (unwrap(*only), Some(format!("{name}[\"model\"]")))
                }
                _ => return Some(resolve::request_built_elsewhere()),
            }
        }
        _ => return Some(resolve::request_built_elsewhere()),
    };
    let model = match dict_value(dict, "model", source) {
        DictEntry::Found(value) => ctx.value(value, 0),
        DictEntry::Replaced => resolve::overridden_by_spread("the request body", "model"),
        DictEntry::ComputedKey => resolve::computed_key(),
        DictEntry::Missing
            if named_children(dict)
                .iter()
                .any(|m| m.kind() == "dictionary_splat") =>
        {
            resolve::request_built_elsewhere()
        }
        DictEntry::Missing => return None,
    };
    Some(match path {
        Some(path) => resolve::through_constant(&path, model),
        None => model,
    })
}

impl Names<'_> {
    /// How many times the file writes the module-level name `name` (anywhere at module scope and
    /// through `global` in a function). The plain HTTP reader (#723) leaves the provider of a URL
    /// held in a name written more than once not determined.
    pub(super) fn writes_of(&self, name: &str) -> usize {
        self.assigned.get(name).map_or(0, Vec::len)
    }
}
