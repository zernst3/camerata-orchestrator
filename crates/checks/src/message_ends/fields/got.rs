//! A message, or a part of one, that a function gets and sends on: `socket.on("say", (note) =>
//! io.emit("said", note))`. What is in it the senders of the first message show, and those are
//! only known when all code is read.

use super::given;
use super::taken::parameters;
use super::{Fields, Shape};
use crate::client_server::syntax::module::Param;
use crate::client_server::syntax::{At, FileId, Value};
use crate::client_server::Place;
use crate::message_ends::code::{Code, Run};
use crate::message_ends::form::End;

/// Names for names.
const MAX_NAMES: usize = 4;
/// Places of the name of one function.
const MAX_USES: usize = 100;

/// The value that a function gets as one of its parameters, or a part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Got {
    /// The function, by its file and where it starts there.
    pub(in crate::message_ends) function: String,
    /// Which of its parameters it is.
    pub(in crate::message_ends) parameter: usize,
    pub(in crate::message_ends) fields: Vec<String>,
    /// Whether it is taken apart: `JSON.parse(text)`.
    pub(in crate::message_ends) is_parsed: bool,
    /// How many places hand the function to something that may run it.
    pub(in crate::message_ends) runs: usize,
}

/// A function that something runs with each message that is received at a place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Gets {
    pub(in crate::message_ends) function: String,
    /// The repository, the road and the place where the message is received.
    pub(in crate::message_ends) of: (String, &'static str, Place),
    /// How many values of its own the function gets before those of the message.
    pub(in crate::message_ends) own: usize,
}

impl given::Look<'_, '_, '_> {
    /// The value of a parameter that no caller gives. `at` is the place that sends it.
    pub(super) fn got(&self, at: At, (file, param): (FileId, &Param<'_>)) -> Shape {
        let of = At {
            file,
            node: param.function,
        };
        let is_plain = param.default.is_none() && param.path.iter().all(|key| *key != "*");
        let Some(function) = self.code.handler(of).filter(|_| is_plain) else {
            return Shape::Unknown;
        };
        let runs = self.code.runs_of(of);
        if self.is_kept_or_looked_through(of)
            || runs.iter().any(|run| !matches!(run, Run::Handed(_)))
        {
            return Shape::Unknown;
        }
        let got = Got {
            function,
            parameter: param.index,
            fields: param.path.iter().map(ToString::to_string).collect(),
            is_parsed: false,
            runs: runs.len(),
        };
        // Its own names lead to each other: `const note = message`.
        let parameter = program_parameter(self.code, of, param.index);
        if self.is_set_anew(parameter.unwrap_or(at)) {
            return Shape::Unknown;
        }
        match parameter {
            Some(name) => self.after(name, got),
            // `({ note }) => ...`: the name holds only this part.
            None => match self.after(
                at,
                Got {
                    fields: Vec::new(),
                    ..got.clone()
                },
            ) {
                Shape::Got(_) => Shape::Got(got),
                Shape::Fields(fields) => Shape::Fields(Fields {
                    from: vec![got],
                    ..fields
                }),
                _ => Shape::Unknown,
            },
        }
    }

    /// `message = JSON.parse(message)`
    fn is_set_anew(&self, name: At) -> bool {
        let Some(module) = self.code.program.module(name.file) else {
            return true;
        };
        let tree = &module.tree;
        let (uses, all) = module.uses_of(tree.text(name.node), name.node, MAX_USES);
        let is_set = |node| {
            let up = tree.parent(node);
            tree.child(up, "left") == Some(node) && tree.kind(up).ends_with("assignment_expression")
        };
        !all || uses.into_iter().any(is_set)
    }

    /// Whether something else than a call has the function, `app.locals.say = say`, or it takes
    /// its values from `arguments`.
    fn is_kept_or_looked_through(&self, function: At) -> bool {
        let Some(module) = self.code.program.module(function.file) else {
            return true;
        };
        let tree = &module.tree;
        let is_all = |node| tree.is(node, "identifier") && tree.text(node) == "arguments";
        if tree.subtree(function.node).any(is_all) {
            return true;
        }
        let up = tree.parent(function.node);
        let name = tree.child(function.node, "name").or_else(|| {
            let is_named = tree.is(up, "variable_declarator");
            tree.child(up, "name").filter(|_| is_named)
        });
        let Some(name) = name.filter(|name| tree.is(*name, "identifier")) else {
            return false;
        };
        let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
        let is_kept = |node| {
            let up = tree.parent(node);
            let is_given = |field| tree.child(up, field) == Some(node);
            tree.is(up, "assignment_expression") && is_given("right")
                || tree.is(up, "variable_declarator") && is_given("value")
        };
        !all || uses.into_iter().any(is_kept)
    }

    /// The same after what the function does with it: `note.at = now()`.
    fn after(&self, from: At, got: Got) -> Shape {
        match self.changes_of_a_value(from) {
            None => Shape::Unknown,
            Some(fields) if fields.is_empty() => Shape::Got(got),
            Some(fields) => match got.fields.first() {
                Some(first) if fields.contains(first) => Shape::Unknown,
                Some(_) => Shape::Got(got),
                None => {
                    let all = fields.into_iter().map(|field| (field, Shape::Unknown));
                    Shape::Fields(Fields {
                        all: all.collect(),
                        from: vec![got],
                        ..Fields::default()
                    })
                }
            },
        }
    }

    /// `JSON.parse(text)` of a message that comes as text.
    pub(super) fn parsed(&self, call: At, left: usize) -> Shape {
        let Some(text) = self.code.argument(call, 0) else {
            return Shape::Unknown;
        };
        match self.shape(text_of(self.code, text), left) {
            Shape::Got(got) if !got.is_parsed => {
                let got = Got {
                    is_parsed: true,
                    ..got
                };
                self.after(call, got)
            }
            _ => Shape::Unknown,
        }
    }
}

/// The name of a parameter where the function declares it.
fn program_parameter(code: &Code<'_, '_>, function: At, index: usize) -> Option<At> {
    let module = code.program.module(function.file)?;
    let parameter = *parameters(module, function.node).get(index)?;
    let tree = &module.tree;
    let node = tree.child(parameter, "pattern").unwrap_or(parameter);
    tree.is(node, "identifier")
        .then_some(At { node, ..function })
}

/// `data` of `data.toString()` and of `String(data)`, also under another name.
pub(in crate::message_ends) fn text_of(code: &Code<'_, '_>, at: At) -> At {
    let mut at = at;
    for _ in 0..MAX_NAMES {
        let Value::Code(made) = code.program.value(at) else {
            return at;
        };
        let is_string = code
            .called_from(made)
            .is_some_and(|(package, path)| package.is_empty() && path == ["String"]);
        let of = match code.method(made) {
            Some((object, "toString")) => Some(object),
            _ if is_string => code.argument(made, 0),
            _ => None,
        };
        match of {
            Some(of) => at = of,
            None => return at,
        }
    }
    at
}

/// That `handler` gets the message that the end `of` receives. `own` of its values are none of the
/// message.
pub(in crate::message_ends) fn gets(
    code: &Code<'_, '_>,
    handler: At,
    own: usize,
    of: &End,
) -> Option<Gets> {
    Some(Gets {
        function: code.handler(handler)?,
        of: (of.repo.clone(), of.road.name, of.place.clone()),
        own: own + code.bound(handler)?,
    })
}
