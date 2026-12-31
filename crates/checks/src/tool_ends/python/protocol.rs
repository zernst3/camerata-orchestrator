//! A server of the Model Context Protocol that answers its messages itself: one function gives the
//! list of tools, another one runs them by their name.
//!
//! Read in the package `mcp`, on 2026-12-30: 1.x has the decorators `@server.list_tools()` and
//! `@server.call_tool()`, whose function gets the name and the arguments. 2.4.1 takes
//! `Server(.., on_list_tools=.., on_call_tool=..)` (`server/lowlevel/server.py`), whose functions
//! get a context and the `params` of the message; `server.add_request_handler("tools/call", type,
//! code)` takes the same functions.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::dicts::{function, members};
use super::roles::Role;
use crate::client_server::syntax::tree::Syntax;
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::by_hand::Answers;

/// The class of such a server, by its full name.
const SERVERS: &[&str] = &[
    "mcp.server.Server",
    "mcp.server.lowlevel.Server",
    "mcp.server.lowlevel.server.Server",
];

/// The functions of an app that answer the messages about tools.
#[derive(Default)]
pub(super) struct Handlers {
    /// What the parameters of the functions that run tools get.
    pub(super) calls: Vec<(At, usize, Role)>,
    /// The functions that give the list of tools.
    pub(super) lists: HashSet<At>,
    /// Servers of which neither is shown.
    pub(super) hidden: Vec<At>,
    /// Where servers get them.
    pub(super) servers: BTreeSet<FileId>,
    /// The code that reads the messages without a package.
    by_hand: BTreeMap<FileId, Answers>,
    /// What stands for the tools in its answers.
    tools: Vec<At>,
}

impl Handlers {
    pub(super) fn new(program: &PythonProgram<'_>) -> Self {
        let mut found = Handlers::default();
        for (file, tree) in program.files() {
            let answers = Answers::of(tree);
            if !answers.calls.is_empty() {
                found.add_by_hand(program, file, answers);
            }
        }
        let servers: Vec<At> = program
            .all("call")
            .filter(|call| is_a_server(program, *call))
            .collect();
        if servers.is_empty() {
            return found;
        }
        let files = servers.iter().map(|server| server.file);
        found.servers.extend(files);
        for code in program.all("function_definition") {
            found.decorated(program, code);
        }
        for call in program.all("call") {
            found.added(program, call);
        }
        for server in servers {
            let mut is_shown = !found.is_empty();
            for argument in program.arguments(server) {
                let at = At {
                    node: argument.value,
                    ..server
                };
                let code = function(program, at);
                match (argument.name, code) {
                    (Some("on_list_tools"), Some(code)) => {
                        found.lists.insert(code);
                        is_shown = true;
                    }
                    (Some("on_call_tool"), Some(code)) => {
                        found.asked(program, code);
                        is_shown = true;
                    }
                    _ => {}
                }
            }
            if !is_shown {
                found.hidden.push(server);
            }
        }
        found
    }

    /// `if method == "tools/list": return {.., "result": {"tools": TOOLS}}`.
    fn add_by_hand(&mut self, program: &PythonProgram<'_>, file: FileId, answers: Answers) {
        self.servers.insert(file);
        let Some(tree) = program.tree(file) else {
            return;
        };
        for region in &answers.lists {
            let within = tree.subtree(*region);
            let dicts = within.filter(|node| tree.is(*node, "dictionary"));
            let lists = dicts.filter_map(|node| members(program, At { file, node }).get("tools"));
            self.tools.extend(lists);
        }
        self.by_hand.insert(file, answers);
    }

    /// Whether `at` runs because a message that is read without a package calls a tool.
    pub(super) fn is_in_a_call(&self, tree: &Syntax<'_>, at: At) -> bool {
        let answers = self.by_hand.get(&at.file);
        answers.is_some_and(|answers| answers.is_in_a_call(tree, at.node))
    }

    /// What stands for the tools in the one answer of a file that reads such messages.
    pub(super) fn list_by_hand(&self, file: FileId) -> Option<At> {
        let mut lists = self.tools.iter().filter(|list| list.file == file);
        let only = lists.next()?;
        lists.next().is_none().then_some(*only)
    }

    /// The files that read such messages.
    pub(super) fn files(&self) -> impl Iterator<Item = FileId> + '_ {
        self.by_hand.keys().copied()
    }

    /// `server.add_request_handler("tools/list", type, code)`.
    fn added(&mut self, program: &PythonProgram<'_>, call: At) {
        let callee = program.child(call, "function");
        let method = callee.and_then(|callee| program.child(callee, "attribute"));
        if method.is_none_or(|name| program.source(name) != "add_request_handler") {
            return;
        }
        let arguments = program.arguments(call);
        let [message, .., code] = arguments.as_slice() else {
            return;
        };
        let here = |node| At { node, ..call };
        let message = program.text(here(message.value));
        let Some(code) = function(program, here(code.value)) else {
            return;
        };
        match message.as_deref() {
            Some("tools/list") => {
                self.lists.insert(code);
                self.servers.insert(call.file);
            }
            Some("tools/call") => {
                self.asked(program, code);
                self.servers.insert(call.file);
            }
            _ => {}
        }
    }

    /// A function that gets a context and the `params` of a message.
    fn asked(&mut self, program: &PythonProgram<'_>, code: At) {
        let first = first_of(program, code);
        self.calls.push((code, first + 1, Role::Asked));
    }

    /// `@server.list_tools()` and `@server.call_tool()`.
    fn decorated(&mut self, program: &PythonProgram<'_>, code: At) {
        for decorator in program.decorators(code) {
            let callee = program.child(decorator, "function").unwrap_or(decorator);
            let method = program.child(callee, "attribute");
            match method.map(|name| program.source(name)) {
                Some("list_tools") => {
                    self.lists.insert(code);
                    self.servers.insert(code.file);
                }
                Some("call_tool") => {
                    let first = first_of(program, code);
                    self.calls.push((code, first, Role::Name));
                    self.calls.push((code, first + 1, Role::args()));
                }
                _ => {}
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.calls.is_empty() && self.lists.is_empty()
    }

    /// The files that such a server takes something from, itself or through others.
    pub(super) fn reach(&self, program: &PythonProgram<'_>) -> HashSet<FileId> {
        let mut open: Vec<FileId> = self.servers.iter().copied().collect();
        let mut found = HashSet::new();
        while let Some(file) = open.pop() {
            if found.insert(file) {
                open.extend(
                    program
                        .imports(file)
                        .into_iter()
                        .filter_map(|(.., from)| from),
                );
            }
        }
        found
    }

    /// What stands for the tools in the answers of the functions that list them.
    pub(super) fn answers(&self, program: &PythonProgram<'_>) -> Vec<At> {
        let returns = self.lists.iter().flat_map(|code| program.returns(*code));
        let tools = returns.map(|at| {
            // `ListToolsResult(tools=[..])`.
            let result = super::dicts::dict(program, at);
            let tools = result.and_then(|at| members(program, at).get("tools"));
            tools.unwrap_or(at)
        });
        let mut found: Vec<At> = tools.chain(self.tools.iter().copied()).collect();
        found.sort_unstable();
        found
    }
}

fn is_a_server(program: &PythonProgram<'_>, call: At) -> bool {
    let callee = program.child(call, "function");
    matches!(callee.map(|c| program.value(c)), Some(Value::Outside(full))
        if SERVERS.contains(&full.as_str()))
}

/// The index of the first parameter that is not the object itself.
fn first_of(program: &PythonProgram<'_>, code: At) -> usize {
    let parameters = program.parameters(code);
    let is_itself = parameters.first().is_some_and(|p| p.name == "self");
    usize::from(is_itself)
}
