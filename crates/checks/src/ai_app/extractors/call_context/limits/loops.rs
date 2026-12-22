//! Agent loops written by hand: a loop that calls the model, runs the tools it asks for and
//! calls it again with their results.
//!
//! A loop is an agent loop only when the code in it feeds tool results back ([`RESULT_MARKS`]).
//! A worker that takes jobs from a queue calls a model in an endless loop too, and has no steps.
//!
//! A loop is reported as endless only when the code shows that nothing but the model ends it: its
//! condition, and every `if` or `switch` that leaves it or goes on to the next round, asks about
//! the model's answer and nothing else ([`Loops::asks_the_answer_only`]). In this order:
//!
//! 1. **A limit**: the head runs a fixed number of rounds, a counter that grows or shrinks by a
//!    number is compared or counted down in a way out, or the length of the conversation is.
//! 2. **Not determined**: any other way out (a spend check, a stop flag of the job, a function
//!    whose answer the file does not show, an error that ends the loop), options of the call that
//!    hang on a count, a call in the loop with no tools, a round that starts new work, a name that
//!    may stand for a limit and a wait for a person.
//! 3. **Nothing ends it** but the model.
//!
//! Every loop around the call is judged. A loop over a list (the tool calls of one answer) is no
//! limit on the steps when a loop around it has none. A loop in another file that calls the
//! exported function with the call in it is found through its import.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::around::words;
use super::clients::own_nodes;
use super::options::{Reader, Shown};
use crate::ai_app::extractors::tools_and_stores::names::{Bound, Resolved};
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

/// Words in a way out that ask how much was used, which grows with the conversation.
const USAGE_WORDS: &[&str] = &[
    "usage", "token", "tokens", "cost", "spent", "spend", "credits",
];

/// Functions that only look at what they are given.
const PLAIN_FUNCTIONS: &[&str] = &[
    "len",
    "any",
    "all",
    "bool",
    "str",
    "int",
    "isinstance",
    "hasattr",
    "getattr",
    "next",
    "list",
    "Boolean",
    "String",
    "Number",
    "Array",
    "Object",
    "JSON",
    "json",
    "undefined",
];

/// The keys that hold the conversation a call sends.
const CONVERSATION_KEYS: &[&str] = &["messages", "input", "contents", "history", "prompt"];

/// How many names in a row an answer is followed through.
const MAX_ROUNDS: usize = 16;

const WHY_LIMIT: &str = "something in the loop may be a limit, and the code does not settle it";
const WHY_EXIT: &str =
    "something other than the model's answer can end the loop, and the code does \
                        not show that it limits the steps";
const WHY_OPTIONS: &str =
    "a call in the loop may leave the model no tool to ask for, which ends it";
const WHY_NEW_WORK: &str = "each round of the loop may start new work";
const WHY_WAITING: &str = "the loop waits for a person or for work in each round";

/// Reads the loops of one file. Each loop is judged once.
pub(crate) struct Loops<'l, 'a, 't, S> {
    reader: &'l Reader<'a, 't, S>,
    /// The model calls of the file: their options are never a loop's limit.
    model_calls: HashSet<usize>,
    /// The model calls that show they have no tools, so the model cannot ask for one.
    without_tools: HashSet<usize>,
    judged: RefCell<HashMap<usize, Steps>>,
    /// The declaration that holds each function or value, by the node it holds.
    held_by: HashMap<usize, usize>,
    /// Every declaration of a name in the file.
    by_name: HashMap<&'l str, Vec<usize>>,
}

impl<'l, 'a, 't, S: Syntax> Loops<'l, 'a, 't, S> {
    pub(crate) fn new(
        reader: &'l Reader<'a, 't, S>,
        model_calls: HashSet<usize>,
        without_tools: HashSet<usize>,
    ) -> Self {
        let mut held_by = HashMap::new();
        let mut by_name: HashMap<&'l str, Vec<usize>> = HashMap::new();
        for (index, decl) in reader.names.all() {
            reader.step(1);
            by_name.entry(decl.name.as_str()).or_default().push(index);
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
            without_tools,
            judged: RefCell::new(HashMap::new()),
            held_by,
            by_name,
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
        let found = self.strongest(places, has_tools);
        if found != Steps::NoLoop {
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

    /// The answer of several places that lead to the model: an endless loop wins, then one the
    /// code does not settle.
    pub(crate) fn strongest(&self, places: Vec<Node<'t>>, has_tools: bool) -> Steps {
        let (mut open, mut limited) = (None, None);
        for place in places {
            match self.at(place, has_tools) {
                Steps::NoLoop => {}
                found @ Steps::Unlimited { .. } => return found,
                found @ Steps::Open { .. } => open = open.or(Some(found)),
                found @ Steps::Limited { .. } => limited = limited.or(Some(found)),
            }
        }
        open.or(limited).unwrap_or(Steps::NoLoop)
    }

    /// The loops around one place that leads to the model, innermost first. A loop with a real
    /// limit bounds the run, whatever starts it again. A loop over a list does not.
    fn at(&self, place: Node<'t>, has_tools: bool) -> Steps {
        let mut endless = None;
        let mut over_a_list = None;
        let mut current = place.parent();
        while let Some(node) = current {
            self.reader.step(1);
            if is_function(node) {
                break;
            }
            if is_loop(node) {
                match self.judge(node, place) {
                    Steps::NoLoop => {
                        if node.kind() == "while_statement" || has_no_condition(node) {
                            endless = endless.or(Some(node));
                        }
                    }
                    steps @ Steps::Limited { .. } if self.is_over_a_list(node) => {
                        over_a_list = over_a_list.or(Some(steps));
                    }
                    steps => return steps,
                }
            }
            current = node.parent();
        }
        if let Some(steps) = over_a_list {
            return steps;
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

    /// Whether a loop runs once for each part of a list, not a number of times.
    fn is_over_a_list(&self, node: Node<'t>) -> bool {
        node.child_by_field_name("right")
            .map(S::inner)
            .is_some_and(|over| !(S::is_call(over) && self.reader.callee_name(over) == "range"))
    }

    /// What ends `node`, [`Steps::NoLoop`] when it feeds no tool results back.
    fn judge(&self, node: Node<'t>, place: Node<'t>) -> Steps {
        if let Some(known) = self.judged.borrow().get(&node.id()) {
            return known.clone();
        }
        let steps = self.read_loop(node, place);
        self.judged.borrow_mut().insert(node.id(), steps.clone());
        steps
    }

    fn read_loop(&self, node: Node<'t>, place: Node<'t>) -> Steps {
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
        let conversation = self.conversation(node, place);
        let ways_out = self.ways_out(node, &nodes);
        for way in &ways_out {
            if let Some(at) = self.counts(*way, &counters, &conversation) {
                return limited(at);
            }
        }
        // What the calls in the loop are given may end it too.
        let calls: Vec<Node<'t>> = self.calls_in(node);
        if calls.iter().any(|c| {
            self.without_tools.contains(&c.id()) || self.hangs_on_a_count(*c, node, &counters)
        }) {
            return open(WHY_OPTIONS);
        }
        let answer = self.answer_names(node, place, &calls, &nodes);
        if conversation
            .iter()
            .any(|name| !answer.contains(name) && self.is_declared_in(name, node))
        {
            return open(WHY_NEW_WORK);
        }
        for way in &ways_out {
            if !self.asks_the_answer_only(*way, &answer) || self.asks_the_usage(*way) {
                return open(WHY_EXIT);
            }
        }
        if nodes.iter().any(|n| self.ends_on_an_error(*n)) {
            return open(WHY_EXIT);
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
            // The function that is called waits, not the object it is called on: `input(..)` asks
            // a person, `input.push(..)` grows a list.
            // The helper that holds the model call waits for the model, whatever its name.
            let asks_the_model = S::callee(place).is_some_and(|c| {
                descendants(c)
                    .into_iter()
                    .any(|x| self.reader.text(x) == name)
            });
            if asks_the_model {
                continue;
            }
            if self.is_called(*n) && words.iter().any(|w| WAITING_WORDS.contains(&w.as_str())) {
                return open(WHY_WAITING);
            }
        }
        Steps::Unlimited { starts }
    }

    /// Whether `name` is the function of a call: `f` of `f(..)` and of `x.f(..)`.
    fn is_called(&self, name: Node<'t>) -> bool {
        if S::call_of(name).is_some() {
            return true;
        }
        name.parent()
            .filter(|p| {
                p.child_by_field_name("property")
                    .or_else(|| p.child_by_field_name("attribute"))
                    .is_some_and(|last| last.id() == name.id())
            })
            .is_some_and(|member| S::call_of(member).is_some())
    }

    /// The model calls inside a loop.
    fn calls_in(&self, node: Node<'t>) -> Vec<Node<'t>> {
        descendants(node)
            .into_iter()
            .filter(|n| {
                self.reader.step(1);
                self.model_calls.contains(&n.id())
            })
            .collect()
    }

    /// The names of the list a place sends to the model: the value of `messages`, `input` or
    /// `contents`, or the arguments of the helper that holds the call.
    fn conversation(&self, node: Node<'t>, place: Node<'t>) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let holder = if self.model_calls.contains(&place.id()) {
            descendants(place)
                .into_iter()
                .filter(|n| {
                    self.reader.step(1);
                    matches!(
                        n.kind(),
                        "pair" | "keyword_argument" | "shorthand_property_identifier"
                    )
                })
                .filter_map(|n| {
                    if n.kind() == "shorthand_property_identifier" {
                        return CONVERSATION_KEYS
                            .contains(&self.reader.text(n))
                            .then_some(n);
                    }
                    let key = n
                        .child_by_field_name("key")
                        .or_else(|| n.child_by_field_name("name"))?;
                    let key = self
                        .reader
                        .text(key)
                        .trim_matches(|c| matches!(c, '"' | '\''));
                    CONVERSATION_KEYS
                        .contains(&key)
                        .then(|| n.child_by_field_name("value"))
                        .flatten()
                })
                .collect()
        } else {
            place
                .child_by_field_name("arguments")
                .map(named_children)
                .unwrap_or_default()
        };
        let _ = node;
        for value in holder {
            // The list itself, or a list built from it (`[system, ...messages]`).
            for n in descendants(value) {
                self.reader.step(1);
                if S::is_identifier(n) && !self.is_called(n) {
                    out.insert(self.reader.text(n).to_string());
                }
            }
        }
        out
    }

    /// The questions that decide whether the loop goes on: its own condition, and those of each
    /// `if` or `switch` in it that leaves it or goes on to the next round.
    fn ways_out(&self, node: Node<'t>, nodes: &[Node<'t>]) -> Vec<Node<'t>> {
        let mut out: Vec<Node<'t>> = node
            .child_by_field_name("condition")
            .filter(|c| c.kind() != "empty_statement")
            .into_iter()
            .collect();
        for n in nodes {
            let asked = match n.kind() {
                "if_statement" | "elif_clause" => n.child_by_field_name("condition"),
                "switch_statement" => n.child_by_field_name("value"),
                "match_statement" => n.child_by_field_name("subject"),
                _ => None,
            };
            if asked.is_some() && self.moves_on(*n, node) {
                out.extend(asked);
            }
        }
        out
    }

    /// Whether something under `part` leaves `node` or starts its next round. A `break` of a loop
    /// or a `switch` inside it is theirs.
    fn moves_on(&self, part: Node<'t>, node: Node<'t>) -> bool {
        own_nodes(part).into_iter().any(|n| {
            self.reader.step(1);
            match n.kind() {
                "return_statement" | "throw_statement" | "raise_statement" => true,
                "break_statement" | "continue_statement" => {
                    let mut current = n.parent();
                    while let Some(p) = current {
                        if p.id() == node.id() {
                            return true;
                        }
                        let own = is_loop(p)
                            || (p.kind() == "switch_statement" && n.kind() == "break_statement");
                        if own {
                            return false;
                        }
                        current = p.parent();
                    }
                    false
                }
                _ => false,
            }
        })
    }

    /// The place in a way out that limits the rounds: a counter compared or counted down, or the
    /// length of the conversation compared.
    fn counts(
        &self,
        way: Node<'t>,
        counters: &BTreeSet<String>,
        conversation: &BTreeSet<String>,
    ) -> Option<Node<'t>> {
        let whole = S::inner(way);
        // `while (left--)` and Python's `while left:`.
        let counted_down = whole.kind() == "update_expression"
            || (S::is_identifier(whole) && counters.contains(&self.reader.compact(whole)));
        if counted_down {
            return Some(whole);
        }
        descendants(way).into_iter().find(|n| {
            self.reader.step(1);
            let Some((left, right, orders)) = self.comparison(*n) else {
                return false;
            };
            let sides = [S::inner(left), S::inner(right)];
            let is_counter = |n: Node<'t>| {
                n.kind() == "update_expression" || counters.contains(&self.reader.compact(n))
            };
            let is_text = |n: Node<'t>| matches!(n.kind(), "string" | "template_string");
            let counted = sides.iter().any(|s| is_counter(*s));
            if counted && (orders || !sides.iter().any(|s| is_text(*s))) {
                return true;
            }
            if !orders
                || sides
                    .iter()
                    .any(|s| matches!(self.reader.text(*s), "0" | "1"))
            {
                return false;
            }
            sides.iter().any(|s| {
                let of = match S::member_parts(*s, self.reader.source) {
                    Some((object, "length")) => Some(S::inner(object)),
                    _ if S::is_call(*s) && self.reader.callee_name(*s) == "len" => {
                        match self.reader.positional(*s, 0) {
                            Shown::Value(list) => Some(S::inner(list)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                of.is_some_and(|list| {
                    S::is_identifier(list) && conversation.contains(self.reader.text(list))
                })
            })
        })
    }

    /// Whether the options of a call in the loop hang on a count (`tool_choice: last ? "none" :
    /// "auto"` with `last = n >= 6`).
    fn hangs_on_a_count(
        &self,
        call: Node<'t>,
        node: Node<'t>,
        counters: &BTreeSet<String>,
    ) -> bool {
        descendants(call).into_iter().any(|n| {
            self.reader.step(1);
            if !S::is_identifier(n) {
                return false;
            }
            let name = self.reader.text(n);
            if counters.contains(name) {
                return true;
            }
            self.values_in(name, node).into_iter().any(|value| {
                descendants(value)
                    .into_iter()
                    .any(|v| S::is_identifier(v) && counters.contains(self.reader.text(v)))
            })
        })
    }

    /// The values the loop gives `name`.
    fn values_in(&self, name: &str, node: Node<'t>) -> Vec<Node<'t>> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter(|i| {
                self.reader.step(1);
                node.byte_range()
                    .contains(&self.reader.names.decl(**i).at.start_byte())
            })
            .filter_map(|i| match self.reader.names.decl(*i).bound {
                Bound::Value(v) => Some(v),
                _ => None,
            })
            .collect()
    }

    fn is_declared_in(&self, name: &str, node: Node<'t>) -> bool {
        self.by_name.get(name).into_iter().flatten().any(|i| {
            let decl = self.reader.names.decl(*i);
            node.byte_range().contains(&decl.at.start_byte()) && is_declaration(decl.at)
        })
    }

    /// The names that hold the model's answer, or something made of nothing but it: the result of
    /// the call, what is read out of it, text collected from it and a flag set from it.
    fn answer_names(
        &self,
        node: Node<'t>,
        place: Node<'t>,
        calls: &[Node<'t>],
        nodes: &[Node<'t>],
    ) -> BTreeSet<String> {
        let sources: Vec<usize> = calls.iter().map(|c| c.id()).chain([place.id()]).collect();
        // Every name the loop writes, with what it writes: `None` where the value is not one the
        // code shows as a whole.
        let mut writes: BTreeMap<String, Vec<Option<Node<'t>>>> = BTreeMap::new();
        for n in descendants(node) {
            self.reader.step(1);
            let (target, value) = match n.kind() {
                "variable_declarator" => (
                    n.child_by_field_name("name"),
                    n.child_by_field_name("value"),
                ),
                "assignment_expression"
                | "augmented_assignment_expression"
                | "assignment"
                | "augmented_assignment" => (
                    n.child_by_field_name("left"),
                    n.child_by_field_name("right"),
                ),
                "for_in_statement" | "for_statement" | "for_in_clause" => (
                    n.child_by_field_name("left"),
                    n.child_by_field_name("right"),
                ),
                "named_expression" => (
                    n.child_by_field_name("name"),
                    n.child_by_field_name("value"),
                ),
                _ => continue,
            };
            let Some(target) = target else { continue };
            for name in descendants(target) {
                let plain = matches!(
                    name.kind(),
                    "identifier" | "shorthand_property_identifier_pattern"
                );
                if plain {
                    writes
                        .entry(self.reader.text(name).to_string())
                        .or_default()
                        .push(value);
                }
            }
        }
        let _ = nodes;
        let mut answer = BTreeSet::new();
        // A name built from another needs a round of its own. The rest stay unknown, which leaves
        // the loop not determined.
        for _ in 0..MAX_ROUNDS {
            let before = answer.len();
            for (name, values) in &writes {
                if answer.contains(name) {
                    continue;
                }
                let from_the_answer = values.iter().all(|value| {
                    value.is_some_and(|v| {
                        let whole = S::inner(v);
                        if sources.contains(&whole.id()) || self.leads_to(whole, &sources) {
                            return true;
                        }
                        is_plain_value(whole) && self.is_under_the_answer(v, node, &answer)
                            || (!is_plain_value(whole)
                                && self.asks_the_answer_only(v, &{
                                    // `text += delta` reads its own name.
                                    let mut with_itself = answer.clone();
                                    with_itself.insert(name.clone());
                                    with_itself
                                })
                                && !self.is_a_count(v))
                    })
                });
                if from_the_answer {
                    answer.insert(name.clone());
                }
            }
            if answer.len() == before {
                break;
            }
        }
        answer
    }

    /// Whether the value is what a call to the model gives, through `.then(..)`, `.json()` and the
    /// like: the call is at the start of the chain.
    fn leads_to(&self, value: Node<'t>, sources: &[usize]) -> bool {
        let mut current = value;
        for _ in 0..12 {
            self.reader.step(1);
            if sources.contains(&current.id()) {
                return true;
            }
            let next = if S::is_call(current) {
                S::callee(current).map(S::inner)
            } else {
                S::member_parts(current, self.reader.source).map(|(object, _)| S::inner(object))
            };
            match next {
                Some(node) => current = node,
                None => return false,
            }
        }
        false
    }

    /// `n = n + 1`: a count, not the answer.
    fn is_a_count(&self, value: Node<'t>) -> bool {
        descendants(value)
            .into_iter()
            .any(|n| matches!(n.kind(), "number" | "integer" | "float"))
            && matches!(
                S::inner(value).kind(),
                "binary_expression" | "binary_operator" | "number" | "integer" | "float"
            )
    }

    /// Whether every `if` between a plain value (`done = true`) and the loop asks about the answer
    /// only.
    fn is_under_the_answer(
        &self,
        value: Node<'t>,
        node: Node<'t>,
        answer: &BTreeSet<String>,
    ) -> bool {
        let mut under = false;
        let mut current = value.parent();
        while let Some(n) = current {
            if n.id() == node.id() {
                break;
            }
            if matches!(n.kind(), "if_statement" | "elif_clause") {
                match n.child_by_field_name("condition") {
                    Some(c) if self.asks_the_answer_only(c, answer) => under = true,
                    _ => return false,
                }
            }
            current = n.parent();
        }
        under
    }

    /// Whether an expression asks about the model's answer and nothing else: every name in it holds
    /// the answer, is made inside the expression itself, or is a plain function or a word the code
    /// spells out.
    fn asks_the_answer_only(&self, asked: Node<'t>, answer: &BTreeSet<String>) -> bool {
        descendants(asked).into_iter().all(|n| {
            self.reader.step(1);
            if n.kind() == "this" {
                return false;
            }
            if !S::is_identifier(n) || self.is_attribute_name(n) {
                return true;
            }
            let name = self.reader.text(n);
            answer.contains(name)
                || PLAIN_FUNCTIONS.contains(&name)
                || self.is_made_in(name, asked)
                || self.is_a_word(n)
        })
    }

    /// A name declared inside `part`: the parameter of a small function, or the variable of a
    /// comprehension.
    fn is_made_in(&self, name: &str, part: Node<'t>) -> bool {
        self.by_name.get(name).into_iter().flatten().any(|i| {
            part.byte_range()
                .contains(&self.reader.names.decl(*i).at.start_byte())
        })
    }

    /// A name for a text the code spells out (`const DONE = "stop"`).
    fn is_a_word(&self, name: Node<'t>) -> bool {
        match self
            .reader
            .names
            .resolve(self.reader.text(name), name.start_byte())
        {
            Resolved::One(i) => match &self.reader.names.decl(i).bound {
                Bound::Value(v) => S::string(*v, self.reader.source).is_some(),
                _ => false,
            },
            _ => false,
        }
    }

    /// Python: the `attr` of `x.attr` and the name of a keyword are identifiers too.
    fn is_attribute_name(&self, node: Node<'t>) -> bool {
        node.parent().is_some_and(|p| {
            let field = match p.kind() {
                "attribute" => "attribute",
                "keyword_argument" => "name",
                _ => return false,
            };
            p.child_by_field_name(field)
                .is_some_and(|a| a.id() == node.id())
        })
    }

    fn asks_the_usage(&self, asked: Node<'t>) -> bool {
        descendants(asked).into_iter().any(|n| {
            matches!(
                n.kind(),
                "identifier" | "property_identifier" | "shorthand_property_identifier"
            ) && words(self.reader.text(n))
                .iter()
                .any(|w| USAGE_WORDS.contains(&w.as_str()))
        })
    }

    /// An error that ends the loop with a `return` or a `break`: what fails is not shown. Throwing
    /// it on is what happens with no `catch` too.
    fn ends_on_an_error(&self, node: Node<'t>) -> bool {
        matches!(node.kind(), "catch_clause" | "except_clause")
            && own_nodes(node)
                .into_iter()
                .any(|n| matches!(n.kind(), "return_statement" | "break_statement"))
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

    /// The names the loop counts with, each changed by a number: `i++`, `n += 1`, `n = n + 1`.
    /// Text that grows (`text += delta`) is no count.
    fn counters(&self, nodes: &[Node<'t>]) -> BTreeSet<String> {
        let is_number = |n: Node<'t>| matches!(S::inner(n).kind(), "number" | "integer" | "float");
        let mut out = BTreeSet::new();
        for n in nodes {
            let left = n.child_by_field_name("left");
            let right = n.child_by_field_name("right");
            let target = match n.kind() {
                "update_expression" => n.child_by_field_name("argument"),
                "augmented_assignment_expression" | "augmented_assignment" => {
                    left.filter(|_| right.is_some_and(is_number))
                }
                "assignment_expression" | "assignment" => {
                    let grows = left.zip(right).is_some_and(|(l, r)| {
                        let sum = S::inner(r);
                        let name = self.reader.compact(l);
                        matches!(sum.kind(), "binary_expression" | "binary_operator")
                            && ["left", "right"]
                                .iter()
                                .any(|f| sum.child_by_field_name(f).is_some_and(is_number))
                            && descendants(sum)
                                .into_iter()
                                .any(|x| self.reader.compact(x) == name)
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

/// A value the code spells out: `true`, `None`, a text, a number.
fn is_plain_value(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "true"
            | "false"
            | "null"
            | "undefined"
            | "none"
            | "string"
            | "number"
            | "integer"
            | "float"
    )
}

/// Whether a name is declared here rather than given a new value: in Python both look alike, so
/// there every write counts as one.
fn is_declaration(at: Node<'_>) -> bool {
    at.parent()
        .is_none_or(|p| p.kind() != "assignment_expression")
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

/// The name of the function around a call, and whether it is a method of a class.
pub(crate) struct Function {
    pub(crate) name: String,
    pub(crate) is_method: bool,
}

/// The function a call is in, when it has a name another file can call it by.
pub(crate) fn function_name<S: Syntax>(call: Node<'_>, source: &str) -> Option<Function> {
    let mut function = enclosing_function(call)?;
    // A small function handed to another call belongs to the function around it.
    loop {
        let parent = function.parent()?;
        if let Some(name) = function.child_by_field_name("name") {
            let mut class = function.parent();
            while let Some(n) = class {
                if matches!(n.kind(), "class_body" | "class_definition") {
                    break;
                }
                if is_function(n) {
                    return None;
                }
                class = n.parent();
            }
            return Some(Function {
                name: source.get(name.byte_range())?.to_string(),
                is_method: class.is_some(),
            });
        }
        if parent.kind() == "variable_declarator" {
            let name = parent.child_by_field_name("name")?;
            return Some(Function {
                name: source.get(name.byte_range())?.to_string(),
                is_method: false,
            });
        }
        function = enclosing_function(function)?;
    }
}

/// Whether a file holds a mark of a tool result.
pub(crate) fn may_feed_results(source: &str) -> bool {
    RESULT_MARKS
        .iter()
        .filter(|m| **m != "tool")
        .any(|m| source.contains(m))
        || source.contains("\"tool\"")
        || source.contains("'tool'")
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
