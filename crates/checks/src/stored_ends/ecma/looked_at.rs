//! What the code looks at inside a value that it gets back from a store.

use std::collections::BTreeSet;

use super::inside::{field, Values, MAX_CALLERS, MAX_DEPTH};
use crate::client_server::app::flow::{uses, Act, Found, Reach, Start, ANY};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};
use crate::client_server::text::{plain, Piece, Reader};
use crate::client_server::Place;
use crate::stored_ends::form::{way_to, Field, Inside, ITEM};
use crate::tool_ends::fields_of_schema;

const REACH: Reach = Reach {
    everywhere: false,
    copies: true,
    steps: 2_000,
};

/// Members that every value has. They are no fields.
const OF_EVERY_VALUE: &[&str] = &["length", "constructor", "hasOwnProperty", "toString"];
/// Methods of a list that hand each item to a function.
const EACH: &[&str] = &[
    "map",
    "forEach",
    "filter",
    "find",
    "some",
    "every",
    "flatMap",
    "findIndex",
    "findLast",
];
/// Methods that give a list with the same items.
const SAME_ITEMS: &[&str] = &[
    "filter",
    "slice",
    "concat",
    "sort",
    "toSorted",
    "reverse",
    "toReversed",
];

/// What a read gives: what is looked at inside, and whether the value goes on into another key.
pub(super) struct Got {
    pub(super) inside: Inside,
    pub(super) moves: bool,
    /// Where the code of this key gets the value, or where it gives what is written.
    pub(super) at: At,
}

/// How the value is held where it is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The text that was stored.
    Text,
    /// What `JSON.parse` made of it.
    Parsed,
}

impl<'s> Values<'_, '_, 's> {
    /// What the code looks at inside the value that the call at `get` gives. `calls` are the
    /// calls that gave the key, the innermost one first: only the last of them stands for this
    /// key alone.
    pub(super) fn read(&self, get: At, calls: &[At]) -> Got {
        let mut got = Got {
            inside: Inside::default(),
            moves: false,
            at: get,
        };
        let mut at = get;
        let mut form = Form::Text;
        for call in calls {
            match self.handed_back(at, form, *call, MAX_DEPTH) {
                Some(as_what) => form = as_what,
                // The value stays in this function, or parts of it go to its caller.
                None => break,
            }
            at = *call;
        }
        got.at = at;
        self.look(Start::Made(at), at, form, "", MAX_DEPTH, &mut got);
        got
    }

    /// How the function that `call` runs gives back the value at `at`.
    fn handed_back(&self, at: At, form: Form, call: At, left: usize) -> Option<Form> {
        let left = self.step(left)?;
        let returns = self.program.returns(self.program.callee(call)?);
        let walked = uses(self.program, &[Start::Made(at)], REACH);
        let mut whole = (walked.places.iter())
            .filter(|(_, path)| is_whole(form, path))
            .map(|(at, _)| *at);
        let parsed = whole.clone().filter_map(|at| self.parsed(at, form));
        let parsed: Vec<At> = parsed.collect();
        for at in parsed {
            if let Some(form) = self.handed_back(at, Form::Parsed, call, left) {
                return Some(form);
            }
        }
        whole
            .any(|at| returns.iter().any(|given| self.is_same(at, *given)))
            .then_some(form)
    }

    fn is_same(&self, at: At, given: At) -> bool {
        let bare = |at: At| self.module(at).map(|m| m.bare(at.node));
        at.file == given.file && (at.node == given.node || bare(at) == bare(given))
    }

    /// The call that parses the text at `at`.
    fn parsed(&self, at: At, form: Form) -> Option<At> {
        let call = self.given_to(at).filter(|_| form == Form::Text)?;
        (self.called(call) == "JSON.parse").then_some(call)
    }

    /// Follow a value to every place that looks at it. `home` is where it comes from, and `way`
    /// leads to it inside the stored one.
    fn look(&self, start: Start<'s>, home: At, form: Form, way: &str, left: usize, got: &mut Got) {
        let Some(left) = self.step(left) else {
            got.inside.open.insert(way.to_string());
            return;
        };
        let walked = uses(self.program, &[start], REACH);
        self.places(&walked, home, form, way, left, got);
        if form == Form::Text {
            return;
        }
        let mut is_filled = false;
        for one in &walked.uses {
            match one.act {
                Act::Leaves(call) => {
                    let schema = call.filter(|_| one.path.is_empty());
                    if schema.is_some_and(|call| self.checked(call, way, left, got)) {
                        continue;
                    }
                    got.inside.open.insert(way_of(way, &one.path).0);
                }
                Act::Called(call) => self.method(call, &one.path, way, left, got),
                Act::Written(_) => match one.path.as_slice() {
                    [ANY] => is_filled = true,
                    [name] => {
                        let known = got.inside.fields.entry(way_to(way, name));
                        let known = known.or_insert_with(|| field(Place::of(self.program, home)));
                        known.is_set = true;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        // `{ ...DEFAULTS, ...saved }` has what the defaults have.
        if is_filled {
            got.inside
                .fields
                .values_mut()
                .for_each(|one| one.copes = true);
        }
    }

    fn places(
        &self,
        walked: &Found<'s>,
        home: At,
        form: Form,
        way: &str,
        left: usize,
        got: &mut Got,
    ) {
        let called: BTreeSet<&[&str]> = walked
            .uses
            .iter()
            .filter(|one| matches!(one.act, Act::Called(_)))
            .map(|one| one.path.as_slice())
            .collect();
        // In the order of the code: the first place that reads a field is named.
        let mut places: Vec<(At, &[&str])> = walked
            .places
            .iter()
            .map(|(at, path)| (*at, path.as_slice()))
            .collect();
        places.sort_unstable();
        self.given_back(&places, home, form, way, left, got);
        for (place, path) in places {
            if is_whole(form, path) {
                if let Some(call) = self.parsed(place, form) {
                    self.look(Start::Made(call), call, Form::Parsed, way, left, got);
                } else if form == Form::Text {
                    self.compared(place, &mut got.inside);
                }
                if let Some(call) = self.given_to_a_store(place) {
                    got.moves |= call;
                }
            }
            if form == Form::Text {
                continue;
            }
            if let Some(call) = self.given_to(place) {
                // The whole of it goes on as a text.
                if self.called(call) == "JSON.stringify" {
                    got.inside.open.insert(way_of(way, path).0);
                }
            }
            let is_field = path
                .last()
                .is_some_and(|name| *name != ITEM && !OF_EVERY_VALUE.contains(name));
            if !is_field || called.contains(path) {
                continue;
            }
            let (to, is_known) = way_of(way, path);
            if !is_known {
                got.inside.open.insert(to);
                continue;
            }
            let found = self.field_at(place);
            let known = got.inside.fields.entry(to).or_insert_with(|| found.clone());
            known.copes |= found.copes;
            known.beside.extend(found.beside);
        }
    }

    /// The function around gives the value back: each of its callers looks at it.
    fn given_back(
        &self,
        places: &[(At, &[&'s str])],
        home: At,
        form: Form,
        way: &str,
        left: usize,
        got: &mut Got,
    ) {
        let Some(module) = self.module(home) else {
            return;
        };
        let Some(node) = module.function_of(home.node) else {
            return;
        };
        let function = At { node, ..home };
        let returns = self.program.returns(function);
        let given = places
            .iter()
            .filter(|(at, _)| returns.iter().any(|given| self.is_same(*at, *given)));
        let ways: BTreeSet<&[&str]> = given
            .filter(|(at, _)| self.parsed(*at, form).is_none())
            .map(|(_, path)| *path)
            .collect();
        if ways.is_empty() {
            return;
        }
        let state = self.state_from(function);
        // Of several callers the one that gave the key gets this value.
        let of_key = self
            .calls
            .iter()
            .find(|call| self.program.callee(**call) == Some(function));
        let callers = of_key.map_or_else(|| self.callers(function), std::slice::from_ref);
        for path in ways {
            let path = if is_whole(form, path) { &[][..] } else { path };
            let (to, is_known) = way_of(way, path);
            if let Some(start) = state.filter(|_| is_known) {
                self.look(start, home, form, &to, left, got);
            } else if !is_known || callers.is_empty() || callers.len() > MAX_CALLERS {
                got.inside.open.insert(to);
            } else {
                for call in callers {
                    self.look(Start::Made(*call), *call, form, &to, left, got);
                }
            }
        }
    }

    /// `const [items] = useState(() => load())`: the name that holds what `function` gives.
    fn state_from(&self, function: At) -> Option<Start<'s>> {
        let call = self.given_to(function)?;
        let module = self.module(call)?;
        let tree = &module.tree;
        match self.called(call).trim_start_matches("React.") {
            "useMemo" => Some(Start::Made(call)),
            "useState" => {
                let pattern = tree.child(tree.parent(call.node), "name")?;
                let first = tree.children(pattern).next()?;
                let name = module.key_of(tree.text(first), first)?;
                Some(Start::Name(call.file, name))
            }
            _ => None,
        }
    }

    /// A method of the value or of a part of it is called.
    fn method(&self, call: At, path: &[&'s str], way: &str, left: usize, got: &mut Got) {
        let Some((method, list)) = path.split_last() else {
            return;
        };
        let (list, is_known) = way_of(way, list);
        if OF_EVERY_VALUE.contains(method) {
            return;
        }
        let item = way_to(&list, ITEM);
        let mut is_followed = false;
        if is_known && EACH.contains(method) {
            let handler = self
                .arguments(call)
                .first()
                .map(|at| self.program.value(*at));
            if let Some(Value::Code(function)) = handler {
                if is_function(self.program.kind(function)) {
                    is_followed = true;
                    let start = Start::Param(function, 0);
                    self.look(start, function, Form::Parsed, &item, left, got);
                }
            }
        }
        if is_known && SAME_ITEMS.contains(method) {
            is_followed = true;
            self.look(Start::Made(call), call, Form::Parsed, &list, left, got);
        }
        if is_known && matches!(*method, "find" | "findLast" | "at" | "pop" | "shift") {
            is_followed = true;
            self.look(Start::Made(call), call, Form::Parsed, &item, left, got);
        }
        if !is_followed {
            got.inside.open.insert(list);
        }
    }

    /// `Settings.parse(value)`: a schema reads the fields it names, and gives the others up.
    fn checked(&self, call: At, way: &str, left: usize, got: &mut Got) -> bool {
        let Some(module) = self.module(call) else {
            return false;
        };
        let tree = &module.tree;
        let Some(callee) = tree.child(call.node, "function").map(|c| module.bare(c)) else {
            return false;
        };
        let method = tree.child(callee, "property").map_or("", |p| tree.text(p));
        let schema = tree.child(callee, "object");
        let Some(schema) = schema.filter(|_| matches!(method, "parse" | "safeParse")) else {
            return false;
        };
        let schema = At {
            node: schema,
            ..call
        };
        let Some(known) = fields_of_schema(self.program, schema) else {
            return false;
        };
        for (name, is_needed) in known.needed {
            let mut one = field(Place::of(self.program, call));
            // `safeParse` tells the code that the value does not fit.
            one.copes = !is_needed || method == "safeParse";
            got.inside.fields.insert(way_to(way, &name), one);
        }
        if !known.whole {
            got.inside.open.insert(way.to_string());
        }
        // What is done with the result says nothing about other fields.
        let mut more = Got {
            inside: Inside::default(),
            moves: false,
            at: call,
        };
        self.look(Start::Made(call), call, Form::Parsed, way, left, &mut more);
        got.moves |= more.moves;
        true
    }

    /// Whether the value is put into a store again, when it is handed to something.
    fn given_to_a_store(&self, place: At) -> Option<bool> {
        let module = self.module(place)?;
        let tree = &module.tree;
        let mut node = place.node;
        for _ in 0..MAX_DEPTH {
            node = tree.parent(node);
            if tree.kind(node).ends_with("statement") || tree.is(node, "statement_block") {
                return None;
            }
            if tree.is(node, "call_expression") {
                let callee = tree.child(node, "function").map(|c| module.bare(c));
                let method = callee.and_then(|c| tree.child(c, "property"));
                if method.is_some_and(|m| matches!(tree.text(m), "setItem" | "set")) {
                    return Some(true);
                }
            }
        }
        None
    }

    /// `saved === "dark"` and `switch (saved) { case "dark": }`.
    fn compared(&self, place: At, inside: &mut Inside) {
        let Some(module) = self.module(place) else {
            return;
        };
        let tree = &module.tree;
        let up = tree.parent(place.node);
        let mut others = Vec::new();
        match tree.kind(up) {
            "binary_expression" => {
                let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                if matches!(operator, "===" | "==" | "!==" | "!=") {
                    let sides = ["left", "right"].map(|side| tree.child(up, side));
                    others.extend(sides.into_iter().flatten().filter(|n| *n != place.node));
                }
            }
            "parenthesized_expression" if tree.is(tree.parent(up), "switch_statement") => {
                let body = tree.child(tree.parent(up), "body");
                let cases = body.into_iter().flat_map(|body| tree.children(body));
                others.extend(cases.filter_map(|case| tree.child(case, "value")));
            }
            _ => return,
        }
        for node in others {
            for text in Reader::new(self.program).read(At { node, ..place }) {
                match plain(&text) {
                    Some(text) if !text.is_empty() => {
                        inside.texts.insert(text);
                    }
                    // `null` is no text, and compares with a value that is not there.
                    Some(_) => {}
                    None if text == [Piece::Nothing] => {}
                    // It may be compared with any text.
                    None => {
                        inside.open.insert(String::new());
                    }
                }
            }
        }
    }

    /// One read of a field.
    fn field_at(&self, place: At) -> Field {
        let mut found = field(Place::of(self.program, place));
        let Some(module) = self.module(place) else {
            return found;
        };
        let tree = &module.tree;
        super::versions::find(tree, place.node, &mut found);
        let mut node = place.node;
        // Whether what is looked at now says only if the field is there.
        let mut is_asked = false;
        for _ in 0..MAX_DEPTH {
            let up = tree.parent(node);
            let is = |field: &str| tree.child(up, field) == Some(node);
            match tree.kind(up) {
                "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression" => {}
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    match operator {
                        "??" | "||" | "&&" => {
                            found.copes = true;
                            if !is_asked {
                                found.beside.extend(names_in(module, up));
                            }
                        }
                        "===" | "==" | "!==" | "!=" => {
                            found.copes = true;
                            let sides = ["left", "right"].map(|side| tree.child(up, side));
                            let mut others = sides.into_iter().flatten().filter(|n| *n != node);
                            // `saved.owner !== me`: without the field the answer is always one.
                            found.is_matched |= !is_asked
                                && others.any(|other| {
                                    let kind = tree.kind(module.bare(other));
                                    let is_name =
                                        matches!(kind, "identifier" | "member_expression");
                                    is_name && tree.text(other) != "undefined"
                                });
                            is_asked = true;
                        }
                        _ => return found,
                    }
                }
                "ternary_expression" => {
                    found.copes |= is("condition");
                    if !is_asked {
                        found.beside.extend(names_in(module, up));
                    }
                }
                "member_expression" | "subscript_expression" => {
                    found.copes |= tree.child(up, "optional_chain").is_some()
                        || tree.child_of_kind(up, "optional_chain").is_some();
                    return found;
                }
                // `if (Array.isArray(saved.order))`.
                "arguments" => is_asked = true,
                "call_expression" if is_asked => {}
                "unary_expression" => {
                    let asks = ["!", "typeof"].iter().any(|o| tree.text(up).starts_with(o));
                    if !asks {
                        return found;
                    }
                    found.copes = true;
                    is_asked = true;
                }
                "if_statement"
                | "while_statement"
                | "object_assignment_pattern"
                | "assignment_pattern" => {
                    found.copes = true;
                    return found;
                }
                _ => return found,
            }
            node = up;
        }
        found
    }
}

/// A cookie of a request holds its text under `value`.
fn is_whole(form: Form, path: &[&str]) -> bool {
    path.is_empty() || (form == Form::Text && path == ["value"])
}

/// The way that `path` leads from `way`. False when a part is known only while the app runs: then
/// it is the way to what has it.
fn way_of(way: &str, path: &[&str]) -> (String, bool) {
    let mut to = way.to_string();
    for key in path {
        if *key == ANY || (*key != ITEM && key.contains(['.', '[', '('])) {
            return (to, false);
        }
        to = way_to(&to, key);
    }
    (to, true)
}

/// The names of the members in an expression.
fn names_in(module: &Module<'_>, node: NodeId) -> BTreeSet<String> {
    let tree = &module.tree;
    let names = tree
        .subtree(node)
        .filter(|n| tree.is(*n, "property_identifier"));
    names.map(|n| tree.text(n).to_string()).collect()
}
