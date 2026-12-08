//! Python: model calls read from the syntax tree.
//!
//! One pass collects what the file binds (imports, module-level names and the SDK clients it
//! constructs); a second pass matches every call against the table ([`super::table`]). The
//! model id is resolved by [`super::python_values`].

use std::collections::HashMap;

use tree_sitter::Node;

use super::python_values::{self as values, Names};
use super::python_writes::declared_global;
use super::receiver::{self, ClientBinding};
use super::resolve;
use super::scoped::{Scoped, EVERYWHERE};
use super::table::{self, Client, Sdk, SdkLang, Shape};
use super::Recognized;
use crate::ai_app::inventory::{Fact, Reason};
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
    };
    for node in &nodes {
        if node.kind() == "call" {
            file.bind_construction(*node);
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
pub(super) struct Imports(HashMap<String, String>);

impl Imports {
    pub(super) fn get(&self, local: &str) -> Option<&str> {
        self.0.get(local).map(String::as_str)
    }

    fn add(&mut self, node: Node<'_>, source: &str) {
        match node.kind() {
            "import_statement" => {
                for name in named_children(node) {
                    match name.kind() {
                        // `import a.b.c` binds `a`, which names the module `a`.
                        "dotted_name" => {
                            let full = text(name, source);
                            let first = full.split('.').next().unwrap_or(full).trim();
                            self.0.insert(first.to_string(), first.to_string());
                        }
                        "aliased_import" => {
                            if let (Some(module), Some(alias)) = (
                                name.child_by_field_name("name"),
                                name.child_by_field_name("alias"),
                            ) {
                                self.0.insert(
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
                    self.0.insert(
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
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}

/// The base of a callee chain.
enum Base<'t> {
    /// A name: an import, a client variable, `self`, anything.
    Name(String),
    /// An inline call: `OpenAI().chat...`.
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
    /// Clients by the expression they are stored in (`client`, `self.client`). `None` marks a
    /// construction of an imported class that is not an SDK client.
    clients: Scoped<Option<ClientBinding>>,
}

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
        let binding = match self.named(call) {
            Some(Named::Client(sdk, client)) => Some(ClientBinding {
                sdk,
                client,
                base_url: values::has_keyword(call, "base_url", self.source),
            }),
            // Something imported that is not an SDK client: its methods are known not to be
            // model calls. A local function's result stays open to the shape rule.
            _ if self.calls_import(call) => None,
            _ => return,
        };
        let visible = visible_range(call, &key, self.source);
        self.clients.insert(key, visible, binding);
    }

    /// Whether the callee of `call` is an imported name that is known not to be an SDK client.
    /// A name imported from one of the table's modules is not known: the next cloud class the
    /// SDK adds stays open to the shape rule instead of being dropped.
    fn calls_import(&self, call: Node<'_>) -> bool {
        call.child_by_field_name("function").is_some_and(|callee| {
            let (base, segments) = chain(callee, self.source);
            self.qualify(&base, &segments)
                .is_some_and(|path| !is_sdk_path(&path))
        })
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
                if inline.kind() != "call" {
                    return None;
                }
                return match self.named(*inline)? {
                    Named::Client(sdk, client) => self.client_method(
                        call,
                        &[Some(ClientBinding {
                            sdk,
                            client,
                            base_url: values::has_keyword(*inline, "base_url", self.source),
                        })],
                        &segments.join("."),
                    ),
                    Named::Call(..) => None,
                };
            }
        };
        for split in (0..=segments.len()).rev() {
            let mut key = receiver.clone();
            for segment in &segments[..split] {
                key.push('.');
                key.push_str(segment);
            }
            let bindings = self.clients.get(&key, call.start_byte());
            if !bindings.is_empty() {
                return self.client_method(call, &bindings, &segments[split..].join("."));
            }
        }
        if self.imports.get(&receiver).is_some_and(is_sdk_path) {
            return None;
        }
        self.by_shape(call, &segments)
    }

    /// A method `path` on a receiver that holds one of `bindings` ([`receiver::method_on`]).
    fn client_method(
        &self,
        call: Node<'t>,
        bindings: &[Option<ClientBinding>],
        path: &str,
    ) -> Option<Recognized> {
        let found = receiver::method_on(bindings, path)?;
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
        let resolved = values::model_of_call(call, shape.model, &self.names, self.source);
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
            resolve::operation(shape),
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
        let resolved = values::model_of_call(call, matches[0].1.model, &self.names, self.source);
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

/// Whether a dotted import path is inside one of the table's Python modules.
fn is_sdk_path(path: &str) -> bool {
    table::sdks_for(SdkLang::Python).any(|sdk| {
        sdk.modules
            .iter()
            .any(|m| path == *m || path.starts_with(&format!("{m}.")))
    })
}

/// Where a stored construction is visible: a `self.` attribute in its class, a name assigned in
/// a function in that function, a module-level name in the whole file. A name the function
/// declares `global` is the module's variable, so it is visible in the whole file.
fn visible_range(node: Node<'_>, key: &str, source: &str) -> std::ops::Range<usize> {
    let mut current = node.parent();
    while let Some(n) = current {
        let scope = if key.starts_with("self.") {
            n.kind() == "class_definition"
        } else {
            n.kind() == "function_definition"
        };
        if scope {
            let global = n
                .child_by_field_name("body")
                .is_some_and(|body| declared_global(body, source).iter().any(|g| g == key));
            return if global { EVERYWHERE } else { n.byte_range() };
        }
        current = n.parent();
    }
    EVERYWHERE
}
