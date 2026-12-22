//! Small questions about one expression, and the one this module exists for: which package does
//! the object behind it come from ([`Code::origin`])?

use std::cell::Cell;

use crate::client_server::syntax::module::{is_function, Binding, Param};
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::text::{Piece, Reader};

/// Names, calls and wrappers followed from an object to the package it comes from.
const MAX_ORIGIN: usize = 24;
/// Expressions looked at for one object, every branch counted.
const MAX_ORIGIN_STEPS: usize = 400;
/// Calls looked at in one chain (`db.from("orders").select().eq()`).
const MAX_CHAIN: usize = 40;

/// Methods that give a client or a part of it, and not the answer of a request.
pub(super) const GIVES_CLIENT: &[&str] = &[
    "$extends",
    "auth",
    "connect",
    "connection",
    "database",
    "db",
    "duplicate",
    "firestore",
    "getConnection",
    "getRepository",
    "messaging",
    "schema",
    "storage",
    "withOptions",
    "withSchema",
];

/// Whether an import names a file of the app itself and not a package.
pub(super) fn is_own(specifier: &str) -> bool {
    let starts = [".", "/", "@/", "~", "#", "src/"];
    starts.iter().any(|s| specifier.starts_with(s))
}

/// What is left of the work for one object, so no shape of code multiplies it.
#[derive(Clone, Copy)]
struct Left<'c> {
    depth: usize,
    steps: &'c Cell<usize>,
}

impl Left<'_> {
    fn next(self) -> Option<Self> {
        self.steps.set(self.steps.get().checked_sub(1)?);
        Some(Left {
            depth: self.depth.checked_sub(1)?,
            ..self
        })
    }
}

/// The package an object comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Origin<'s> {
    pub specifier: &'s str,
    /// The names from the package to it, the export first. `None` for what a call of the package
    /// gave back, such as a client.
    pub direct: Option<Vec<&'s str>>,
}

/// A text the code gives, as far as it shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shown {
    Whole(String),
    /// Not whole. A hole is [`HOLE`].
    Part(String),
}

/// Stands for a value that is only known while the app runs.
pub(in crate::system_map) const HOLE: char = '\u{0}';

impl Shown {
    pub(super) fn whole(self) -> Option<String> {
        match self {
            Shown::Whole(text) => Some(text),
            Shown::Part(_) => None,
        }
    }

    pub(super) fn text(&self) -> &str {
        let (Shown::Whole(text) | Shown::Part(text)) = self;
        text
    }
}

/// One step of a chain after a call: `.select("id")`.
pub(super) struct Step<'s> {
    pub name: &'s str,
    pub call: At,
}

#[derive(Clone, Copy)]
pub(super) struct Code<'p, 's> {
    pub program: &'p Program<'s>,
}

impl<'p, 's> Code<'p, 's> {
    pub(super) fn kind(self, at: At) -> &'static str {
        self.program.kind(at)
    }

    pub(super) fn text(self, at: At) -> &'s str {
        self.program.text(at)
    }

    pub(super) fn child(self, at: At, field: &str) -> Option<At> {
        let node = self.program.module(at.file)?.tree.child(at.node, field)?;
        Some(At {
            file: at.file,
            node,
        })
    }

    pub(super) fn children(self, at: At) -> Vec<At> {
        let here = |node| At {
            file: at.file,
            node,
        };
        self.program
            .module(at.file)
            .map_or_else(Vec::new, |m| m.tree.children(at.node).map(here).collect())
    }

    /// The node around `at`, wrappers that change no value left out.
    pub(super) fn around(self, at: At) -> Option<At> {
        let module = self.program.module(at.file)?;
        let mut node = at.node;
        while node != module.tree.root() {
            node = module.tree.parent(node);
            let wraps = matches!(
                module.tree.kind(node),
                "parenthesized_expression" | "as_expression" | "non_null_expression"
            );
            if !wraps {
                return Some(At {
                    file: at.file,
                    node,
                });
            }
        }
        None
    }

    pub(super) fn bare(self, at: At) -> At {
        self.program.module(at.file).map_or(at, |m| At {
            file: at.file,
            node: m.bare(at.node),
        })
    }

    pub(super) fn arguments(self, call: At) -> Vec<At> {
        let here = |node| At {
            file: call.file,
            node,
        };
        self.program.module(call.file).map_or_else(Vec::new, |m| {
            m.arguments(call.node).into_iter().map(here).collect()
        })
    }

    /// The object and the name of `object.name`.
    pub(super) fn member(self, at: At) -> Option<(At, &'s str)> {
        let at = self.bare(at);
        if self.kind(at) != "member_expression" {
            return None;
        }
        Some((
            self.child(at, "object")?,
            self.text(self.child(at, "property")?),
        ))
    }

    /// The object and the method a call runs.
    pub(super) fn method(self, call: At) -> Option<(At, &'s str)> {
        self.member(self.child(call, "function")?)
    }

    /// The value of `key` in an object literal, also behind a name.
    pub(super) fn field(self, object: At, key: &'s str) -> Option<At> {
        let Value::Code(object) = self.program.value(object) else {
            return None;
        };
        if self.kind(object) != "object" {
            return None;
        }
        self.children(object).into_iter().find_map(|pair| {
            let name = self.child(pair, "key").or_else(|| self.child(pair, "name"));
            let is = |at| crate::client_server::syntax::plain_key(self.text(at)) == key;
            match self.kind(pair) {
                "pair" if name.is_some_and(is) => self.child(pair, "value"),
                "method_definition" if name.is_some_and(is) => Some(pair),
                "shorthand_property_identifier" if is(pair) => Some(pair),
                _ => None,
            }
        })
    }

    /// Every text an expression may be.
    pub(super) fn texts(self, at: At) -> Vec<Shown> {
        let shown = |pieces: Vec<Piece<'_>>| {
            let mut out = String::new();
            let mut whole = true;
            for piece in pieces {
                match piece {
                    Piece::Text(text) => out.push_str(&text.replace(HOLE, "")),
                    _ => {
                        whole = false;
                        out.push(HOLE);
                    }
                }
            }
            if whole && !out.trim().is_empty() {
                Shown::Whole(out)
            } else {
                Shown::Part(out)
            }
        };
        Reader::new(self.program)
            .read(at)
            .into_iter()
            .map(shown)
            .collect()
    }

    /// The parameter of a function that a text is, when it is one whole.
    pub(super) fn parameter(self, at: At) -> Option<(At, usize)> {
        match self.program.value(at) {
            Value::Param(file, param) if param.path.is_empty() => Some((
                At {
                    file,
                    node: param.function,
                },
                param.index,
            )),
            _ => None,
        }
    }

    /// The package the object `at` comes from.
    pub(super) fn origin(self, at: At) -> Option<Origin<'s>> {
        let steps = Cell::new(MAX_ORIGIN_STEPS);
        let left = Left {
            depth: MAX_ORIGIN,
            steps: &steps,
        };
        self.origin_in(at, true, left)
    }

    /// `written` is whether the expression itself is looked at, and not the value of a name: the
    /// answer of a request that was given a name is no client.
    fn origin_in(self, at: At, written: bool, left: Left<'_>) -> Option<Origin<'s>> {
        let left = left.next()?;
        let bare = self.bare(at);
        let value = self.program.value(at);
        match value {
            // A file of the app that is not in the repository says nothing about where it came from.
            Value::Outside(outside) if is_own(outside.specifier) => None,
            Value::Outside(outside) => Some(Origin {
                specifier: outside.specifier,
                direct: Some(outside.path),
            }),
            Value::Param(file, param) => self.given(file, &param, left),
            Value::Code(code) => self.made_by(code, written && code == bare, left),
            Value::Unknown | Value::Absent => match self.kind(bare) {
                "member_expression" => {
                    let (object, name) = self.member(bare)?;
                    let from = self.origin_in(object, written, left)?;
                    let direct = from.direct.map(|mut path| {
                        path.push(name);
                        path
                    });
                    Some(Origin { direct, ..from })
                }
                // `const files = db.storage`: the value of the name is not shown, its start is.
                "identifier" => {
                    let module = self.program.module(bare.file)?;
                    match module.binding(module.tree.text(bare.node), bare.node)? {
                        Binding::Value(node) if *node != bare.node => {
                            let from = At {
                                file: bare.file,
                                node: *node,
                            };
                            self.origin_in(from, false, left)
                        }
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The package behind an expression that makes something.
    fn made_by(self, at: At, written: bool, left: Left<'_>) -> Option<Origin<'s>> {
        let client = |from: Origin<'s>| Origin {
            direct: None,
            ..from
        };
        match self.kind(at) {
            "new_expression" => {
                let class = self.child(at, "constructor")?;
                self.origin_in(class, false, left).map(client)
            }
            "call_expression" => {
                if let Some(function) = self.program.callee(at) {
                    let returns = self.program.returns(function);
                    return returns
                        .into_iter()
                        .take(MAX_ORIGIN)
                        .find_map(|r| self.origin_in(r, false, left))
                        .map(client);
                }
                let function = self.child(at, "function")?;
                let from = self.origin_in(function, written, left)?;
                let gives = from.direct.is_some()
                    || written
                    || self
                        .member(function)
                        .is_some_and(|(_, name)| GIVES_CLIENT.contains(&name));
                gives.then(|| client(from))
            }
            "binary_expression" => [self.child(at, "right"), self.child(at, "left")]
                .into_iter()
                .flatten()
                .find_map(|side| self.origin_in(side, false, left)),
            "ternary_expression" => ["consequence", "alternative"]
                .into_iter()
                .filter_map(|f| self.child(at, f))
                .find_map(|side| self.origin_in(side, false, left)),
            "assignment_expression" => {
                let right = self.child(at, "right")?;
                self.origin_in(right, false, left)
            }
            "class_declaration" | "class" => {
                let heritage = self
                    .children(at)
                    .into_iter()
                    .find(|c| self.kind(*c) == "class_heritage")?;
                let first = self.children(heritage).into_iter().next()?;
                let base = self.child(first, "value").unwrap_or(first);
                self.origin_in(base, false, left)
            }
            _ => None,
        }
    }

    /// The package behind a parameter: the type it is declared with, or the call that hands it to
    /// this function (`prisma.$transaction(async (tx) => ...)`).
    fn given(self, file: FileId, param: &Param<'s>, left: Left<'_>) -> Option<Origin<'s>> {
        let function = At {
            file,
            node: param.function,
        };
        self.declared_type(function, param)
            .or_else(|| {
                let arguments = self.around(function)?;
                if self.kind(arguments) != "arguments" {
                    return None;
                }
                let call = self.around(arguments)?;
                let callee = self.child(call, "function")?;
                self.origin_in(callee, true, left)
            })
            .map(|from| Origin {
                direct: None,
                ..from
            })
    }

    fn declared_type(self, function: At, param: &Param<'s>) -> Option<Origin<'s>> {
        let parameters = self.child(function, "parameters")?;
        let one = *self.children(parameters).get(param.index)?;
        let declared = self.child(one, "type")?;
        // `{ db }: { db: Client }` names one type for each key: only a plain one is read.
        if !param.path.is_empty() {
            return None;
        }
        let module = self.program.module(function.file)?;
        module
            .tree
            .subtree(declared.node)
            .filter(|n| module.tree.is(*n, "type_identifier"))
            .take(MAX_ORIGIN)
            .find_map(|node| {
                let name = module.tree.text(node);
                match module.binding(name, node)? {
                    Binding::Import { specifier, .. }
                        if self.program.import(function.file, specifier).is_none() =>
                    {
                        Some(Origin {
                            specifier,
                            direct: None,
                        })
                    }
                    _ => None,
                }
            })
    }

    /// The calls that follow `call` in its chain, the next one first.
    pub(super) fn chain(self, call: At) -> Vec<Step<'s>> {
        let mut out = Vec::new();
        let mut at = call;
        while out.len() < MAX_CHAIN {
            let Some(member) = self.around(at) else { break };
            let Some(object) = self.child(member, "object") else {
                break;
            };
            if self.bare(object) != self.bare(at) {
                break;
            }
            let (Some(next), Some(name)) = (self.around(member), self.child(member, "property"))
            else {
                break;
            };
            let runs = self.child(next, "function").map(|f| self.bare(f)) == Some(member);
            if self.kind(next) != "call_expression" || !runs {
                break;
            }
            out.push(Step {
                name: self.text(name),
                call: next,
            });
            at = next;
        }
        out
    }

    /// The places an expression goes on from: itself, and where the name it is given is used.
    pub(super) fn carried(self, at: At) -> Vec<At> {
        let mut out = vec![at];
        let mut from = at;
        // `const ref = doc(db, "orders", id)`, with `await` in front as well.
        while let Some(up) = self.around(from) {
            match self.kind(up) {
                "await_expression" => from = up,
                "variable_declarator" => {
                    let name = self.child(up, "name");
                    let Some((module, name)) = self.program.module(at.file).zip(name) else {
                        break;
                    };
                    if module.tree.is(name.node, "identifier") {
                        let text = module.tree.text(name.node);
                        let (uses, _) = module.uses_of(text, name.node, MAX_CHAIN);
                        out.extend(uses.into_iter().map(|node| At {
                            file: at.file,
                            node,
                        }));
                    }
                    break;
                }
                _ => break,
            }
        }
        out
    }

    pub(super) fn is_function(self, at: At) -> bool {
        is_function(self.kind(at))
    }
}
