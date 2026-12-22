//! The tools one model call gives a model, read over [`Syntax`] (#460).
//!
//! A tool list is read where the call passes it ([`super::tool_shapes`]): an array (or list)
//! literal, a Vercel AI SDK object keyed by tool name, or a same-file name that holds one. Each
//! element is a tool definition the code spells out (an object with a `name`, a `function`, a
//! `type`), a same-file function (Python: its name is the tool's name, or the one `@tool("...")`
//! gives it), a tool made by a call that names it (`tool(fn, { name })`, `Tool(name=...)`), or
//! a same-file class with a `name` attribute.
//!
//! What the code does not settle is never dropped: the list becomes not determined with a
//! reason. A list built at runtime (a parameter, a call's result, a name assigned twice, a list
//! used anywhere but a tool slot, which may change it, or one another file reaches, see
//! [`uses`]) reads "tools set at runtime, not enumerated"; a tool imported from another file
//! names the file; a tool whose name the code does not state says so, with its line.

mod bound;
mod elements;
mod uses;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::elsewhere;
use super::names::{callee_name, shown, shown_module, Bound, Names, Resolved};
use super::store_walk::{because, value_name};
use super::syntax::{line, text, Arg, Member, Syntax};
use super::tool_shapes::{
    ListKind, AGENT_FACTORIES, BINDERS, CONFIG_KEYS, FUNCTION_DECLARATIONS, NEUTRAL_METHODS,
    NEUTRAL_SINKS, TOOL_KEYS,
};
use super::tool_types::{self, GEMINI_TOOL_FIELDS};
use crate::ai_app::inventory::{Fact, LineRef, Operation, RepoPath, ToolKind, ToolRef, Traced};
use crate::model_calls::table::SdkLang;
use uses::Held;

/// The words every runtime-built tool list's reason starts with (#460's acceptance line).
pub const RUNTIME: &str = "tools set at runtime, not enumerated";

/// How many names deep a list or a tool is followed before the reader stops.
const MAX_HOPS: usize = 8;

/// What a node is read as, so a node read as one thing can still be read as another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ReadAs {
    Options,
    List,
    ToolSet,
}

/// What a read found: the tools, and why the list may not be whole.
#[derive(Default)]
struct Found {
    items: Vec<ToolRef>,
    reasons: BTreeSet<String>,
    /// The nodes read for this call, each with the fewest names it was reached through.
    seen: HashMap<(usize, ReadAs), usize>,
}

impl Found {
    /// Whether `node` still has to be read: it was not reached before, or only through more names.
    /// Constants that spread each other twice would otherwise be read once for every way to them,
    /// which doubles at each level. A second read gives the same tools, so none is lost.
    fn is_new(&mut self, node: Node<'_>, read_as: ReadAs, hops: usize) -> bool {
        match self.seen.get_mut(&(node.id(), read_as)) {
            Some(before) if *before <= hops => false,
            Some(before) => {
                *before = hops;
                true
            }
            None => {
                self.seen.insert((node.id(), read_as), hops);
                true
            }
        }
    }

    fn not_whole(&mut self, reason: impl Into<String>) {
        self.reasons.insert(reason.into());
    }

    fn runtime(&mut self, at: Node<'_>) {
        self.not_whole(format!("{RUNTIME} (line {})", line(at)));
    }
}

/// The tools reader of one file.
pub(super) struct ToolReader<'a, 't, S: Syntax> {
    pub path: &'a str,
    pub source: &'t str,
    pub names: &'a Names<'t>,
    pub files: &'a [(String, String)],
    pub file: RepoPath,
    by_value: HashMap<usize, usize>,
    /// The node ids of this file's model call sites.
    model_calls: HashSet<usize>,
    /// The members, elements and uses looked at so far.
    steps: Cell<usize>,
    /// Whether each name's value may change, asked once per name ([`uses`]).
    changes: RefCell<HashMap<(usize, Held), Option<String>>>,
    /// Whether every use of a name that holds a request, or a list, is one the reader follows.
    /// `None` while it is being answered, which ends a circle.
    followed: RefCell<HashMap<(usize, Held), Option<bool>>>,
    _syntax: std::marker::PhantomData<S>,
}

impl<'a, 't, S: Syntax> ToolReader<'a, 't, S> {
    pub(super) fn new(
        path: &'a str,
        source: &'t str,
        names: &'a Names<'t>,
        files: &'a [(String, String)],
        file: RepoPath,
        model_calls: HashSet<usize>,
    ) -> Self {
        let by_value = names
            .all()
            .filter_map(|(i, d)| match d.bound {
                Bound::Value(v) => Some((S::inner(v).id(), i)),
                _ => None,
            })
            .collect();
        ToolReader {
            path,
            source,
            names,
            files,
            file,
            by_value,
            model_calls,
            steps: Cell::new(0),
            changes: RefCell::new(HashMap::new()),
            followed: RefCell::new(HashMap::new()),
            _syntax: std::marker::PhantomData,
        }
    }

    /// The steps this reader took.
    pub(super) fn steps(&self) -> usize {
        self.steps.get()
    }

    pub(super) fn step(&self) {
        self.steps.set(self.steps.get().saturating_add(1));
    }

    /// The tools of the model call at `call`.
    pub(super) fn tools_at(&self, call: Node<'t>, operation: &Fact<Operation>) -> Traced<ToolRef> {
        if let Some(op) = operation.value() {
            if !matches!(op, Operation::Generation | Operation::AgentRun) {
                // An embedding, image, audio, moderation, video or OCR call takes no tools.
                return Traced::complete(Vec::new());
            }
        }
        let mut found = Found::default();
        self.request(call, &mut found);
        if self.makes_model_object(call) {
            self.bound(call, &mut found);
        }
        let reasons: Vec<String> = found.reasons.into_iter().collect();
        if reasons.is_empty() {
            Traced::complete(found.items)
        } else {
            Traced::partial(found.items, because(joined(&reasons)))
        }
    }

    // ── The call's own arguments ──────────────────────────────────────────────────────────

    fn request(&self, call: Node<'t>, found: &mut Found) {
        for (index, arg) in S::args(call, self.source).into_iter().enumerate() {
            match arg {
                Arg::Keyword(key, value) => self.option(key, value, found),
                Arg::Splat => found.not_whole(format!(
                    "the call's arguments are partly built elsewhere (line {}), so its tools are \
                     not determined",
                    line(call)
                )),
                Arg::Positional(value) if S::LANG == SdkLang::Ecma => {
                    match self.object_of(value, 0) {
                        Ok(Some(object)) => self.options(object, found, 0),
                        Ok(None) => {}
                        Err(held) if index == 0 => found.not_whole(format!(
                            "the request is {held}, which the code does not settle (line {}), so \
                             its tools are not determined",
                            line(value)
                        )),
                        Err(_) => {}
                    }
                }
                Arg::Positional(_) => {}
            }
        }
    }

    /// One request option: a tool list, a config holding one, or anything else.
    fn option(&self, key: &str, value: Node<'t>, found: &mut Found) {
        if let Some((_, kind)) = TOOL_KEYS.iter().find(|(k, _)| *k == key) {
            self.list(value, *kind, found, 0);
        } else if CONFIG_KEYS.contains(&key) {
            self.config(value, found, 0);
        }
    }

    /// The members of an options object.
    fn options(&self, object: Node<'t>, found: &mut Found, hops: usize) {
        if !found.is_new(object, ReadAs::Options, hops) {
            return;
        }
        for member in S::members(object, self.source) {
            self.step();
            match member {
                Member::Pair { key, value, .. } => self.option(key, value, found),
                Member::Spread(inner) => match self.object_of(inner, hops + 1) {
                    Ok(Some(object)) if hops < MAX_HOPS => self.options(object, found, hops + 1),
                    _ => found.not_whole(format!(
                        "the request is partly built elsewhere (line {}), so its tools are not \
                         determined",
                        line(inner)
                    )),
                },
                Member::Other(node) => found.not_whole(format!(
                    "a key of the request is computed by the code (line {}), so its tools are \
                     not determined",
                    line(node)
                )),
            }
        }
    }

    /// A Gemini config: a dictionary, an object, or a call such as
    /// `types.GenerateContentConfig(tools=[...])`.
    fn config(&self, value: Node<'t>, found: &mut Found, hops: usize) {
        let value = S::inner(value);
        if S::is_call(value) {
            for arg in S::args(value, self.source) {
                match arg {
                    Arg::Keyword(key, v) => {
                        if let Some((_, kind)) = TOOL_KEYS.iter().find(|(k, _)| *k == key) {
                            self.list(v, *kind, found, hops + 1);
                        }
                    }
                    Arg::Splat => found.not_whole(format!(
                        "the config's arguments are built elsewhere (line {}), so its tools are \
                         not determined",
                        line(value)
                    )),
                    Arg::Positional(_) => {}
                }
            }
            return;
        }
        match self.object_of(value, hops) {
            Ok(Some(object)) => {
                for member in S::members(object, self.source) {
                    match member {
                        Member::Pair { key, value, .. } => {
                            if let Some((_, kind)) = TOOL_KEYS.iter().find(|(k, _)| *k == key) {
                                self.list(value, *kind, found, hops + 1);
                            }
                        }
                        Member::Spread(_) | Member::Other(_) => found.not_whole(format!(
                            "the config is partly built elsewhere (line {}), so its tools are \
                             not determined",
                            line(object)
                        )),
                    }
                }
            }
            Ok(None) | Err(_) => found.not_whole(format!(
                "the config is built elsewhere (line {}), so its tools are not determined",
                line(value)
            )),
        }
    }

    /// The object literal (or dictionary) a value is, or a same-file name holds. `Ok(None)` for
    /// a value that is plainly not an object (a string, a number, a function); `Err(held)` for a
    /// value the code does not settle, where `held` says what holds it without quoting code
    /// ([`held_in`]).
    fn object_of(&self, value: Node<'t>, hops: usize) -> Result<Option<Node<'t>>, String> {
        let value = S::inner(value);
        if S::is_object(value) {
            return Ok(Some(value));
        }
        if S::is_identifier(value) {
            let name = text(value, self.source);
            if hops < MAX_HOPS {
                if let Resolved::One(decl) = self.names.resolve(name, value.start_byte()) {
                    if let Bound::Value(v) = self.names.decl(decl).bound {
                        if self.changed(decl, Held::Request).is_none() {
                            return self.object_of(v, hops + 1);
                        }
                    }
                }
            }
            return Err(held_in::<S>(value, self.source));
        }
        if S::is_call(value) || value.kind() == "member_expression" || value.kind() == "attribute" {
            return Err(held_in::<S>(value, self.source));
        }
        Ok(None)
    }

    // ── Tool lists ────────────────────────────────────────────────────────────────────────

    fn list(&self, value: Node<'t>, kind: ListKind, found: &mut Found, hops: usize) {
        let value = S::inner(value);
        if hops > MAX_HOPS {
            found.runtime(value);
            return;
        }
        if !found.is_new(value, ReadAs::List, hops) {
            return;
        }
        if S::is_list(value) {
            for element in S::elements(value) {
                self.step();
                match element {
                    Member::Spread(inner) => self.list(inner, kind, found, hops + 1),
                    Member::Other(e) | Member::Pair { value: e, .. } => {
                        self.element(e, kind, found, None, hops + 1)
                    }
                }
            }
        } else if S::LANG == SdkLang::Ecma && S::is_object(value) {
            self.keyed(value, found, hops);
        } else if S::is_identifier(value) {
            let name = text(value, self.source);
            match self.names.resolve(name, value.start_byte()) {
                Resolved::One(decl) => match &self.names.decl(decl).bound {
                    Bound::Value(v) => match self.changed(decl, Held::List) {
                        None => self.list(*v, kind, found, hops + 1),
                        Some(why) => {
                            found.not_whole(format!("{RUNTIME} (line {}): {why}", line(value)))
                        }
                    },
                    Bound::Import { module, .. } => found.not_whole(format!(
                        "the tools {} are imported from {} (line {}), and imports are not \
                         followed",
                        shown(name),
                        shown_module(module),
                        line(value)
                    )),
                    _ => found.runtime(value),
                },
                Resolved::Several => found.runtime(value),
                Resolved::Free => found.not_whole(format!(
                    "the tools {} are not defined in this file (line {})",
                    shown(name),
                    line(value)
                )),
            }
        } else if value.kind() == "binary_operator"
            && value
                .child_by_field_name("operator")
                .is_some_and(|o| text(o, self.source) == "+")
        {
            // Python `base_tools + [extra]`.
            for side in ["left", "right"] {
                self.step();
                if let Some(part) = value.child_by_field_name(side) {
                    self.list(part, kind, found, hops + 1);
                }
            }
        } else {
            found.runtime(value);
        }
    }

    /// A Vercel AI SDK tool set: `{ weather: tool({...}), search }`, each key a tool's name.
    fn keyed(&self, object: Node<'t>, found: &mut Found, hops: usize) {
        if !found.is_new(object, ReadAs::ToolSet, hops) {
            return;
        }
        for member in S::members(object, self.source) {
            self.step();
            match member {
                Member::Pair {
                    key,
                    key_node,
                    value,
                } => {
                    if let Some(reason) = super::names::refusal(key, "the tool name") {
                        found.not_whole(format!("{reason} (line {})", line(key_node)));
                        continue;
                    }
                    let inner = S::inner(value);
                    let defined = if S::is_identifier(inner) {
                        self.definition_line(inner)
                            .unwrap_or_else(|| line(key_node))
                    } else {
                        line(key_node)
                    };
                    let kind = self.keyed_kind(inner, 0);
                    found.items.push(self.tool_fact(key, defined, kind));
                }
                Member::Spread(inner) => match self.object_of(inner, hops + 1) {
                    Ok(Some(o)) if hops < MAX_HOPS => self.keyed(o, found, hops + 1),
                    _ => found.runtime(inner),
                },
                Member::Other(node) => found.not_whole(format!(
                    "a tool whose name the code computes (line {})",
                    line(node)
                )),
            }
        }
    }

    /// The kind of one entry of a Vercel AI SDK tool set, from its value: a tool the file
    /// defines (`tool({...})`, a function, an object with `execute`) is run by the product; a
    /// provider factory (`openai.tools.webSearchPreview()`, `anthropic.tools.bash_20250124()`)
    /// is looked up in the reviewed table; a name is followed to its same-file value. An import,
    /// a name the file does not settle or any other value leaves the kind not determined.
    fn keyed_kind(&self, value: Node<'t>, hops: usize) -> Fact<ToolKind> {
        let value = S::inner(value);
        if S::is_identifier(value) {
            let name = text(value, self.source);
            let unsettled = || {
                Fact::not_determined(because(format!(
                    "the tool {} is not settled in this file, so its kind is not determined",
                    shown(name)
                )))
            };
            if hops >= MAX_HOPS {
                return unsettled();
            }
            return match self.names.resolve(name, value.start_byte()) {
                Resolved::One(decl) => match &self.names.decl(decl).bound {
                    Bound::Value(v) => self.keyed_kind(*v, hops + 1),
                    Bound::Function(_) | Bound::Class(_) => Fact::determined(ToolKind::Function),
                    Bound::Import { module, .. } => Fact::not_determined(because(format!(
                        "the tool {} is imported from {}, so its kind is not determined",
                        shown(name),
                        shown_module(module)
                    ))),
                    Bound::Param | Bound::Other => unsettled(),
                },
                Resolved::Several | Resolved::Free => unsettled(),
            };
        }
        if S::is_call(value) {
            let callee = S::callee(value).map(|c| text(c, self.source)).unwrap_or("");
            let segments: Vec<&str> = callee.split('.').map(str::trim).collect();
            if let [.., "tools", method] = segments.as_slice() {
                return type_kind(method);
            }
            if matches!(callee_name(callee), Some("tool" | "dynamicTool")) {
                return Fact::determined(ToolKind::Function);
            }
            return Fact::not_determined(because(
                "the tool is made by a call the reviewed list does not name, so its kind is not \
                 determined",
            ));
        }
        let function_like = matches!(
            value.kind(),
            "arrow_function" | "function_expression" | "function"
        );
        let defines = S::is_object(value)
            && S::members(value, self.source)
                .iter()
                .any(|m| matches!(m, Member::Pair { key: "execute", .. }));
        if function_like || defines {
            return Fact::determined(ToolKind::Function);
        }
        Fact::not_determined(because(
            "the tool's value is computed by the code, so its kind is not determined",
        ))
    }

    /// The line a same-file name is defined on.
    fn definition_line(&self, ident: Node<'t>) -> Option<u32> {
        match self
            .names
            .resolve(text(ident, self.source), ident.start_byte())
        {
            Resolved::One(decl) => {
                let d = self.names.decl(decl);
                matches!(
                    d.bound,
                    Bound::Value(_) | Bound::Function(_) | Bound::Class(_)
                )
                .then(|| line(d.at))
            }
            _ => None,
        }
    }

    fn tool(&self, name: &str, defined: u32, kind: ToolKind) -> ToolRef {
        self.tool_fact(name, defined, Fact::determined(kind))
    }

    /// A tool entry whose kind may be not determined.
    fn tool_fact(&self, name: &str, defined: u32, kind: Fact<ToolKind>) -> ToolRef {
        ToolRef {
            name: name.to_string(),
            defined_at: LineRef {
                file: self.file.clone(),
                line: defined,
            },
            write_capable: Fact::not_determined(because(
                "the inventory records each tool's name and place; whether it changes data is \
                 judged by the AI rules",
            )),
            kind,
        }
    }
}

/// The kind of a vendor-defined tool of `type_name`, from the reviewed table
/// ([`tool_types`]); a type the table does not list is not determined.
fn type_kind(type_name: &str) -> Fact<ToolKind> {
    match tool_types::kind_of(type_name) {
        Ok(kind) => Fact::determined(kind),
        Err(reason) => Fact::not_determined(because(reason)),
    }
}

/// The method path and call a use starts: `x.a.b(...)` from `x` is (`a.b`, the call).
pub(super) fn method_call<'t, S: Syntax>(
    node: Node<'t>,
    source: &'t str,
) -> Option<(String, Node<'t>)> {
    let mut segments = Vec::new();
    let mut current = node;
    while let Some((member, prop)) = S::member_of(current, source) {
        segments.push(prop.to_string());
        if let Some(call) = S::call_of(member) {
            return Some((segments.join("."), call));
        }
        current = member;
    }
    None
}

/// What holds a value the code does not settle, as a reason may say it: the name that holds
/// it, the result of a named call, or the field it is read from. Never the code's own text: a
/// call or a field read can carry a key or an address (#460 review, round 1).
pub(super) fn held_in<S: Syntax>(value: Node<'_>, source: &str) -> String {
    if S::is_identifier(value) {
        return format!("held in {}", shown(text(value, source)));
    }
    if S::is_call(value) {
        return match S::callee(value).and_then(|c| callee_name(text(c, source))) {
            Some(name) => format!("the result of `{name}(...)`"),
            None => "the result of a call".to_string(),
        };
    }
    if matches!(value.kind(), "member_expression" | "attribute") {
        if let Some(field) = value
            .child_by_field_name("property")
            .or_else(|| value.child_by_field_name("attribute"))
        {
            let field = text(field, source);
            if callee_name(field) == Some(field) {
                return format!("read from the field `{field}`");
            }
        }
        return "read from a field".to_string();
    }
    "a value the code computes".to_string()
}

/// The name `@tool("...")` gives a Python function, when it gives one.
fn decorated_name<S: Syntax>(def: Node<'_>, source: &str) -> Option<String> {
    let decorated = def
        .parent()
        .filter(|p| p.kind() == "decorated_definition")?;
    for decorator in crate::extract::ecma_walk::named_children(decorated) {
        if decorator.kind() != "decorator" {
            continue;
        }
        let Some(expr) = crate::extract::ecma_walk::named_children(decorator)
            .into_iter()
            .next()
        else {
            continue;
        };
        if !S::is_call(expr) {
            continue;
        }
        let is_tool = S::callee(expr).is_some_and(|c| last_segment(text(c, source)) == "tool");
        if !is_tool {
            continue;
        }
        for arg in S::args(expr, source) {
            let value = match arg {
                Arg::Positional(v) | Arg::Keyword("name_or_callable" | "name", v) => v,
                _ => continue,
            };
            if let Some(name) = S::string(value, source) {
                return Some(name);
            }
        }
    }
    None
}

/// The last dotted segment of a callee's text.
fn last_segment(callee: &str) -> &str {
    let trimmed = callee.trim();
    trimmed.rsplit('.').next().unwrap_or(trimmed).trim()
}

/// Reasons joined: the first three, then how many more.
fn joined(reasons: &[String]) -> String {
    const SHOWN: usize = 3;
    let mut parts: Vec<String> = reasons.iter().take(SHOWN).cloned().collect();
    if reasons.len() > SHOWN {
        parts.push(format!("and {} more", reasons.len() - SHOWN));
    }
    parts.join("; ")
}
