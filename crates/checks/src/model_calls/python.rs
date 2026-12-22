//! Python: model calls read from the syntax tree.
//!
//! One pass collects what the file binds (imports, module-level names and the SDK clients it
//! constructs); a second pass matches every call against the table ([`super::table`]). The
//! model id is resolved by [`super::python_values`].

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::python_values::{self as values, Names};
use super::python_writes::{binds_name, declared_global, declared_nonlocal};
use super::receiver::{self, ClientBinding, Held, UnlistedClass};
use super::resolve;
use super::scoped::{Scoped, EVERYWHERE};
use super::table::{self, Client, Sdk, SdkLang, Shape};
use super::Recognized;
use crate::ai_app::inventory::{Fact, Operation, Reason};
use crate::extract::ecma_walk::{descendants, named_children, text};

/// Every model call in one Python file.
pub(super) fn calls(source: &str) -> Result<Vec<Recognized>, Reason> {
    if !table::hints(SdkLang::Python)
        .iter()
        .any(|hint| source.contains(hint))
    {
        return Ok(Vec::new());
    }
    let tree = crate::extract::python::parse(source).ok_or_else(resolve::too_nested)?;
    let root = tree.root_node();
    let nodes = descendants(root);
    let mut imports = Imports::default();
    for node in &nodes {
        imports.add(*node, source);
    }
    let names = Names::read(root, source, &imports);
    let mut file = File {
        source,
        imports,
        names,
        clients: Scoped::default(),
        functions: local_functions(&nodes, source),
    };
    for node in &nodes {
        if node.kind() == "call" {
            file.bind_construction(*node);
        }
    }
    // A second pass, once every construction is stored: a client a same-file function returns
    // may be held in a variable inside that function (#998).
    for node in &nodes {
        if node.kind() == "call" {
            file.bind_returned(*node);
        }
    }
    Ok(nodes
        .iter()
        .filter(|n| n.kind() == "call")
        .filter_map(|n| file.recognize(*n))
        .collect())
}

/// The file's imports by local name, each as the dotted path it stands for: `from openai import
/// OpenAI` binds `OpenAI` to `openai.OpenAI`; `import google.generativeai as genai` binds
/// `genai` to `google.generativeai`. A relative import keeps its dots (`.settings.MODEL`).
#[derive(Debug, Default)]
pub(super) struct Imports {
    names: HashMap<String, String>,
    /// The modules a plain `import a.b.c` imports whole, with each module above it (`a`, `a.b`,
    /// `a.b.c`): the file shows they are modules, not attributes, so a function called through
    /// the full path (`a.b.c.f(...)`) is a function of `a.b.c` (#1025).
    whole: HashSet<String>,
}

impl Imports {
    pub(super) fn get(&self, local: &str) -> Option<&str> {
        self.names.get(local).map(String::as_str)
    }

    fn add(&mut self, node: Node<'_>, source: &str) {
        match node.kind() {
            "import_statement" => {
                for name in named_children(node) {
                    match name.kind() {
                        // `import a.b.c` binds `a`, which names the module `a`.
                        "dotted_name" => {
                            let full = compact(text(name, source));
                            let first = full.split('.').next().unwrap_or(&full).to_string();
                            let mut module = String::new();
                            for part in full.split('.') {
                                if !module.is_empty() {
                                    module.push('.');
                                }
                                module.push_str(part);
                                self.whole.insert(module.clone());
                            }
                            self.names.insert(first.clone(), first);
                        }
                        "aliased_import" => {
                            if let (Some(module), Some(alias)) = (
                                name.child_by_field_name("name"),
                                name.child_by_field_name("alias"),
                            ) {
                                self.names.insert(
                                    text(alias, source).to_string(),
                                    compact(text(module, source)),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            "import_from_statement" => {
                let Some(module) = node.child_by_field_name("module_name") else {
                    return;
                };
                let module = compact(text(module, source));
                let mut cursor = node.walk();
                for name in node.children_by_field_name("name", &mut cursor) {
                    let (imported, local) = match name.kind() {
                        "dotted_name" => (name, name),
                        "aliased_import" => match (
                            name.child_by_field_name("name"),
                            name.child_by_field_name("alias"),
                        ) {
                            (Some(n), Some(a)) => (n, a),
                            _ => continue,
                        },
                        _ => continue,
                    };
                    let joiner = if module.ends_with('.') { "" } else { "." };
                    self.names.insert(
                        text(local, source).to_string(),
                        format!("{module}{joiner}{}", compact(text(imported, source))),
                    );
                }
            }
            _ => {}
        }
    }

    /// Every imported local name with the dotted path it stands for.
    pub(super) fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.names.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Whether the file imports `module` whole (`import a.b.c` imports `a`, `a.b` and `a.b.c`).
    fn imports_whole(&self, module: &str) -> bool {
        self.whole.contains(module)
    }
}

fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}

/// The base of a callee chain.
enum Base<'t> {
    /// A name: an import, a client variable, `self`, anything.
    Name(String),
    /// Anything else: an inline call (`OpenAI().chat...`), a subscript (`clients[name].chat...`),
    /// a fallback.
    Inline(Node<'t>),
}

/// The attributes the OpenAI and Anthropic Python SDKs put between a resource and its method to
/// return the raw or the streamed HTTP response of the same call.
const RESPONSE_WRAPPERS: &[&str] = &["with_raw_response", "with_streaming_response"];

/// A callee as its base and the attribute names after it, without [`RESPONSE_WRAPPERS`].
fn chain<'t>(node: Node<'t>, source: &str) -> (Base<'t>, Vec<String>) {
    let node = values::unwrap(node);
    match node.kind() {
        "identifier" => (Base::Name(text(node, source).to_string()), Vec::new()),
        "attribute" => {
            let (Some(object), Some(attribute)) = (
                node.child_by_field_name("object"),
                node.child_by_field_name("attribute"),
            ) else {
                return (Base::Inline(node), Vec::new());
            };
            let (base, mut segments) = chain(object, source);
            let attribute = text(attribute, source);
            // `client.chat.completions.with_raw_response.create(...)`: the wrapper returns the
            // same call's raw or streamed response, so the method path is read without it.
            if !RESPONSE_WRAPPERS.contains(&attribute) {
                segments.push(attribute.to_string());
            }
            (base, segments)
        }
        _ => (Base::Inline(node), Vec::new()),
    }
}

/// What a dotted path names in the table.
enum Named {
    Client(&'static Sdk, &'static Client),
    Call(&'static Sdk, &'static Shape),
}

struct File<'s, 't> {
    source: &'s str,
    imports: Imports,
    names: Names<'t>,
    /// Clients by the expression they are stored in (`client`, `self.client`): a listed client,
    /// an unlisted class of a listed SDK, or an imported class that is not an SDK's.
    clients: Scoped<Held>,
    /// The functions the file defines with `def`, by name. A name defined more than once has
    /// every definition.
    functions: HashMap<String, Vec<Node<'t>>>,
}

/// How many same-file functions a returned client is followed through before the extractor
/// stops.
const MAX_RETURN_HOPS: usize = 4;

impl<'s, 't> File<'s, 't> {
    fn qualify(&self, base: &Base<'_>, segments: &[String]) -> Option<String> {
        let Base::Name(name) = base else {
            return None;
        };
        let mut full = self.imports.get(name)?.to_string();
        for segment in segments {
            full.push('.');
            full.push_str(segment);
        }
        Some(full)
    }

    /// What the callee of `call` names in the table, through the imports.
    fn named(&self, call: Node<'_>) -> Option<Named> {
        let callee = call.child_by_field_name("function")?;
        let (base, segments) = chain(callee, self.source);
        let path = self.qualify(&base, &segments)?;
        table::sdks_for(SdkLang::Python).find_map(|sdk| {
            let rest = sdk
                .modules
                .iter()
                .find_map(|m| path.strip_prefix(m).and_then(|r| r.strip_prefix('.')))?;
            if let Some(client) = sdk.clients.iter().find(|c| c.name == rest) {
                return Some(Named::Client(sdk, client));
            }
            let module_methods: &[Shape] = if sdk.module_client { sdk.methods } else { &[] };
            sdk.constructors
                .iter()
                .chain(sdk.functions)
                .chain(module_methods)
                .find(|s| s.name == rest)
                .map(|s| Named::Call(sdk, s))
        })
    }

    fn bind_construction(&mut self, call: Node<'t>) {
        let Some(key) = values::assigned_key(call, self.source) else {
            return;
        };
        // A local function's result is not stored: it stays open to the shape rule.
        let Some(held) = self.held_of(call) else {
            return;
        };
        let other_branch = values::conditional_siblings(call)
            .into_iter()
            .any(|sibling| {
                let sibling = values::unwrap(sibling);
                sibling.kind() != "none" && self.held_of(sibling).is_none()
            });
        let visible = visible_range(call, &key, self.source);
        self.clients.insert(key.clone(), visible.clone(), held);
        if other_branch {
            self.clients.insert(key, visible, Held::Unknown);
        }
    }

    /// What a call of an imported name makes: a listed client; a name from one of the table's
    /// modules that the table does not list, read against that module's rows so the next cloud
    /// class an SDK adds is not dropped (#872); or something imported that is not an SDK client,
    /// whose methods are known not to be model calls. `None` for a constructor or function the
    /// table lists (its call is the call site) and for a name the file does not import.
    fn held_of(&self, call: Node<'_>) -> Option<Held> {
        match self.named(call) {
            Some(Named::Client(sdk, client)) => {
                return Some(Held::Client(ClientBinding {
                    sdk,
                    client,
                    base_url: values::has_keyword(call, "base_url", self.source),
                }))
            }
            Some(Named::Call(..)) => return None,
            None => {}
        }
        let callee = call.child_by_field_name("function")?;
        let (base, segments) = chain(callee, self.source);
        let path = self.qualify(&base, &segments)?;
        let rows = sdk_rows(&path);
        if rows.is_empty() {
            // A capitalised name is a class: its object's methods are known not to be model
            // calls (#872). A lowercase name is a function whose return the file does not show
            // (the EM ruling on #998's design note).
            let name = path.rsplit('.').next().unwrap_or_default();
            if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                return Some(Held::Other);
            }
            return Some(Held::Unknown);
        }
        let (module, class) = path.rsplit_once('.').unwrap_or((path.as_str(), ""));
        Some(Held::Unlisted(UnlistedClass {
            class: class.to_string(),
            module: module.to_string(),
            rows,
        }))
    }

    /// Record the client a call of a same-file function returns (`c = make_client()`), when it
    /// returns one (#998).
    fn bind_returned(&mut self, call: Node<'t>) {
        let Some(key) = values::assigned_key(call, self.source) else {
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
    /// each `return` read as a construction ([`File::held_of`]), a call of another same-file
    /// function, or a name holding a stored client at that point. A return the file does not
    /// settle is an object that is not an SDK's ([`Held::Other`]), so the provider is not
    /// determined; `None` is no object and is skipped. Empty when the callee is imported (not
    /// followed), defined more than once or not at all, or returns no SDK client.
    fn returned(&self, call: Node<'_>, hops: usize) -> Vec<Held> {
        if hops >= MAX_RETURN_HOPS || call.kind() != "call" {
            return Vec::new();
        }
        let Some(callee) = call.child_by_field_name("function").map(values::unwrap) else {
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
            let value = values::unwrap(value);
            match value.kind() {
                "none" => {}
                "call" => {
                    let mut inner = self.held_of(value).into_iter().collect::<Vec<_>>();
                    if inner.is_empty() {
                        inner = self.returned(value, hops + 1);
                    }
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
        if held
            .iter()
            .all(|h| matches!(h, Held::Other | Held::Unknown))
        {
            return Vec::new();
        }
        held
    }

    fn recognize(&self, call: Node<'t>) -> Option<Recognized> {
        match self.named(call) {
            Some(Named::Call(sdk, shape)) => return Some(self.bound(call, sdk, shape, None)),
            Some(Named::Client(..)) => return None,
            None => {}
        }
        let callee = call.child_by_field_name("function")?;
        let (base, segments) = chain(callee, self.source);
        let receiver = match &base {
            Base::Name(name) => name.clone(),
            Base::Inline(inline) => {
                let held: Vec<Held> = match inline.kind() {
                    "call" => match self.held_of(*inline) {
                        Some(h) => vec![h],
                        None => self.returned(*inline, 0),
                    },
                    _ => Vec::new(),
                };
                // A receiver the file does not settle (a same-file function that returns
                // something else, a subscript, a fallback) is read by the call's shape, as when
                // it is stored first (#1061).
                if held.is_empty() {
                    return self.by_shape(call, &segments);
                }
                let path = segments.join(".");
                return match self.client_method(call, &held, &path) {
                    None if receiver::only_unlisted(&held) => self
                        .by_shape(call, &segments)
                        .or_else(|| self.unlisted_method(call, &held, &path)),
                    None => self.unlisted_method(call, &held, &path),
                    found => found,
                };
            }
        };
        // Unlisted classes alone whose rows lack the method, kept for the fail-closed rule once
        // the shape rule has had its turn.
        let mut unlisted_only: Option<(Vec<Held>, String)> = None;
        for split in (0..=segments.len()).rev() {
            let mut key = receiver.clone();
            for segment in &segments[..split] {
                key.push('.');
                key.push_str(segment);
            }
            let bindings = self.clients.get(&key, call.start_byte());
            if bindings.is_empty() {
                continue;
            }
            // A method the table does not list that names a model is still an entry (#998).
            // Unlisted classes alone whose rows lack the method say nothing yet: the call stays
            // open to the shape rule, as before #872.
            let path = segments[split..].join(".");
            let found = self.client_method(call, &bindings, &path);
            if found.is_some() {
                return found;
            }
            if !receiver::only_unlisted(&bindings) {
                return self.unlisted_method(call, &bindings, &path);
            }
            unlisted_only.get_or_insert((bindings, path));
        }
        if let Some(path) = self.imports.get(&receiver) {
            if is_sdk_path(path) {
                return self
                    .module_unlisted_method(call, path, &segments)
                    .or_else(|| self.unlisted_constructor(call, path, &segments))
                    .or_else(|| self.unlisted_function(call, path, &segments));
            }
            // An import above a listed module (`import google.genai` binds `google`): the whole
            // path decides (#1025, review round 1 of PR 1034).
            if let Some(found) = self
                .unlisted_constructor(call, path, &segments)
                .or_else(|| self.unlisted_function(call, path, &segments))
            {
                return Some(found);
            }
        }
        self.by_shape(call, &segments).or_else(|| {
            let (held, path) = unlisted_only?;
            self.unlisted_method(call, &held, &path)
        })
    }

    /// A method the table does not list on a receiver that may hold an SDK client, when the
    /// call passes the keyword `model` ([`receiver::unlisted_method`], #998).
    fn unlisted_method(&self, call: Node<'t>, held: &[Held], path: &str) -> Option<Recognized> {
        if !values::has_keyword(call, "model", self.source) {
            return None;
        }
        let found = receiver::unlisted_method(held, path)?;
        let mut site = self.bound(call, found.sdk, &table::UNLISTED_PYTHON, found.provider);
        site.library = found.library;
        site.operation = found.operation;
        Some(site)
    }

    /// A method the table does not list on a module that is itself a client
    /// (`openai.acme.run(model=...)`, #998), when the call passes the keyword `model`. A name
    /// that starts with a capital is a class of the module, not a method, so it is not one.
    fn module_unlisted_method(
        &self,
        call: Node<'t>,
        module: &str,
        segments: &[String],
    ) -> Option<Recognized> {
        let sdk = table::sdks_for(SdkLang::Python)
            .find(|sdk| sdk.module_client && sdk.modules.contains(&module))?;
        let last = segments.last()?;
        if last.starts_with(|c: char| c.is_ascii_uppercase())
            || !values::has_keyword(call, "model", self.source)
        {
            return None;
        }
        let mut site = self.bound(call, sdk, &table::UNLISTED_PYTHON, None);
        site.operation = resolve::unlisted_method(&segments.join("."));
        Some(site)
    }

    /// The module and name an unlisted call names, when it follows a module the file shows is
    /// one: the import itself or the module it comes from (`f(...)`, `genai.f(...)`), a module a
    /// row lists (`import google.genai`, then `google.genai.f(...)`) or a module imported whole
    /// (`import mistralai.acme`, then `mistralai.acme.f(...)`). A method of something a module
    /// exports (`mistralai.chat.complete(...)`) is not one (#1025, #1065).
    fn unlisted_target(&self, import: &str, segments: &[String]) -> Option<(String, String)> {
        let mut path = import.to_string();
        for segment in segments {
            path.push('.');
            path.push_str(segment);
        }
        let (module, name) = path.rsplit_once('.')?;
        let shown_module =
            segments.len() <= 1 || is_listed_module(module) || self.imports.imports_whole(module);
        if !shown_module {
            return None;
        }
        Some((module.to_string(), name.to_string()))
    }

    /// A function the table does not list, imported from a listed SDK module or a module inside
    /// it (`from google.genai import x`, `genai.x(...)`), when the call passes the keyword
    /// `model` (#1025). It is an entry with the operation not determined, as an unlisted method
    /// on a client is (#998). A name that starts with a capital is a class, read as #872 says,
    /// not a function.
    fn unlisted_function(
        &self,
        call: Node<'t>,
        import: &str,
        segments: &[String],
    ) -> Option<Recognized> {
        let (module, name) = self.unlisted_target(import, segments)?;
        if name.starts_with(|c: char| c.is_ascii_uppercase())
            || !values::has_keyword(call, "model", self.source)
        {
            return None;
        }
        let sdk = sdk_rows(&module).into_iter().next()?;
        let mut site = self.bound(call, sdk, &table::UNLISTED_PYTHON, None);
        site.operation = resolve::unlisted_function(&name, &module);
        Some(site)
    }

    /// A class the table does not list, imported from a listed SDK module or a module inside it
    /// (`from langchain_openai import ChatAcmeNext`), when the call passes one of the model keys
    /// its row's listed constructors read (#1065). It is an entry with the operation and the
    /// provider not determined, beside the #872 storing of the class.
    fn unlisted_constructor(
        &self,
        call: Node<'t>,
        import: &str,
        segments: &[String],
    ) -> Option<Recognized> {
        let (module, name) = self.unlisted_target(import, segments)?;
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            return None;
        }
        let sdk = sdk_rows(&module).into_iter().next()?;
        let keys = table::unlisted_class_model_keys(sdk);
        if !keys
            .iter()
            .any(|key| values::has_keyword(call, key, self.source))
        {
            return None;
        }
        let operation = resolve::unlisted_constructor(&name, &module);
        let provider = resolve::unlisted_constructor_provider(&name, &module);
        let mut site = self.bound_with(call, sdk, &keys, None, operation, Some(provider));
        site.library = module;
        Some(site)
    }

    /// A method `path` on a receiver that holds one of `held` ([`receiver::method_on`]).
    fn client_method(&self, call: Node<'t>, held: &[Held], path: &str) -> Option<Recognized> {
        let found = receiver::method_on(held, path)?;
        let mut site = self.bound(call, found.sdk, found.shape, found.provider);
        site.library = found.library;
        site.operation = found.operation;
        Some(site)
    }

    fn bound(
        &self,
        call: Node<'t>,
        sdk: &'static Sdk,
        shape: &'static Shape,
        provider: Option<Fact<String>>,
    ) -> Recognized {
        self.bound_with(
            call,
            sdk,
            shape.model.keys,
            shape.model.position,
            resolve::operation(shape),
            provider,
        )
    }

    /// A recognized call of `sdk` whose model sits at `position` under one of `keys`, with
    /// `operation` as the call's kind.
    fn bound_with(
        &self,
        call: Node<'t>,
        sdk: &'static Sdk,
        keys: &[&str],
        position: Option<usize>,
        operation: Fact<Operation>,
        provider: Option<Fact<String>>,
    ) -> Recognized {
        let resolved = values::model_of_call(call, keys, position, &self.names, self.source);
        let provider = provider.unwrap_or_else(|| match sdk.provider {
            Some(p) => resolve::provider(p),
            None => values::named_provider(call, resolved.model.as_ref(), self.source),
        });
        let model = resolved.model.unwrap_or_else(resolve::no_model_named);
        values::recognized(
            call,
            self.source,
            sdk.modules[0],
            provider,
            operation,
            model,
        )
    }

    /// A call recognized by its shape alone: its client is made elsewhere. Needs a visible model.
    fn by_shape(&self, call: Node<'t>, segments: &[String]) -> Option<Recognized> {
        // Paths of two segments or more: a one-word method says too little on its own.
        let matches = (0..segments.len().saturating_sub(1)).find_map(|start| {
            let found = table::methods_named(SdkLang::Python, &segments[start..].join("."));
            (!found.is_empty()).then_some(found)
        })?;
        let resolved = values::model_of_call(
            call,
            matches[0].1.model.keys,
            matches[0].1.model.position,
            &self.names,
            self.source,
        );
        if !resolved.visible {
            return None;
        }
        let model = resolved.model?;
        let mut libraries: Vec<&str> = matches.iter().map(|(sdk, _)| sdk.modules[0]).collect();
        libraries.sort_unstable();
        libraries.dedup();
        let shapes: Vec<&Shape> = matches.iter().map(|(_, s)| *s).collect();
        Some(values::recognized(
            call,
            self.source,
            &libraries.join(" or "),
            resolve::client_elsewhere(),
            resolve::shared_operation(&shapes),
            model,
        ))
    }
}

/// The functions `nodes` define with `def`, by name.
fn local_functions<'t>(nodes: &[Node<'t>], source: &str) -> HashMap<String, Vec<Node<'t>>> {
    let mut out: HashMap<String, Vec<Node<'t>>> = HashMap::new();
    for node in nodes.iter().filter(|n| n.kind() == "function_definition") {
        if let Some(name) = node.child_by_field_name("name") {
            out.entry(text(name, source).to_string())
                .or_default()
                .push(*node);
        }
    }
    out
}

/// The value of each `return` in a function's body, outside the functions, lambdas and classes
/// nested in it.
fn returned_values(function: Node<'_>) -> Vec<Node<'_>> {
    fn walk<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
        for child in named_children(node) {
            match child.kind() {
                "function_definition" | "lambda" | "class_definition" => {}
                "return_statement" => out.extend(named_children(child).into_iter().next()),
                _ => walk(child, out),
            }
        }
    }
    let mut out = Vec::new();
    if let Some(body) = function.child_by_field_name("body") {
        walk(body, &mut out);
    }
    out
}

/// Whether `module` is exactly one of the table's Python modules.
fn is_listed_module(module: &str) -> bool {
    table::sdks_for(SdkLang::Python).any(|sdk| sdk.modules.contains(&module))
}

/// Whether a dotted import path is inside one of the table's Python modules.
fn is_sdk_path(path: &str) -> bool {
    !sdk_rows(path).is_empty()
}

/// The table rows whose module holds the dotted import path.
fn sdk_rows(path: &str) -> Vec<&'static Sdk> {
    table::sdks_for(SdkLang::Python)
        .filter(|sdk| {
            sdk.modules
                .iter()
                .any(|m| path == *m || path.starts_with(&format!("{m}.")))
        })
        .collect()
}

/// Where a stored construction is visible: a `self.` attribute in its class, a name assigned in
/// a function in that function, a module-level name in the whole file. A name the function
/// declares `global` is the module's variable, so it is visible in the whole file. A name it
/// declares `nonlocal` is the variable of the nearest enclosing function that binds it (#872),
/// so it is visible in that function.
fn visible_range(node: Node<'_>, key: &str, source: &str) -> std::ops::Range<usize> {
    let mut current = node.parent();
    let mut nonlocal = false;
    while let Some(n) = current {
        current = n.parent();
        let scope = if key.starts_with("self.") {
            n.kind() == "class_definition"
        } else {
            n.kind() == "function_definition"
        };
        if !scope {
            continue;
        }
        let Some(body) = n.child_by_field_name("body") else {
            return n.byte_range();
        };
        let declares = |names: Vec<String>| names.iter().any(|g| g == key);
        if declares(declared_global(body, source)) {
            return EVERYWHERE;
        }
        if declares(declared_nonlocal(body, source)) {
            nonlocal = true;
            continue;
        }
        // Past a `nonlocal`, a function that neither binds the name nor declares it is skipped:
        // the name belongs to a function further out.
        if nonlocal && !binds_name(n, key, source) {
            continue;
        }
        return n.byte_range();
    }
    EVERYWHERE
}

impl Imports {
    /// The imports among `nodes`, read the way [`calls`] reads them. The plain HTTP reader (#723)
    /// uses it to tell an SDK construction and an HTTP client import.
    pub(super) fn of_nodes(nodes: &[Node<'_>], source: &str) -> Self {
        let mut imports = Imports::default();
        for node in nodes {
            imports.add(*node, source);
        }
        imports
    }
}
