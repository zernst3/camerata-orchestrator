//! Tools bound to a model object: a call that makes a LangChain chat model or a Gemini
//! `GenerativeModel` gets the tools the file binds to it (`bind_tools`, an agent factory) (#460).

use tree_sitter::Node;

use super::*;

impl<'t, S: Syntax> ToolReader<'_, 't, S> {
    // ── Tools bound to a model object ─────────────────────────────────────────────────────

    /// Whether the call makes a model object that tools can be bound to later: a constructor
    /// (`new ChatOpenAI()`, `ChatOpenAI()`, `GenerativeModel()`) or a factory of one.
    pub(super) fn makes_model_object(&self, call: Node<'t>) -> bool {
        let Some(callee) = S::callee(call) else {
            return false;
        };
        let last = last_segment(text(callee, self.source));
        match S::LANG {
            SdkLang::Ecma => {
                call.kind() == "new_expression"
                    || matches!(last, "getGenerativeModel" | "initChatModel")
            }
            SdkLang::Python => {
                last.chars().next().is_some_and(char::is_uppercase) || last == "init_chat_model"
            }
        }
    }

    /// Tools given to the model object the call makes, wherever this file gives them.
    pub(super) fn bound(&self, call: Node<'t>, found: &mut Found) {
        let uses: Vec<Node<'t>> = if let Some(decl) = self.by_value.get(&call.id()).copied() {
            let d = self.names.decl(decl);
            if d.exported {
                found.not_whole(format!(
                    "the model object is exported as {} (line {}), and tools given to it in \
                     other files are not followed",
                    shown(&d.name),
                    line(d.at)
                ));
            } else if S::LANG == SdkLang::Python && S::function_around(d.at).is_none() {
                if let Some(other) = elsewhere::importer(self.files, self.path, &d.name) {
                    found.not_whole(format!(
                        "the model object {} is imported by {other}, and tools given to it \
                         there are not followed",
                        shown(&d.name)
                    ));
                }
            }
            self.names.uses(decl).to_vec()
        } else {
            vec![call]
        };
        for use_ in uses {
            self.model_use(use_, call, found);
        }
    }

    pub(super) fn model_use(&self, node: Node<'t>, site: Node<'t>, found: &mut Found) {
        if let Some((path, call)) = method_call::<S>(node, self.source) {
            if let Some((_, position, keys)) = BINDERS.iter().find(|(m, _, _)| *m == path) {
                self.slot(call, *position, keys, found);
            } else if !NEUTRAL_METHODS.contains(&path.as_str()) {
                found.not_whole(format!(
                    "the model object's {} is called (line {}), a method the inventory does \
                     not read, so tools given to it are not determined",
                    shown(&path),
                    line(call)
                ));
            }
            return;
        }
        // The node the site itself makes, used in no chain and held by no name: only an argument
        // can take it.
        let outer = S::outer(node);
        if let Some(parent) = outer.parent() {
            if parent.kind() == "binary_operator"
                && parent
                    .child_by_field_name("operator")
                    .is_some_and(|o| text(o, self.source) == "|")
            {
                return; // A LangChain pipe: `prompt | llm`.
            }
        }
        match argument_of::<S>(outer, self.source) {
            Some((call, slot)) => {
                let name = S::callee(call)
                    .map(|c| last_segment(text(c, self.source)))
                    .unwrap_or("");
                if let Some(factory) = AGENT_FACTORIES.iter().find(|f| f.name == name) {
                    let is_model = match &slot {
                        Slot::Position(i) => factory.model_position == Some(*i),
                        Slot::Key(k) => factory.model_keys.contains(k),
                    };
                    if is_model {
                        self.slot(call, factory.tools_position, factory.tools_keys, found);
                        return;
                    }
                }
                if NEUTRAL_SINKS.contains(&name) {
                    return;
                }
                let to = S::callee(call)
                    .and_then(|c| callee_name(text(c, self.source)))
                    .map(|n| format!("`{n}`"))
                    .unwrap_or_else(|| "a call".to_string());
                found.not_whole(format!(
                    "the model object is passed to {to} (line {}), which is not followed, so \
                     tools given to it there are not determined",
                    line(call)
                ));
            }
            None if outer.id() == S::outer(site).id() && self.by_value.contains_key(&site.id()) => {
            }
            None => found.not_whole(format!(
                "the model object is passed on (line {}), and tools given to it there are not \
                 followed",
                line(outer)
            )),
        }
    }

    /// The tool list in a call's slot: a positional index, a keyword, or an options key.
    pub(super) fn slot(
        &self,
        call: Node<'t>,
        position: Option<usize>,
        keys: &[&str],
        found: &mut Found,
    ) {
        let args = S::args(call, self.source);
        let mut positional = 0;
        for arg in &args {
            match arg {
                Arg::Positional(v) => {
                    if Some(positional) == position {
                        self.list(*v, ListKind::Tools, found, 0);
                        return;
                    }
                    if S::LANG == SdkLang::Ecma {
                        if let Ok(Some(object)) = self.object_of(*v, 0) {
                            for (k, value) in self.object_fields(object) {
                                if keys.contains(&k) {
                                    self.list(value, ListKind::Tools, found, 0);
                                    return;
                                }
                            }
                        }
                    }
                    positional += 1;
                }
                Arg::Keyword(k, v) if keys.contains(k) => {
                    self.list(*v, ListKind::Tools, found, 0);
                    return;
                }
                Arg::Keyword(..) => {}
                Arg::Splat => {
                    found.not_whole(format!(
                        "the tools are passed through arguments built elsewhere (line {})",
                        line(call)
                    ));
                    return;
                }
            }
        }
    }
}

/// Where a value sits among a call's arguments.
pub(super) enum Slot<'t> {
    Position(usize),
    Key(&'t str),
}

/// The call a value is an argument of, and its slot: a positional index, a Python keyword or a
/// key of a JavaScript options object.
pub(super) fn argument_of<'t, S: Syntax>(
    outer: Node<'t>,
    source: &'t str,
) -> Option<(Node<'t>, Slot<'t>)> {
    let parent = outer.parent()?;
    match parent.kind() {
        "arguments" | "argument_list" => {
            let call = parent.parent()?;
            let mut index = 0;
            for arg in S::args(call, source) {
                if let Arg::Positional(v) = arg {
                    if v.id() == outer.id() {
                        return Some((call, Slot::Position(index)));
                    }
                    index += 1;
                }
            }
            None
        }
        "keyword_argument" => {
            let call = parent.parent()?.parent()?;
            let name = parent.child_by_field_name("name")?;
            Some((call, Slot::Key(text(name, source))))
        }
        "pair" | "object" => {
            let (object, key) = if parent.kind() == "pair" {
                let key = parent.child_by_field_name("key")?;
                (parent.parent()?, text(key, source))
            } else {
                // `{ llm }` shorthand.
                (parent, text(outer, source))
            };
            let arguments = S::outer(object).parent()?;
            if arguments.kind() != "arguments" {
                return None;
            }
            Some((arguments.parent()?, Slot::Key(key)))
        }
        _ => None,
    }
}
