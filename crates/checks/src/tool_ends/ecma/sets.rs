//! The object that gives tools to a model by their names: `{ getWeather, edit: editTool(x) }`.
//! A tool a library makes has no name of its own there, so the key is the only place it stands.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::objects::constant;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::ends_shared::CallsByFunction;

/// Places followed for the name of one tool.
const MAX_PLACES: usize = 200;
/// Objects and functions followed into one another for the names of one set.
const MAX_SETS: usize = 8;
/// Keys that say what stands there and not what it is called.
const NO_NAMES: &[&str] = &["tool", "tools", "default", "value", "definition"];

/// The names a model gets tools under.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Set {
    pub(super) names: BTreeSet<String>,
    /// What stands under the names.
    pub(super) tools: Vec<At>,
    /// False when the code may add tools that it does not show.
    pub(super) whole: bool,
}

impl Set {
    fn empty() -> Self {
        Set {
            names: BTreeSet::new(),
            tools: Vec::new(),
            whole: true,
        }
    }

    fn add(&mut self, other: Set) {
        self.names.extend(other.names);
        self.tools.extend(other.tools);
        self.whole &= other.whole;
    }
}

pub(super) struct Sets<'p, 's> {
    program: &'p Program<'s>,
    callers: OnceCell<CallsByFunction>,
}

impl<'p, 's> Sets<'p, 's> {
    pub(super) fn new(program: &'p Program<'s>) -> Self {
        Sets {
            program,
            callers: OnceCell::new(),
        }
    }

    /// The names the tool written at `tool` stands under, the first one seen before the others.
    /// Without any it is called what the code calls it.
    pub(super) fn names(&self, tool: At) -> Vec<String> {
        let (mut found, called) = self.names_and_variables(tool);
        if found.is_empty() {
            found.extend(called.into_iter().next());
        }
        found
    }

    /// The names a model gets the tool under, and what the code calls it on the way there.
    pub(super) fn names_and_variables(&self, tool: At) -> (Vec<String>, Vec<String>) {
        let mut found: Vec<String> = Vec::new();
        let mut called: Vec<String> = Vec::new();
        let mut open = vec![tool];
        let mut seen: HashSet<At> = HashSet::new();
        while let Some(at) = open.pop() {
            if !seen.insert(at) || seen.len() > MAX_PLACES {
                continue;
            }
            let Some(module) = self.program.module(at.file) else {
                continue;
            };
            let mut step = Step {
                found: &mut found,
                called: &mut called,
                open: &mut open,
            };
            self.up(module, at, &mut step);
        }
        (found, called)
    }

    /// Where the value at `at` goes next, or the key it stands under.
    fn up(&self, module: &Module<'s>, at: At, step: &mut Step<'_>) {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let up = tree.parent(at.node);
        if up == at.node {
            return;
        }
        match tree.kind(up) {
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "ternary_expression"
            | "binary_expression" => step.open.push(here(up)),
            "pair" if tree.field(at.node) == "value" => {
                if let Some(key) = tree.child(up, "key") {
                    if !tree.is(key, "computed_property_name") {
                        step.name(plain_key(tree.text(key)));
                    }
                }
            }
            "object" if tree.is(at.node, "shorthand_property_identifier") => {
                step.name(tree.text(at.node));
            }
            "variable_declarator" if tree.field(at.node) == "value" => {
                if let Some(name) = tree.child(up, "name") {
                    self.uses(module, here(name), step);
                }
            }
            "assignment_expression" if tree.field(at.node) == "right" => {
                let Some(left) = tree.child(up, "left") else {
                    return;
                };
                match tree.kind(left) {
                    "identifier" => self.uses(module, here(left), step),
                    "member_expression" => {
                        let key = tree.child(left, "property");
                        step.found.extend(key.map(|k| tree.text(k).to_string()));
                    }
                    "subscript_expression" => {
                        let key = tree.child(left, "index");
                        let key = key.filter(|k| tree.is(*k, "string"));
                        step.found
                            .extend(key.map(|k| plain_key(tree.text(k)).to_string()));
                    }
                    _ => {}
                }
            }
            "return_statement" | "arrow_function" | "export_statement" => {
                let function = match tree.kind(up) {
                    "export_statement" => return self.exported(here(at.node), step),
                    "arrow_function" if tree.field(at.node) != "body" => return,
                    "arrow_function" => up,
                    _ => match module.function_of(up) {
                        Some(function) => function,
                        None => return,
                    },
                };
                step.called(name_of(module, function));
                let callers = self.callers.get_or_init(CallsByFunction::default);
                step.open
                    .extend(callers.of(self.program, here(function)).iter().copied());
            }
            // `guard(tool, ...)` gives a tool back as a rule.
            "arguments" => {
                let call = tree.parent(up);
                if tree.is(call, "call_expression") {
                    step.open.push(here(call));
                }
            }
            _ => {}
        }
    }

    /// The places where a name stands that holds the tool, in its own file and in others.
    fn uses(&self, module: &Module<'s>, name: At, step: &mut Step<'_>) {
        let text = module.tree.text(name.node);
        step.called(Some(text));
        if let Some(key) = module.key_of(text, name.node) {
            let places = module.places_of(key).iter();
            let places = places.filter(|node| **node != name.node);
            step.open.extend(places.map(|node| At {
                node: *node,
                ..name
            }));
        }
        let tree = &module.tree;
        if let Some(value) = tree.child(tree.parent(name.node), "value") {
            let value = At {
                node: module.bare(value),
                ..name
            };
            self.exported(value, step);
        }
    }

    /// The names other files know the value written at `at` by.
    fn exported(&self, at: At, step: &mut Step<'_>) {
        for (file, name) in self.program.names_of(at) {
            let Some(module) = self.program.module(*file) else {
                continue;
            };
            let places = module.places_of(*name).iter();
            step.open.extend(places.map(|node| At {
                file: *file,
                node: *node,
            }));
        }
    }

    /// The names under which the object at `tools` gives tools to a model.
    pub(super) fn of(&self, tools: At) -> Set {
        self.set(tools, MAX_SETS)
    }

    fn set(&self, at: At, left: usize) -> Set {
        let (Some(left), Some(module)) = (left.checked_sub(1), self.program.module(at.file)) else {
            return Set::default();
        };
        let tree = &module.tree;
        match self.program.value(at) {
            Value::Code(code) => self.written(code, left),
            Value::Absent => Set::empty(),
            // A name that gets more than one value.
            Value::Unknown if tree.is(module.bare(at.node), "identifier") => {
                let name = At {
                    node: module.bare(at.node),
                    ..at
                };
                let mut all = Set::empty();
                let values = values_of(module, name);
                all.whole = !values.is_empty();
                for value in values {
                    all.add(self.set(value, left));
                }
                all
            }
            Value::Global(path) if path == ["undefined"] => Set::empty(),
            _ => Set::default(),
        }
    }

    fn written(&self, code: At, left: usize) -> Set {
        let Some(module) = self.program.module(code.file) else {
            return Set::default();
        };
        let tree = &module.tree;
        let here = |node| At { node, ..code };
        let mut found = Set::empty();
        match tree.kind(code.node) {
            "object" => {
                // Code elsewhere may write to it.
                found.whole = matches!(
                    self.program.member_of(Value::Code(code), "\u{0}"),
                    Value::Absent
                ) || tree
                    .children(code.node)
                    .any(|member| tree.is(member, "spread_element"));
                for member in tree.children(code.node) {
                    let key = match tree.kind(member) {
                        "pair" => tree.child(member, "key"),
                        "method_definition" => tree.child(member, "name"),
                        "shorthand_property_identifier" => Some(member),
                        "spread_element" => {
                            let from = tree.children(member).next();
                            found.add(from.map_or_else(Set::default, |f| self.set(here(f), left)));
                            continue;
                        }
                        _ => None,
                    };
                    let key = key.filter(|k| !tree.is(*k, "computed_property_name"));
                    match key {
                        Some(key) => {
                            found.names.insert(plain_key(tree.text(key)).to_string());
                            let tool = tree.child(member, "value").unwrap_or(member);
                            found.tools.push(here(tool));
                        }
                        None => found.whole &= tree.is(member, "comment"),
                    }
                }
                self.added(module, code, &mut found);
            }
            "ternary_expression" => {
                for field in ["consequence", "alternative"] {
                    let part = tree.child(code.node, field);
                    found.add(part.map_or_else(Set::default, |p| self.set(here(p), left)));
                }
            }
            "binary_expression" => {
                let operator = tree.child(code.node, "operator").map(|o| tree.text(o));
                let fields: &[&str] = match operator {
                    Some("&&") => &["right"],
                    _ => &["left", "right"],
                };
                for field in fields {
                    let part = tree.child(code.node, field);
                    found.add(part.map_or_else(Set::default, |p| self.set(here(p), left)));
                }
            }
            "call_expression" => {
                let returns = self
                    .program
                    .callee(code)
                    .map(|function| self.program.returns(function))
                    .unwrap_or_default();
                found.whole = !returns.is_empty();
                for one in returns {
                    found.add(self.set(one, left));
                }
                // A function that changes a set gives most of it back.
                if !found.whole {
                    for node in module.arguments(code.node) {
                        found.names.extend(self.set(here(node), left).names);
                    }
                }
            }
            "null" | "undefined" | "false" => {}
            _ => return Set::default(),
        }
        found
    }

    /// `tools.search = ...` and `Object.assign(tools, more)` after the object at `code`.
    fn added(&self, module: &Module<'s>, code: At, found: &mut Set) {
        let tree = &module.tree;
        let mut node = code.node;
        while tree.kind(tree.parent(node)).ends_with("_expression") && node != tree.parent(node) {
            node = tree.parent(node);
        }
        let up = tree.parent(node);
        if !tree.is(up, "variable_declarator") {
            return;
        }
        let Some(name) = tree.child(up, "name").filter(|n| tree.is(*n, "identifier")) else {
            return;
        };
        let Some(key) = module.key_of(tree.text(name), name) else {
            return;
        };
        for place in module.places_of(key) {
            let member = tree.parent(*place);
            match tree.kind(member) {
                "member_expression" | "subscript_expression" => {
                    let is_set = tree.field(member) == "left"
                        && tree.is(tree.parent(member), "assignment_expression")
                        && tree.child(member, "object") == Some(*place);
                    if !is_set {
                        continue;
                    }
                    let key = tree.child(member, "property").or_else(|| {
                        tree.child(member, "index")
                            .filter(|i| tree.is(*i, "string"))
                    });
                    match key {
                        Some(key) => {
                            found.names.insert(plain_key(tree.text(key)).to_string());
                        }
                        None => found.whole = false,
                    }
                }
                "arguments" => {
                    let callee = tree.child(tree.parent(member), "function");
                    if callee.is_some_and(|c| tree.text(c) == "Object.assign") {
                        found.whole = false;
                    }
                }
                _ => {}
            }
        }
    }

    /// The texts a list may hold: `["a", ...(x ? ["b"] : [])]`, whatever way the code takes. With
    /// the place of each.
    pub(super) fn texts(&self, at: At) -> Vec<(String, At)> {
        let mut found = BTreeMap::new();
        self.list(at, MAX_SETS, &mut found);
        found.into_iter().map(|(at, text)| (text, at)).collect()
    }

    fn list(&self, at: At, left: usize, found: &mut BTreeMap<At, String>) {
        let (Some(left), Some(module)) = (left.checked_sub(1), self.program.module(at.file)) else {
            return;
        };
        match self.program.value(at) {
            Value::Code(code) => {
                let Some(module) = self.program.module(code.file) else {
                    return;
                };
                let tree = &module.tree;
                let here = |node| At { node, ..code };
                match tree.kind(code.node) {
                    "array" => {
                        for item in tree.children(code.node) {
                            let from = tree.children(item).next();
                            match from.filter(|_| tree.is(item, "spread_element")) {
                                Some(from) => self.list(here(from), left, found),
                                None => {
                                    let text = constant(self.program, here(item));
                                    found.extend(text.map(|text| (here(item), text)));
                                }
                            }
                        }
                    }
                    "ternary_expression" => {
                        for field in ["consequence", "alternative"] {
                            if let Some(part) = tree.child(code.node, field) {
                                self.list(here(part), left, found);
                            }
                        }
                    }
                    "binary_expression" => {
                        if let Some(part) = tree.child(code.node, "right") {
                            self.list(here(part), left, found);
                        }
                    }
                    _ => {}
                }
            }
            Value::Unknown if module.tree.is(module.bare(at.node), "identifier") => {
                let name = At {
                    node: module.bare(at.node),
                    ..at
                };
                for value in values_of(module, name) {
                    self.list(value, left, found);
                }
            }
            _ => {}
        }
    }
}

/// What following one place adds.
struct Step<'a> {
    found: &'a mut Vec<String>,
    called: &'a mut Vec<String>,
    open: &'a mut Vec<At>,
}

impl Step<'_> {
    fn name(&mut self, key: &str) {
        if !NO_NAMES.contains(&key) && !self.found.iter().any(|known| known == key) {
            self.found.push(key.to_string());
        }
    }

    fn called(&mut self, name: Option<&str>) {
        self.called.extend(name.map(str::to_string));
    }
}

/// What a function is called where it is written.
fn name_of<'s>(module: &Module<'s>, function: NodeId) -> Option<&'s str> {
    let tree = &module.tree;
    let own = tree.child(function, "name");
    let up = tree.parent(function);
    let held = || {
        let is_value = tree.is(up, "variable_declarator");
        tree.child(up, "name").filter(|_| is_value)
    };
    own.or_else(held)
        .filter(|_| is_function(tree.kind(function)))
        .map(|name| tree.text(name))
}

/// Every value the name at `name` is given: where it is declared and where it is set again.
fn values_of(module: &Module<'_>, name: At) -> Vec<At> {
    let tree = &module.tree;
    let Some(key) = module.key_of(tree.text(name.node), name.node) else {
        return Vec::new();
    };
    let places = module.places_of(key).iter();
    let values = places.filter_map(|place| {
        let up = tree.parent(*place);
        match tree.kind(up) {
            "variable_declarator" if tree.field(*place) == "name" => tree.child(up, "value"),
            "assignment_expression" if tree.field(*place) == "left" => tree.child(up, "right"),
            _ => None,
        }
    });
    let at = |node| At { node, ..name };
    values.map(at).collect()
}
