//! One element of a tool list: a tool the code spells out, a same-file function or class, a
//! tool made by a call that names it, or a Gemini function declaration (#460).

use tree_sitter::Node;

use super::*;

impl<'t, S: Syntax> ToolReader<'_, 't, S> {
    // ── One element ───────────────────────────────────────────────────────────────────────

    pub(super) fn element(
        &self,
        e: Node<'t>,
        kind: ListKind,
        found: &mut Found,
        defined: Option<u32>,
        hops: usize,
    ) {
        if !self.step() {
            return;
        }
        let e = S::inner(e);
        let at = defined.unwrap_or_else(|| line(e));
        if hops > MAX_HOPS {
            found.runtime(e);
            return;
        }
        if S::is_object(e) {
            let fields = self.object_fields(e);
            self.described(&fields, kind, at, found, e);
        } else if S::is_identifier(e) {
            let name = text(e, self.source);
            match self.names.resolve(name, e.start_byte()) {
                Resolved::One(decl) => {
                    let d = self.names.decl(decl);
                    let def_line = line(d.at);
                    match &d.bound {
                        Bound::Value(v) => self.element(*v, kind, found, Some(def_line), hops + 1),
                        Bound::Function(def) if S::LANG == SdkLang::Python => {
                            let tool_name = decorated_name::<S>(*def, self.source)
                                .unwrap_or_else(|| name.to_string());
                            self.push_named(&tool_name, def_line, ToolKind::Function, found);
                        }
                        Bound::Function(_) | Bound::Class(_) => found.not_whole(format!(
                            "a tool passed as {} states no tool name (line {})",
                            shown(name),
                            line(e)
                        )),
                        Bound::Import { module, .. } => found.not_whole(format!(
                            "the tool {} is imported from {} (line {}), and imports are not \
                             followed",
                            shown(name),
                            shown_module(module),
                            line(e)
                        )),
                        Bound::Param | Bound::Other => found.runtime(e),
                    }
                }
                Resolved::Several => found.runtime(e),
                Resolved::Free => found.not_whole(format!(
                    "the tool {} is not defined in this file (line {})",
                    shown(name),
                    line(e)
                )),
            }
        } else if S::is_call(e) {
            self.made_by_call(e, kind, at, found);
        } else {
            found.not_whole(format!(
                "a tool the code computes (line {}), whose name is not determined",
                line(e)
            ));
        }
    }

    /// A tool made by a call: its options name it (`tool(fn, { name })`, `Tool(name=...)`,
    /// `types.Tool(function_declarations=[...])`), or it is an instance of a same-file class
    /// with a `name` attribute, or `from_function(func=f)` names it by `f`.
    pub(super) fn made_by_call(&self, call: Node<'t>, kind: ListKind, at: u32, found: &mut Found) {
        let callee = S::callee(call);
        let maker = callee
            .and_then(|c| callee_name(text(c, self.source)))
            .map(|n| format!("`{n}(...)`"))
            .unwrap_or_else(|| "a call".to_string());
        let mut fields: Vec<(&'t str, Node<'t>)> = Vec::new();
        for arg in S::args(call, self.source) {
            match arg {
                Arg::Keyword(k, v) => fields.push((k, v)),
                Arg::Positional(v) if S::is_object(v) => fields.extend(self.object_fields(v)),
                _ => {}
            }
        }
        let names_tool = fields.iter().any(|(k, _)| {
            ["name", "type", "function", "server_label"].contains(k)
                || FUNCTION_DECLARATIONS.contains(k)
                || GEMINI_TOOL_FIELDS.contains(k)
        });
        if names_tool {
            self.described(&fields, kind, at, found, call);
            return;
        }
        if S::LANG == SdkLang::Python {
            if let Some(def) = self.function_argument(call) {
                self.push_named(&def, at, ToolKind::Function, found);
                return;
            }
            if let Some(name) = callee.and_then(|c| self.class_tool_name(c)) {
                match name {
                    Fact::Determined { value } => {
                        self.push_named(&value, at, ToolKind::Function, found)
                    }
                    Fact::NotDetermined { reason } => {
                        found.not_whole(format!("{} (line {at})", reason.as_str()))
                    }
                }
                return;
            }
        }
        found.not_whole(format!(
            "a tool made by {maker} states no tool name (line {})",
            line(call)
        ));
    }

    /// `from_function(func=f)` or `FunctionTool.from_defaults(fn=f)`: the tool is named after
    /// the same-file function `f`.
    pub(super) fn function_argument(&self, call: Node<'t>) -> Option<String> {
        let callee = S::callee(call)?;
        if !matches!(
            last_segment(text(callee, self.source)),
            "from_function" | "from_defaults"
        ) {
            return None;
        }
        let f = S::args(call, self.source)
            .into_iter()
            .find_map(|a| match a {
                Arg::Keyword("func" | "fn", v) => Some(v),
                _ => None,
            })
            .or_else(|| {
                S::args(call, self.source)
                    .into_iter()
                    .find_map(|a| match a {
                        Arg::Positional(v) => Some(v),
                        _ => None,
                    })
            })?;
        let f = S::inner(f);
        if !S::is_identifier(f) {
            return None;
        }
        match self.names.resolve(text(f, self.source), f.start_byte()) {
            Resolved::One(d) if matches!(self.names.decl(d).bound, Bound::Function(_)) => {
                Some(self.names.decl(d).name.clone())
            }
            _ => None,
        }
    }

    /// The `name` attribute of a same-file class (`class Search(BaseTool): name = "search"`).
    pub(super) fn class_tool_name(&self, callee: Node<'t>) -> Option<Fact<String>> {
        let callee = S::inner(callee);
        if !S::is_identifier(callee) {
            return None;
        }
        let Resolved::One(d) = self
            .names
            .resolve(text(callee, self.source), callee.start_byte())
        else {
            return None;
        };
        let Bound::Class(class) = self.names.decl(d).bound else {
            return None;
        };
        let body = class.child_by_field_name("body")?;
        for statement in crate::extract::ecma_walk::named_children(body) {
            let assignment = crate::extract::ecma_walk::named_children(statement)
                .into_iter()
                .find(|n| n.kind() == "assignment");
            let Some(assignment) = assignment else {
                continue;
            };
            let is_name = assignment
                .child_by_field_name("left")
                .is_some_and(|l| text(l, self.source) == "name");
            if let (true, Some(right)) = (is_name, assignment.child_by_field_name("right")) {
                return Some(value_name::<S>(
                    self.names,
                    self.source,
                    right,
                    "the tool name",
                    0,
                ));
            }
        }
        Some(Fact::not_determined(because(format!(
            "the tool class `{}` states no `name`",
            text(callee, self.source)
        ))))
    }

    /// The keyed fields of an object literal or dictionary (a later key replaces an earlier one).
    pub(super) fn object_fields(&self, object: Node<'t>) -> Vec<(&'t str, Node<'t>)> {
        S::members(object, self.source)
            .into_iter()
            .filter_map(|m| match m {
                Member::Pair { key, value, .. } => Some((key, value)),
                _ => None,
            })
            .collect()
    }

    /// A tool described by its fields: an OpenAI, Anthropic, Mistral or Gemini tool definition,
    /// or an MCP server entry.
    pub(super) fn described(
        &self,
        fields: &[(&'t str, Node<'t>)],
        kind: ListKind,
        at: u32,
        found: &mut Found,
        node: Node<'t>,
    ) {
        let get = |key: &str| {
            fields
                .iter()
                .rev()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| *v)
        };
        let named = |value: Node<'t>, found: &mut Found, tool: Fact<ToolKind>| match value_name::<S>(
            self.names,
            self.source,
            value,
            "the tool name",
            0,
        ) {
            Fact::Determined { value } => found.items.push(self.tool_fact(&value, at, tool)),
            Fact::NotDetermined { reason } => {
                found.not_whole(format!("{} (line {at})", reason.as_str()))
            }
        };
        if kind == ListKind::McpServers {
            match get("name").or_else(|| get("server_label")) {
                Some(v) => named(v, found, Fact::determined(ToolKind::McpServer)),
                None => found.not_whole(format!("an MCP server states no name (line {at})")),
            }
            return;
        }
        let mut any = false;
        for key in FUNCTION_DECLARATIONS {
            if let Some(list) = get(key) {
                any = true;
                self.declarations(list, at, found);
            }
        }
        for key in GEMINI_TOOL_FIELDS {
            if get(key).is_some() {
                any = true;
                found.items.push(self.tool_fact(key, at, type_kind(key)));
            }
        }
        if any {
            return;
        }
        if let Some(t) = get("type") {
            match S::string(t, self.source).as_deref() {
                Some("mcp") => match get("server_label").or_else(|| get("name")) {
                    Some(v) => named(v, found, Fact::determined(ToolKind::McpServer)),
                    None => found.not_whole(format!("an MCP server states no label (line {at})")),
                },
                Some("function") | Some("custom") => {
                    match get("name")
                        .or_else(|| get("function").and_then(|f| self.field(f, "name")))
                    {
                        Some(v) => named(v, found, Fact::determined(ToolKind::Function)),
                        None => {
                            found.not_whole(format!("a function tool states no name (line {at})"))
                        }
                    }
                }
                Some(other) => {
                    let tool_kind = if other == tool_types::SHELL {
                        self.shell_kind(get("environment"))
                    } else {
                        type_kind(other)
                    };
                    match get("name") {
                        Some(v) => named(v, found, tool_kind),
                        None => {
                            if let Some(reason) =
                                super::super::names::refusal(other, "the tool type")
                            {
                                found.not_whole(format!("{reason} (line {at})"));
                            } else {
                                found.items.push(self.tool_fact(other, at, tool_kind));
                            }
                        }
                    }
                }
                None => found.not_whole(format!(
                    "a tool whose type the code computes (line {at}), whose name is not \
                     determined"
                )),
            }
            return;
        }
        if let Some(v) = get("function").and_then(|f| self.field(f, "name")) {
            named(v, found, Fact::determined(ToolKind::Function));
        } else if let Some(v) = get("name") {
            named(v, found, Fact::determined(ToolKind::Function));
        } else {
            found.not_whole(format!(
                "a tool whose name the code does not state (line {})",
                line(node)
            ));
        }
    }

    /// Gemini function declarations: each names one function tool.
    pub(super) fn declarations(&self, list: Node<'t>, at: u32, found: &mut Found) {
        let list = S::inner(list);
        if !S::is_list(list) {
            found.runtime(list);
            return;
        }
        for element in S::elements(list) {
            let e = match element {
                Member::Other(e) => S::inner(e),
                Member::Spread(inner) | Member::Pair { value: inner, .. } => {
                    found.runtime(inner);
                    continue;
                }
            };
            // A same-file name holding the declaration: read its value.
            let e = if S::is_identifier(e) {
                let name = text(e, self.source);
                match self.names.resolve(name, e.start_byte()) {
                    Resolved::One(d) => match &self.names.decl(d).bound {
                        Bound::Value(v) => S::inner(*v),
                        Bound::Import { module, .. } => {
                            found.not_whole(format!(
                                "the function declaration {} is imported from {} (line {}), \
                                 and imports are not followed",
                                shown(name),
                                shown_module(module),
                                line(e)
                            ));
                            continue;
                        }
                        _ => {
                            found.runtime(e);
                            continue;
                        }
                    },
                    Resolved::Several => {
                        found.runtime(e);
                        continue;
                    }
                    Resolved::Free => {
                        found.not_whole(format!(
                            "the function declaration {} is not defined in this file (line {})",
                            shown(name),
                            line(e)
                        ));
                        continue;
                    }
                }
            } else {
                e
            };
            let fields: Vec<(&'t str, Node<'t>)> = if S::is_object(e) {
                self.object_fields(e)
            } else if S::is_call(e) {
                S::args(e, self.source)
                    .into_iter()
                    .filter_map(|a| match a {
                        Arg::Keyword(k, v) => Some((k, v)),
                        _ => None,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            match fields.iter().rev().find(|(k, _)| *k == "name") {
                Some((_, v)) => {
                    match value_name::<S>(self.names, self.source, *v, "the tool name", 0) {
                        Fact::Determined { value } => {
                            found
                                .items
                                .push(self.tool(&value, line(e).max(at), ToolKind::Function))
                        }
                        Fact::NotDetermined { reason } => {
                            found.not_whole(format!("{} (line {})", reason.as_str(), line(e)))
                        }
                    }
                }
                None => found.not_whole(format!(
                    "a function declaration states no name (line {})",
                    line(e)
                )),
            }
        }
    }

    /// A key's value in an object literal or dictionary (or a same-file name holding one).
    pub(super) fn field(&self, object: Node<'t>, key: &str) -> Option<Node<'t>> {
        let object = self.object_of(object, 0).ok().flatten()?;
        self.object_fields(object)
            .into_iter()
            .rev()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
    }

    /// Who runs an OpenAI `shell` tool: its `environment.type` says ([`tool_types::SHELL`]).
    fn shell_kind(&self, environment: Option<Node<'t>>) -> Fact<ToolKind> {
        let settled = environment
            .and_then(|e| self.field(e, "type"))
            .and_then(|t| S::string(t, self.source))
            .and_then(|t| tool_types::shell_environment(&t));
        match settled {
            Some(kind) => Fact::determined(kind),
            None => Fact::not_determined(because(
                "the `shell` tool runs in the vendor's container or on the product's own machine, \
                 as its `environment` says, and the code does not settle which",
            )),
        }
    }

    pub(super) fn push_named(&self, name: &str, at: u32, kind: ToolKind, found: &mut Found) {
        match super::super::names::refusal(name, "the tool name") {
            Some(reason) => found.not_whole(format!("{reason} (line {at})")),
            None => found.items.push(self.tool(name, at, kind)),
        }
    }
}
