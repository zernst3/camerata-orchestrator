//! Agent loops written by hand: a loop that calls the model, runs the tools it asks for and
//! calls it again with their results.
//!
//! A loop is an agent loop only when the code in it feeds tool results back ([`RESULT_MARKS`]).
//! A worker that takes jobs from a queue calls a model in an endless loop too, and has no steps.
//!
//! What ends an agent loop is read in this order:
//!
//! 1. its head runs a fixed number of rounds (`for i in range(8)`, a counter, a list), or an
//!    `if` in it that leaves the loop compares a counter or the length of the conversation: the
//!    step limit is set at that line;
//! 2. something in the loop may be a limit the reader cannot settle (another comparison, a name
//!    such as `budget` or `deadline`, a person who answers each round): not determined;
//! 3. nothing: there is no step limit, and the model alone decides when to stop.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::around::words;
use super::clients::own_nodes;
use super::options::{Reader, Shown};
use crate::ai_app::extractors::tools_and_stores::names::Bound;
use crate::ai_app::extractors::tools_and_stores::syntax::Syntax;
use crate::ai_app::inventory::LineRef;
use crate::extract::ecma_walk::{descendants, is_function_like, named_children};

/// What a loop says about the number of steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Steps {
    /// The code shows no agent loop around the call.
    NoLoop,
    /// A loop with a step limit at `limit`.
    Limited { limit: LineRef, starts: LineRef },
    /// A loop with nothing that ends it but the model.
    Unlimited { starts: LineRef },
    Open {
        why: String,
        starts: Option<LineRef>,
    },
}

/// What tool results look like in the request formats the table's libraries document: the role
/// or type of the message that carries one, or the key that names the call it answers.
const RESULT_MARKS: &[&str] = &[
    "tool",
    "tool_result",
    "tool-result",
    "tool_call_id",
    "tool_use_id",
    "toolCallId",
    "function_call_output",
    "functionResponse",
    "function_response",
    "from_function_response",
    "ToolMessage",
];

/// Words of a name that may stand for a limit the reader cannot settle.
const LIMIT_WORDS: &[&str] = &[
    "max",
    "limit",
    "limits",
    "budget",
    "step",
    "steps",
    "turn",
    "turns",
    "iteration",
    "iterations",
    "iter",
    "attempt",
    "attempts",
    "round",
    "rounds",
    "depth",
    "deadline",
    "timeout",
    "elapsed",
    "abort",
    "aborted",
    "signal",
    "cancel",
    "cancelled",
    "canceled",
    "quota",
    "remaining",
    "tries",
    "retries",
    "guard",
    "exceeded",
    "reached",
    "monotonic",
];

/// Words of a call that waits for a person or for work.
const WAITING_WORDS: &[&str] = &[
    "input", "question", "readline", "recv", "receive", "take", "dequeue", "poll", "prompt", "ask",
];

const WHY_LIMIT: &str = "something in the loop may be a limit, and the code does not settle it";
const WHY_WAITING: &str = "the loop waits for a person or for work in each round";

/// Reads the loops of one file. Each loop is judged once.
pub(crate) struct Loops<'l, 'a, 't, S> {
    reader: &'l Reader<'a, 't, S>,
    /// The model calls of the file: their options are never a loop's limit.
    model_calls: HashSet<usize>,
    judged: RefCell<HashMap<usize, Steps>>,
    /// The declaration that holds each function or value, by the node it holds.
    held_by: HashMap<usize, usize>,
}

impl<'l, 'a, 't, S: Syntax> Loops<'l, 'a, 't, S> {
    pub(crate) fn new(reader: &'l Reader<'a, 't, S>, model_calls: HashSet<usize>) -> Self {
        let mut held_by = HashMap::new();
        for (index, decl) in reader.names.all() {
            reader.step(1);
            match &decl.bound {
                Bound::Function(f) if !decl.class_scope => {
                    held_by.insert(f.id(), index);
                }
                Bound::Value(v) => {
                    held_by.insert(v.id(), index);
                    held_by.insert(S::inner(*v).id(), index);
                }
                _ => {}
            }
        }
        Loops {
            reader,
            model_calls,
            judged: RefCell::new(HashMap::new()),
            held_by,
        }
    }

    /// The steps of `call`. `tools`: what the call shows about its tools.
    pub(crate) fn around(&self, call: Node<'t>, tools: &Shown<'t>) -> Steps {
        let has_tools = !matches!(tools, Shown::Absent);
        let function = enclosing_function(call);
        let mut places = vec![call];
        let mut calls_itself = false;
        if let Some(function) = function {
            for place in self.calls_of(function) {
                let inside = function.byte_range().contains(&place.start_byte());
                calls_itself |= inside;
                if !inside {
                    places.push(place);
                }
            }
        }
        let mut open = None;
        let mut limited = None;
        for place in places {
            match self.at(place, has_tools) {
                Steps::NoLoop => {}
                found @ Steps::Unlimited { .. } => return found,
                found @ Steps::Open { .. } => open = open.or(Some(found)),
                found @ Steps::Limited { .. } => limited = limited.or(Some(found)),
            }
        }
        if let Some(found) = open.or(limited) {
            return found;
        }
        if calls_itself && has_tools {
            return Steps::Open {
                why: "the function calls itself with the results of the tools, and how often is \
                      not followed"
                    .to_string(),
                starts: None,
            };
        }
        Steps::NoLoop
    }

    /// The loop around one place that calls the model.
    fn at(&self, place: Node<'t>, has_tools: bool) -> Steps {
        let mut endless = None;
        let mut current = place.parent();
        while let Some(node) = current {
            self.reader.step(1);
            if is_function(node) {
                break;
            }
            if is_loop(node) {
                match self.judge(node) {
                    Steps::NoLoop => {
                        if node.kind() == "while_statement" || has_no_condition(node) {
                            endless = endless.or(Some(node));
                        }
                    }
                    steps => return steps,
                }
            }
            current = node.parent();
        }
        match endless {
            // The call may use tools, and the loop does not show that it feeds results back.
            Some(node) if has_tools => Steps::Open {
                why: "the call has tools and sits in a loop, and the code does not show whether \
                      the loop answers them"
                    .to_string(),
                starts: Some(self.reader.at(node)),
            },
            _ => Steps::NoLoop,
        }
    }

    /// What ends `node`, [`Steps::NoLoop`] when it feeds no tool results back.
    fn judge(&self, node: Node<'t>) -> Steps {
        if let Some(known) = self.judged.borrow().get(&node.id()) {
            return known.clone();
        }
        let steps = self.read_loop(node);
        self.judged.borrow_mut().insert(node.id(), steps.clone());
        steps
    }

    fn read_loop(&self, node: Node<'t>) -> Steps {
        let nodes = self.nodes_of(node);
        let feeds_results = nodes.iter().any(|n| {
            let text = match n.kind() {
                "string" => S::string(*n, self.reader.source).unwrap_or_default(),
                "identifier" | "property_identifier" | "shorthand_property_identifier" => {
                    self.reader.text(*n).to_string()
                }
                _ => return false,
            };
            RESULT_MARKS.contains(&text.as_str())
        });
        if !feeds_results {
            return Steps::NoLoop;
        }
        let starts = self.reader.at(node);
        let limited = |at: Node<'t>| Steps::Limited {
            limit: self.reader.at(at),
            starts: starts.clone(),
        };
        let open = |why: &str| Steps::Open {
            why: why.to_string(),
            starts: Some(starts.clone()),
        };
        match self.head(node) {
            Head::Counted => return limited(node),
            Head::Open => return open(WHY_LIMIT),
            Head::Endless => {}
        }
        let counters = self.counters(&nodes);
        let mut unsettled = false;
        for comparison in self.deciding_comparisons(node, &nodes) {
            match self.bounds(comparison, &counters) {
                Bounds::Yes => return limited(comparison),
                Bounds::Maybe => unsettled = true,
                Bounds::No => {}
            }
        }
        if unsettled {
            return open(WHY_LIMIT);
        }
        for n in &nodes {
            let name = match n.kind() {
                "identifier" | "property_identifier" | "shorthand_property_identifier" => {
                    self.reader.text(*n)
                }
                _ => continue,
            };
            // `Date.now()` and `time.time()` read a clock, which only a deadline needs.
            let clock = matches!(name, "Date" | "performance" | "perf_counter")
                || (name == "time" && n.parent().is_some_and(|p| p.kind() == "attribute"));
            let words = words(name);
            if clock || words.iter().any(|w| LIMIT_WORDS.contains(&w.as_str())) {
                return open(WHY_LIMIT);
            }
            let is_called = S::call_of(*n).is_some()
                || n.parent()
                    .filter(|p| matches!(p.kind(), "member_expression" | "attribute"))
                    .is_some_and(|p| S::call_of(p).is_some());
            if is_called && words.iter().any(|w| WAITING_WORDS.contains(&w.as_str())) {
                return open(WHY_WAITING);
            }
        }
        Steps::Unlimited { starts }
    }

    /// The nodes of a loop without what the model calls in it are given.
    fn nodes_of(&self, node: Node<'t>) -> Vec<Node<'t>> {
        let mut out = Vec::new();
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            self.reader.step(1);
            if self.model_calls.contains(&n.id()) {
                continue;
            }
            out.push(n);
            let mut children = named_children(n);
            children.reverse();
            stack.extend(children);
        }
        out
    }

    fn head(&self, node: Node<'t>) -> Head {
        match node.kind() {
            // Python's `for x in y`, and JavaScript's `for (const x of y)`.
            "for_in_statement" => {
                let head = node
                    .child_by_field_name("body")
                    .map_or(node.end_byte(), |b| b.start_byte());
                let text = self
                    .reader
                    .source
                    .get(node.start_byte()..head)
                    .unwrap_or_default();
                if text.contains("await") {
                    Head::Open
                } else {
                    Head::Counted
                }
            }
            "for_statement" if node.child_by_field_name("right").is_some() => {
                let over = node.child_by_field_name("right").map(S::inner);
                match over
                    .filter(|o| S::is_call(*o))
                    .map(|o| self.reader.callee_name(o))
                {
                    Some(name)
                        if matches!(name.as_str(), "count" | "cycle" | "repeat" | "iter") =>
                    {
                        Head::Endless
                    }
                    _ => Head::Counted,
                }
            }
            _ => Head::Endless,
        }
    }

    /// The comparisons that can end the loop: those of its condition, and those of an `if` that
    /// leaves it.
    fn deciding_comparisons(&self, node: Node<'t>, nodes: &[Node<'t>]) -> Vec<Node<'t>> {
        let mut conditions: Vec<Node<'t>> =
            node.child_by_field_name("condition").into_iter().collect();
        for n in nodes {
            if !matches!(n.kind(), "if_statement" | "elif_clause") {
                continue;
            }
            let leaves = n.child_by_field_name("consequence").is_some_and(|c| {
                own_nodes(c).into_iter().any(|x| {
                    self.reader.step(1);
                    matches!(
                        x.kind(),
                        "break_statement"
                            | "return_statement"
                            | "throw_statement"
                            | "raise_statement"
                    )
                })
            });
            if leaves {
                conditions.extend(n.child_by_field_name("condition"));
            }
        }
        conditions
            .into_iter()
            .flat_map(descendants)
            .filter(|n| {
                self.reader.step(1);
                self.comparison(*n).is_some()
            })
            .collect()
    }

    /// The two sides of a comparison, and whether it orders them (`<`) rather than asks for
    /// equality.
    fn comparison(&self, node: Node<'t>) -> Option<(Node<'t>, Node<'t>, bool)> {
        match node.kind() {
            "binary_expression" => {
                let operator = node
                    .child_by_field_name("operator")
                    .map(|o| self.reader.text(o))?;
                let orders = matches!(operator, "<" | "<=" | ">" | ">=");
                let equals = matches!(operator, "==" | "===" | "!=" | "!==");
                (orders || equals).then_some(())?;
                Some((
                    node.child_by_field_name("left")?,
                    node.child_by_field_name("right")?,
                    orders,
                ))
            }
            "comparison_operator" => {
                let sides = named_children(node);
                let (first, last) = (*sides.first()?, *sides.last()?);
                let between = self
                    .reader
                    .source
                    .get(first.end_byte()..last.start_byte())
                    .unwrap_or_default();
                Some((first, last, between.contains('<') || between.contains('>')))
            }
            _ => None,
        }
    }

    /// Whether a comparison limits the number of rounds.
    fn bounds(&self, comparison: Node<'t>, counters: &BTreeSet<String>) -> Bounds {
        let Some((left, right, orders)) = self.comparison(comparison) else {
            return Bounds::No;
        };
        let (left, right) = (S::inner(left), S::inner(right));
        let counted = |n: Node<'t>| {
            n.kind() == "update_expression" || counters.contains(&self.reader.compact(n))
        };
        if counted(left) || counted(right) {
            return Bounds::Yes;
        }
        if !orders {
            return Bounds::No;
        }
        let is_length = |n: Node<'t>| {
            matches!(S::member_parts(n, self.reader.source), Some((_, "length")))
                || (S::is_call(n) && self.reader.callee_name(n) == "len")
        };
        // `calls.length > 0` asks whether there is anything left to do.
        let is_zero_or_one = |n: Node<'t>| matches!(self.reader.text(n), "0" | "1");
        match (
            is_length(left) || is_length(right),
            is_zero_or_one(left) || is_zero_or_one(right),
        ) {
            (true, false) => Bounds::Yes,
            (_, true) => Bounds::No,
            _ => Bounds::Maybe,
        }
    }

    /// The names the loop counts with: `i++`, `n += 1`, `n = n + 1`.
    fn counters(&self, nodes: &[Node<'t>]) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for n in nodes {
            let target = match n.kind() {
                "update_expression" => n.child_by_field_name("argument"),
                "augmented_assignment_expression" | "augmented_assignment" => {
                    n.child_by_field_name("left")
                }
                "assignment_expression" | "assignment" => {
                    let left = n.child_by_field_name("left");
                    let grows = left
                        .zip(n.child_by_field_name("right"))
                        .is_some_and(|(l, r)| {
                            matches!(S::inner(r).kind(), "binary_expression" | "binary_operator")
                                && descendants(r)
                                    .into_iter()
                                    .any(|x| self.reader.compact(x) == self.reader.compact(l))
                        });
                    left.filter(|_| grows)
                }
                _ => None,
            };
            out.extend(target.map(|t| self.reader.compact(t)));
        }
        out
    }

    /// The calls of `function` in this file, when its name is settled: by its name, or as a
    /// method of the same object.
    fn calls_of(&self, function: Node<'t>) -> Vec<Node<'t>> {
        if let Some(index) = self.held_by.get(&function.id()) {
            return self
                .reader
                .names
                .uses(*index)
                .iter()
                .filter_map(|u| {
                    self.reader.step(1);
                    S::call_of(*u)
                })
                .collect();
        }
        let Some(name) = function.child_by_field_name("name") else {
            return Vec::new();
        };
        let name = self.reader.text(name);
        let mut class = function.parent();
        while let Some(n) = class {
            if matches!(n.kind(), "class_body" | "class_definition") {
                break;
            }
            class = n.parent();
        }
        class
            .map(descendants)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| {
                self.reader.step(1);
                S::is_call(*n)
                    && S::callee(*n)
                        .and_then(|c| S::member_parts(c, self.reader.source))
                        .is_some_and(|(object, prop)| {
                            prop == name && matches!(self.reader.text(object), "this" | "self")
                        })
            })
            .collect()
    }

    /// How a library's own loop is used: `None` when the code lets it run to its end, or the
    /// reason that is not settled.
    pub(crate) fn run_to_the_end(&self, call: Node<'t>) -> Option<String> {
        const ENDS: &[&str] = &[
            "done",
            "until_done",
            "runUntilDone",
            "finalMessage",
            "then",
            "get_final_message",
        ];
        let not_shown =
            || Some("the code that reads the library's loop may stop it early".to_string());
        let ends = |node: Node<'t>| -> Option<bool> {
            let outer = S::outer(node);
            let awaited = {
                let mut n = node;
                let mut found = false;
                while n.id() != outer.id() {
                    let Some(parent) = n.parent() else { break };
                    found |= matches!(parent.kind(), "await_expression" | "await");
                    n = parent;
                }
                found
            };
            if awaited {
                return Some(true);
            }
            if let Some((_, name)) = S::member_of(node, self.reader.source) {
                return Some(ENDS.contains(&name));
            }
            let parent = outer.parent()?;
            let over = matches!(parent.kind(), "for_in_statement" | "for_statement")
                && parent
                    .child_by_field_name("right")
                    .is_some_and(|r| r.id() == outer.id());
            if !over {
                return Some(false);
            }
            let body = parent.child_by_field_name("body")?;
            let leaves = own_nodes(body).into_iter().any(|n| {
                self.reader.step(1);
                matches!(
                    n.kind(),
                    "break_statement" | "return_statement" | "throw_statement" | "raise_statement"
                )
            });
            Some(!leaves)
        };
        // Held in a name: every use of it decides.
        if let Some(index) = self
            .held_by
            .get(&call.id())
            .filter(|_| S::outer(call).id() == call.id())
        {
            let uses = self.reader.names.uses(*index);
            let to_the_end = !uses.is_empty() && uses.iter().all(|u| ends(*u) == Some(true));
            return if to_the_end { None } else { not_shown() };
        }
        match ends(call) {
            Some(true) => None,
            _ => not_shown(),
        }
    }
}

enum Head {
    /// A fixed number of rounds.
    Counted,
    /// Nothing in the head ends it by a count; the body decides.
    Endless,
    Open,
}

enum Bounds {
    Yes,
    Maybe,
    No,
}

fn is_loop(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "while_statement" | "do_statement" | "for_statement" | "for_in_statement"
    )
}

/// `for (;;)`.
fn has_no_condition(node: Node<'_>) -> bool {
    node.kind() == "do_statement"
        || (node.kind() == "for_statement"
            && node.child_by_field_name("right").is_none()
            && node
                .child_by_field_name("condition")
                .is_none_or(|c| c.kind() == "empty_statement"))
}

fn is_function(node: Node<'_>) -> bool {
    is_function_like(node) || matches!(node.kind(), "function_definition" | "lambda")
}

fn enclosing_function(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node.parent();
    while let Some(n) = current {
        if is_function(n) {
            return Some(n);
        }
        current = n.parent();
    }
    None
}
