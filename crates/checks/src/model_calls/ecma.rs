//! JavaScript and TypeScript: model calls read from the syntax tree.
//!
//! One pass collects what the file binds (imports, `require` calls, module-level constants and
//! the SDK clients it constructs); a second pass looks at every call and `new` expression and
//! matches it against the table ([`super::table`]). The model id is then resolved by
//! [`super::ecma_values`].

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::ecma_returns::{local_functions, returned_values};
use super::ecma_values::{self as values, Names};
use super::receiver::{self, BaseUrl, ClientBinding, Held, UnlistedClass};
use super::resolve;
use super::scoped::{Scoped, EVERYWHERE};
use super::table::{self, Client, Sdk, SdkLang, Shape};
use super::Recognized;
use crate::ai_app::inventory::{Fact, Operation, Reason};
use crate::extract::ecma_walk::{
    descendants, import_bindings, named_children, namespace_imports, parse_path, text, unquote,
};

/// Every model call in one JavaScript or TypeScript file.
pub(super) fn calls(path: &str, source: &str) -> Result<Vec<Recognized>, Reason> {
    if !worth_parsing(source) {
        return Ok(Vec::new());
    }
    let tree = parse_path(path, source).ok_or_else(resolve::too_nested)?;
    let root = tree.root_node();
    let mut imports = Imports::default();
    for (local, binding) in import_bindings(&tree, source) {
        let module = normalize_specifier(&binding.specifier);
        imports.0.insert(local, (module, vec![binding.origin]));
    }
    for (local, specifier) in namespace_imports(&tree, source) {
        imports
            .0
            .insert(local, (normalize_specifier(&specifier), Vec::new()));
    }
    let nodes = descendants(root);
    for node in &nodes {
        if node.kind() == "variable_declarator" {
            imports.add_require(*node, source);
        }
    }
    let names = Names::read(root, source, &imports);
    let mut file = File {
        source,
        imports,
        names,
        clients: Scoped::default(),
        factories: HashMap::new(),
        functions: local_functions(&nodes, source),
    };
    for node in &nodes {
        if matches!(node.kind(), "new_expression" | "call_expression") {
            file.bind_construction(*node);
        }
    }
    // A second pass, once every construction is stored: a client a same-file function returns
    // may be held in a variable inside that function (#998).
    for node in &nodes {
        if node.kind() == "call_expression" {
            file.bind_returned(*node);
        }
    }
    Ok(nodes
        .iter()
        .filter(|n| matches!(n.kind(), "new_expression" | "call_expression"))
        .filter_map(|n| file.recognize(*n))
        .collect())
}

/// Whether the file names anything the table looks for. Most files do not, and are not parsed.
fn worth_parsing(source: &str) -> bool {
    table::hints(SdkLang::Ecma)
        .iter()
        .any(|hint| source.contains(hint))
}

/// The SDK module of an import specifier: `npm:` and `jsr:` prefixes, CDN hosts, builds and
/// versions dropped (`npm:openai@4`, `jsr:@openai/openai` and `https://esm.sh/v135/openai@4.20.0`
/// are all `openai`). The forms are in [`super::specifier`] (#723).
pub(super) fn normalize_specifier(specifier: &str) -> String {
    super::specifier::module_of(specifier)
}

/// The file's imports by local name: the module and the export path (`["default"]` for a default
/// import, `["OpenAI"]` for a named one, `[]` for a namespace or `require` of the whole module).
#[derive(Debug, Default)]
pub(super) struct Imports(HashMap<String, (String, Vec<String>)>);

impl Imports {
    pub(super) fn get(&self, local: &str) -> Option<&(String, Vec<String>)> {
        self.0.get(local)
    }

    /// Every imported local name with its module.
    pub(super) fn modules(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(local, (module, _))| (local.as_str(), module.as_str()))
    }

    /// `const X = require("m")`, `const { X } = require("m")`, `const { X } = await import("m")`
    /// and `const X = require("m").default`.
    fn add_require(&mut self, declarator: Node<'_>, source: &str) {
        let (Some(name), Some(value)) = (
            declarator.child_by_field_name("name"),
            declarator.child_by_field_name("value"),
        ) else {
            return;
        };
        let mut value = unwrap(value);
        let mut tail = Vec::new();
        if value.kind() == "member_expression" {
            if let (Some(object), Some(property)) = (
                value.child_by_field_name("object"),
                value.child_by_field_name("property"),
            ) {
                tail.push(text(property, source).to_string());
                value = unwrap(object);
            }
        }
        let Some(module) = required_module(value, source) else {
            return;
        };
        match name.kind() {
            "identifier" => {
                self.0
                    .insert(text(name, source).to_string(), (module, tail));
            }
            "object_pattern" => {
                for part in named_children(name) {
                    let (key, local) = match part.kind() {
                        "shorthand_property_identifier_pattern" => (part, part),
                        "pair_pattern" => match (
                            part.child_by_field_name("key"),
                            part.child_by_field_name("value"),
                        ) {
                            (Some(k), Some(v)) if v.kind() == "identifier" => (k, v),
                            _ => continue,
                        },
                        _ => continue,
                    };
                    self.0.insert(
                        text(local, source).to_string(),
                        (module.clone(), vec![text(key, source).to_string()]),
                    );
                }
            }
            _ => {}
        }
    }
}

/// The module of `require("m")` or `import("m")`.
pub(super) fn required_module(call: Node<'_>, source: &str) -> Option<String> {
    if call.kind() != "call_expression" {
        return None;
    }
    let callee = call.child_by_field_name("function")?;
    let is_loader = matches!(text(callee, source), "require" | "import");
    let arg = named_children(call.child_by_field_name("arguments")?)
        .into_iter()
        .next()?;
    (is_loader && arg.kind() == "string").then(|| normalize_specifier(unquote(text(arg, source))))
}

/// Strip the wrappers that do not change a value: `await`, parentheses, `as`, `satisfies`, `!`.
pub(super) fn unwrap(mut node: Node<'_>) -> Node<'_> {
    while matches!(
        node.kind(),
        "await_expression"
            | "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "type_assertion"
    ) {
        match named_children(node).into_iter().next() {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// What a name refers to after imports: the SDK module and the path inside it.
pub(super) type Qualified = (String, Vec<String>);

/// The base of a callee chain.
enum Base<'t> {
    /// A name: an import, a client variable, a parameter, anything.
    Name(String),
    /// `this`.
    This,
    /// Anything else: an inline construction or call (`new OpenAI().chat...`), an inline loader
    /// (`require("ai").f(...)`), a computed subscript (`clients[name].chat...`), a fallback.
    Inline(Node<'t>),
}

/// The property a subscript with a string literal names: `client["chat"]` is `client.chat`.
fn literal_subscript<'s>(subscript: Node<'_>, source: &'s str) -> Option<&'s str> {
    let index = unwrap(subscript.child_by_field_name("index")?);
    (index.kind() == "string").then(|| unquote(text(index, source)))
}

/// Whether a callee reads a subscript on the way to its method.
fn reads_a_subscript(callee: Node<'_>) -> bool {
    let mut node = unwrap(callee);
    while node.kind() == "member_expression" {
        let Some(object) = node.child_by_field_name("object") else {
            return false;
        };
        node = unwrap(object);
    }
    node.kind() == "subscript_expression"
}

/// A callee as its base and the property names after it: `this.client.chat.completions.create`
/// is `(This, ["client", "chat", "completions", "create"])`.
fn chain<'t>(node: Node<'t>, source: &str) -> (Base<'t>, Vec<String>) {
    let node = unwrap(node);
    match node.kind() {
        "identifier" => (Base::Name(text(node, source).to_string()), Vec::new()),
        "this" => (Base::This, Vec::new()),
        "member_expression" => {
            let (Some(object), Some(property)) = (
                node.child_by_field_name("object"),
                node.child_by_field_name("property"),
            ) else {
                return (Base::Inline(node), Vec::new());
            };
            let (base, mut segments) = chain(object, source);
            segments.push(text(property, source).to_string());
            (base, segments)
        }
        "subscript_expression" => {
            let (Some(object), Some(property)) = (
                node.child_by_field_name("object"),
                literal_subscript(node, source),
            ) else {
                return (Base::Inline(node), Vec::new());
            };
            let (base, mut segments) = chain(object, source);
            segments.push(property.to_string());
            (base, segments)
        }
        _ => (Base::Inline(node), Vec::new()),
    }
}

/// A Vercel AI SDK provider made by a factory (`const acme = createOpenAI({...})`) or a
/// variable that may be made by more than one factory or another value.
#[derive(Clone, Copy)]
pub(super) enum FactoryBinding {
    Factory {
        sdk: &'static Sdk,
        base_url: BaseUrl,
    },
    NotDetermined,
}

struct File<'s, 't> {
    source: &'s str,
    imports: Imports,
    names: Names<'t>,
    /// Clients by the expression they are stored in: a listed client, an unlisted class of a
    /// listed SDK, or an imported class that is not an SDK's.
    clients: Scoped<Held>,
    factories: HashMap<String, FactoryBinding>,
    /// The functions the file defines, by name: a declaration, or a variable whose value is a
    /// function or an arrow function. A name defined more than once has every definition.
    functions: HashMap<String, Vec<Node<'t>>>,
}

/// How many same-file functions a returned client is followed through (`a()` returns `b()`,
/// which returns the client) before the extractor stops.
const MAX_RETURN_HOPS: usize = 4;

impl<'s, 't> File<'s, 't> {
    /// What a callee resolves to through the file's imports, following module-level `const`
    /// aliases of an imported name or namespace (`const Aws = AnthropicAws`). A module loaded
    /// inline (`require("ai").f`, `(await import("ai")).f`) is that module whole (#1106).
    fn qualify(&self, base: &Base<'_>, segments: &[String]) -> Option<Qualified> {
        let (module, path) = match base {
            Base::Name(name) => self.import_of(name)?,
            Base::Inline(loader) => (required_module(*loader, self.source)?, Vec::new()),
            Base::This => return None,
        };
        let mut full = path;
        full.extend(segments.iter().cloned());
        Some((module, full))
    }

    /// The import a name stands for, following module-level `const` aliases of an imported
    /// name or namespace.
    fn import_of(&self, name: &str) -> Option<(String, Vec<String>)> {
        let mut current = name.to_string();
        for _ in 0..=resolve::MAX_CONSTANT_HOPS {
            if let Some((module, path)) = self.imports.get(&current) {
                return Some((module.clone(), path.clone()));
            }
            current = self.names.alias_of(&current, self.source)?;
        }
        None
    }

    /// The SDK client a `new` expression constructs, if it constructs one.
    fn client_of(&self, construction: Node<'_>) -> Option<(&'static Sdk, &'static Client)> {
        if construction.kind() != "new_expression" {
            return None;
        }
        let callee = construction.child_by_field_name("constructor")?;
        let (base, segments) = chain(callee, self.source);
        let (module, path) = self.qualify(&base, &segments)?;
        table::sdks_for(SdkLang::Ecma)
            .filter(|sdk| sdk.modules.contains(&module.as_str()))
            .find_map(|sdk| {
                sdk.clients
                    .iter()
                    .find(|c| names_export(&path, c.name))
                    .map(|c| (sdk, c))
            })
    }

    /// Record the client or provider factory a construction is stored in.
    fn bind_construction(&mut self, node: Node<'t>) {
        let Some(key) = assigned_key(node, self.source) else {
            return;
        };
        if node.kind() == "call_expression" {
            let factory = self.factory_of(node);
            let sibling_not_factory =
                conditional_siblings(node, self.source)
                    .into_iter()
                    .any(|branch| {
                        let branch = unwrap(branch);
                        branch.kind() != "call_expression" || self.factory_of(branch).is_none()
                    });
            match factory {
                Some(binding) => {
                    let state = if self.factories.contains_key(&key) || sibling_not_factory {
                        FactoryBinding::NotDetermined
                    } else {
                        binding
                    };
                    self.factories.insert(key, state);
                }
                None if self.factories.contains_key(&key) => {
                    self.factories.insert(key, FactoryBinding::NotDetermined);
                }
                None => {}
            }
            return;
        }
        if self.factories.contains_key(&key) {
            self.factories
                .insert(key.clone(), FactoryBinding::NotDetermined);
        }
        // A class the file defines itself is not stored: it stays open to the shape rule.
        let Some(held) = self.held_of(node) else {
            return;
        };
        let other_branch = conditional_siblings(node, self.source)
            .into_iter()
            .any(|branch| {
                let branch = unwrap(branch);
                !matches!(branch.kind(), "null" | "undefined") && self.held_of(branch).is_none()
            });
        let visible = visible_range(node, &key, self.source);
        self.clients.insert(key.clone(), visible.clone(), held);
        if other_branch {
            self.clients.insert(key, visible, Held::Other);
        }
    }

    /// What a `new` expression of an imported class makes: a listed client; an unlisted class
    /// of a module a table row lists, or of a listed vendor's npm scope (`@anthropic-ai/`), which
    /// is read against its vendor's rows so the next cloud client an SDK adds is not dropped
    /// (#872); or a class that is not an SDK's. `None` for a class the file defines itself and
    /// for a listed constructor.
    fn held_of(&self, construction: Node<'_>) -> Option<Held> {
        if let Some((sdk, client)) = self.client_of(construction) {
            return Some(Held::Client(ClientBinding {
                sdk,
                client,
                base_url: values::base_url(construction, &self.names, self.source),
            }));
        }
        if construction.kind() != "new_expression" {
            return None;
        }
        let callee = construction.child_by_field_name("constructor")?;
        let (base, segments) = chain(callee, self.source);
        let (module, path) = self.qualify(&base, &segments)?;
        // A listed constructor (`new ChatOpenAI(...)`) is a call site itself, not a client: the
        // variable is not stored, as in Python, and stays open to the shape rule.
        if find_shape(&module, &path, |sdk| sdk.constructors).is_some() {
            return None;
        }
        // The module object itself (`new genai()` on a `require`) is no class at all.
        if path.is_empty() || !from_listed_sdk(&module) {
            return Some(Held::Other);
        }
        Some(Held::Unlisted(UnlistedClass {
            class: path.join("."),
            rows: listed_rows(&module),
            module,
        }))
    }

    /// Record the client a call of a same-file function returns (`const c = makeClient()`), when
    /// it returns one (#998).
    fn bind_returned(&mut self, call: Node<'t>) {
        let Some(key) = assigned_key(call, self.source) else {
            return;
        };
        let held = self.returned(call, 0);
        if held.is_empty() {
            return;
        }
        let visible = visible_range(call, &key, self.source);
        for h in held {
            self.clients.insert(key.clone(), visible.clone(), h);
        }
    }

    /// What a call of a function the file defines may return, when that may be an SDK client:
    /// each `return` (or an arrow function's expression body) read as a construction
    /// ([`File::held_of`]), a call of another same-file function, or a variable holding a stored
    /// client at that point. A return the file does not settle (a parameter, a value it computes)
    /// is an object that is not an SDK's ([`Held::Other`]), so the variable may hold either and
    /// the provider is not determined. `null` and `undefined` are no object at all and are
    /// skipped. Empty when the callee is imported (another file, not followed: see the PR's
    /// design note), defined more than once or not at all, or returns no SDK client: the call is
    /// then read as before.
    fn returned(&self, call: Node<'_>, hops: usize) -> Vec<Held> {
        if hops >= MAX_RETURN_HOPS || call.kind() != "call_expression" {
            return Vec::new();
        }
        let Some(callee) = call.child_by_field_name("function").map(unwrap) else {
            return Vec::new();
        };
        if callee.kind() != "identifier" {
            return Vec::new();
        }
        let name = text(callee, self.source);
        if self.imports.get(name).is_some() {
            return Vec::new();
        }
        let [function] = self
            .functions
            .get(name)
            .map(Vec::as_slice)
            .unwrap_or_default()
        else {
            return Vec::new();
        };
        let mut held = Vec::new();
        for value in returned_values(*function) {
            let value = unwrap(value);
            match value.kind() {
                "null" | "undefined" => {}
                "new_expression" => held.push(self.held_of(value).unwrap_or(Held::Other)),
                "call_expression" => {
                    let inner = self.returned(value, hops + 1);
                    if inner.is_empty() {
                        held.push(Held::Other);
                    }
                    held.extend(inner);
                }
                "identifier" => {
                    let stored = self
                        .clients
                        .get(text(value, self.source), value.start_byte());
                    if stored.is_empty() {
                        held.push(Held::Other);
                    }
                    held.extend(stored);
                }
                _ => held.push(Held::Other),
            }
        }
        if held.iter().all(|h| matches!(h, Held::Other)) {
            return Vec::new();
        }
        held
    }

    /// A Vercel AI SDK provider factory call (`createOpenAI({...})`).
    fn factory_of(&self, call: Node<'_>) -> Option<FactoryBinding> {
        let callee = call.child_by_field_name("function")?;
        let (base, segments) = chain(callee, self.source);
        let (module, path) = self.qualify(&base, &segments)?;
        table::sdks_for(SdkLang::Ecma)
            .filter(|sdk| sdk.modules.contains(&module.as_str()))
            .find(|sdk| {
                sdk.provider_factories
                    .iter()
                    .any(|f| names_export(&path, f))
            })
            .map(|sdk| FactoryBinding::Factory {
                sdk,
                base_url: values::base_url(call, &self.names, self.source),
            })
    }

    /// The call site `node` is, if it is one. What a subscript reads out of an object
    /// (`clients["openai"]`) may be an SDK client whatever the object's own class is, so a call
    /// through one that is no entry otherwise is still open to the shape rule (#1061).
    fn recognize(&self, node: Node<'t>) -> Option<Recognized> {
        self.recognize_callee(node).or_else(|| {
            let callee = node.child_by_field_name("function")?;
            reads_a_subscript(callee)
                .then(|| self.by_shape(node, &chain(callee, self.source).1))
                .flatten()
        })
    }

    fn recognize_callee(&self, node: Node<'t>) -> Option<Recognized> {
        if node.kind() == "new_expression" {
            let callee = node.child_by_field_name("constructor")?;
            let (base, segments) = chain(callee, self.source);
            let (module, path) = self.qualify(&base, &segments)?;
            if let Some((sdk, shape)) = find_shape(&module, &path, |sdk| sdk.constructors) {
                return Some(self.bound(node, sdk, shape, None));
            }
            return self.unlisted_name(node, &module, &path, true);
        }
        let callee = node.child_by_field_name("function")?;
        let (base, segments) = chain(callee, self.source);
        if let Some((module, path)) = self.qualify(&base, &segments) {
            if let Some((sdk, shape)) = find_shape(&module, &path, |sdk| sdk.functions) {
                return Some(self.bound(node, sdk, shape, None));
            }
            let class = path
                .first()
                .is_some_and(|name| name.starts_with(|c: char| c.is_ascii_uppercase()));
            if let Some(found) = self.unlisted_name(node, &module, &path, class) {
                return Some(found);
            }
        }
        // A method on a client: the longest stored prefix of the chain, or an inline `new`.
        let receiver_key = match &base {
            Base::Name(name) => Some(name.clone()),
            Base::This => Some("this".to_string()),
            Base::Inline(inline) => {
                let held: Vec<Held> = match inline.kind() {
                    "call_expression" => self.returned(*inline, 0),
                    _ => self.held_of(*inline).into_iter().collect(),
                };
                // A receiver the file does not settle (the result of a function from another
                // file, a computed subscript, a fallback) is read by the call's shape, as when
                // it is stored in a variable first (#1061).
                if held.is_empty() {
                    return self.by_shape(node, &segments);
                }
                let path = segments.join(".");
                return match self.client_method(node, &held, &path) {
                    None if receiver::only_unlisted(&held) => self
                        .by_shape(node, &segments)
                        .or_else(|| self.unlisted_method(node, &held, &path)),
                    None => self.unlisted_method(node, &held, &path),
                    found => found,
                };
            }
        };
        let receiver_key = receiver_key?;
        // Unlisted classes alone whose rows lack the method, kept for the fail-closed rule once
        // the shape rule has had its turn.
        let mut unlisted_only: Option<(Vec<Held>, String)> = None;
        for split in (0..=segments.len()).rev() {
            let mut key = receiver_key.clone();
            for segment in &segments[..split] {
                key.push('.');
                key.push_str(segment);
            }
            let bindings = self.clients.get(&key, node.start_byte());
            if bindings.is_empty() {
                continue;
            }
            // Clients of SDKs, or constructions of something else: either way the receiver is
            // known, and only the table decides; a method it does not list that names a model
            // is still an entry (#998). Unlisted classes alone whose rows lack the method say
            // nothing yet: the call stays open to the shape rule, as before #872.
            let path = segments[split..].join(".");
            let found = self.client_method(node, &bindings, &path);
            if found.is_some() {
                return found;
            }
            if !receiver::only_unlisted(&bindings) {
                return self.unlisted_method(node, &bindings, &path);
            }
            unlisted_only.get_or_insert((bindings, path));
        }
        if let Base::Name(name) = &base {
            if self
                .imports
                .get(name)
                .is_some_and(|(module, _)| is_sdk_module(module))
            {
                return None;
            }
        }
        self.by_shape(node, &segments).or_else(|| {
            let (held, path) = unlisted_only?;
            self.unlisted_method(node, &held, &path)
        })
    }

    /// A method the table does not list on a receiver that may hold an SDK client, when the
    /// call passes an options object with a `model` key ([`receiver::unlisted_method`], #998).
    fn unlisted_method(&self, node: Node<'t>, held: &[Held], path: &str) -> Option<Recognized> {
        let position =
            values::model_key_position(node, table::UNLISTED_ECMA[0].model.keys, self.source)?;
        let call = receiver::unlisted_method(held, path)?;
        let shape = table::UNLISTED_ECMA.get(position)?;
        let mut found = self.bound(node, call.sdk, shape, call.provider);
        found.library = call.library;
        found.operation = call.operation;
        Some(found)
    }

    /// A name the table does not list, imported from a listed SDK module (or a path inside it,
    /// `ai/rsc`), when the call passes an options object with a model key among its first three
    /// arguments (#1025, #1065). A capitalised name or a `new` expression is a class; any other
    /// is a function. Only the name the module exports counts: a method of something it exports
    /// (`ns.chat.complete`), its default export and a name the table lists in any other role (a
    /// client, a constructor, a provider function or factory) are not one.
    fn unlisted_name(
        &self,
        node: Node<'t>,
        module: &str,
        path: &[String],
        class: bool,
    ) -> Option<Recognized> {
        let sdk = listed_sdk(module).or_else(|| {
            if class {
                listed_rows(module).into_iter().next()
            } else {
                None
            }
        })?;
        // The name the module exports itself (`{ x }`, `ns.x`), not a method of something it
        // exports (`ns.chat.complete`) nor its default export.
        let [name] = path else {
            return None;
        };
        if name == "default" || table::lists_name(sdk, name) {
            return None;
        }
        if class {
            let keys = table::unlisted_class_model_keys(sdk);
            let position = values::model_key_position(node, &keys, self.source)?;
            let operation = resolve::unlisted_constructor(name, module);
            let provider = resolve::unlisted_constructor_provider(name, module);
            let mut found =
                self.bound_with(node, sdk, &keys, Some(position), operation, Some(provider));
            found.library = module.to_string();
            return Some(found);
        }
        let keys = table::UNLISTED_ECMA[0].model.keys;
        let position = values::model_key_position(node, keys, self.source)?;
        let shape = table::UNLISTED_ECMA.get(position)?;
        let mut found = self.bound(node, sdk, shape, None);
        found.operation = resolve::unlisted_function(name, module);
        Some(found)
    }

    /// A method `path` on a receiver that holds one of `held` ([`receiver::method_on`]).
    fn client_method(&self, node: Node<'t>, held: &[Held], path: &str) -> Option<Recognized> {
        let call = receiver::method_on(held, path)?;
        let mut found = self.bound(node, call.sdk, call.shape, call.provider);
        found.library = call.library;
        found.operation = call.operation;
        Some(found)
    }

    /// A recognized call of `sdk`. The provider is the SDK's own (or, for the Vercel AI SDK, the
    /// one the model value names) unless `provider` overrides it.
    fn bound(
        &self,
        node: Node<'t>,
        sdk: &'static Sdk,
        shape: &'static Shape,
        provider: Option<Fact<String>>,
    ) -> Recognized {
        self.bound_with(
            node,
            sdk,
            shape.model.keys,
            shape.model.position,
            resolve::operation(shape),
            provider,
        )
    }

    /// A recognized call of `sdk` whose model sits at `position` under one of `keys`, with
    /// `operation` as the call's kind. The provider is the SDK's own (or, for the Vercel AI SDK,
    /// the one the model value names) unless `provider` overrides it.
    fn bound_with(
        &self,
        node: Node<'t>,
        sdk: &'static Sdk,
        keys: &[&str],
        position: Option<usize>,
        operation: Fact<Operation>,
        provider: Option<Fact<String>>,
    ) -> Recognized {
        let args = node.child_by_field_name("arguments");
        let resolved = values::model_of_call(
            args,
            keys,
            position,
            sdk,
            &self.names,
            &self.factories,
            self.source,
        );
        let provider = provider.unwrap_or_else(|| match (sdk.provider, resolved.provider) {
            (Some(p), _) => resolve::provider(p),
            (None, Some(from_call)) => from_call,
            (None, None) => resolve::provider_not_determined(
                "the call does not name the provider, and the model value does not show it",
            ),
        });
        let model = resolved.model.unwrap_or_else(resolve::no_model_named);
        values::recognized(
            node,
            self.source,
            sdk.modules[0],
            provider,
            operation,
            model,
        )
    }

    /// A call recognized by its shape alone: its client is made elsewhere. Needs a visible model.
    fn by_shape(&self, node: Node<'t>, segments: &[String]) -> Option<Recognized> {
        // Paths of two segments or more: a one-word method says too little on its own.
        let matches = (0..segments.len().saturating_sub(1)).find_map(|start| {
            let found = table::methods_named(SdkLang::Ecma, &segments[start..].join("."));
            (!found.is_empty()).then_some(found)
        })?;
        let (first_sdk, first_shape) = matches[0];
        let args = node.child_by_field_name("arguments");
        let resolved = values::model_of_call(
            args,
            first_shape.model.keys,
            first_shape.model.position,
            first_sdk,
            &self.names,
            &self.factories,
            self.source,
        );
        let model = resolved.model?;
        if !resolved.visible {
            return None;
        }
        let mut libraries: Vec<&str> = matches.iter().map(|(sdk, _)| sdk.modules[0]).collect();
        libraries.sort_unstable();
        libraries.dedup();
        let shapes: Vec<&Shape> = matches.iter().map(|(_, s)| *s).collect();
        Some(values::recognized(
            node,
            self.source,
            &libraries.join(" or "),
            resolve::client_elsewhere(),
            resolve::shared_operation(&shapes),
            model,
        ))
    }
}

/// Whether an import path names the export `name` (`default` also matches a `require` or
/// namespace binding used whole).
fn names_export(path: &[String], name: &str) -> bool {
    match path {
        [] => name == "default",
        [only] => only == name,
        _ => false,
    }
}

fn is_sdk_module(module: &str) -> bool {
    table::sdks_for(SdkLang::Ecma).any(|sdk| sdk.modules.contains(&module))
}

/// The first row whose module is `module` or a parent of it (`ai/acme`).
fn listed_sdk(module: &str) -> Option<&'static Sdk> {
    table::sdks_for(SdkLang::Ecma).find(|sdk| {
        sdk.modules
            .iter()
            .any(|m| module == *m || module.strip_prefix(m).is_some_and(|r| r.starts_with('/')))
    })
}

/// The constructor or function shape named by an import path.
fn find_shape(
    module: &str,
    path: &[String],
    shapes: impl Fn(&'static Sdk) -> &'static [Shape],
) -> Option<(&'static Sdk, &'static Shape)> {
    let joined = path.join(".");
    table::sdks_for(SdkLang::Ecma)
        .filter(|sdk| sdk.modules.contains(&module))
        .find_map(|sdk| {
            shapes(sdk)
                .iter()
                .find(|s| s.name == joined)
                .map(|s| (sdk, s))
        })
}

/// The expression a construction is stored in: `client` for `const client = new X()`,
/// `this.client` for `this.client = new X()` and for a class field `client = new X()`.
fn assigned_key(node: Node<'_>, source: &str) -> Option<String> {
    let mut value = node;
    let mut parent = value.parent()?;
    while matches!(
        parent.kind(),
        "await_expression"
            | "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
    ) || branch_of_conditional(parent, value, source)
    {
        value = parent;
        parent = value.parent()?;
    }
    let is = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|f| f.id() == value.id())
    };
    match parent.kind() {
        "variable_declarator" if is("value") => parent
            .child_by_field_name("name")
            .filter(|n| n.kind() == "identifier")
            .map(|n| text(n, source).to_string()),
        "assignment_expression" if is("right") => parent
            .child_by_field_name("left")
            .map(|l| assignment_key(l, source)),
        "public_field_definition" | "field_definition" if is("value") => parent
            .child_by_field_name("name")
            .or_else(|| parent.child_by_field_name("property"))
            .map(|n| format!("this.{}", text(n, source))),
        _ => None,
    }
}

/// The key of an assignment's left side, spelled as [`chain`] spells a receiver, so
/// `clients["main"] = ...` and `clients.main` are one key.
fn assignment_key(left: Node<'_>, source: &str) -> String {
    let (base, segments) = chain(left, source);
    let mut key = match base {
        Base::Name(name) => name,
        Base::This => "this".to_string(),
        Base::Inline(_) => return text(left, source).split_whitespace().collect(),
    };
    for segment in segments {
        key.push('.');
        key.push_str(&segment);
    }
    key
}

/// Whether `value` is one of the result branches of a ternary expression or a logical fallback
/// (`??`, `||`, `&&`), which a variable declaration or assignment can take as its value.
fn branch_of_conditional(parent: Node<'_>, value: Node<'_>, source: &str) -> bool {
    let is_field = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|f| f.id() == value.id())
    };
    match parent.kind() {
        "ternary_expression" => is_field("consequence") || is_field("alternative"),
        "binary_expression" => {
            let operator = parent
                .child_by_field_name("operator")
                .map(|o| text(o, source))
                .unwrap_or_default();
            matches!(operator, "??" | "||" | "&&") && (is_field("left") || is_field("right"))
        }
        _ => false,
    }
}

/// The branch of each conditional expression or logical fallback that `node` is not, along the
/// walk from the construction to the variable it is stored in.
fn conditional_siblings<'t>(node: Node<'t>, source: &str) -> Vec<Node<'t>> {
    let mut siblings = Vec::new();
    let mut value = node;
    let mut parent = value.parent();
    while let Some(p) = parent {
        if branch_of_conditional(p, value, source) {
            if let Some(sibling) = sibling_branch(p, value) {
                siblings.push(sibling);
            }
        } else if !matches!(
            p.kind(),
            "await_expression"
                | "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
        ) {
            break;
        }
        value = p;
        parent = value.parent();
    }
    siblings
}

/// The other result branch of a ternary expression or a logical fallback.
fn sibling_branch<'t>(parent: Node<'t>, value: Node<'t>) -> Option<Node<'t>> {
    let is = |field: &str| {
        parent
            .child_by_field_name(field)
            .is_some_and(|f| f.id() == value.id())
    };
    match parent.kind() {
        "ternary_expression" if is("consequence") => parent.child_by_field_name("alternative"),
        "ternary_expression" if is("alternative") => parent.child_by_field_name("consequence"),
        "binary_expression" if is("left") => parent.child_by_field_name("right"),
        "binary_expression" if is("right") => parent.child_by_field_name("left"),
        _ => None,
    }
}

/// Where a stored construction is visible: a `this.` field in its class, a variable declared in
/// a function in that function, anything else in the whole file. A plain assignment
/// (`client = new Anthropic()`) takes the range of the nearest enclosing function that declares
/// the name, since it writes that variable, and the whole file when no function does.
fn visible_range(node: Node<'_>, key: &str, source: &str) -> std::ops::Range<usize> {
    let class_kinds = ["class_declaration", "class", "abstract_class_declaration"];
    let mut declared = false;
    let mut current = node.parent();
    while let Some(n) = current {
        if key.starts_with("this.") && class_kinds.contains(&n.kind()) {
            return n.byte_range();
        }
        if n.kind() == "variable_declarator" {
            declared = true;
        }
        let function = crate::extract::ecma_walk::is_function_like(n);
        if function && (declared || function_declares(n, key, source)) {
            return n.byte_range();
        }
        current = n.parent();
    }
    EVERYWHERE
}

/// Whether `module` is one a table row lists, or is inside the npm scope of one (`@anthropic-ai/`).
fn from_listed_sdk(module: &str) -> bool {
    !listed_rows(module).is_empty()
}

/// The rows an unlisted class of `module` is read against: the rows that list `module` itself,
/// or, when none does, every row in its npm scope.
fn listed_rows(module: &str) -> Vec<&'static Sdk> {
    let own: Vec<&'static Sdk> = table::sdks_for(SdkLang::Ecma)
        .filter(|sdk| sdk.modules.contains(&module))
        .collect();
    if !own.is_empty() {
        return own;
    }
    let Some((scope, _)) = module.split_once('/').filter(|_| module.starts_with('@')) else {
        return Vec::new();
    };
    table::sdks_for(SdkLang::Ecma)
        .filter(|sdk| {
            sdk.modules
                .iter()
                .any(|m| m.split_once('/').is_some_and(|(s, _)| s == scope))
        })
        .collect()
}

/// Whether `function` declares the variable `name` itself ([`declared_names`]).
pub(super) fn function_declares(function: Node<'_>, name: &str, source: &str) -> bool {
    !name.contains('.') && each_declared(function, source, &mut |declared| declared == name)
}

/// The variables `function` declares itself: its parameters, and each `let`, `const`, `var`, loop
/// variable, `catch` parameter, function and class in its body, outside the functions nested in
/// it. A name a pattern binds (`{ payload }`) counts.
pub(super) fn declared_names(function: Node<'_>, source: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    each_declared(function, source, &mut |declared| {
        names.insert(declared.to_string());
        false
    });
    names
}

/// Hand each variable `function` declares itself to `found`, until it says to stop.
fn each_declared(function: Node<'_>, source: &str, found: &mut dyn FnMut(&str) -> bool) -> bool {
    fn walk(node: Node<'_>, source: &str, found: &mut dyn FnMut(&str) -> bool) -> bool {
        named_children(node).into_iter().any(|child| {
            if crate::extract::ecma_walk::is_function_like(child) {
                return child.kind().ends_with("function_declaration")
                    && child
                        .child_by_field_name("name")
                        .is_some_and(|n| found(text(n, source)));
            }
            (declares(child) && found(text(child, source))) || walk(child, source, found)
        })
    }
    let params = function
        .child_by_field_name("parameters")
        .or_else(|| function.child_by_field_name("parameter"));
    let in_params = params.is_some_and(|p| {
        descendants(p)
            .into_iter()
            .any(|n| (declares(n) || n.id() == p.id()) && found(text(n, source)))
    });
    in_params
        || function
            .child_by_field_name("body")
            .is_some_and(|body| walk(body, source, found))
}

/// Whether `node` is a name where it is bound: in a declarator, a parameter, a pattern, a
/// `catch` or the head of a `for (const name of ..)` loop.
fn declares(node: Node<'_>) -> bool {
    let loop_variable = || {
        node.parent().is_some_and(|p| {
            p.kind() == "for_in_statement"
                && p.child_by_field_name("kind").is_some()
                && p.child_by_field_name("left")
                    .is_some_and(|l| l.id() == node.id())
        })
    };
    matches!(
        node.kind(),
        "identifier" | "shorthand_property_identifier_pattern"
    ) && (crate::extract::ecma_walk::is_binding_position(node) || loop_variable())
}

impl Imports {
    /// The imports of a parsed file, read the way [`calls`] reads them: named, default and
    /// namespace imports and `require` or `import()` bindings. The plain HTTP reader (#723) uses
    /// it to tell an SDK construction and an HTTP client import.
    pub(super) fn of_tree(tree: &tree_sitter::Tree, source: &str) -> Self {
        let mut imports = Imports::default();
        for (local, binding) in import_bindings(tree, source) {
            let module = normalize_specifier(&binding.specifier);
            imports.0.insert(local, (module, vec![binding.origin]));
        }
        for (local, specifier) in namespace_imports(tree, source) {
            imports
                .0
                .insert(local, (normalize_specifier(&specifier), Vec::new()));
        }
        for node in descendants(tree.root_node()) {
            if node.kind() == "variable_declarator" {
                imports.add_require(node, source);
            }
        }
        imports
    }
}
