//! JavaScript and TypeScript: the values around a recognized call. Where the model id sits in
//! the arguments, what it resolves to (literal, same-file constant, environment default or not
//! determined with the reason) and the scope the call sits in.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::ecma::{unwrap, FactoryBinding, Imports};
use super::ecma_writes::{record_member_writes, MemberWrite};
use super::receiver::BaseUrl;
use super::resolve::{self, MAX_CONSTANT_HOPS};
use super::table::{self, Sdk, SdkLang};
use super::Recognized;
use crate::ai_app::inventory::{Fact, ModelId, Operation, Scope, ANONYMOUS};
use crate::extract::ecma_walk::{
    descendants, function_name, is_binding_position, is_function_like, named_children, text,
    unquote,
};

/// The names a file binds at its top level (constants with their values, variables that are not
/// constants and imports with their modules) and the writes into the keys of any name.
pub(super) struct Names<'t> {
    consts: HashMap<String, Node<'t>>,
    mutables: HashSet<String>,
    imported: HashMap<String, String>,
    /// Writes into a name's keys anywhere in the file (`CONFIG.model = ...`,
    /// `CONFIG["models"] = ...`, `Object.assign(CONFIG, ...)`): a `const` object can still be
    /// changed this way.
    member_writes: Vec<MemberWrite<'t>>,
}

impl<'t> Names<'t> {
    pub(super) fn read(root: Node<'t>, source: &str, imports: &Imports) -> Self {
        let mut names = Names {
            consts: HashMap::new(),
            mutables: HashSet::new(),
            imported: imports
                .modules()
                .map(|(local, module)| (local.to_string(), module.to_string()))
                .collect(),
            member_writes: Vec::new(),
        };
        for node in descendants(root) {
            record_member_writes(node, source, &mut names.member_writes);
        }
        for statement in named_children(root) {
            let declaration = if statement.kind() == "export_statement" {
                match statement.child_by_field_name("declaration") {
                    Some(d) => d,
                    None => continue,
                }
            } else {
                statement
            };
            let constant = match declaration.kind() {
                "lexical_declaration" => declaration
                    .child(0)
                    .is_some_and(|keyword| text(keyword, source) == "const"),
                "variable_declaration" => false,
                _ => continue,
            };
            for declarator in named_children(declaration) {
                if declarator.kind() != "variable_declarator" {
                    continue;
                }
                let Some(name) = declarator
                    .child_by_field_name("name")
                    .filter(|n| n.kind() == "identifier")
                else {
                    continue;
                };
                let name = text(name, source).to_string();
                match declarator.child_by_field_name("value") {
                    Some(value) if constant => {
                        names.consts.insert(name, value);
                    }
                    _ => {
                        names.mutables.insert(name);
                    }
                }
            }
        }
        names
    }

    /// The name a module-level constant aliases, when its value is a plain identifier
    /// (`const Aws = AnthropicAws`).
    pub(super) fn alias_of(&self, name: &str, source: &str) -> Option<String> {
        let value = unwrap(*self.consts.get(name)?);
        (value.kind() == "identifier").then(|| text(value, source).to_string())
    }

    /// Whether the file writes into `base` (as it is visible at the write) at `keys`, a prefix of
    /// them or a key inside them.
    fn written_into(&self, base: &str, keys: &[&str], source: &str) -> bool {
        self.member_writes.iter().any(|write| {
            text(write.base, source) == base
                && !is_shadowed(write.base, base, source)
                && write
                    .keys
                    .iter()
                    .zip(keys)
                    .all(|(written, key)| written.as_deref().is_none_or(|w| w == *key))
        })
    }
}

/// What the extractor found in a call's model position.
pub(super) struct Resolution {
    /// `None` when the call names no model at all.
    pub(super) model: Option<ModelId>,
    /// The provider the model value names (the Vercel AI SDK's `openai("...")`).
    pub(super) provider: Option<Fact<String>>,
    /// Whether the model position is in the code at the call (or in a same-file constant
    /// request), rather than in a request built elsewhere.
    pub(super) visible: bool,
}

/// The model id of a call whose model sits at `position` in `args`, under one of `keys`.
pub(super) fn model_of_call(
    args: Option<Node<'_>>,
    keys: &[&str],
    position: Option<usize>,
    sdk: &Sdk,
    names: &Names<'_>,
    factories: &HashMap<String, FactoryBinding>,
    source: &str,
) -> Resolution {
    let absent = Resolution {
        model: None,
        provider: None,
        visible: false,
    };
    let Some(arg) = args
        .map(named_children)
        .and_then(|a| a.into_iter().nth(position.unwrap_or(0)))
    else {
        return absent;
    };
    match option(unwrap(arg), keys, names, source) {
        Lookup::Absent => absent,
        Lookup::Hidden => Resolution {
            model: Some(resolve::request_built_elsewhere()),
            provider: None,
            visible: false,
        },
        Lookup::Written(path) => Resolution {
            model: Some(resolve::reassigned(&path)),
            provider: None,
            visible: true,
        },
        Lookup::ComputedKey => Resolution {
            model: Some(resolve::computed_key()),
            provider: None,
            visible: true,
        },
        // Like a spread with no model key: a key may be there that the code does not show.
        Lookup::MaybeComputedKey => Resolution {
            model: Some(resolve::computed_key_may_be_model()),
            provider: None,
            visible: false,
        },
        Lookup::Found { value, via } => {
            let ctx = Ctx { names, source };
            let (model, provider) = if sdk.provider.is_none() {
                let (model, provider) = ai_sdk_model(value, &ctx, factories);
                (model, Some(provider))
            } else {
                (ctx.value(value, 0), None)
            };
            let model = match via {
                Some(name) => resolve::through_constant(&name, model),
                None => model,
            };
            Resolution {
                model: Some(model),
                provider,
                visible: true,
            }
        }
    }
}

enum Lookup<'t> {
    /// The options object holds no model key.
    Absent,
    /// The options come from somewhere the code at the call does not show.
    Hidden,
    /// The model value, and the constant it was read through, if any (`REQUEST.model`).
    Found {
        value: Node<'t>,
        via: Option<String>,
    },
    /// The model key of a constant request the file writes into (`REQUEST.model = ...`).
    Written(String),
    /// A key the code computes (`[key]: ...`) follows the model key and can replace it (#872).
    ComputedKey,
    /// No member names a model key, and one whose key the code computes may be one: the model
    /// is not shown at the call, as with a spread.
    MaybeComputedKey,
}

/// The last member of `members` that sets `key` by name, with its index: a later member wins
/// in an object literal, whether it is a pair (`model: ...`, `"model": ...`, `["model"]: ...`),
/// a shorthand (`model`), or an accessor or method (`get model() {...}`), whose value the code
/// computes when it runs. A member whose key the code computes (`[key]: ...`) names no key:
/// [`computed_key_from`] says whether one follows.
fn named_member<'t>(members: &[Node<'t>], key: &str, source: &str) -> Option<(usize, Node<'t>)> {
    members.iter().enumerate().rev().find_map(|(at, member)| {
        let value = match member.kind() {
            "pair" => match member
                .child_by_field_name("key")
                .map(|k| key_name(k, source))?
            {
                KeyName::Is(name) if name == key => member.child_by_field_name("value")?,
                _ => return None,
            },
            "shorthand_property_identifier" if text(*member, source) == key => *member,
            "method_definition" => match member
                .child_by_field_name("name")
                .map(|k| key_name(k, source))?
            {
                KeyName::Is(name) if name == key => *member,
                _ => return None,
            },
            _ => return None,
        };
        Some((at, value))
    })
}

/// Whether a member from index `from` on has a key the code computes when it runs (`[key]:
/// ...`, `[key]() {...}`), which may be any key (#872).
fn computed_key_from(members: &[Node<'_>], from: usize, source: &str) -> bool {
    members.iter().skip(from).any(|member| {
        let key = match member.kind() {
            "pair" => member.child_by_field_name("key"),
            "method_definition" => member.child_by_field_name("name"),
            _ => None,
        };
        key.is_some_and(|k| matches!(key_name(k, source), KeyName::Computed))
    })
}

/// What a member's key names.
enum KeyName {
    /// A key written in the code: a name, a string, a number or a computed literal (`["model"]`).
    Is(String),
    /// A key the code computes when it runs (`[key]`, `[`${a}`]`).
    Computed,
}

fn key_name(key: Node<'_>, source: &str) -> KeyName {
    if key.kind() != "computed_property_name" {
        return KeyName::Is(crate::extract::ecma::unescape_js(unquote(text(
            key, source,
        ))));
    }
    match named_children(key).into_iter().next().map(unwrap) {
        Some(inner) if inner.kind() == "string" => KeyName::Is(crate::extract::ecma::unescape_js(
            string_content(inner, source),
        )),
        Some(inner)
            if inner.kind() == "template_string"
                && !named_children(inner)
                    .iter()
                    .any(|c| c.kind() == "template_substitution") =>
        {
            KeyName::Is(crate::extract::ecma::unescape_js(string_content(
                inner, source,
            )))
        }
        Some(inner) if inner.kind() == "number" => KeyName::Is(text(inner, source).to_string()),
        _ => KeyName::Computed,
    }
}

/// The model value inside an options argument.
fn option<'t>(arg: Node<'t>, keys: &[&str], names: &Names<'t>, source: &str) -> Lookup<'t> {
    match arg.kind() {
        "object" => {
            let members = named_children(arg);
            // The last member that names the first key that is present: a later key wins in an
            // object literal.
            let found = keys
                .iter()
                .find_map(|key| named_member(&members, key, source));
            // A spread after the model key can replace it, and a spread with no model key can
            // carry one. A computed key after the model key can replace it (#872); with no
            // model key it may be one, which, like a spread, the code at the call does not show.
            let spread_from = |from: usize| {
                members
                    .iter()
                    .skip(from)
                    .any(|m| m.kind() == "spread_element")
            };
            match found {
                Some((at, _)) if spread_from(at + 1) => Lookup::Hidden,
                Some((at, _)) if computed_key_from(&members, at + 1, source) => Lookup::ComputedKey,
                Some((_, value)) => Lookup::Found { value, via: None },
                None if spread_from(0) => Lookup::Hidden,
                None if computed_key_from(&members, 0, source) => Lookup::MaybeComputedKey,
                None => Lookup::Absent,
            }
        }
        "identifier" => {
            let name = text(arg, source);
            if is_shadowed(arg, name, source) {
                return Lookup::Hidden;
            }
            match names.consts.get(name).map(|v| unwrap(*v)) {
                Some(object) if object.kind() == "object" => {
                    match option(object, keys, names, source) {
                        Lookup::Found { value, .. } => {
                            let key = keys
                                .iter()
                                .find(|k| has_key(object, k, source))
                                .copied()
                                .unwrap_or("model");
                            let path = format!("{name}.{key}");
                            if names.written_into(name, &[key], source) {
                                Lookup::Written(path)
                            } else {
                                Lookup::Found {
                                    value,
                                    via: Some(path),
                                }
                            }
                        }
                        other => other,
                    }
                }
                _ => Lookup::Hidden,
            }
        }
        _ => Lookup::Hidden,
    }
}

/// Whether a member of the object literal sets `key` by name (a computed key may, but is not
/// known to).
fn has_key(object: Node<'_>, key: &str, source: &str) -> bool {
    named_member(&named_children(object), key, source).is_some()
}

/// The address a construction's options give under `baseURL`: a literal or a same-file constant
/// that names a host, or one the code does not settle.
pub(super) fn base_url(construction: Node<'_>, names: &Names<'_>, source: &str) -> BaseUrl {
    let Some(options) = construction
        .child_by_field_name("arguments")
        .and_then(|a| named_children(a).into_iter().next())
        .map(unwrap)
    else {
        return BaseUrl::Own;
    };
    match option(options, &["baseURL"], names, source) {
        Lookup::Found { value, .. } => match (Ctx { names, source }).value(value, 0) {
            ModelId::Literal { value } | ModelId::FromConstant { value, .. } => BaseUrl::of(&value),
            _ => BaseUrl::NotShown,
        },
        _ if has_option(construction, &["baseURL"], source) => BaseUrl::NotShown,
        _ => BaseUrl::Own,
    }
}

/// Whether the first argument of a construction is an options object with one of `keys`.
pub(super) fn has_option(construction: Node<'_>, keys: &[&str], source: &str) -> bool {
    construction
        .child_by_field_name("arguments")
        .and_then(|a| named_children(a).into_iter().next())
        .map(unwrap)
        .is_some_and(|arg| arg.kind() == "object" && keys.iter().any(|k| has_key(arg, k, source)))
}

/// The index of the first of a call's first three arguments that is an options object with one
/// of `keys`, `None` when none is (#998, #1065).
pub(super) fn model_key_position(call: Node<'_>, keys: &[&str], source: &str) -> Option<usize> {
    let args = call.child_by_field_name("arguments")?;
    named_children(args)
        .into_iter()
        .take(3)
        .map(unwrap)
        .position(|arg| arg.kind() == "object" && keys.iter().any(|k| has_key(arg, k, source)))
}

/// The Vercel AI SDK's model value: a provider function call (`openai("id")`,
/// `openai.embedding("id")`, a factory-made provider), or a gateway string.
fn ai_sdk_model(
    value: Node<'_>,
    ctx: &Ctx<'_, '_>,
    factories: &HashMap<String, FactoryBinding>,
) -> (ModelId, Fact<String>) {
    ai_sdk_model_hops(value, ctx, factories, 0)
}

fn ai_sdk_model_hops(
    value: Node<'_>,
    ctx: &Ctx<'_, '_>,
    factories: &HashMap<String, FactoryBinding>,
    hops: usize,
) -> (ModelId, Fact<String>) {
    let value = unwrap(value);
    let unknown = || {
        resolve::provider_not_determined(
            "the model value does not name a provider function the code shows",
        )
    };
    if hops > MAX_CONSTANT_HOPS {
        return (resolve::too_many_hops(), unknown());
    }
    match value.kind() {
        "string" | "template_string" => (ctx.value(value, hops), resolve::gateway_string()),
        "identifier" => {
            let name = text(value, ctx.source);
            match ctx.names.consts.get(name) {
                Some(inner) if !is_shadowed(value, name, ctx.source) => {
                    let (model, provider) = ai_sdk_model_hops(*inner, ctx, factories, hops + 1);
                    (resolve::through_constant(name, model), provider)
                }
                _ => (ctx.value(value, hops), unknown()),
            }
        }
        "call_expression" => {
            let Some(callee) = value.child_by_field_name("function") else {
                return (resolve::computed(), unknown());
            };
            let callee_text: String = text(callee, ctx.source).split_whitespace().collect();
            let loaded = loaded_maker(callee, ctx.source);
            let base = match &loaded {
                Some((_, maker)) => maker.as_str(),
                None => callee_text.split('.').next().unwrap_or_default(),
            };
            let provider = match &loaded {
                Some((module, _)) => module_provider(module),
                None => provider_function(base, ctx, factories),
            };
            let first_arg = value
                .child_by_field_name("arguments")
                .and_then(|a| named_children(a).into_iter().next());
            match (provider, first_arg) {
                (Some(provider), Some(arg)) => (ctx.value(arg, hops), provider),
                (Some(provider), None) => (resolve::no_model_named(), provider),
                (None, _) => {
                    let outside = match &loaded {
                        Some((module, _)) => unlisted_module(module.clone()),
                        None => outside_module(base, value, ctx),
                    };
                    match outside {
                        Some(module) => resolve::outside_model_value(base, &module),
                        None => (resolve::computed(), unknown()),
                    }
                }
            }
        }
        _ => (ctx.value(value, hops), unknown()),
    }
}

/// The provider a local name stands for when it is a Vercel AI SDK provider function: imported
/// from a provider package, or made by one of its factories.
fn provider_function(
    name: &str,
    ctx: &Ctx<'_, '_>,
    factories: &HashMap<String, FactoryBinding>,
) -> Option<Fact<String>> {
    if let Some(binding) = factories.get(name) {
        let FactoryBinding::Factory { sdk, base_url } = binding else {
            return Some(resolve::provider_factory_not_determined());
        };
        return Some(match (*base_url, sdk.provider) {
            (BaseUrl::Host(provider), _) | (BaseUrl::Own, Some(provider)) => {
                resolve::provider(provider)
            }
            (BaseUrl::NotShown, _) | (BaseUrl::Own, None) => resolve::own_base_url(),
        });
    }
    module_provider(ctx.names.imported.get(name)?)
}

/// The module and first exported name of a model value's maker loaded inline
/// (`require("@ai-sdk/openai").openai(...)`, #1106).
fn loaded_maker(callee: Node<'_>, source: &str) -> Option<(String, String)> {
    let mut node = unwrap(callee);
    let mut maker = String::new();
    while node.kind() == "member_expression" {
        maker = text(node.child_by_field_name("property")?, source).to_string();
        node = unwrap(node.child_by_field_name("object")?);
    }
    let module = super::ecma::required_module(node, source)?;
    (!maker.is_empty()).then_some((module, maker))
}

/// The provider of a module whose exports are Vercel AI SDK provider functions.
fn module_provider(module: &str) -> Option<Fact<String>> {
    table::sdks_for(SdkLang::Ecma)
        .filter(|sdk| sdk.modules.contains(&module))
        .find(|sdk| !sdk.provider_functions.is_empty())
        .and_then(|sdk| sdk.provider)
        .map(resolve::provider)
}

/// The module a model value's maker comes from when the table does not list it: `azure` imported
/// from `@ai-sdk/azure`, or `bedrock` made by `createAmazonBedrock` from
/// `@ai-sdk/amazon-bedrock`, or a maker imported from another file of the repo.
fn outside_module(name: &str, at: Node<'_>, ctx: &Ctx<'_, '_>) -> Option<String> {
    let module = match ctx.names.imported.get(name) {
        Some(module) => module.clone(),
        None => {
            let made = ctx
                .names
                .consts
                .get(name)
                .filter(|_| !is_shadowed(at, name, ctx.source))
                .map(|v| unwrap(*v))
                .filter(|v| v.kind() == "call_expression")?;
            let callee: String = text(made.child_by_field_name("function")?, ctx.source)
                .split_whitespace()
                .collect();
            let maker = callee.split('.').next().unwrap_or_default();
            ctx.names.imported.get(maker)?.clone()
        }
    };
    unlisted_module(module)
}

/// `module` when no table row lists it.
fn unlisted_module(module: String) -> Option<String> {
    let listed = table::sdks_for(SdkLang::Ecma).any(|sdk| sdk.modules.contains(&module.as_str()));
    (!listed).then_some(module)
}

struct Ctx<'n, 't> {
    names: &'n Names<'t>,
    source: &'n str,
}

impl Ctx<'_, '_> {
    /// What a value in the model position resolves to.
    fn value(&self, node: Node<'_>, hops: usize) -> ModelId {
        if hops > MAX_CONSTANT_HOPS {
            return resolve::too_many_hops();
        }
        let node = unwrap(node);
        match node.kind() {
            "string" => resolve::literal(string_content(node, self.source)),
            "template_string" => {
                if named_children(node)
                    .iter()
                    .any(|c| c.kind() == "template_substitution")
                {
                    resolve::template()
                } else {
                    resolve::literal(string_content(node, self.source))
                }
            }
            "identifier" | "shorthand_property_identifier" => {
                self.name(text(node, self.source), node, hops)
            }
            "member_expression" | "subscript_expression" => {
                if let Some(variable) = env_variable(node, self.source) {
                    return resolve::env_without_default(&variable);
                }
                self.property(node, hops)
            }
            "call_expression" => match env_variable(node, self.source) {
                Some(variable) => resolve::env_without_default(&variable),
                None => resolve::computed(),
            },
            "binary_expression" => self.with_default(node, hops),
            _ => resolve::computed(),
        }
    }

    /// `ENV ?? "default"` or `ENV || "default"`.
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
        if !matches!(operator, "??" | "||") {
            return resolve::computed();
        }
        let Some(variable) = env_variable(unwrap(left), self.source) else {
            return resolve::computed();
        };
        match self.value(right, hops + 1).value() {
            Some(default) => resolve::environment_default(&variable, default),
            None => resolve::env_without_default(&variable),
        }
    }

    /// A name in the model position: a parameter, a local, a module constant, a module
    /// variable or an import.
    fn name(&self, name: &str, at: Node<'_>, hops: usize) -> ModelId {
        if let Some(function) = parameter_owner(at, name, self.source) {
            return resolve::parameter(name, &function);
        }
        if declared_locally(at, name, self.source) {
            return resolve::local_variable(name);
        }
        if let Some(value) = self.names.consts.get(name) {
            return resolve::through_constant(name, self.value(*value, hops + 1));
        }
        if self.names.mutables.contains(name) {
            return resolve::module_variable(name);
        }
        if let Some(module) = self.names.imported.get(name) {
            return resolve::imported(name, module);
        }
        resolve::undefined_name(name)
    }

    /// `CONFIG.models.chat` or `CONFIG["chat"]` on a module-level constant object.
    fn property(&self, node: Node<'_>, hops: usize) -> ModelId {
        let mut keys = Vec::new();
        let mut current = node;
        loop {
            match current.kind() {
                "member_expression" => {
                    let (Some(object), Some(property)) = (
                        current.child_by_field_name("object"),
                        current.child_by_field_name("property"),
                    ) else {
                        return resolve::computed();
                    };
                    keys.push(text(property, self.source).to_string());
                    current = unwrap(object);
                }
                "subscript_expression" => {
                    let (Some(object), Some(index)) = (
                        current.child_by_field_name("object"),
                        current.child_by_field_name("index"),
                    ) else {
                        return resolve::computed();
                    };
                    if index.kind() != "string" {
                        return resolve::computed();
                    }
                    keys.push(string_content(index, self.source).to_string());
                    current = unwrap(object);
                }
                "identifier" => break,
                _ => return resolve::computed(),
            }
        }
        keys.reverse();
        let base = text(current, self.source);
        let Some(mut value) = self
            .names
            .consts
            .get(base)
            .filter(|_| !is_shadowed(current, base, self.source))
            .map(|v| unwrap(*v))
        else {
            // Not a constant object: say what the base is (a parameter, an import...).
            return self.name(base, current, hops);
        };
        for key in &keys {
            if value.kind() != "object" {
                return resolve::computed();
            }
            // The last member that names the key wins, as in an object literal, and a spread or
            // a computed key after it can replace it.
            let members = named_children(value);
            match named_member(&members, key, self.source) {
                Some((at, _))
                    if members[at + 1..]
                        .iter()
                        .any(|m| m.kind() == "spread_element") =>
                {
                    return resolve::overridden_by_spread(base, key)
                }
                Some((at, _)) if computed_key_from(&members, at + 1, self.source) => {
                    return resolve::computed_key()
                }
                Some((_, next)) => value = unwrap(next),
                None => return resolve::computed(),
            }
        }
        let path = format!("{base}.{}", keys.join("."));
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        if self.names.written_into(base, &key_refs, self.source) {
            return resolve::reassigned(&path);
        }
        resolve::through_constant(&path, self.value(value, hops + 1))
    }
}

/// The text inside a string or template literal's quotes, as written.
pub(super) fn string_content<'s>(node: Node<'_>, source: &'s str) -> &'s str {
    let raw = text(node, source);
    if raw.len() >= 2 {
        raw.get(1..raw.len() - 1).unwrap_or_default()
    } else {
        ""
    }
}

/// The environment variable an expression reads: `process.env.X`, `process.env["X"]`,
/// `import.meta.env.X`, `Bun.env.X` or `Deno.env.get("X")`.
fn env_variable(node: Node<'_>, source: &str) -> Option<String> {
    const ENV_OBJECTS: &[&str] = &["process.env", "import.meta.env", "Bun.env"];
    let compact = |n: Node<'_>| text(n, source).split_whitespace().collect::<String>();
    match node.kind() {
        "member_expression" => {
            let object = node.child_by_field_name("object")?;
            let property = node.child_by_field_name("property")?;
            ENV_OBJECTS
                .contains(&compact(unwrap(object)).as_str())
                .then(|| text(property, source).to_string())
        }
        "subscript_expression" => {
            let object = node.child_by_field_name("object")?;
            let index = node.child_by_field_name("index")?;
            (ENV_OBJECTS.contains(&compact(unwrap(object)).as_str()) && index.kind() == "string")
                .then(|| string_content(index, source).to_string())
        }
        "call_expression" => {
            let callee = node.child_by_field_name("function")?;
            let arg = named_children(node.child_by_field_name("arguments")?)
                .into_iter()
                .next()?;
            (compact(callee) == "Deno.env.get" && arg.kind() == "string")
                .then(|| string_content(arg, source).to_string())
        }
        _ => None,
    }
}

/// The function whose parameter `name` is, as a reader would name it, when `name` at `at` is a
/// parameter of an enclosing function.
fn parameter_owner(at: Node<'_>, name: &str, source: &str) -> Option<String> {
    let mut node = at.parent();
    while let Some(current) = node {
        if is_function_like(current) {
            let params = current
                .child_by_field_name("parameters")
                .or_else(|| current.child_by_field_name("parameter"));
            if let Some(params) = params {
                let binds = descendants(params).into_iter().any(|n| {
                    text(n, source) == name
                        && (n.kind() == "shorthand_property_identifier_pattern"
                            || (n.kind() == "identifier"
                                && (is_binding_position(n) || n.id() == params.id())))
                });
                if binds {
                    return Some(segment(current, source));
                }
            }
        }
        node = current.parent();
    }
    None
}

/// Whether `name` is declared inside a function enclosing `at`.
fn declared_locally(at: Node<'_>, name: &str, source: &str) -> bool {
    let mut node = at.parent();
    while let Some(current) = node {
        if is_function_like(current) {
            if let Some(body) = current.child_by_field_name("body") {
                let binds = |pattern: Node<'_>| {
                    descendants(pattern).into_iter().any(|id| {
                        matches!(
                            id.kind(),
                            "identifier" | "shorthand_property_identifier_pattern"
                        ) && text(id, source) == name
                    })
                };
                let declared = descendants(body).into_iter().any(|n| match n.kind() {
                    "variable_declarator" => n.child_by_field_name("name").is_some_and(binds),
                    // `for (const NAME of ...)`; without `const`, `let` or `var` the loop writes
                    // an outer name and declares nothing.
                    "for_in_statement" if n.child_by_field_name("kind").is_some() => {
                        n.child_by_field_name("left").is_some_and(binds)
                    }
                    "catch_clause" => n.child_by_field_name("parameter").is_some_and(binds),
                    "function_declaration"
                    | "generator_function_declaration"
                    | "class_declaration" => n
                        .child_by_field_name("name")
                        .is_some_and(|id| text(id, source) == name),
                    _ => false,
                });
                if declared {
                    return true;
                }
            }
        }
        node = current.parent();
    }
    false
}

/// Whether a module-level name is shadowed at `at` by a parameter or a local.
fn is_shadowed(at: Node<'_>, name: &str, source: &str) -> bool {
    parameter_owner(at, name, source).is_some() || declared_locally(at, name, source)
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

/// The scope of a call, following the identity rule's conventions
/// ([`crate::ai_app::inventory::Scope`]): classes and the objects that hold methods are a
/// segment, a function bound to a name takes that name, a callback is named by its call.
pub(super) fn scope_of(node: Node<'_>, source: &str) -> Scope {
    let mut segments: Vec<String> = Vec::new();
    let mut current = node.parent();
    while let Some(n) = current {
        if is_function_like(n) {
            segments.push(segment(n, source));
        } else if matches!(
            n.kind(),
            "class_declaration" | "class" | "abstract_class_declaration"
        ) {
            if let Some(name) = n.child_by_field_name("name") {
                segments.push(text(name, source).to_string());
            }
        } else if n.kind() == "object" && !segments.is_empty() {
            if let Some(name) = n
                .parent()
                .filter(|p| p.kind() == "variable_declarator")
                .and_then(|p| p.child_by_field_name("name"))
                .filter(|name| name.kind() == "identifier")
            {
                segments.push(text(name, source).to_string());
            }
        }
        current = n.parent();
    }
    segments.reverse();
    Scope::function(segments)
}

/// The scope segment of one function-like node.
fn segment(function: Node<'_>, source: &str) -> String {
    if let Some(name) = function_name(function, source) {
        return name.to_string();
    }
    let mut child = function;
    let mut parent = function.parent();
    while let Some(p) = parent.filter(|p| p.kind() == "parenthesized_expression") {
        child = p;
        parent = p.parent();
    }
    let Some(parent) = parent else {
        return ANONYMOUS.to_string();
    };
    match parent.kind() {
        "pair" => parent
            .child_by_field_name("key")
            .map(|k| unquote(text(k, source)).to_string())
            .unwrap_or_else(|| ANONYMOUS.to_string()),
        "assignment_expression" => parent
            .child_by_field_name("left")
            .map(|left| match left.kind() {
                "member_expression" => left
                    .child_by_field_name("property")
                    .map(|p| text(p, source).to_string())
                    .unwrap_or_default(),
                _ => text(left, source).to_string(),
            })
            .unwrap_or_else(|| ANONYMOUS.to_string()),
        "public_field_definition" | "field_definition" => parent
            .child_by_field_name("name")
            .or_else(|| parent.child_by_field_name("property"))
            .map(|n| text(n, source).to_string())
            .unwrap_or_else(|| ANONYMOUS.to_string()),
        "arguments" => {
            let Some(call) = parent.parent() else {
                return ANONYMOUS.to_string();
            };
            let callee = call
                .child_by_field_name("function")
                .or_else(|| call.child_by_field_name("constructor"))
                .map(|c| text(c, source))
                .unwrap_or_default();
            let first_string = named_children(parent)
                .into_iter()
                .filter(|a| a.id() != child.id())
                .find(|a| a.kind() == "string")
                .map(|a| string_content(a, source));
            Scope::callback_segment(callee, first_string)
        }
        _ => ANONYMOUS.to_string(),
    }
}

/// The model id a request body names under `model` (#723's plain HTTP calls): an object literal
/// or a same-file constant object, read by the same rules as an SDK call's options. `None` when
/// the body names no `model` key.
pub(super) fn model_in_body(body: Node<'_>, names: &Names<'_>, source: &str) -> Option<ModelId> {
    let ctx = Ctx { names, source };
    match option(unwrap(body), &["model"], names, source) {
        Lookup::Absent => None,
        Lookup::Hidden => Some(resolve::request_built_elsewhere()),
        Lookup::Written(path) => Some(resolve::reassigned(&path)),
        Lookup::ComputedKey => Some(resolve::computed_key()),
        Lookup::MaybeComputedKey => Some(resolve::computed_key_may_be_model()),
        Lookup::Found { value, via } => {
            let model = ctx.value(value, 0);
            Some(match via {
                Some(name) => resolve::through_constant(&name, model),
                None => model,
            })
        }
    }
}
