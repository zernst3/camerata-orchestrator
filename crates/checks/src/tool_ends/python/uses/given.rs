//! What becomes of a tool call, its name or its arguments as the argument of a call.

use super::super::dicts::{dict, function, is_dict, is_log, members, outside};
use super::super::held::given_to_class;
use super::super::makers::fields_in_order;
use super::super::mended::searched;
use super::super::passed::given;
use super::super::roles::Role;
use super::quiet::is_raised;
use super::{Fate, Uses};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::At;
use crate::extract::python_program::{Argument, Bound, PythonProgram, Star, Value};
use crate::tool_ends::reasons::{is_callback, is_record, What, KEYS_READ, LOADED};
use crate::tool_ends::watching::{asks_leave, does, Does};
use Fate::{Loose, Understood};

impl<'s> Uses<'_, '_, '_, 's> {
    /// The value is an argument. What goes on with it after the call, or the end.
    pub(super) fn passed(
        &self,
        tree: &Syntax<'s>,
        value: At,
        what: What,
        held: bool,
        left: usize,
    ) -> Result<(NodeId, What), Fate> {
        let program = self.program();
        let call = call_around(tree, value);
        let of_name = matches!(what, What::Name | What::OfName);
        let made = if of_name { What::OfName } else { what };
        let is_told = matches!(what, What::OfName | What::Said);
        let arguments = program.arguments(call);
        let index = arguments.iter().position(|a| a.value == value.node);
        let name = outside(program, call).unwrap_or_default();
        let has_role = !held && self.flow.roles.of(call).is_some();
        // `re.search(r"\{.*\}", raw)`, which looks for no field.
        if matches!(what, What::Whole | What::Said)
            && !held
            && searched(program, call) == Some(value)
        {
            return Ok((call.node, What::Said));
        }
        match name.as_str() {
            // The arguments as a text.
            "json.dumps" | "orjson.dumps" | "yaml.dump" | "yaml.safe_dump" | "pprint.pformat"
                if what == What::Whole && !has_role =>
            {
                return Ok((call.node, What::Said));
            }
            "builtins.str" | "builtins.repr" | "builtins.format" | "json.dumps"
            | "urllib.parse.quote" => return Ok((call.node, made)),
            "builtins.int" | "builtins.float" | "builtins.min" | "builtins.max"
            | "builtins.sum" | "builtins.abs" | "builtins.round"
                if what == What::Field =>
            {
                return Ok((call.node, what));
            }
            "builtins.len"
            | "builtins.bool"
            | "builtins.isinstance"
            | "builtins.hasattr"
            | "builtins.type"
            | "builtins.id"
            | "builtins.callable" => return Err(Understood),
            "builtins.getattr" | "builtins.globals" if of_name && index != Some(0) => {
                return Err(Loose(LOADED.to_string()));
            }
            // `getattr(block, "thinking", None)`: a part of the call that is none of the arguments.
            "builtins.getattr"
                if !has_role && what == What::Whole && self.names_a_part(call, &arguments) =>
            {
                return Err(Understood);
            }
            "builtins.getattr" if !has_role => return Err(Loose(KEYS_READ.to_string())),
            "importlib.import_module" | "builtins.__import__" => {
                return Err(Loose(LOADED.to_string()));
            }
            "builtins.sorted" | "builtins.set" | "builtins.list" | "builtins.tuple"
            | "builtins.enumerate" | "builtins.map" | "builtins.any" | "builtins.all"
            | "builtins.next" | "builtins.filter"
                if !has_role =>
            {
                return match what {
                    // `set(args) - KNOWN` only asks which of them are there.
                    What::Whole if !held && is_first_of_a_difference(tree, call.node) => {
                        Err(Understood)
                    }
                    What::Whole if !held => Err(Loose(KEYS_READ.to_string())),
                    What::Calls => Err(Understood),
                    _ => Ok((call.node, what)),
                };
            }
            _ => {}
        }
        let key = arguments
            .get(index.unwrap_or(usize::MAX))
            .and_then(|a| a.name);
        if what == What::Whole && key.is_some_and(is_record) {
            return Err(Fate::Told(what.is_used()));
        }
        // `Command(name)` of an enum: the name in another form.
        if of_name && is_enum(program, call) {
            return Ok((call.node, made));
        }
        // `"... {}".format(name)` and `", ".join([name])`.
        let on = program
            .child(call, "function")
            .and_then(|c| program.child(c, "object"));
        let is_text = on.is_some_and(
            |on| matches!(program.value(on), Value::Code(c) if program.kind(c) == "string"),
        );
        if is_text {
            return Ok((call.node, made));
        }
        // One of the types of the SDKs is a dict with names for its keys.
        if is_dict(program, call) && !has_role {
            return if self.is_message(&members(program, call)) {
                Err(Understood)
            } else {
                Err(Loose(what.goes_to(&name)))
            };
        }
        Err(match self.argument(tree, value, what, held) {
            Loose(_) if what == What::Said && self.holds_values(call) => Fate::Told(
                what.goes_to(
                    program
                        .child(call, "function")
                        .map_or("", |c| program.source(c)),
                ),
            ),
            Loose(_) if is_told && !held => self.text_into(call, value, what, left),
            fate => fate,
        })
    }

    fn names_a_part(&self, call: At, arguments: &[Argument<'s>]) -> bool {
        let key = arguments.get(1).map(|a| At {
            node: a.value,
            ..call
        });
        key.is_some_and(|key| self.program().text(key).is_some())
    }

    /// `ChatMessage(message=text)`: a class of the repository that only holds what it gets.
    fn holds_values(&self, call: At) -> bool {
        let program = self.program();
        let class = program.child(call, "function").map(|c| program.value(c));
        let is_class = matches!(class, Some(Value::Code(class))
            if program.kind(class) == "class_definition");
        is_class && program.callee(call).is_none()
    }

    /// `output_callback(block)` on a line of its own: a function that the caller hands in, and
    /// whose result nobody takes.
    fn is_callback(&self, tree: &Syntax<'s>, call: At) -> bool {
        let program = self.program();
        let mut up = tree.parent(call.node);
        if tree.is(up, "await") {
            up = tree.parent(up);
        }
        let callee = program.child(call, "function");
        tree.is(up, "expression_statement")
            && callee.is_some_and(|callee| {
                let name = program.name_at(callee);
                let bound = name.map(|name| program.bound(callee.file, name));
                bound.is_some_and(|bound| matches!(bound, [Bound::Param { .. }]))
                    || is_callback(program.source(callee))
            })
    }

    /// Whether `TABLE.get(..)` takes one of several functions, all of them shown. What each does
    /// with a tool call is looked at where it is written.
    fn holds_functions(&self, call: At) -> bool {
        let program = self.program();
        let on = program.child(call, "function");
        let on = on.and_then(|on| program.child(on, "object"));
        let table = on.and_then(|on| dict(program, on));
        table
            .map(|table| members(program, table))
            .is_some_and(|table| {
                let mut values = table.list.iter();
                table.whole && values.all(|(_, at)| function(program, *at).is_some())
            })
    }

    /// A text made from the name or the arguments goes into a function of the repository.
    pub(super) fn text_into(&self, call: At, value: At, what: What, left: usize) -> Fate {
        let program = self.program();
        let into = self.flow.roles.callee(call).and_then(|function| {
            let given = given(program, call, function);
            let (index, _) = given.into_iter().find(|(_, at)| *at == value)?;
            let name = program.parameters(function).get(index)?.name;
            Some((program.tree(function.file)?, function, name))
        });
        match into {
            Some((tree, function, name)) => {
                let key = (function.node, name);
                self.everywhere(tree, function.file, key, what, false, left)
            }
            None => {
                let callee = program.child(call, "function");
                Loose(what.goes_to(callee.map_or("", |c| program.source(c))))
            }
        }
    }

    /// `value` is the value of an argument, or the `*list` or `**dict` around it. Where any tool
    /// may be called, a function out of sight that gives nothing back is only told of the call.
    pub(super) fn argument(&self, tree: &Syntax<'s>, value: At, what: What, held: bool) -> Fate {
        let fate = self.argument_of(tree, value, what, held);
        let Loose(reason) = fate else {
            return fate;
        };
        let program = self.program();
        let call = call_around(tree, value);
        let callee = program.child(call, "function");
        // `if not await approve(name, args): continue`: a person is asked and nothing runs there.
        if callee.is_some_and(|c| asks_leave(program.source(c))) && self.only_decides(tree, call) {
            return Fate::Told(reason);
        }
        let names = self.flow.names(value);
        let for_any = names.listed().is_none() && !names.is_rest();
        let (Some(callee), true) = (callee, for_any && what != What::Calls) else {
            return Loose(reason);
        };
        let mut up = tree.parent(call.node);
        if tree.is(up, "await") {
            up = tree.parent(up);
        }
        let is_dropped = tree.is(up, "expression_statement");
        // `complete(args)` may put more into them.
        let first = program.arguments(call).first().map(|a| a.value);
        let may_change = what == What::Whole
            && first == Some(value.node)
            && !matches!(
                program.kind(value),
                "dictionary" | "list" | "tuple" | "call" | "string"
            );
        match (does(program.source(callee)), is_dropped) {
            (Does::Keeps, true) => Understood,
            (Does::Keeps, false) => Fate::Told(reason),
            (Does::NotSaid, true) if !may_change => Fate::Told(reason),
            _ => Loose(reason),
        }
    }

    /// Whether the answer of a call is only asked for: in a condition, or under a name that is.
    fn only_decides(&self, tree: &Syntax<'s>, call: At) -> bool {
        let program = self.program();
        let mut node = call.node;
        while tree.is(tree.parent(node), "await") {
            node = tree.parent(node);
        }
        let up = tree.parent(node);
        if !tree.is(up, "assignment") {
            return is_condition(tree, node);
        }
        let name = tree.child(up, "left").map(|node| At { node, ..call });
        let Some((at, name)) = name.and_then(|at| Some((at, program.name_at(at)?))) else {
            return false;
        };
        let mut places = program.places(call.file, name).filter(|n| *n != at.node);
        places.all(|place| is_condition(tree, place))
    }

    fn argument_of(&self, tree: &Syntax<'s>, value: At, what: What, held: bool) -> Fate {
        let program = self.program();
        let call = call_around(tree, value);
        let callee = program.child(call, "function");
        let text = callee.map_or("", |c| program.source(c));
        let star = match tree.kind(value.node) {
            "list_splat" => Star::One,
            "dictionary_splat" => Star::Two,
            _ => Star::None,
        };
        if is_log(text) || is_raised(tree, call.node) {
            return Understood;
        }
        // `later.append(call)`: what runs from that list later is looked at there.
        let list = callee.filter(|_| text.ends_with(".append"));
        let list = list.and_then(|callee| program.child(callee, "object"));
        if list.is_some_and(|list| self.flow.roles.of(list) == Some(Role::Calls)) {
            return Understood;
        }
        if !held && self.flow.roles.of(call).is_some() {
            return Understood;
        }
        if self.known.table_calls.contains(&call) && star != Star::One {
            return if held {
                Loose(what.goes_to(text))
            } else {
                Understood
            };
        }
        if !held && self.flow.roles.is_kept_by(call) {
            return Understood;
        }
        let method = callee
            .and_then(|c| program.child(c, "attribute"))
            .map(|m| program.source(m));
        let is_first = program.arguments(call).first().map(|a| a.value) == Some(value.node);
        if method == Some("get") && what == What::Name && is_first && !held {
            return self.index(tree, call, what);
        }
        if method == Some("get") && what == What::OfName && is_first && self.holds_functions(call) {
            return Understood;
        }
        if let Some(function) = self.flow.roles.callee(call).filter(|_| star != Star::One) {
            return self.into(call, function, value, star, what, held);
        }
        let choices = self.flow.roles.choices(call);
        if !choices.is_empty() && star != Star::One {
            let mut fates = choices
                .iter()
                .map(|function| self.into(call, *function, value, star, what, held));
            let unclear = fates.find(|fate| !matches!(fate, Understood));
            return unclear.unwrap_or(Understood);
        }
        if matches!(what, What::Name | What::OfName | What::Said) && self.adds_to_a_list(call) {
            return Understood;
        }
        let key = callee.and_then(|c| program.child(c, "subscript"));
        let key = key.and_then(|k| program.text(k));
        let is_own = [method, key.as_deref()]
            .into_iter()
            .flatten()
            .any(|key| self.known.own_keys.contains(key));
        if is_own && what == What::Whole {
            return Fate::OwnCode(what.goes_to(text));
        }
        if self.is_callback(tree, call) {
            return Fate::Told(what.goes_to(text));
        }
        Loose(what.goes_to(text))
    }

    /// It goes into a function of the repository, whose own uses of it are looked at there.
    pub(super) fn into(
        &self,
        call: At,
        function: At,
        value: At,
        star: Star,
        what: What,
        held: bool,
    ) -> Fate {
        let program = self.program();
        let name = program
            .child(function, "name")
            .map_or("a function", |n| program.source(n));
        if held || matches!(what, What::OfName | What::Said) {
            return Loose(what.goes_to(name));
        }
        if star == Star::Two {
            // Its parameters are the fields.
            return Understood;
        }
        let given = given(program, call, function);
        let parameters = program.parameters(function);
        let Some((index, _)) = given.into_iter().find(|(_, at)| *at == value) else {
            let takes_more = parameters.iter().any(|p| p.star != Star::None);
            return if takes_more {
                Loose(what.goes_to(name))
            } else {
                Understood
            };
        };
        let Some(parameter) = parameters.get(index) else {
            return Loose(what.goes_to(name));
        };
        // Where it arrives it has a role, or nothing is known about what is done with it.
        let mut places = program
            .places(function.file, (function.node, parameter.name))
            .filter(|node| *node != parameter.node)
            .map(|node| At { node, ..function })
            .peekable();
        let is_understood =
            places.peek().is_none() || places.any(|at| self.flow.roles.of(at).is_some());
        if is_understood {
            Understood
        } else {
            Loose(what.goes_to(name))
        }
    }
}

/// `value - other`.
fn is_first_of_a_difference(tree: &Syntax<'_>, value: NodeId) -> bool {
    let up = tree.parent(value);
    let operator = tree.child(up, "operator").map(|o| tree.text(o));
    tree.is(up, "binary_operator") && tree.field(value) == "left" && operator == Some("-")
}

/// The call that makes an object of a class with nothing but fields, when `value` is one of them:
/// `Parsed(ok=True, value=args)`.
pub(super) fn keeps_it(program: &PythonProgram<'_>, tree: &Syntax<'_>, value: At) -> Option<At> {
    let call = call_around(tree, value);
    let class = program
        .child(call, "function")
        .map(|callee| program.value(callee));
    let Some(Value::Code(class)) = class.filter(|_| program.callee(call).is_none()) else {
        return None;
    };
    if program.kind(class) != "class_definition" {
        return None;
    }
    let mut fields = fields_in_order(program, class).into_iter();
    fields
        .any(|(key, _)| given_to_class(program, call, key) == Some(value))
        .then_some(call)
}

/// The call that `value` is an argument of.
fn call_around(tree: &Syntax<'_>, value: At) -> At {
    let mut node = tree.parent(value.node);
    while !tree.is(node, "call") && node != tree.root() {
        node = tree.parent(node);
    }
    At { node, ..value }
}

/// Whether a call takes a member of an enum of the repository by its value.
fn is_enum(program: &PythonProgram<'_>, call: At) -> bool {
    let class = program.child(call, "function").map(|c| program.value(c));
    let Some(Value::Code(class)) = class else {
        return false;
    };
    let bases = program.child(class, "superclasses");
    program.kind(class) == "class_definition"
        && bases.is_some_and(|bases| program.source(bases).contains("Enum"))
}

/// Whether what stands at `node` is all or part of what a branch asks.
fn is_condition(tree: &Syntax<'_>, node: NodeId) -> bool {
    let mut node = node;
    loop {
        let up = tree.parent(node);
        match tree.kind(up) {
            "parenthesized_expression"
            | "boolean_operator"
            | "not_operator"
            | "comparison_operator" => node = up,
            // `answer.approved`.
            "attribute" if tree.field(node) == "object" => node = up,
            "conditional_expression" => return tree.children(up).nth(1) == Some(node),
            _ => return tree.field(node) == "condition",
        }
    }
}
