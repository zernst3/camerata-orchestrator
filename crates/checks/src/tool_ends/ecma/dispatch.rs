//! The code that picks what to run by the name of a tool call: branches, a `switch`, a table of
//! functions, and code that runs whatever the name says.

use std::collections::{BTreeMap, HashSet};

use super::objects::{code_of, constant, function, may_be_function, members, object};
use super::reads::{self, is_log, Reads};
use super::roles::{Role, Roles};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::form::{Dispatch, Run};

/// Tables that call one another, each found once the one before it is known.
const MAX_ROUNDS: usize = 4;
/// Enclosing expressions looked at for the branch a comparison decides.
const MAX_UP: usize = 40;

/// What the code does for one name.
enum Branch {
    /// These statements or this expression.
    Code(Vec<At>),
    /// Everything after a check that the name is this one: `if (name !== "x") return;`.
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

pub(super) fn read<'s>(program: &Program<'s>, roles: &Roles<'_, 's>) -> Vec<Dispatch> {
    let has_calls = program.files().any(|(_, module)| {
        let text = module.tree.text(module.tree.root());
        ["tool_use", "tool_calls", "function_call"]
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
                is_new |= hand(program, roles, *function, *call);
            }
        }
        if !is_new {
            break;
        }
    }
    build(program, roles, found)
}

/// The arguments of a call through a table go to the function the table holds.
fn hand<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, function: At, call: At) -> bool {
    let arguments = program
        .module(call.file)
        .map(|m| m.arguments(call.node))
        .unwrap_or_default();
    let mut is_new = false;
    for (index, node) in arguments.into_iter().enumerate() {
        let role = roles.of(At {
            file: call.file,
            node,
        });
        if let Some(role) = role {
            is_new |= roles.hand(function, index, role);
        }
    }
    is_new
}

fn build<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, found: Vec<Found>) -> Vec<Dispatch> {
    let mut homes: BTreeMap<(FileId, NodeId), Vec<Found>> = BTreeMap::new();
    for one in found {
        homes.entry(one.home).or_default().push(one);
    }
    let mut dispatches = Vec::new();
    for picks in homes.into_values() {
        let names = picks
            .iter()
            .filter(|p| matches!(p.pick, Pick::Tool(..)))
            .count();
        let mut dispatch = Dispatch {
            runs: Vec::new(),
            any_name: None,
            uses_arguments: false,
            place: Place::of(program, picks[0].place),
        };
        let shared = shared(&picks);
        for one in picks {
            let (name, branch) = match one.pick {
                Pick::Any(reason) => {
                    dispatch.any_name.get_or_insert(reason);
                    continue;
                }
                // Code for several names that asks for the name once more reads other fields for
                // each.
                Pick::Tool(name, Branch::Code(nodes))
                    if nodes.first().is_some_and(|n| shared.contains(n))
                        && nodes.iter().any(|n| asks_for_name(program, roles, *n)) =>
                {
                    (name, Branch::NotShown)
                }
                Pick::Tool(name, branch) => (name, branch),
            };
            let (reads, uses) = match &branch {
                Branch::Code(nodes) => {
                    // A branch that makes a part of a page shows the call and runs nothing.
                    if nodes.iter().any(|n| makes_a_page(program, *n)) {
                        continue;
                    }
                    (
                        reads::of_code(program, roles, nodes),
                        nodes.iter().any(|n| uses_arguments(program, roles, *n)),
                    )
                }
                // With several names in one function the rest is not one tool's alone.
                Branch::Rest(_) if names > 1 => (Reads::not_shown(), true),
                Branch::Rest(all) => (
                    reads::of_code(program, roles, &[*all]),
                    uses_arguments(program, roles, *all),
                ),
                Branch::Function(function, call) => (
                    reads::of_function(program, roles, *function),
                    call.is_some(),
                ),
                Branch::NotShown => (Reads::not_shown(), true),
            };
            dispatch.uses_arguments |= uses;
            dispatch.runs.push(Run {
                name,
                reads: reads.fields,
                reads_all: reads.all,
                place: Place::of(program, one.place),
            });
        }
        if !dispatch.runs.is_empty() || dispatch.any_name.is_some() {
            dispatches.push(dispatch);
        }
    }
    dispatches.sort_by(|a, b| a.place.cmp(&b.place));
    dispatches
}

/// The code that more than one name runs, by its first node.
fn shared(picks: &[Found]) -> HashSet<At> {
    let mut seen = HashSet::new();
    let starts = picks.iter().filter_map(|p| match &p.pick {
        Pick::Tool(_, Branch::Code(nodes)) => nodes.first().copied(),
        _ => None,
    });
    starts.filter(|start| !seen.insert(*start)).collect()
}

fn asks_for_name<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, at: At) -> bool {
    program.module(at.file).is_some_and(|module| {
        let tree = &module.tree;
        tree.subtree(at.node)
            .filter(|n| matches!(tree.kind(*n), "identifier" | "member_expression"))
            .any(|node| {
                let file = at.file;
                roles.of(At { file, node }) == Some(Role::Name)
            })
    })
}

fn makes_a_page(program: &Program<'_>, at: At) -> bool {
    program.module(at.file).is_some_and(|m| {
        m.tree
            .subtree(at.node)
            .any(|n| m.tree.kind(n).starts_with("jsx_"))
    })
}

fn uses_arguments<'s>(program: &Program<'s>, roles: &Roles<'_, 's>, at: At) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    module
        .tree
        .subtree(at.node)
        .filter(|n| {
            matches!(
                module.tree.kind(*n),
                "identifier" | "shorthand_property_identifier" | "member_expression"
            )
        })
        .any(|node| {
            matches!(
                roles.of(At {
                    file: at.file,
                    node
                }),
                Some(
                    Role::Args(_) | Role::Raw | Role::Field(_) | Role::Checked(_) | Role::Result(_)
                )
            )
        })
}

fn picks<'s>(program: &Program<'s>, roles: &Roles<'_, 's>) -> Vec<Found> {
    let mut found = Vec::new();
    for (file, module) in program.files() {
        let mut finder = Finder {
            program,
            roles,
            module,
            file,
            found: &mut found,
        };
        for node in module.tree.subtree(module.tree.root()) {
            match module.tree.kind(node) {
                "switch_statement" => finder.switch(node),
                "binary_expression" => finder.comparison(node),
                "subscript_expression" => finder.table(node),
                "call_expression" => finder.call(node),
                _ => {}
            }
        }
    }
    found
}

struct Finder<'a, 'p, 's> {
    program: &'a Program<'s>,
    roles: &'a Roles<'p, 's>,
    module: &'a Module<'s>,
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

    fn add(&mut self, place: NodeId, pick: Pick) {
        let root = self.module.tree.root();
        self.found.push(Found {
            home: (self.file, self.module.function_of(place).unwrap_or(root)),
            place: self.at(place),
            pick,
        });
    }

    fn any(&mut self, place: NodeId, reason: &str) {
        self.add(place, Pick::Any(reason.to_string()));
    }

    fn switch(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(value), Some(body)) = (tree.child(node, "value"), tree.child(node, "body"))
        else {
            return;
        };
        if !self.is_name(value) {
            return;
        }
        let mut waiting: Vec<(NodeId, String)> = Vec::new();
        for case in tree.children(body).collect::<Vec<_>>() {
            let statements: Vec<At> = tree
                .children(case)
                .filter(|n| tree.field(*n) == "body")
                .map(|n| self.at(n))
                .collect();
            if let Some(label) = tree.child(case, "value") {
                match constant(self.program, self.at(label)) {
                    Some(name) => waiting.push((case, name)),
                    None => self.any(case, "a case whose name the code does not show"),
                }
            }
            if statements.is_empty() {
                // This case runs what the next one runs.
                continue;
            }
            for (case, name) in waiting.drain(..) {
                self.add(case, Pick::Tool(name, Branch::Code(statements.clone())));
            }
        }
    }

    fn comparison(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let operator = tree.child(node, "operator").map_or("", |o| tree.text(o));
        if !matches!(operator, "===" | "==" | "!==" | "!=") {
            return;
        }
        let (Some(left), Some(right)) = (tree.child(node, "left"), tree.child(node, "right"))
        else {
            return;
        };
        let other = if self.is_name(left) {
            right
        } else if self.is_name(right) {
            left
        } else {
            return;
        };
        match constant(self.program, self.at(other)) {
            Some(name) => {
                if let Some(branch) = self.branch(node, operator.starts_with('!')) {
                    self.add(node, Pick::Tool(name, branch));
                }
            }
            None if self.looks_up(node, other) => {
                self.any(node, "a tool that is looked up by its name in a list");
            }
            None => {}
        }
    }

    /// Whether a comparison with something not shown looks for the tool to run:
    /// `tools.find((t) => t.name === name)`, or a loop over the tools. Tools that hold their own
    /// code are described with it, so nothing stays open there.
    fn looks_up(&self, node: NodeId, other: NodeId) -> bool {
        let tree = &self.module.tree;
        let is_member = tree.is(self.module.bare(other), "member_expression");
        if !is_member {
            return false;
        }
        let around = self
            .roles
            .around(self.at(node), |m, n| is_function(m.tree.kind(n)));
        let method = around.and_then(|f| {
            let arguments = tree.parent(f.node);
            let callee = tree.child(tree.parent(arguments), "function")?;
            let name = tree.child(callee, "property")?;
            tree.is(arguments, "arguments")
                .then(|| (tree.text(name), tree.child(callee, "object")))
        });
        match method {
            Some(("some" | "every" | "findIndex", _)) => false,
            Some((_, Some(list))) => !self.all_hold_their_code(list),
            _ => true,
        }
    }

    fn all_hold_their_code(&self, list: NodeId) -> bool {
        let Value::Code(list) = self.program.value(self.at(list)) else {
            return false;
        };
        let Some(module) = self.program.module(list.file) else {
            return false;
        };
        if !module.tree.is(list.node, "array") {
            return false;
        }
        let mut items = module.tree.children(list.node).peekable();
        items.peek().is_some()
            && items.all(|node| {
                object(
                    self.program,
                    At {
                        file: list.file,
                        node,
                    },
                )
                .is_some_and(|o| code_of(self.program, &members(self.program, o)).is_some())
            })
    }

    /// The code that runs when the comparison at `node` holds, or when it does not for one that
    /// is turned round. `None` when it decides nothing here.
    fn branch(&self, node: NodeId, turned: bool) -> Option<Branch> {
        let tree = &self.module.tree;
        let mut node = node;
        let mut turned = turned;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            let field = tree.field(node);
            let code = |n: Option<NodeId>| n.map(|n| Branch::Code(vec![self.at(n)]));
            match tree.kind(up) {
                "parenthesized_expression" => {}
                "unary_expression"
                    if tree
                        .child(up, "operator")
                        .is_some_and(|o| tree.text(o) == "!") =>
                {
                    turned = !turned;
                }
                "if_statement" | "ternary_expression" if field == "condition" => {
                    let then = if turned { "alternative" } else { "consequence" };
                    let found = code(tree.child(up, then));
                    if found.is_none() && turned {
                        return self.rest(up);
                    }
                    return found;
                }
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    match operator {
                        "||" => {}
                        "&&" if field == "left" && !self.is_in_a_condition(up) => {
                            return code(tree.child(up, "right"));
                        }
                        "&&" => {}
                        _ => return None,
                    }
                }
                _ => return None,
            }
            node = up;
        }
        None
    }

    fn rest(&self, check: NodeId) -> Option<Branch> {
        let function = self.module.function_of(check);
        Some(Branch::Rest(
            self.at(function.unwrap_or(self.module.tree.root())),
        ))
    }

    fn is_in_a_condition(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut node = node;
        for _ in 0..MAX_UP {
            let up = tree.parent(node);
            match tree.kind(up) {
                "parenthesized_expression" | "binary_expression" | "unary_expression" => node = up,
                "if_statement" | "ternary_expression" => return tree.field(node) == "condition",
                _ => return false,
            }
        }
        false
    }

    /// `handlers[name]`.
    fn table(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let (Some(table), Some(index)) = (tree.child(node, "object"), tree.child(node, "index"))
        else {
            return;
        };
        if !self.is_name(index) {
            return;
        }
        let call = self.call_of(node);
        let Some(table) = object(self.program, self.at(table)) else {
            if call.is_some() {
                self.any(node, "a table of tools that the code does not show");
            }
            return;
        };
        let found = members(self.program, table);
        let entries: Vec<(String, At)> = found
            .list
            .iter()
            .map(|(key, at)| ((*key).to_string(), *at))
            .collect();
        self.entries(node, entries, found.whole, call);
    }

    fn entries(
        &mut self,
        node: NodeId,
        entries: Vec<(String, At)>,
        whole: bool,
        call: Option<Called<'s>>,
    ) {
        let mut runs = false;
        for (name, at) in entries {
            let direct = function(self.program, at);
            let held = direct.or_else(|| {
                let parts = members(self.program, object(self.program, at)?);
                let wanted = call.as_ref().and_then(|c| c.member);
                let code = match wanted.and_then(|key| parts.get(key)) {
                    Some(code) => code,
                    None => code_of(self.program, &parts)?.1,
                };
                function(self.program, code)
            });
            let branch = match held {
                Some(function) => Branch::Function(function, call.as_ref().map(|c| c.call)),
                None if call.is_some() && may_be_function(self.program, at) => Branch::NotShown,
                None => continue,
            };
            runs = true;
            self.add(node, Pick::Tool(name, branch));
        }
        if !whole && (runs || call.is_some()) {
            self.any(
                node,
                "a table of tools that may hold more than the code shows",
            );
        }
    }

    /// The call that runs what is taken out of a table at `node`: at once, through a member, or
    /// through the name it is given.
    fn call_of(&self, node: NodeId) -> Option<Called<'s>> {
        self.call_in(node, None, MAX_UP)
    }

    fn call_in(&self, node: NodeId, member: Option<&'s str>, left: usize) -> Option<Called<'s>> {
        let tree = &self.module.tree;
        let mut left = left;
        let mut node = node;
        let mut member = member;
        loop {
            left = left.checked_sub(1)?;
            let up = tree.parent(node);
            let field = tree.field(node);
            match tree.kind(up) {
                "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "await_expression" => {}
                "binary_expression"
                    if tree
                        .child(up, "operator")
                        .is_some_and(|o| matches!(tree.text(o), "??" | "||")) => {}
                "member_expression" if field == "object" => {
                    member = tree.child(up, "property").map(|p| tree.text(p));
                }
                "call_expression" if field == "function" => {
                    return Some(Called {
                        call: self.at(up),
                        member,
                    });
                }
                "variable_declarator" if field == "value" => {
                    let name = tree.child(up, "name")?;
                    let names: Vec<(NodeId, Option<&'s str>)> = if tree.is(name, "identifier") {
                        vec![(name, member)]
                    } else {
                        tree.subtree(name)
                            .filter(|n| tree.is(*n, "shorthand_property_identifier_pattern"))
                            .map(|n| (n, Some(tree.text(n))))
                            .collect()
                    };
                    return names.into_iter().find_map(|(name, member)| {
                        let key = self.module.key_of(tree.text(name), up)?;
                        self.module
                            .places_of(key)
                            .iter()
                            .filter(|n| **n != name)
                            .find_map(|n| self.call_in(*n, member, left))
                    });
                }
                _ => return None,
            }
            node = up;
        }
    }

    fn call(&mut self, node: NodeId) {
        let tree = &self.module.tree;
        let Some(callee) = tree.child(node, "function") else {
            return;
        };
        let arguments = self.module.arguments(node);
        // `import(`./tools/${name}`)`.
        if tree.is(callee, "import") || tree.text(callee) == "require" {
            let by_name = arguments.iter().any(|a| {
                tree.subtree(*a).any(|n| {
                    matches!(tree.kind(n), "identifier" | "member_expression") && self.is_name(n)
                })
            });
            if by_name {
                self.any(node, "the code of a tool is loaded by its name");
            }
            return;
        }
        let bare = self.module.bare(callee);
        if tree.is(bare, "member_expression") {
            let method = tree.child(bare, "property").map_or("", |p| tree.text(p));
            if method == "get" && arguments.first().is_some_and(|a| self.is_name(*a)) {
                self.map(node, bare);
                return;
            }
        }
        if self.hands_on(tree.text(bare), &arguments)
            && self.program.callee(self.at(node)).is_none()
        {
            self.any(node, "the tool call goes to code that is not read");
        }
    }

    /// `byName.get(name)`.
    fn map(&mut self, node: NodeId, callee: NodeId) {
        let Some(call) = self.call_of(node) else {
            return;
        };
        let entries = self
            .module
            .tree
            .child(callee, "object")
            .and_then(|map| self.map_entries(self.at(map)));
        match entries {
            Some(entries) => self.entries(node, entries, true, Some(call)),
            None => self.any(node, "a table of tools that the code does not show"),
        }
    }

    /// The entries of `new Map([["name", function], ...])` that nothing is added to.
    fn map_entries(&self, map: At) -> Option<Vec<(String, At)>> {
        let Value::Code(made) = self.program.value(map) else {
            return None;
        };
        let module = self.program.module(made.file)?;
        let tree = &module.tree;
        let here = |node| At {
            file: made.file,
            node,
        };
        let is_map = tree.is(made.node, "new_expression")
            && tree
                .child(made.node, "constructor")
                .is_some_and(|c| tree.text(c) == "Map");
        let grows = module.members_called("set").iter().any(|m| {
            tree.child(*m, "object").is_some_and(
                |o| matches!(self.program.value(here(o)), Value::Code(on) if on == made),
            )
        });
        if !is_map || grows {
            return None;
        }
        let first = module.arguments(made.node).first().copied()?;
        if !tree.is(first, "array") {
            return None;
        }
        tree.children(first)
            .map(|pair| {
                let mut parts = tree.children(pair);
                let (key, value) = (parts.next()?, parts.next()?);
                (tree.is(pair, "array"))
                    .then(|| constant(self.program, here(key)))?
                    .map(|key| (key, here(value)))
            })
            .collect()
    }

    /// Whether a call gives a whole tool call, or its name and its arguments, to its callee to do
    /// something with. Writing them down or adding them to a list is nothing of that kind.
    fn hands_on(&self, callee: &str, arguments: &[NodeId]) -> bool {
        let last = callee.rsplit('.').next().unwrap_or_default();
        let sets_state = last
            .strip_prefix("set")
            .is_some_and(|rest| rest.starts_with(char::is_uppercase));
        let keeps = matches!(
            last,
            "push"
                | "unshift"
                | "add"
                | "append"
                | "enqueue"
                | "write"
                | "stringify"
                | "includes"
                | "indexOf"
                | "insert"
                | "create"
                | "save"
                | "update"
                | "track"
                | "capture"
        );
        if keeps || sets_state || is_log(callee) || callee == "Error" {
            return false;
        }
        let tree = &self.module.tree;
        let mut given: Vec<Role<'s>> = Vec::new();
        for argument in arguments {
            given.extend(self.roles.of(self.at(*argument)));
            if tree.is(*argument, "object") {
                let parts = members(self.program, self.at(*argument));
                given.extend(parts.list.iter().filter_map(|(_, at)| self.roles.of(*at)));
            }
        }
        let has = |is: fn(&Role<'s>) -> bool| given.iter().any(is);
        has(|r| *r == Role::Call)
            || (has(|r| *r == Role::Name) && has(|r| matches!(r, Role::Args(_) | Role::Raw)))
    }
}

/// How something taken out of a table is run.
struct Called<'s> {
    call: At,
    /// The member that is called: `run` in `tools[name].run(args)`.
    member: Option<&'s str>,
}
