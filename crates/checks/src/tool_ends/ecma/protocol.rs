//! A server of the Model Context Protocol that answers its messages itself: one handler gives the
//! list of tools, another one runs them by their name.
//!
//! Read on 2026-12-30 in `@modelcontextprotocol/sdk` 1.x (`shared/protocol.d.ts`
//! `setRequestHandler`, `types.d.ts` `ListToolsRequestSchema`, `CallToolRequestSchema`): the
//! message is `{ method, params: { name, arguments } }`, and the arguments are an object.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::objects::{constant, function, members, object};
use crate::client_server::syntax::tree::Syntax;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::tool_ends::by_hand::Answers;

const HANDLES: &str = "setRequestHandler";

/// What a handler answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Message {
    /// The list of tools.
    List,
    /// The call of a tool.
    Call,
}

/// The handlers of an app.
#[derive(Default)]
pub(super) struct Handlers {
    /// The functions that run a tool, each with where it is handed to the server.
    calls: BTreeSet<At>,
    /// The functions that list them.
    pub(super) answers: HashSet<At>,
    /// What stands for the tools in the answers of those that list them.
    pub(super) lists: Vec<At>,
    /// Those that list tools in a way the code does not show.
    pub(super) hidden: Vec<At>,
    /// Those that run tools with code that is not shown.
    pub(super) hidden_calls: Vec<At>,
    /// Where servers get them.
    pub(super) servers: BTreeSet<FileId>,
    /// The code that reads the messages without a package.
    by_hand: HashMap<FileId, Answers>,
}

impl Handlers {
    pub(super) fn new(program: &Program<'_>) -> Self {
        let mut found = Handlers::default();
        for (file, module) in program.files() {
            for member in module.members_called(HANDLES) {
                let node = module.tree.parent(*member);
                let call = At { file, node };
                if let Some((message, handler)) = handled(program, call) {
                    found.add(program, call, message, handler);
                }
            }
            let answers = Answers::of(&module.tree);
            if !answers.calls.is_empty() {
                found.add_by_hand(program, file, answers);
            }
        }
        found
    }

    fn add(&mut self, program: &Program<'_>, call: At, message: Message, handler: At) {
        self.servers.insert(call.file);
        let Some(code) = code_of(program, handler) else {
            match message {
                Message::List => self.hidden.push(call),
                Message::Call => self.hidden_calls.push(call),
            }
            return;
        };
        if message == Message::Call {
            self.calls.insert(code);
            return;
        }
        self.answers.insert(code);
        let answers = program.returns(code);
        let lists: Vec<At> = answers
            .into_iter()
            .filter_map(|answer| members(program, object(program, answer)?).get("tools"))
            .collect();
        if lists.is_empty() {
            self.hidden.push(call);
        }
        self.lists.extend(lists);
    }

    /// `case "tools/list": return { tools }`.
    fn add_by_hand(&mut self, program: &Program<'_>, file: FileId, answers: Answers) {
        self.servers.insert(file);
        let Some(module) = program.module(file) else {
            return;
        };
        for region in &answers.lists {
            let within = module.tree.subtree(*region);
            let objects = within.filter(|node| module.tree.is(*node, "object"));
            let lists = objects.filter_map(|node| members(program, At { file, node }).get("tools"));
            self.lists.extend(lists);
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
        let mut lists = self.lists.iter().filter(|list| list.file == file);
        let only = lists.next().filter(|_| self.by_hand.contains_key(&file))?;
        lists.next().is_none().then_some(*only)
    }

    /// Whether the first parameter of a function is the message that asks for a tool.
    pub(super) fn takes_a_call(&self, function: At) -> bool {
        self.calls.contains(&function)
    }

    /// The files with functions that run tools.
    pub(super) fn files(&self) -> impl Iterator<Item = FileId> + '_ {
        let by_hand = self.by_hand.keys().copied();
        self.calls.iter().map(|code| code.file).chain(by_hand)
    }

    /// The files that such a server takes something from, itself or through others.
    pub(super) fn reach(&self, program: &Program<'_>) -> HashSet<FileId> {
        let mut open: Vec<FileId> = self.servers.iter().copied().collect();
        let mut found = HashSet::new();
        while let Some(file) = open.pop() {
            let module = program.module(file).filter(|_| found.insert(file));
            let specifiers = module.into_iter().flat_map(|module| module.specifiers());
            open.extend(specifiers.filter_map(|specifier| program.import(file, specifier)));
        }
        found
    }
}

/// The message that `server.setRequestHandler(message, handler)` handles, and the handler.
fn handled(program: &Program<'_>, call: At) -> Option<(Message, At)> {
    let module = program.module(call.file)?;
    let arguments = module.arguments(call.node);
    let [message, handler, ..] = arguments.as_slice() else {
        return None;
    };
    let here = |node| At { node, ..call };
    let name = match program.value(here(*message)) {
        Value::Outside(outside) => outside.path.last()?.to_string(),
        _ => constant(program, here(*message))
            .unwrap_or_else(|| module.tree.text(*message).to_string()),
    };
    let message = match name.as_str() {
        "ListToolsRequestSchema" | "tools/list" => Message::List,
        "CallToolRequestSchema" | "tools/call" => Message::Call,
        _ => return None,
    };
    Some((message, here(*handler)))
}

/// The function behind a handler: also `this.run.bind(this)`.
fn code_of(program: &Program<'_>, handler: At) -> Option<At> {
    if let Some(code) = function(program, handler) {
        return Some(code);
    }
    let module = program.module(handler.file)?;
    let tree = &module.tree;
    let node = module.bare(handler.node);
    let callee = module.bare(tree.child(node, "function")?);
    let is_bound = tree
        .child(callee, "property")
        .is_some_and(|name| tree.text(name) == "bind");
    let node = tree.child(callee, "object").filter(|_| is_bound)?;
    function(program, At { node, ..handler })
}
