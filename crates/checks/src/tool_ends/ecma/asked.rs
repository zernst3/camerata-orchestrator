//! Names the code asks for beside the tools it gives a model (`activeTools`, `toolChoice`,
//! `hasToolCall("x")`), and who answers the call of a tool that holds no code.

use std::collections::{BTreeMap, BTreeSet};

use super::objects::{constant, members, object};
use super::sets::Sets;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};
use crate::client_server::Place;
use crate::tool_ends::asked::keeps_its_items;
use crate::tool_ends::compare::words;
use crate::tool_ends::form::{Answer, Asked, RunBy, ToolEnds};

/// The keys of a list of names that picks among the tools.
const PICKS: &[&str] = &["activeTools", "experimental_activeTools"];
/// What the name of a tool stands behind in the `type` of a part of a message.
const PART: &str = "tool-";
/// Words of code that takes every call, whatever its name.
const FOR_ALL: &[&str] = &[
    "isToolUIPart",
    "isToolOrDynamicToolUIPart",
    "getToolName",
    "getToolOrDynamicToolName",
    "toolCalls",
];
/// Kinds of parts that say what happened and name no tool.
const NO_TOOLS: &[&str] = &[
    "call",
    "result",
    "error",
    "invocation",
    "input-start",
    "input-delta",
    "input-end",
    "input-available",
    "output-available",
    "output-error",
    "call-streaming-start",
    "call-delta",
];

pub(super) fn read(
    program: &Program<'_>,
    sets: &Sets<'_, '_>,
    pages: &[(usize, At)],
    ends: &mut ToolEnds,
) {
    let mut answers = Answers::default();
    let mut given: BTreeSet<String> = ends.described.iter().map(|t| t.name.clone()).collect();
    let has_pages = !pages.is_empty();
    for (file, module) in program.files() {
        for call in module.tree.subtree(module.tree.root()) {
            if matches!(module.tree.kind(call), "call_expression" | "new_expression") {
                beside(program, sets, At { file, node: call }, &mut given, ends);
            }
        }
        if has_pages {
            answers.in_file(
                program,
                module,
                At {
                    file,
                    node: module.tree.root(),
                },
            );
        }
    }
    answers.parts.retain(|name, _| !given.contains(name));
    for (tool, made) in pages {
        let tool = &mut ends.described[*tool];
        let answer = answers.to(&tool.name);
        tool.by = RunBy::Page(match answer {
            Answer::ByName(_) => answer,
            _ => {
                let variables = sets.names_and_variables(*made).1;
                let is_open = answer == Answer::NotSeen;
                let instead = answers.instead(&tool.name, &variables, is_open);
                instead.unwrap_or(answer)
            }
        });
    }
}

/// The names one call asks for among the tools it is given.
fn beside(
    program: &Program<'_>,
    sets: &Sets<'_, '_>,
    call: At,
    given: &mut BTreeSet<String>,
    ends: &mut ToolEnds,
) {
    let Some(module) = program.module(call.file) else {
        return;
    };
    let tree = &module.tree;
    let here = |node| At { node, ..call };
    let options = module.arguments(call.node).into_iter().find_map(|node| {
        let options = members(program, object(program, here(node))?);
        options.get("tools").map(|tools| (node, options, tools))
    });
    let Some((node, options, tools)) = options else {
        return;
    };
    let mut asked: Vec<(String, At)> = Vec::new();
    for key in PICKS {
        if let Some(list) = options.get(key) {
            asked.extend(sets.texts(list));
        }
    }
    for node in tree.subtree(node) {
        asked.extend(one_name(program, module, here(node)));
    }
    let (names, whole) = in_a_list(program, tools).unwrap_or_else(|| {
        let set = sets.of(tools);
        given.extend(set.names.iter().cloned());
        (set.names, set.whole)
    });
    // Something else may be called `tools`, too.
    if names.is_empty() {
        return;
    }
    for (name, place) in asked {
        if names.contains(&name) {
            continue;
        }
        ends.asked.push(Asked {
            name,
            place: Place::of(program, place),
            tools: Place::of(program, tools),
            names: names.clone(),
            whole,
        });
    }
}

/// The names of the tools in a list, `[{ type: "function", function: { name } }]`, and whether
/// those are all. `None`: it is no list.
fn in_a_list(program: &Program<'_>, tools: At) -> Option<(BTreeSet<String>, bool)> {
    let Value::Code(list) = program.value(tools) else {
        return None;
    };
    let tree = &program.module(list.file)?.tree;
    let of_one = |node| {
        let parts = members(program, object(program, At { node, ..list })?);
        let inner = parts.get("function").and_then(|at| object(program, at));
        let name = match inner {
            Some(inner) => members(program, inner).get("name"),
            None => parts.get("name"),
        };
        constant(program, name?)
    };
    let all = tree
        .is(list.node, "array")
        .then(|| tree.children(list.node));
    let all: Vec<Option<String>> = all?.map(of_one).collect();
    let is_plain = |file| {
        program.module(file).is_some_and(|module| {
            let node = program.module(tools.file).map(|m| (m, m.bare(tools.node)));
            node.is_none_or(|(m, node)| {
                !m.tree.kind(node).contains("identifier")
                    || keeps_its_items(&module.tree, m.tree.text(node))
            })
        })
    };
    let stays = is_plain(list.file) && is_plain(tools.file);
    let whole = stays && all.iter().all(Option::is_some);
    Some((all.into_iter().flatten().collect(), whole))
}

/// The name in `{ type: "tool", toolName: "x" }`, `hasToolCall("x")` and `call.toolName === "x"`.
fn one_name(program: &Program<'_>, module: &Module<'_>, at: At) -> Option<(String, At)> {
    let tree = &module.tree;
    let here = |node| At { node, ..at };
    let named = match tree.kind(at.node) {
        "pair" => {
            let key = plain_key(tree.text(tree.child(at.node, "key")?));
            // `tool_choice: { type: "function", function: { name: "x" } }`.
            let is_choice = matches!(key, "toolChoice" | "tool_choice");
            let choice = object(program, here(tree.child(at.node, "value")?));
            choice.filter(|_| is_choice).and_then(|choice| {
                let parts = members(program, choice);
                let kind = parts.get("type").and_then(|kind| constant(program, kind));
                let names_one = matches!(kind.as_deref(), Some("tool" | "function" | "custom"));
                let inner = parts
                    .get("function")
                    .and_then(|inner| object(program, inner));
                let name = match inner {
                    Some(inner) => members(program, inner).get("name"),
                    None => parts.get("name"),
                };
                parts.get("toolName").or(name.filter(|_| names_one))
            })?
        }
        "call_expression" => {
            let callee = tree.child(at.node, "function")?;
            let is_asked = tree.text(callee) == "hasToolCall";
            here(
                module
                    .arguments(at.node)
                    .first()
                    .copied()
                    .filter(|_| is_asked)?,
            )
        }
        "binary_expression" => compared_name(module, at.node).map(here)?,
        _ => return None,
    };
    constant(program, named).map(|name| (name, named))
}

/// The text a `toolName` is compared with.
fn compared_name(module: &Module<'_>, node: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    let operator = tree.text(tree.child(node, "operator")?);
    if !matches!(operator, "===" | "==" | "!==" | "!=") {
        return None;
    }
    let (left, right) = (tree.child(node, "left")?, tree.child(node, "right")?);
    let is_name = |n: NodeId| {
        let n = module.bare(n);
        let own = tree.child(n, "property").unwrap_or(n);
        tree.text(own) == "toolName"
    };
    if is_name(left) {
        Some(right)
    } else {
        is_name(right).then_some(left)
    }
}

/// Where the code answers the calls of tools.
#[derive(Default)]
struct Answers {
    by_name: BTreeMap<String, Place>,
    /// Names the code waits for as `"tool-<name>"`, which can be nothing else.
    parts: BTreeMap<String, Place>,
    for_all: BTreeSet<Place>,
}

impl Answers {
    fn in_file(&mut self, program: &Program<'_>, module: &Module<'_>, root: At) {
        let tree = &module.tree;
        let place = |node| Place::of(program, At { node, ..root });
        for node in tree.subtree(root.node) {
            match tree.kind(node) {
                "string" => {
                    let text = plain_key(tree.text(node));
                    let up = tree.parent(node);
                    let is_picked = matches!(tree.kind(up), "binary_expression" | "switch_case")
                        || tree.is(up, "array");
                    if let Some(name) = text.strip_prefix(PART) {
                        if name.is_empty() {
                            self.for_all.insert(place(node));
                        } else if is_picked && !NO_TOOLS.contains(&name) {
                            for names in [&mut self.by_name, &mut self.parts] {
                                names.entry(name.to_string()).or_insert_with(|| place(node));
                            }
                        }
                    } else if matches!(tree.kind(up), "binary_expression" | "switch_case")
                        && !text.is_empty()
                    {
                        self.by_name
                            .entry(text.to_string())
                            .or_insert_with(|| place(node));
                    }
                }
                "identifier" | "property_identifier" | "shorthand_property_identifier_pattern"
                    if FOR_ALL.contains(&tree.text(node)) =>
                {
                    self.for_all.insert(place(node));
                }
                _ => {}
            }
        }
    }

    /// A name the code waits for that no model gets, when the tool can be meant by it: its words
    /// stand in the name of the tool or in what the code calls it, or the other way round. Without
    /// code that takes every call the only name that is left will do.
    fn instead(&self, name: &str, variables: &[String], is_open: bool) -> Option<Answer> {
        let mut own: Vec<Vec<String>> = variables.iter().map(|name| words(name)).collect();
        own.push(words(name));
        let holds = |one: &[String], other: &[String]| other.iter().all(|w| one.contains(w));
        let is_meant = |left: &&String| {
            let left = words(left);
            own.iter().any(|own| holds(own, &left) || holds(&left, own))
        };
        let meant = self.parts.keys().filter(is_meant);
        let mut all = self.parts.keys();
        let only = all.next().filter(|_| is_open && all.next().is_none());
        let name = meant.max_by_key(|left| words(left).len()).or(only)?;
        Some(Answer::OtherName {
            name: name.clone(),
            place: self.parts[name].clone(),
        })
    }

    fn to(&self, name: &str) -> Answer {
        if let Some(place) = self.by_name.get(name) {
            return Answer::ByName(place.clone());
        }
        let first = self.for_all.first();
        first.map_or(Answer::NotSeen, |place| Answer::ForAll(place.clone()))
    }
}
