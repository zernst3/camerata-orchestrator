//! Which expressions are a tool call of a model, its name and its arguments.
//!
//! A tool call is known by how the SDKs give it: an item whose `type` the code compares with
//! `tool_use` or `function_call`, or one out of `tool_calls`. From there the name and the
//! arguments are followed through names, patterns and the parameters of the repository's own
//! functions. An expression that is not reached from such a place has no role.

use std::cell::{OnceCell, Ref, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

mod carriers;
pub(super) mod copies;
mod forms;
mod helpers;
mod named;
mod origins;
mod results;
pub(super) use self::helpers::MAX_HELPER_STEPS;

use self::carriers::Carrier;
use self::copies::{put_together, Copy};
use self::forms::{is_a_list, returned};
use super::aside::{keeps_calls, list_of, Lists};
use super::held::Held;
use super::mended::is_mended;
use super::objects::{at_times, constant, either, members, object, pattern_of_rest, says_nothing};
use super::parts::OfTools;
use super::protocol::Handlers;
use crate::client_server::syntax::module::{is_function, Binding, Module, Param, Scoped};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{given, Given, ParamRef};
use crate::tool_ends::added::{Added, By, Writes, ANY, OTHERS};
use crate::tool_ends::memo::Memo;
use crate::tool_ends::order::{one_runs_always, runs_always, Before, Reached};
use crate::tool_ends::words::{self, is_call_class, is_call_type, is_list, is_text_type, Part};

/// Stands for fields of several names.
const NO_NAME: &str = "";

/// Functions followed for the keys they add to an object they are given.
const MAX_ADDING: usize = 3;

/// What an expression is in a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Role<'s> {
    /// Several tool calls.
    Calls,
    /// One tool call, or its `function` part.
    Call,
    /// The message that asks a server for a tool: `{ params: { name, arguments } }`.
    Message,
    /// The `params` of such a message, with the arguments as an object.
    Asked,
    Name,
    /// The arguments as the text the model wrote.
    Raw,
    /// The arguments, with the keys the code has added or replaced itself.
    Args(Added<&'s str>),
    /// What a check of the arguments gives: `safeParse(...)`, with the schema.
    Result(At, Added<&'s str>),
    /// The arguments after a check by this schema.
    /// With what the code sets by itself before the check.
    Checked(At, Added<&'s str>),
    /// The arguments after a check by one of several schemas, which left nothing else in them.
    Sifted,
    /// One field of the arguments, and who gives it.
    Field(&'s str, By),
    /// An object with the arguments under this key.
    Around(&'static str),
}

impl Role<'_> {
    /// A tool call, by itself or among others.
    pub(super) fn is_a_call(&self) -> bool {
        matches!(self, Role::Calls | Role::Call | Role::Message | Role::Asked)
    }

    /// What a place is that gets this from one side and `other` from another. Which of them is read
    /// first says nothing.
    fn or(self, other: Self) -> Self {
        let of_others = |mut all: Added<_>| {
            all.set(OTHERS, false);
            Role::Args(all)
        };
        let is_field = |role: &Self| matches!(role, Role::Field(..));
        match (self, other) {
            (one, other) if one == other => one,
            (Role::Args(mut all), Role::Args(more)) => {
                all.join(more);
                Role::Args(all)
            }
            (Role::Args(all), Role::Field(..)) | (Role::Field(..), Role::Args(all)) => {
                of_others(all)
            }
            (one, other) if one.is_sifted() && other.is_sifted() => Role::Sifted,
            (one, other)
                if (one.is_sifted() && is_field(&other))
                    || (is_field(&one) && other.is_sifted()) =>
            {
                of_others(Added::default())
            }
            // One further on may give all of the arguments.
            (one, other) if is_field(&one) || is_field(&other) => Role::Field(NO_NAME, By::Others),
            // What is not checked may bring any field, and what is parsed in one place is no text.
            (one, other) if one.rank() <= other.rank() => one,
            (_, other) => other,
        }
    }

    /// The one that says most comes first.
    fn rank(&self) -> usize {
        match self {
            Role::Args(_) => 0,
            Role::Around(_) => 1,
            Role::Checked(..) => 2,
            Role::Sifted => 3,
            Role::Result(..) => 4,
            Role::Raw => 5,
            Role::Call => 6,
            Role::Calls => 7,
            Role::Asked => 8,
            Role::Message => 9,
            Role::Name => 10,
            Role::Field(..) => 11,
        }
    }

    /// The tool call or its arguments as a whole.
    pub(super) fn is_whole(&self) -> bool {
        matches!(
            self,
            Role::Call
                | Role::Message
                | Role::Asked
                | Role::Raw
                | Role::Args(_)
                | Role::Checked(..)
                | Role::Sifted
                | Role::Result(..)
        )
    }

    /// Only fields that a schema of the code names are left in it.
    pub(super) fn is_sifted(&self) -> bool {
        matches!(self, Role::Checked(..) | Role::Sifted)
    }
}

pub(super) struct Roles<'p, 's> {
    program: &'p Program<'s>,
    known: Memo<Role<'s>>,
    /// What a parameter gets from code that calls the function through a table.
    handed: RefCell<HashMap<(At, usize), Role<'s>>>,
    of_tools: RefCell<OfTools>,
    /// Where code writes to the object a name holds.
    writes: Writes<Scoped<'s>, Write<'s>>,
    /// The functions that give back what they get.
    helpers: RefCell<HashMap<At, helpers::Given<'s>>>,
    /// The forms of an object that keeps a tool call.
    carriers: RefCell<Option<Rc<Vec<Carrier<'s>>>>>,
    held: Held<'s>,
    lists: OnceCell<Lists>,
    handlers: Handlers,
}

/// A place that sets keys in an object.
struct Write<'s> {
    /// The assignment or the call.
    node: NodeId,
    keys: Added<&'s str>,
}

impl<'p, 's> Roles<'p, 's> {
    pub(super) fn new(program: &'p Program<'s>) -> Self {
        Roles {
            program,
            known: Memo::default(),
            handed: RefCell::default(),
            of_tools: RefCell::default(),
            writes: RefCell::default(),
            helpers: RefCell::default(),
            carriers: RefCell::default(),
            held: Held::default(),
            lists: OnceCell::default(),
            handlers: Handlers::new(program),
        }
    }

    /// Say that parameter `index` of `function` gets `role`. True when that is new.
    pub(super) fn hand(&self, function: At, index: usize, role: Role<'s>) -> bool {
        let known = self.handed.borrow().get(&(function, index)).cloned();
        let role = known.clone().map_or(role.clone(), |known| known.or(role));
        let is_new = known.as_ref() != Some(&role);
        if is_new {
            self.handed.borrow_mut().insert((function, index), role);
            // What was worked out without it may be wrong now.
            self.known.clear();
        }
        is_new
    }

    /// Where the code takes the schema out of a described tool, whichever it is.
    pub(super) fn own_schemas(&self) -> Ref<'_, HashSet<At>> {
        Ref::map(self.of_tools.borrow(), |of| &of.schemas)
    }

    /// The tools of which `call` may call a function beside the one that runs them.
    pub(super) fn tools_of(&self, call: At) -> BTreeSet<usize> {
        let of_tools = self.of_tools.borrow();
        of_tools.calls.get(&call).cloned().unwrap_or_default()
    }

    /// The objects that are made of described tools, each with the tools it may be.
    pub(super) fn made_of_tools(&self) -> Ref<'_, HashMap<At, BTreeSet<usize>>> {
        Ref::map(self.of_tools.borrow(), |of| &of.made)
    }

    pub(super) fn know_of_tools(&self, taken: OfTools) {
        self.of_tools.replace(taken);
    }

    pub(super) fn handlers(&self) -> &Handlers {
        &self.handlers
    }

    /// Whether the code at `function` runs a tool that something hands it.
    pub(super) fn is_handed(&self, function: At) -> bool {
        self.handed.borrow().keys().any(|(to, _)| *to == function)
    }

    /// What the expression at `at` is.
    pub(super) fn of(&self, at: At) -> Option<Role<'s>> {
        let module = self.program.module(at.file)?;
        let at = At {
            file: at.file,
            node: module.bare(at.node),
        };
        if self.known.is_idle() && self.carriers.borrow().is_none() {
            // They are looked for first: in the middle of a question some answers are missing.
            self.carriers();
        }
        self.known.ask(at, &|at| {
            let module = self.program.module(at.file)?;
            // `args.id = ...` writes it.
            let tree = &module.tree;
            let is_set = tree.field(at.node) == "left"
                && tree.is(tree.parent(at.node), "assignment_expression");
            let found = self.look(module, at);
            let found = found.or_else(|| self.asked_by_hand(module, at));
            found.filter(|role| !is_set || !matches!(role, Role::Field(..)))
        })
    }

    /// `params` where the code has asked whether the message calls a tool.
    fn asked_by_hand(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let name = match tree.kind(at.node) {
            "identifier" => Some(at.node),
            "member_expression" => tree.child(at.node, "property"),
            "subscript_expression" => tree.child(at.node, "index"),
            _ => None,
        };
        let is_params = plain_key(tree.text(name?)) == "params";
        (is_params && self.handlers.is_in_a_call(tree, at)).then_some(Role::Asked)
    }

    fn look(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let child = |field| tree.child(at.node, field).map(here);
        match tree.kind(at.node) {
            "identifier" | "shorthand_property_identifier" => self.name(module, at),
            "member_expression" => {
                let object = child("object")?;
                let key = tree.text(tree.child(at.node, "property")?);
                // `args.toString` in `args.toString()` is no field.
                let up = tree.parent(at.node);
                let is_method = tree.is(up, "call_expression") && tree.field(at.node) == "function";
                let found = self.member(module, at, object, key);
                found.filter(|role| !(is_method && matches!(role, Role::Field(..))))
            }
            "subscript_expression" => {
                let object = child("object")?;
                let index = tree.child(at.node, "index")?;
                if tree.is(index, "string") {
                    return self.member(module, at, object, plain_key(tree.text(index)));
                }
                matches!(self.of(object)?, Role::Calls).then_some(Role::Call)
            }
            "binary_expression" => {
                let operator = tree.text(tree.child(at.node, "operator")?);
                if !matches!(operator, "??" | "||") {
                    return None;
                }
                self.one_of(child("left")?, child("right")?)
            }
            "ternary_expression" => self.one_of(child("consequence")?, child("alternative")?),
            "call_expression" => self.called(module, at),
            "object" => self.spread(module, at),
            _ => None,
        }
    }

    /// `earlier ?? args`: the arguments, or something whose keys are the code's own.
    fn one_of(&self, one: At, other: At) -> Option<Role<'s>> {
        match (self.of(one), self.of(other)) {
            (Some(Role::Args(mut added)), None) => {
                self.mix(&mut added, other);
                Some(Role::Args(added))
            }
            (None, Some(Role::Args(mut added))) => {
                self.mix(&mut added, one);
                Some(Role::Args(added))
            }
            // `typeof args === "string" ? JSON.parse(args) : args`, either way round.
            (Some(Role::Raw), Some(Role::Args(added))) => Some(Role::Args(added)),
            // `args.input ?? args`: some models put the arguments one step deeper.
            (Some(Role::Field(..)), Some(Role::Args(mut added)))
            | (Some(Role::Args(mut added)), Some(Role::Field(..))) => {
                added.set(ANY, false);
                Some(Role::Args(added))
            }
            // `parsed(args.list) ?? args.list` may be another thing than the field.
            (Some(Role::Field(..)), None) if !is_plain(self.program, other) => None,
            (None, Some(Role::Field(..))) if !is_plain(self.program, one) => None,
            (Some(Role::Field(key, _)), Some(Role::Field(second, _))) if key != second => None,
            (one, other) => one.or(other),
        }
    }

    fn mix(&self, added: &mut Added<&'s str>, other: At) {
        if !says_nothing(self.program, other) {
            added.set(ANY, false);
        }
    }

    /// `{ ...args, userId }`: the arguments, with keys the code sets.
    fn spread(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let spreads = tree
            .children(at.node)
            .filter(|n| tree.is(*n, "spread_element"));
        let mut added =
            spreads
                .filter_map(|n| tree.children(n).next())
                .find_map(|node| {
                    match self.of(At {
                        file: at.file,
                        node,
                    })? {
                        Role::Args(added) => Some(added),
                        Role::Checked(..) | Role::Sifted => Some(Added::default()),
                        _ => None,
                    }
                })?;
        added.set_all(self.keys(at));
        for (key, _) in at_times(self.program, at) {
            added.set(key, false);
        }
        if self.hides_keys(at) {
            added.set(ANY, false);
        }
        Some(Role::Args(added))
    }

    /// `Object.assign({}, args, { userId })`: the same.
    fn assigned(&self, module: &Module<'s>, call: At) -> Option<Role<'s>> {
        let parts = module.arguments(call.node);
        let mut added = None;
        for node in &parts {
            match self.of(At {
                node: *node,
                ..call
            }) {
                Some(Role::Args(keys)) => added = Some(keys),
                Some(role) if role.is_sifted() => added = Some(Added::default()),
                _ => {}
            }
        }
        let mut added = added?;
        for node in parts {
            let at = At { node, ..call };
            match object(self.program, at) {
                Some(object) => {
                    added.set_all(self.keys(object));
                    if self.hides_keys(object) {
                        added.set(ANY, false);
                    }
                }
                None if self.of(at).is_none() => added.set(ANY, false),
                None => {}
            }
        }
        Some(Role::Args(added))
    }

    /// Whether the object at `at` gets keys that the code does not show: `[key]: value`, or a
    /// spread of something else than the arguments and an object written out.
    fn hides_keys(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return true;
        };
        let tree = &module.tree;
        tree.children(at.node).any(|part| match tree.kind(part) {
            "spread_element" => tree.children(part).next().is_some_and(|from| {
                let from = At { node: from, ..at };
                self.of(from).is_none()
                    && either(self.program, from).is_none()
                    && object(self.program, from)
                        .is_none_or(|object| !members(self.program, object).whole)
            }),
            "pair" => tree
                .child(part, "key")
                .is_some_and(|key| tree.is(key, "computed_property_name")),
            _ => false,
        })
    }

    fn keys(&self, object: At) -> impl Iterator<Item = &'s str> {
        let keys = members(self.program, object).list.into_iter();
        keys.map(|(key, _)| key)
    }

    fn member(&self, module: &Module<'s>, at: At, object: At, key: &'s str) -> Option<Role<'s>> {
        if is_list(key) {
            return Some(Role::Calls);
        }
        if let Some(role) = self.of(object) {
            return part(&role, key);
        }
        let tree = &module.tree;
        if is_a_list(tree, object.node) {
            return None;
        }
        // `call.function.name` beside `call.function.arguments`, wherever the call comes from.
        let inner = module.bare(object.node);
        if matches!(key, "name" | "arguments")
            && tree.is(inner, "member_expression")
            && tree
                .child(inner, "property")
                .is_some_and(|p| tree.text(p) == "function")
            && self.reads_function_arguments(module, at.node)
        {
            return part(&Role::Call, key);
        }
        // `const call = { name: block.name, input: block.input }`.
        match self.program.value(at) {
            Value::Code(value) if value != at => {
                let role = self.of(value)?;
                Some(self.set_since(at.file, key, role))
            }
            // `options.body` of a function that is called with `{ body: args }`.
            Value::Param(file, param) if file == at.file && !param.path.is_empty() => {
                let node = param.function;
                let given = self.given_by_callers(At { file, node }, &param);
                let given = given.map(|role| self.set_since(at.file, key, role));
                given.or_else(|| self.carried(module, at, object, key))
            }
            _ => self
                .of_result(object, key)
                .or_else(|| self.carried(module, at, object, key)),
        }
    }

    /// Whether the function around `node` reads `<something>.function.arguments`.
    fn reads_function_arguments(&self, module: &Module<'s>, node: NodeId) -> bool {
        let tree = &module.tree;
        let around = module.function_of(node).unwrap_or(tree.root());
        let (start, end) = tree.span(around);
        module.members_called("arguments").iter().any(|n| {
            let (from, to) = tree.span(*n);
            start <= from
                && to <= end
                && tree.child(*n, "object").is_some_and(|o| {
                    let text = tree.text(o);
                    text.ends_with(".function") || text.ends_with("?.function")
                })
        })
    }

    fn called(&self, module: &Module<'s>, at: At) -> Option<Role<'s>> {
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        let first = module.arguments(at.node).first().copied().map(here);
        let callee = module.bare(tree.child(at.node, "function")?);
        if tree.is(callee, "member_expression") {
            let on = here(tree.child(callee, "object")?);
            let method = tree.text(tree.child(callee, "property")?);
            if method == "parse" && tree.text(on.node) == "JSON" {
                return match self.of(first?) {
                    Some(Role::Raw) => Some(Role::Args(Added::default())),
                    None if is_mended(self.program, self, first?) => {
                        Some(Role::Args(Added::default()))
                    }
                    // What a text holds is another thing than the text.
                    Some(Role::Field(..)) => None,
                    other => other,
                };
            }
            if method == "assign" && tree.text(on.node) == "Object" {
                return self.assigned(module, at);
            }
            // `Object.fromEntries(Object.entries(args))` has the same keys.
            if method == "fromEntries" && tree.text(on.node) == "Object" {
                return self.copied(&put_together(module, first?)?, None);
            }
            match method {
                "parse" | "parseAsync" | "safeParse" | "safeParseAsync" => {
                    let checks = first.and_then(|first| self.of(first));
                    if let Some(role) = checks.filter(Role::is_whole) {
                        let added = match role {
                            Role::Args(added) => added,
                            _ => Added::default(),
                        };
                        return Some(if method.starts_with("safe") {
                            Role::Result(on, added)
                        } else {
                            Role::Checked(on, added)
                        });
                    }
                }
                "find" | "findLast" | "filter" => {
                    let picks = first.is_some_and(|f| self.compares_type(module, f.node, None));
                    if picks || self.of(on) == Some(Role::Calls) {
                        return Some(if method == "filter" {
                            Role::Calls
                        } else {
                            Role::Call
                        });
                    }
                }
                "at" | "shift" | "pop" if self.of(on) == Some(Role::Calls) => {
                    return Some(Role::Call);
                }
                "slice" | "splice" | "toReversed" | "concat"
                    if self.of(on) == Some(Role::Calls) =>
                {
                    return Some(Role::Calls);
                }
                _ => {}
            }
        }
        if tree.text(callee) == "structuredClone" {
            return self.of(first?);
        }
        // `parseArguments(call.function.arguments)`.
        let function = self.callee(at)?;
        // `clean(value)` inside of `clean` gets a part of what `clean` was called with.
        let is_within = function.file == at.file && {
            let (from, to) = tree.span(function.node);
            let (start, end) = tree.span(at.node);
            from <= start && end <= to
        };
        if is_within {
            first.and_then(|first| self.of(first))?;
        }
        if let Some(role) = self.handed_on(module, at, function) {
            return role;
        }
        let returns = self.program.returns(function).into_iter();
        let mut returns = returns.filter(|r| self.checks_what_it_gets(module, at, function, *r));
        let role = |given| match self.given_under(module, at, function, given) {
            Some(own) => own.and_then(|own| self.of(own)),
            None => self.of(given),
        };
        let role = returned(returns.by_ref().filter_map(role))?;
        let is_of_others = matches!(role, Role::Args(_) | Role::Checked(..) | Role::Sifted)
            && self.only_others_give(module, at, function);
        (!is_of_others).then_some(role)
    }

    /// Whether the code in `node` compares the `type` of `name`, or of anything when no name is
    /// given, with the type of a tool call.
    fn compares_type(&self, module: &Module<'s>, node: NodeId, name: Option<&str>) -> bool {
        let tree = &module.tree;
        let is_type = |n: NodeId| {
            let n = module.bare(n);
            tree.is(n, "member_expression")
                && tree
                    .child(n, "property")
                    .is_some_and(|p| tree.text(p) == "type")
                && name.is_none_or(|name| {
                    tree.child(n, "object")
                        .is_some_and(|o| tree.text(o) == name)
                })
        };
        let is_call = |n: NodeId| tree.is(n, "string") && is_call_type(plain_key(tree.text(n)));
        tree.subtree(node).any(|n| match tree.kind(n) {
            "binary_expression" => match (tree.child(n, "left"), tree.child(n, "right")) {
                (Some(l), Some(r)) => (is_type(l) && is_call(r)) || (is_call(l) && is_type(r)),
                _ => false,
            },
            "switch_statement" => {
                tree.child(n, "value").is_some_and(is_type)
                    && tree.child(n, "body").is_some_and(|body| {
                        tree.children(body)
                            .filter_map(|c| tree.child(c, "value"))
                            .any(is_call)
                    })
            }
            _ => false,
        })
    }

    /// Whether code changes the list, the table or the object made at `made`.
    pub(super) fn is_changed(&self, made: At) -> bool {
        self.held.changed.has(self.program, made)
    }

    /// Whether code may give the object made at `made` something else under `key`.
    pub(super) fn is_key_changed(&self, made: At, key: &str) -> bool {
        self.held.changed.has_key(self.program, made, key)
    }

    pub(super) fn held(&self) -> &Held<'s> {
        &self.held
    }

    /// The function of the repository a call runs, also through something that holds it.
    pub(super) fn callee(&self, call: At) -> Option<At> {
        self.held.callee(self.program, call)
    }

    /// The functions a call may run, when there are several.
    pub(super) fn choices(&self, call: At) -> &[At] {
        self.held.choices(self.program, call)
    }

    /// Every call of a function of the repository.
    pub(super) fn callers_of(&self, function: At) -> &[At] {
        self.held.callers_of(self.program, function)
    }

    /// The calls that give `function` the tool calls of a list one by one: `calls.map(run)`.
    pub(super) fn goes_through(&self, function: At) -> Vec<At> {
        let calls = self.lists().of(function).iter();
        let calls = calls.filter(|call| self.is_list_of_calls(**call));
        calls.copied().collect()
    }

    /// The function that gets each tool call of a list at `call`.
    pub(super) fn gets_each(&self, call: At) -> Option<At> {
        let function = self.lists().function(call)?;
        self.is_list_of_calls(call).then_some(function)
    }

    fn lists(&self) -> &Lists {
        self.lists.get_or_init(|| Lists::read(self.program))
    }

    fn is_list_of_calls(&self, call: At) -> bool {
        let module = self.program.module(call.file);
        let list = module.and_then(|module| list_of(module, call));
        list.is_some_and(|list| self.of(list) == Some(Role::Calls))
    }
}

/// The node of a function's list of parameters that declares `param`.
pub(super) fn parameter(module: &Module<'_>, param: &Param<'_>) -> Option<NodeId> {
    let tree = &module.tree;
    if !is_function(tree.kind(param.function)) {
        return None;
    }
    let list = tree.child(param.function, "parameters")?;
    tree.children(list).nth(param.index)
}

/// The node that declares parameter `index` of a function, and its name or pattern without a type
/// or a default.
pub(super) fn parameter_name(
    module: &Module<'_>,
    function: NodeId,
    index: usize,
) -> Option<(NodeId, NodeId)> {
    let tree = &module.tree;
    let written = match tree.child(function, "parameters") {
        Some(list) => tree.children(list).nth(index)?,
        None => tree.child(function, "parameter").filter(|_| index == 0)?,
    };
    let name = tree.child(written, "pattern").unwrap_or(written);
    Some((written, tree.child(name, "left").unwrap_or(name)))
}

/// The part `key` of a tool call or of its arguments.
fn part<'s>(role: &Role<'s>, key: &'s str) -> Option<Role<'s>> {
    match (role, key) {
        (Role::Call, key) => match words::part(key)? {
            Part::Name => Some(Role::Name),
            Part::Object => Some(Role::Args(Added::default())),
            Part::Text => Some(Role::Raw),
            Part::Inner => Some(Role::Call),
        },
        (Role::Message, "params") => Some(Role::Asked),
        (Role::Asked, "name") => Some(Role::Name),
        (Role::Asked, "arguments") => Some(Role::Args(Added::default())),
        (Role::Around(around), key) => (*around == key).then(|| Role::Args(Added::default())),
        (Role::Result(schema, added), "data") => Some(Role::Checked(*schema, added.clone())),
        (Role::Args(added), key) => added.by(key).map(|by| Role::Field(key, by)),
        (Role::Checked(_, added), key) => added.by(key).map(|by| Role::Field(key, by)),
        (Role::Sifted, key) => Some(Role::Field(key, By::Model)),
        _ => None,
    }
}

/// Whether a value is written out in full: `"none"`, `0`, `[]`.
fn is_plain(program: &Program<'_>, at: At) -> bool {
    let Some(tree) = program.module(at.file).map(|module| &module.tree) else {
        return false;
    };
    match tree.kind(at.node) {
        "string" | "number" | "true" | "false" | "null" | "undefined" => true,
        "parenthesized_expression" | "unary_expression" | "as_expression" => {
            let inner = tree.children(at.node).next();
            inner.is_some_and(|node| is_plain(program, At { node, ..at }))
        }
        "array" | "object" => tree.children(at.node).next().is_none(),
        kind => kind == "identifier" && tree.text(at.node) == "undefined",
    }
}
