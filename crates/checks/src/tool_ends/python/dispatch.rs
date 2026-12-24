//! The code that picks what to run by the name of a tool call: branches, `match`, a dict of
//! functions, and code that runs whatever the name says.

use std::collections::BTreeMap;

use super::dicts::{bare, code_of, dict, function, is_log, may_be_function, members, outside};
use super::reads::{self, Reads};
use super::roles::{is_call_pattern, operands, Role, Roles};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::form::{Dispatch, Run};

/// Dicts of functions that call one another, each found once the one before it is known.
const MAX_ROUNDS: usize = 4;
/// Names followed from the place a function is taken out of a dict to its call.
const MAX_NAMES: usize = 8;

/// What the code does for one name.
enum Branch {
    /// This block or this expression.
    Code(At),
    /// Everything after a check that the name is this one: `if name != "x": return`.
    Rest(At),
    /// A function, with the call that runs it.
    Function(At, Option<At>),
    /// It runs, but the code is not shown.
    NotShown,
}

enum Pick {
    Tool(String, Branch),
    Any(String),
}

struct Found {
    /// The function the pick stands in: all picks of one function are one dispatch.
    home: (FileId, NodeId),
    place: At,
    pick: Pick,
}

pub(super) fn read<'s>(program: &PythonProgram<'s>, roles: &Roles<'_, 's>) -> Vec<Dispatch> {
    let has_calls = program.files().any(|(_, tree)| {
        let text = tree.text(tree.root());
        ["tool_use", "tool_calls", "function_call", "ToolUseBlock"]
            .iter()
            .any(|word| text.contains(word))
    });
    if !has_calls {
        return Vec::new();
    }
    let mut found = Vec::new();
    for _ in 0..MAX_ROUNDS {
        found = picks(program, roles);
        let mut is_new = false;
        for one in &found {
            if let Pick::Tool(_, Branch::Function(function, Some(call))) = &one.pick {
                is_new |= roles.hand(*call, *function);
            }
        }
        if !is_new {
            break;
        }
    }
    build(program, roles, found)
}

fn build<'s>(
    program: &PythonProgram<'s>,
    roles: &Roles<'_, 's>,
    found: Vec<Found>,
) -> Vec<Dispatch> {
    let mut homes: BTreeMap<(FileId, NodeId), Vec<Found>> = BTreeMap::new();
    for one in found {
        homes.entry(one.home).or_default().push(one);
    }
    let mut dispatches = Vec::new();
    for picks in homes.into_values() {
        let is_tool = |p: &&Found| matches!(p.pick, Pick::Tool(..));
        let names = picks.iter().filter(is_tool).count();
        let mut dispatch = Dispatch {
            runs: Vec::new(),
            any_name: None,
            uses_arguments: false,
            place: program.place(picks[0].place),
        };
        for one in picks {
            let (name, branch) = match one.pick {
                Pick::Any(reason) => {
                    dispatch.any_name.get_or_insert(reason);
                    continue;
                }
                Pick::Tool(name, branch) => (name, branch),
            };
            let (reads, uses) = match branch {
                // With several names in one function the rest is not one tool's alone.
                Branch::Rest(_) if names > 1 => (Reads::not_shown(), true),
                Branch::Code(code) | Branch::Rest(code) => (
                    reads::of_code(program, roles, &[code]),
                    uses_arguments(program, roles, code),
                ),
                Branch::Function(function, Some(call)) => {
                    (reads::of_call(program, roles, call, function), true)
                }
                Branch::Function(_, None) => (Reads::not_shown(), false),
                Branch::NotShown => (Reads::not_shown(), true),
            };
            dispatch.uses_arguments |= uses;
            dispatch.runs.push(Run {
                name,
                reads: reads.fields,
                reads_all: reads.all,
                place: program.place(one.place),
            });
        }
        dispatches.push(dispatch);
    }
    dispatches.sort_by(|a, b| a.place.cmp(&b.place));
    dispatches
}

fn uses_arguments(program: &PythonProgram<'_>, roles: &Roles<'_, '_>, at: At) -> bool {
    let nodes = program.tree(at.file).into_iter().flat_map(|tree| {
        tree.subtree(at.node)
            .filter(|n| matches!(tree.kind(*n), "identifier" | "attribute" | "subscript"))
    });
    nodes
        .filter_map(|node| roles.of(At { node, ..at }))
        .any(|role| {
            matches!(
                role,
                Role::Args(_) | Role::Raw | Role::Field(_) | Role::Checked(_)
            )
        })
}

fn picks<'s>(program: &PythonProgram<'s>, roles: &Roles<'_, 's>) -> Vec<Found> {
    let mut found = Vec::new();
    for (file, tree) in program.files() {
        let mut finder = Finder {
            program,
            roles,
            tree,
            file,
            found: &mut found,
        };
        for node in tree.subtree(tree.root()) {
            match tree.kind(node) {
                "match_statement" => finder.matched(node),
                "comparison_operator" => finder.comparison(node),
                "subscript" => finder.entry(node),
                "call" => finder.call(node),
                _ => {}
            }
        }
    }
    found
}

struct Finder<'a, 'p, 's> {
    program: &'a PythonProgram<'s>,
    roles: &'a Roles<'p, 's>,
    tree: &'a Syntax<'s>,
    file: FileId,
    found: &'a mut Vec<Found>,
}

impl<'s> Finder<'_, '_, 's> {
    fn at(&self, node: NodeId) -> At {
        At {
            file: self.file,
            node,
        }
    }

    fn is_name(&self, node: NodeId) -> bool {
        self.roles.of(self.at(node)) == Some(Role::Name)
    }

    /// The name, or a text made with it: `f"tool_{name}"`.
    fn holds_name(&self, node: NodeId) -> bool {
        let mut parts = self.tree.subtree(node);
        parts.any(|n| {
            matches!(self.tree.kind(n), "identifier" | "attribute" | "subscript") && self.is_name(n)
        })
    }

    fn add(&mut self, place: NodeId, pick: Pick) {
        let around = self.program.function_of(self.at(place));
        self.found.push(Found {
            home: (self.file, around.map_or(self.tree.root(), |f| f.node)),
            place: self.at(place),
            pick,
        });
    }

    fn any(&mut self, place: NodeId, reason: &str) {
        self.add(place, Pick::Any(reason.to_string()));
    }

    /// The same code for one name or for several. When it asks for the name once more, what it
    /// reads is not shown for each.
    fn shared(&mut self, place: NodeId, names: Vec<String>, code: At) {
        let asks_again = names.len() > 1 && self.holds_name(code.node);
        for name in names {
            let branch = if asks_again {
                Branch::NotShown
            } else {
                Branch::Code(code)
            };
            self.add(place, Pick::Tool(name, branch));
        }
    }

    fn matched(&mut self, node: NodeId) {
        let tree = self.tree;
        let (Some(subject), Some(body)) = (tree.child(node, "subject"), tree.child(node, "body"))
        else {
            return;
        };
        let is_name = self.is_name(subject);
        for case in tree.children(body) {
            let Some(code) = tree.child(case, "consequence") else {
                continue;
            };
            let patterns = tree.children(case).take_while(|n| *n != code);
            let names: Vec<String> = patterns
                .flat_map(|n| tree.subtree(n))
                .filter(|n| {
                    if is_name {
                        return true;
                    }
                    // `case ToolUseBlock(name="get_order"):`.
                    let key = tree.parent(*n);
                    tree.is(key, "keyword_pattern")
                        && tree.children(key).next().map(|k| tree.text(k)) == Some("name")
                        && is_call_pattern(tree, tree.parent(tree.parent(key)))
                })
                .filter(|n| matches!(tree.kind(*n), "string" | "dotted_name"))
                .filter_map(|n| self.program.text(self.at(n)))
                .collect();
            self.shared(case, names, self.at(code));
        }
    }

    fn comparison(&mut self, node: NodeId) {
        let tree = self.tree;
        let operator = tree.child(node, "operators").map_or("", |o| tree.text(o));
        let sides = operands(tree, node);
        let [left, right] = sides.as_slice() else {
            return;
        };
        let other = if self.is_name(*left) {
            *right
        } else if self.is_name(*right) && matches!(operator, "==" | "!=") {
            *left
        } else {
            return;
        };
        let (names, is_turned) = match operator {
            "==" | "is" => (
                self.program.text(self.at(other)).into_iter().collect(),
                false,
            ),
            "!=" => (
                self.program.text(self.at(other)).into_iter().collect(),
                true,
            ),
            "in" => (self.texts(other), false),
            _ => return,
        };
        if names.is_empty() {
            if operator == "==" && self.looks_up(other) {
                self.any(node, "a tool that is looked up by its name in a list");
            }
            return;
        }
        match self.branch(node, is_turned) {
            Some(Branch::Code(code)) => self.shared(node, names, code),
            Some(Branch::Rest(rest)) => {
                for name in names {
                    self.add(node, Pick::Tool(name, Branch::Rest(rest)));
                }
            }
            _ => {}
        }
    }

    /// The texts of `("a", "b")`.
    fn texts(&self, list: NodeId) -> Vec<String> {
        let Value::Code(list) = self.program.value(self.at(list)) else {
            return Vec::new();
        };
        let tree = self.program.tree(list.file);
        let tree = tree.filter(|t| matches!(t.kind(list.node), "list" | "tuple" | "set"));
        tree.into_iter()
            .flat_map(|t| t.children(list.node))
            .filter_map(|node| self.program.text(At { node, ..list }))
            .collect()
    }

    /// Whether a comparison with something not shown looks for the tool to run:
    /// `next(t for t in tools if t.name == name)`, or a loop over the tools.
    fn looks_up(&self, other: NodeId) -> bool {
        let other = bare(self.program, self.at(other));
        matches!(self.program.kind(other), "attribute" | "subscript" | "call")
    }

    /// The code that runs when the comparison at `node` holds, or when it does not for one that
    /// is turned round. `None` when it decides nothing here.
    fn branch(&self, node: NodeId, turned: bool) -> Option<Branch> {
        let tree = self.tree;
        let (mut node, mut turned) = (node, turned);
        loop {
            let up = tree.parent(node);
            let field = tree.field(node);
            match tree.kind(up) {
                "parenthesized_expression" | "boolean_operator" => {}
                "not_operator" => turned = !turned,
                "if_statement" | "elif_clause" if field == "condition" => {
                    if !turned {
                        let then = tree.child(up, "consequence")?;
                        return Some(Branch::Code(self.at(then)));
                    }
                    let other = tree.children(up).find(|n| tree.is(*n, "else_clause"));
                    if let Some(other) = other {
                        return Some(Branch::Code(self.at(tree.child(other, "body")?)));
                    }
                    let around = self.program.function_of(self.at(up));
                    return Some(Branch::Rest(around.unwrap_or_else(|| self.at(tree.root()))));
                }
                "conditional_expression" => {
                    let parts: Vec<NodeId> = tree.children(up).collect();
                    let [then, condition, other] = parts.as_slice() else {
                        return None;
                    };
                    let code = if turned { other } else { then };
                    return (*condition == node).then(|| Branch::Code(self.at(*code)));
                }
                _ => return None,
            }
            node = up;
        }
    }

    /// `HANDLERS[name]`.
    fn entry(&mut self, node: NodeId) {
        let tree = self.tree;
        let (Some(table), Some(index)) = (tree.child(node, "value"), tree.child(node, "subscript"))
        else {
            return;
        };
        if self.holds_name(index) {
            self.table(node, table, self.is_name(index));
        }
    }

    /// What is taken at `node` out of `table` by the name, or by a text made with it.
    fn table(&mut self, node: NodeId, table: NodeId, by_name: bool) {
        let call = self.call_of(node, None, MAX_NAMES);
        let table = dict(self.program, self.at(table)).filter(|_| by_name);
        let Some(table) = table else {
            if call.is_some() {
                self.any(node, "a table of tools that the code does not show");
            }
            return;
        };
        let found = members(self.program, table);
        let mut runs = false;
        for (name, at) in found.list {
            let held = function(self.program, at).or_else(|| {
                let parts = members(self.program, dict(self.program, at)?);
                match call.as_ref().and_then(|c| c.key.as_deref()) {
                    Some(key) => function(self.program, parts.get(key)?),
                    None => code_of(self.program, &parts).map(|(_, code)| code),
                }
            });
            let branch = match held {
                Some(function) => Branch::Function(function, call.as_ref().map(|c| c.call)),
                None if call.is_some() && may_be_function(self.program, at) => Branch::NotShown,
                None => continue,
            };
            runs = true;
            self.add(node, Pick::Tool(name, branch));
        }
        if !found.whole && (runs || call.is_some()) {
            self.any(
                node,
                "a table of tools that may hold more than the code shows",
            );
        }
    }

    /// The call that runs what is taken out of a table at `node`: at once, through a key, or
    /// through the name it is given.
    fn call_of(&self, node: NodeId, key: Option<String>, left: usize) -> Option<Called> {
        let tree = self.tree;
        let left = left.checked_sub(1)?;
        let (mut node, mut key) = (node, key);
        loop {
            let up = tree.parent(node);
            let field = tree.field(node);
            let mut name = None;
            match tree.kind(up) {
                "parenthesized_expression" | "await" | "boolean_operator" => {}
                "conditional_expression" => {}
                "attribute" => {
                    key = tree
                        .child(up, "attribute")
                        .map(|k| tree.text(k).to_string())
                }
                "subscript" if field == "value" => {
                    key = Some(self.program.text(self.at(tree.child(up, "subscript")?))?);
                }
                "call" if field == "function" => {
                    let call = self.at(up);
                    return Some(Called { call, key });
                }
                "assignment" if field == "right" => name = tree.child(up, "left"),
                "named_expression" => name = tree.child(up, "name"),
                _ => return None,
            }
            if let Some(name) = name.filter(|n| tree.is(*n, "identifier")) {
                let holder = self.program.name_at(self.at(name))?;
                return self
                    .program
                    .places(self.file, holder)
                    .filter(|n| *n != name)
                    .find_map(|n| self.call_of(n, key.clone(), left));
            }
            if tree.is(up, "assignment") {
                return None;
            }
            node = up;
        }
    }

    fn call(&mut self, node: NodeId) {
        let tree = self.tree;
        let Some(callee) = tree.child(node, "function") else {
            return;
        };
        let call = self.at(node);
        let arguments: Vec<NodeId> = self
            .program
            .arguments(call)
            .iter()
            .map(|a| a.value)
            .collect();
        let full = outside(self.program, call);
        match full.as_deref() {
            Some("builtins.getattr") if arguments.get(1).is_some_and(|a| self.holds_name(*a)) => {
                self.any(node, "the code of a tool is looked up by its name");
                return;
            }
            Some("importlib.import_module" | "builtins.__import__")
                if arguments.first().is_some_and(|a| self.holds_name(*a)) =>
            {
                self.any(node, "the code of a tool is loaded by its name");
                return;
            }
            Some(name) if name.starts_with("builtins.") => return,
            _ => {}
        }
        if let Some(on) = tree.child(callee, "object") {
            let method = tree.child(callee, "attribute").map(|m| tree.text(m));
            if method == Some("get") && arguments.first().is_some_and(|a| self.is_name(*a)) {
                self.table(node, on, true);
                return;
            }
        }
        // An object of the repository's own that keeps the call runs nothing by itself.
        let is_class = matches!(
            self.program.value(self.at(callee)),
            Value::Code(code) if self.program.kind(code) == "class_definition"
        );
        if !is_class
            && self.hands_on(tree.text(callee), &arguments)
            && self.program.callee(call).is_none()
        {
            self.any(node, "the tool call goes to code that is not read");
        }
    }

    /// Whether a call gives a whole tool call, or its name and its arguments, to its callee to do
    /// something with. Writing them down or adding them to a list is nothing of that kind.
    fn hands_on(&self, callee: &str, arguments: &[NodeId]) -> bool {
        let last = callee.rsplit('.').next().unwrap_or_default();
        let keeps = matches!(
            last,
            "append"
                | "appendleft"
                | "extend"
                | "insert"
                | "add"
                | "put"
                | "put_nowait"
                | "write"
                | "dumps"
                | "format"
                | "create"
                | "save"
                | "update"
                | "track"
                | "capture"
                | "join"
        );
        if keeps || is_log(callee) {
            return false;
        }
        let mut given: Vec<Role> = Vec::new();
        for argument in arguments {
            given.extend(self.roles.of(self.at(*argument)));
            if let Some(dict) = dict(self.program, self.at(*argument)) {
                let parts = members(self.program, dict);
                given.extend(parts.list.iter().filter_map(|(_, at)| self.roles.of(*at)));
            }
        }
        let has = |is: fn(&Role) -> bool| given.iter().any(is);
        has(|r| *r == Role::Call)
            || (has(|r| *r == Role::Name) && has(|r| matches!(r, Role::Args(_) | Role::Raw)))
    }
}

/// How something taken out of a table is run.
struct Called {
    call: At,
    /// The key or the attribute that is called: `run` in `TOOLS[name]["run"](args)`.
    key: Option<String>,
}
