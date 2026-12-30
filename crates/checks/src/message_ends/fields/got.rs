//! A message, or a part of one, that a function gets and sends on: `socket.on("say", (note) =>
//! io.emit("said", note))`. What is in it the senders of the first message show, and those are
//! only known when all code is read.

use super::given;
use super::taken::parameters;
use super::{Fields, Shape};
use crate::client_server::syntax::module::Param;
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::message_ends::code::{Code, Run};
use crate::message_ends::form::{End, Road};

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
    pub(in crate::message_ends) form: Form,
    /// Whether code that isn't followed may change it, unless it is text.
    pub(in crate::message_ends) is_open: bool,
    /// How many places hand the function to something that may run it.
    pub(in crate::message_ends) runs: usize,
}

/// What became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    AsItCame,
    /// `data.toString()`
    Text,
    /// `JSON.parse(data)`
    Parsed,
}

/// Where the text of a message is in the values that a handler gets: `event.data`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wired {
    pub(in crate::message_ends) fields: Vec<String>,
}

/// A function that something runs with each message that is received at a place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Gets {
    pub(in crate::message_ends) function: String,
    /// The repository, the road and the place where the message is received.
    pub(in crate::message_ends) of: (String, &'static str, Place),
    /// How many values of its own the function gets before those of the message.
    pub(in crate::message_ends) own: usize,
    /// For a road where a message is text.
    pub(in crate::message_ends) text: Option<Wired>,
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
            form: Form::AsItCame,
            is_open: false,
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
                Shape::Got(other) => Shape::Got(Got {
                    is_open: other.is_open,
                    ..got
                }),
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
            None => Shape::Got(Got {
                is_open: true,
                ..got
            }),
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

    /// `data.toString()` and `String(data)` of one that comes as bytes or as text.
    pub(super) fn text_of_got(&self, call: At, left: usize) -> Option<Shape> {
        let from = self.code.called_from(call);
        let is_string =
            from.is_some_and(|(package, path)| package.is_empty() && path == ["String"]);
        let of = match self.code.method(call) {
            Some((object, "toString")) => object,
            _ if is_string => self.code.argument(call, 0)?,
            _ => return None,
        };
        match self.shape(of, left) {
            Shape::Got(got) if got.form != Form::Parsed => Some(Shape::Got(Got {
                form: Form::Text,
                is_open: false,
                ..got
            })),
            _ => None,
        }
    }

    /// `JSON.parse(text)` of a message that comes as text.
    pub(super) fn parsed(&self, call: At, left: usize) -> Shape {
        let Some(text) = self.code.argument(call, 0) else {
            return Shape::Unknown;
        };
        match self.shape(text, left) {
            Shape::Got(got) if got.form != Form::Parsed => {
                let got = Got {
                    form: Form::Parsed,
                    is_open: false,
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
        text: None,
    })
}

/// The same on a road where a message is text: the value at `own`, or its field `field`.
pub(in crate::message_ends) fn gets_text(
    code: &Code<'_, '_>,
    handler: At,
    own: usize,
    field: &str,
    (road, place): (Road, Place),
) -> Option<Gets> {
    let fields = Some(field.to_string()).filter(|field| !field.is_empty());
    let repo = code.gap(None, road, handler, "").repo;
    Some(Gets {
        function: code.handler(handler)?,
        of: (repo, road.name, place),
        own: own + code.bound(handler)?,
        text: Some(Wired {
            fields: fields.into_iter().collect(),
        }),
    })
}

impl Shape {
    /// It goes out as the text of an object, so what came in as text is that object.
    pub(in crate::message_ends) fn is_sent_as_text(&mut self) {
        *self = match std::mem::replace(self, Shape::Unknown) {
            Shape::Got(got) if got.form != Form::Parsed => Shape::Got(Got {
                form: Form::Parsed,
                is_open: false,
                ..got
            }),
            _ => Shape::Unknown,
        };
    }
}
