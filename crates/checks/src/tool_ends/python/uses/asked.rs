//! What a test, a comparison and a key do with a value.

use super::*;

impl<'s> Uses<'_, '_, '_, 's> {
    /// Whether the code at `around` goes through the keys of the arguments, `for key, value in
    /// args.items()`, only to tell people: each key goes into a text or a log and nowhere else.
    pub(super) fn is_told(&self, tree: &Syntax<'s>, around: At) -> bool {
        let here = |node| At { node, ..around };
        let Some(left) = tree.child(around.node, "left") else {
            return false;
        };
        let key = match tree.kind(left) {
            "identifier" => Some(left),
            _ => tree.children(left).next(),
        };
        let Some(name) = key.and_then(|key| self.program().name_at(here(key))) else {
            return false;
        };
        let mut places = self.program().places(around.file, name);
        places.all(|place| {
            Some(place) == key || {
                let up = tree.parent(place);
                let call = tree.parent(up);
                let callee = tree.child(call, "function").map_or("", |c| tree.text(c));
                tree.is(up, "interpolation") || (tree.is(up, "argument_list") && is_log(callee))
            }
        })
    }

    /// Whether the loop at `each` only makes a copy, which is followed.
    pub(super) fn is_copied(&self, each: At) -> bool {
        copies::only_copies(self.program(), each, |at| {
            matches!(self.flow.roles.of(at), Some(Role::Args(_)))
        })
    }

    /// `any(.. for key in args)` and `all(..)`.
    pub(super) fn is_only_asked(&self, tree: &Syntax<'s>, clause: At) -> bool {
        let generator = tree.parent(clause.node);
        let mut call = tree.parent(generator);
        if tree.is(call, "argument_list") {
            call = tree.parent(call);
        }
        let name = tree.is(call, "call").then(|| {
            outside(
                self.program(),
                At {
                    node: call,
                    ..clause
                },
            )
        });
        tree.is(clause.node, "for_in_clause")
            && matches!(
                name.flatten().as_deref(),
                Some("builtins.any" | "builtins.all")
            )
    }

    /// The value is what a branch asks for.
    pub(super) fn tested(&self, at: At, what: What, parts: &[NodeId]) -> Fate {
        let quiet = |node: &NodeId| self.is_quiet(At { node: *node, ..at }, MAX_QUIET);
        // A test made from the name picks what runs, unless nothing runs there.
        if what != What::OfName || parts.iter().all(quiet) {
            Understood
        } else {
            Loose(TESTED.to_string())
        }
    }

    /// The name beside `==` or `in`. `None`: the answer is not known, and what is done with it
    /// says more.
    pub(super) fn compared(
        &self,
        tree: &Syntax<'s>,
        comparison: At,
        node: NodeId,
        what: What,
    ) -> Option<Fate> {
        let program = self.program();
        let sides = operands(tree, comparison.node);
        let other = sides.iter().copied().find(|side| *side != node)?;
        let other = At {
            node: other,
            ..comparison
        };
        match operator(tree, comparison.node).as_str() {
            "in" | "not in" if sides.first() == Some(&node) => {
                let is_known = what == What::Name
                    && (self.flow.texts(other).is_some() || self.flow.made_texts(other).is_some());
                return is_known.then_some(Understood);
            }
            "==" | "!=" | "is" | "is not" => {}
            _ => return Some(Understood),
        }
        let is_known = || {
            // `next(t for t in TOOLS if t["name"] == name)` over a list that is shown.
            let mut generator = tree.parent(comparison.node);
            // `any(t["name"] == name for t in TOOLS)` has no condition of its own.
            if tree.is(generator, "if_clause") {
                generator = tree.parent(generator);
            }
            let mut call = tree.parent(generator);
            if tree.is(call, "argument_list") {
                call = tree.parent(call);
            }
            let found = self.flow.taken(At {
                node: call,
                ..other
            });
            found.flatten().is_some()
        };
        let is_shown = || program.text(other).is_some() || made_texts(program, other).is_some();
        let is_plain = what == What::Name && (is_shown() || is_known());
        Some(if program.source(other) == "None" || is_plain {
            Understood
        } else {
            Loose(COMPARED.to_string())
        })
    }

    /// Whether a `match` on the name writes out every name it asks for.
    pub(super) fn shows_labels(&self, tree: &Syntax<'s>, statement: At) -> bool {
        let Some(body) = tree.child(statement.node, "body") else {
            return false;
        };
        let patterns = tree.subtree(body).filter(|n| tree.is(*n, "case_pattern"));
        patterns
            .filter(|n| !tree.is(tree.parent(*n), "case_pattern"))
            .filter_map(|n| tree.child_of_kind(n, "dotted_name"))
            // A single name takes whatever stands there; `Tool.GET` is a value.
            .filter(|n| tree.children(*n).count() > 1)
            .all(|node| self.program().text(At { node, ..statement }).is_some())
    }

    /// Something is read from it, or called on it. What goes on after that, or the end.
    pub(super) fn member(
        &self,
        tree: &Syntax<'s>,
        member: At,
        what: What,
        held: bool,
    ) -> Result<(NodeId, What), Fate> {
        let program = self.program();
        let here = |node| At { node, ..member };
        let call = tree.parent(member.node);
        let is_called = tree.is(call, "call") && tree.field(member.node) == "function";
        let next = if is_called { call } else { member.node };
        let method = tree
            .child(member.node, "attribute")
            .map_or("", |m| tree.text(m));
        let text = tree.text(member.node);
        match what {
            What::Name | What::OfName => return Ok((next, What::OfName)),
            // `raw.replace("title", "name")` changes a field of the text.
            What::Said if is_called && self.asks_for_a_field(here(call)) => {
                return Err(Loose(KEYS_READ.to_string()));
            }
            What::Said => return Ok((next, what)),
            What::Field => return Ok((next, What::Field)),
            What::Whole if held => {
                // `job.args` is known by itself.
                let is_known = self.flow.roles.of(member).is_some();
                let arguments = program.arguments(At {
                    node: next,
                    ..member
                });
                let is_plain = |node| matches!(tree.kind(node), "string" | "integer");
                return if is_known {
                    Err(Understood)
                } else if is_called && !arguments.iter().all(|a| is_plain(a.value)) {
                    Err(Loose(what.goes_to(text)))
                } else {
                    Ok((next, what))
                };
            }
            _ if !is_called || held => return Err(Understood),
            // The call as a text.
            What::Whole if matches!(method, "model_dump_json" | "to_json") => {
                return Ok((next, What::Said));
            }
            // What is put into the list was looked at there.
            What::Calls if matches!(method, "append" | "extend" | "insert" | "clear" | "sort") => {
                return Err(Understood);
            }
            What::Calls | What::Whole => {}
        }
        let call = At {
            node: call,
            ..member
        };
        let first = program.arguments(call).first().map(|a| At {
            node: a.value,
            ..call
        });
        let shows_key = || first.is_some_and(|key| program.text(key).is_some());
        Err(match method {
            "get" | "pop" | "__getitem__" | "__contains__" if shows_key() => Understood,
            "get" if first.is_some_and(|key| is_of_the_description(program, key)) => Understood,
            "get" if named_by_callers(program, self.flow.roles, call).is_some() => Understood,
            "items" | "keys"
                if self.is_told(
                    tree,
                    At {
                        node: tree.parent(call.node),
                        ..call
                    },
                ) =>
            {
                Understood
            }
            "items" | "keys"
                if self.is_copied(At {
                    node: tree.parent(call.node),
                    ..call
                }) =>
            {
                Understood
            }
            "get" | "pop" | "items" | "keys" | "values" | "popitem" | "__iter__" => {
                Loose(KEYS_READ.to_string())
            }
            // The keys they add stand beside the arguments from then on.
            "update" | "setdefault" => Understood,
            _ if self.flow.roles.of(call).is_some() => Understood,
            "copy" => Understood,
            _ if self.is_of_a_text(call, method) => return Ok((call.node, What::Said)),
            _ => Loose(what.goes_to(text)),
        })
    }

    /// A method of a text is called on the arguments: see `ecma/uses.rs::of_text`.
    fn is_of_a_text(&self, call: At, method: &str) -> bool {
        let program = self.program();
        let on = program.child(call, "function");
        let on = on.and_then(|on| program.child(on, "object"));
        is_text_method(method)
            && matches!(
                on.and_then(|on| self.flow.roles.of(on)),
                Some(Role::Raw | Role::Args(_))
            )
            && !self.asks_for_a_field(call)
    }

    fn asks_for_a_field(&self, call: At) -> bool {
        let program = self.program();
        let mut arguments = program.arguments(call).into_iter();
        arguments.any(|a| {
            !asks_for_none(
                program,
                At {
                    node: a.value,
                    ..call
                },
            )
        })
    }

    /// `raw[raw.find("{"):]` of the arguments as the model wrote them, or `found[0]` of what was
    /// searched for in them.
    pub(super) fn is_a_cut(&self, subscript: At, what: What) -> bool {
        let program = self.program();
        let index = program
            .child(subscript, "subscript")
            .map(|index| program.kind(index));
        let on = program.child(subscript, "value");
        matches!(index, Some("slice" | "integer"))
            && (what == What::Said || on.and_then(|on| self.flow.roles.of(on)) == Some(Role::Raw))
    }

    /// `args[key]`.
    pub(super) fn key(&self, tree: &Syntax<'s>, subscript: At) -> Fate {
        let key = self.program().child(subscript, "subscript");
        if key.is_some_and(|key| self.program().text(key).is_some()) {
            return Understood;
        }
        if key.is_some_and(|key| is_of_the_description(self.program(), key)) {
            return Understood;
        }
        if named_by_callers(self.program(), self.flow.roles, subscript).is_some() {
            return Understood;
        }
        // `args[key]` for each key of `args`: what is done with the key says what this reads.
        let through = key.and_then(|key| copies::goes_through(self.program(), key));
        let on = self.program().child(subscript, "value");
        if let (Some(from), Some(on)) = (through, on) {
            if self.program().source(from) == self.program().source(on) {
                return Understood;
            }
        }
        let up = tree.parent(subscript.node);
        // `args[key] = value`: any key may be the code's own from then on.
        let is_written =
            tree.field(subscript.node) == "left" && tree.kind(up).ends_with("assignment");
        if is_written {
            Understood
        } else {
            Loose(KEYS_READ.to_string())
        }
    }

    /// `HANDLERS[name]`. A table that is shown speaks for itself, and one whose value is not
    /// called holds data.
    pub(super) fn index(&self, tree: &Syntax<'s>, at: At, what: What) -> Fate {
        let is_shown =
            what == What::Name && matches!(self.flow.taken(at), Some(Some(taken)) if taken.whole);
        // A table that functions of the repository fill, one read call for each tool.
        let table = match tree.kind(at.node) {
            "call" => tree
                .child(at.node, "function")
                .and_then(|c| tree.child(c, "object")),
            _ => tree.child(at.node, "value"),
        };
        let table = table.and_then(|node| store_of(self.program(), At { node, ..at }));
        let is_read = what == What::Name && table.is_some_and(|t| self.known.tables.contains(&t));
        if is_shown || is_read || called(self.program(), tree, at).is_none() {
            Understood
        } else {
            Loose(LOOKED_UP.to_string())
        }
    }
}
