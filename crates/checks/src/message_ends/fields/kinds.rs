//! What a receiver takes out of a message that says itself what it is: `{ type: "paid", ... }`.
//! Which names it tells apart, and which fields it reads for each of them.

use std::collections::{BTreeMap, BTreeSet};

use super::rows::EACH;
use super::taken::{Condition, Look, Way, Wire};
use super::{Need, Path, Read, Taken, When};
use crate::client_server::syntax::At;
use crate::message_ends::code::{Code, Written};
use crate::message_ends::pattern::{Pattern, Piece};

/// The fields that hold the name of a message.
pub(in crate::message_ends) const KEYS: &[&str] = &[
    "type",
    "event",
    "action",
    "op",
    "kind",
    "cmd",
    "command",
    "method",
    "topic",
    "t",
    "messageType",
    "message_type",
    "msgType",
    "msg_type",
    "eventType",
    "event_type",
    "msg",
    "name",
];

/// What a receiver makes of messages.
pub(in crate::message_ends) struct Kinds {
    /// The field with the name, when the receiver tells names apart.
    pub(in crate::message_ends) key: Option<String>,
    pub(in crate::message_ends) all: Vec<Kind>,
    pub(in crate::message_ends) others: Others,
    /// What it takes of every message, when it tells no names apart.
    pub(in crate::message_ends) of_every: Option<Taken>,
}

/// One name it knows.
pub(in crate::message_ends) struct Kind {
    pub(in crate::message_ends) name: Written,
    pub(in crate::message_ends) at: At,
    /// Names with the same one are handled by the same code.
    pub(in crate::message_ends) handler: String,
    pub(in crate::message_ends) taken: Taken,
    /// Whether something is wrong when nobody sends it. Not for the name of all others.
    pub(in crate::message_ends) needs_a_sender: bool,
}

/// What it does with a name that it doesn't mention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::message_ends) enum Others {
    Nothing,
    NotKnown,
    Every,
}

/// The parts of a message that often hold another one: `{ id, data: { type: "paid" } }`.
pub(in crate::message_ends) const HOLDERS: &[&str] = &[
    "data", "payload", "body", "detail", "message", "event", "msg", "content",
];

/// `type`, or `data.type`.
pub(in crate::message_ends) fn key_of(path: &Path) -> Option<String> {
    let is_key = match path.fields.as_slice() {
        [only] => only != EACH,
        [outer, inner] => outer != EACH && KEYS.contains(&inner.as_str()),
        _ => false,
    };
    (is_key && path.value == 0).then(|| path.fields.join("."))
}

/// `data` of `data.type`: it is read on the way to the name.
pub(in crate::message_ends) fn is_on_the_way(path: &Path, key: &str) -> bool {
    is_at(path, key) || key.starts_with(&format!("{}.", path.fields.join(".")))
}

pub(in crate::message_ends) fn is_at(path: &Path, key: &str) -> bool {
    path.fields.join(".") == key
}

/// One comparison with the name: the field, the expression of the names, and the code it leads to.
struct Test {
    at: At,
    /// The names, when they are no expression: the key of a table.
    key: Option<String>,
    /// Whether each name that begins like it is meant: `type.startsWith("order.")`.
    is_start: bool,
    leads_to: At,
    /// Whether it is no name of a message: `*` of `handlers.get("*")`.
    is_fixed: bool,
}

/// What `handler` does, that gets the event of a web socket. `None` when the code doesn't show
/// that it reads the message.
pub(in crate::message_ends) fn kinds(
    code: &Code<'_, '_>,
    handler: At,
    wire: Wire,
) -> Option<Kinds> {
    let mut look = Look::new(code);
    if !look.follow_wire(handler, wire) {
        return None;
    }
    told_apart(&look, false)
}

/// The same for a function whose first value is the message, or the text of it.
pub(in crate::message_ends) fn kinds_of_value(code: &Code<'_, '_>, function: At) -> Vec<Kinds> {
    let mut as_object = Look::new(code);
    let mut as_text = Look::new(code);
    if !as_object.follow_value(function) {
        return Vec::new();
    }
    as_text.follow_wire(
        function,
        Wire {
            text: Vec::new(),
            at: 0,
        },
    );
    let mut found: Vec<Kinds> = Vec::new();
    for look in [&as_object, &as_text] {
        let all = [false, true].map(|inner| told_apart(look, inner));
        found.extend(all.into_iter().flatten().filter(|one| one.key.is_some()));
    }
    if found.is_empty() {
        found.extend(told_apart(&as_object, false));
    }
    found
}

/// What a function takes of its first value when the field `key` of it is `name`.
pub(in crate::message_ends) fn taken_as(
    code: &Code<'_, '_>,
    function: At,
    (key, name): (&str, &str),
) -> Option<Taken> {
    let mut look = Look::new(code);
    look.follow_value(function)
        .then(|| look.taken_of(key, name))
}

/// The names it tells apart by a field of the message, or by one of an `inner` object.
fn told_apart(look: &Look<'_, '_, '_>, inner: bool) -> Option<Kinds> {
    let code = look.code;
    if !look.parts.values().any(|path| path.value == 0) {
        return None;
    }
    let mut tests = look.tests();
    tests.retain(|key, _| key.contains('.') == inner);
    let best = tests.iter().max_by_key(|(key, tests)| {
        let last = key.rsplit('.').next().unwrap_or(key);
        let known = KEYS.iter().position(|k| *k == last);
        (
            known.is_some(),
            tests.len(),
            known.map(|at| KEYS.len() - at),
        )
    });
    let key = best
        .filter(|(key, tests)| inner || KEYS.contains(&key.as_str()) || tests.len() > 1)
        .map(|(key, _)| key.clone());
    let Some(key) = key else {
        let others = look.others("");
        return Some(Kinds {
            key: None,
            all: Vec::new(),
            others,
            of_every: Some(look.taken_of("", "")),
        });
    };
    let mut others = look.others(&key);
    let mut all: Vec<Kind> = Vec::new();
    for test in tests.remove(&key).unwrap_or_default() {
        let names = match &test.key {
            Some(key) => vec![Written {
                from: vec![test.at],
                ..Written::of(Pattern::text(key))
            }],
            None => code.names(test.at),
        };
        for mut name in names {
            let Some(text) = name.pattern.plain().map(ToString::to_string) else {
                others = others.max(Others::NotKnown);
                continue;
            };
            if test.is_start {
                name.pattern = Pattern::new([Piece::Text(text.clone()), Piece::Any]);
            }
            if all.iter().any(|k| k.name.pattern == name.pattern) {
                code.mark_read(std::slice::from_ref(&name));
                continue;
            }
            all.push(Kind {
                name,
                at: test.at,
                handler: look.start_of(test.leads_to),
                taken: look.taken_of(&key, &text),
                needs_a_sender: !test.is_fixed
                    && !look.beside.contains(&text)
                    && !look.is_given_here(&key, &text),
            });
        }
    }
    Some(Kinds {
        key: Some(key),
        all,
        others,
        of_every: None,
    })
}

impl Look<'_, '_, '_> {
    fn start_of(&self, at: At) -> String {
        let module = self.code.program.module(at.file);
        let start = module.map_or(0, |m| m.tree.span(at.node).0);
        format!("{}:{start}", self.code.program.path(at.file))
    }

    /// The comparisons with a field of the message, by the field.
    fn tests(&self) -> BTreeMap<String, Vec<Test>> {
        let mut found: BTreeMap<String, Vec<Test>> = BTreeMap::new();
        let mut parts: Vec<(&At, &Path)> = self.parts.iter().collect();
        parts.sort();
        for (at, path) in parts {
            let Some(key) = key_of(path) else {
                continue;
            };
            let Some(module) = self.code.program.module(at.file) else {
                continue;
            };
            let tree = &module.tree;
            let here = |node| At {
                file: at.file,
                node,
            };
            let up = tree.parent(at.node);
            if let Some(asked) = self.asked.get(at) {
                let fixed = self.fixed_in(asked.table);
                let tests = asked.all.iter().map(|(at, name, leads_to)| Test {
                    at: *at,
                    key: Some(name.clone()),
                    is_start: false,
                    leads_to: *leads_to,
                    is_fixed: fixed.contains(name),
                });
                found.entry(key.clone()).or_default().extend(tests);
                continue;
            }
            let mut add = |names: At, leads_to: At| {
                let kind = self.code.program.kind(names);
                if !matches!(kind, "null" | "undefined" | "true" | "false" | "number") {
                    let all = found.entry(key.clone()).or_default();
                    all.push(Test {
                        at: names,
                        key: None,
                        is_start: false,
                        leads_to,
                        is_fixed: false,
                    });
                }
            };
            match tree.kind(up) {
                "binary_expression" => {
                    let operator = tree.child(up, "operator").map_or("", |o| tree.text(o));
                    let (left, right) = (tree.child(up, "left"), tree.child(up, "right"));
                    let other = if left == Some(at.node) { right } else { left };
                    if let ("===" | "==" | "!==" | "!=", Some(other)) = (operator, other) {
                        if tree.text(other) != "undefined" {
                            add(here(module.bare(other)), here(up));
                        }
                    }
                }
                "switch_statement" => {
                    let cases = tree.child(up, "body").into_iter();
                    let cases: Vec<_> = cases.flat_map(|body| tree.children(body)).collect();
                    for (n, case) in cases.iter().enumerate() {
                        let Some(value) = tree.child(*case, "value") else {
                            continue;
                        };
                        // A case without code of its own runs that of the next one.
                        let runs = cases[n..].iter().find(|c| {
                            let mut parts = tree.children(**c);
                            parts.any(|p| Some(p) != tree.child(**c, "value"))
                        });
                        add(here(value), here(*runs.unwrap_or(case)));
                    }
                }
                // `["paid", "sent"].includes(msg.type)`
                "arguments" => {
                    let call = here(tree.parent(up));
                    if let Some((list, "includes" | "has")) = self.code.method(call) {
                        for item in self.listed(list) {
                            add(item, call);
                        }
                    }
                }
                // `msg.type.startsWith("order.")`
                "member_expression" => {
                    let call = here(tree.parent(up));
                    if let Some((_, "startsWith")) = self.code.method(call) {
                        let first = self.code.argument(call, 0);
                        let tests = first.map(|at| Test {
                            at,
                            key: None,
                            is_start: true,
                            leads_to: call,
                            is_fixed: false,
                        });
                        found.entry(key.clone()).or_default().extend(tests);
                    }
                }
                // `handlers[msg.type]`
                "subscript_expression" if tree.child(up, "index") == Some(at.node) => {
                    let table = tree.child(up, "object").map(here);
                    let fixed = table.map(|t| self.fixed_in(t)).unwrap_or_default();
                    let keys = table.into_iter().flat_map(|t| self.keys_of(t));
                    let tests = keys.map(|(at, key, leads_to)| Test {
                        at,
                        is_fixed: fixed.contains(&key),
                        key: Some(key),
                        is_start: false,
                        leads_to,
                    });
                    found.entry(key.clone()).or_default().extend(tests);
                }
                _ => {}
            }
        }
        found
    }

    /// Whether the code gives such a message itself to what gets those of the connection:
    /// `dispatch({ type: "reset" })` beside `dispatch(JSON.parse(e.data))`.
    fn is_given_here(&self, key: &str, name: &str) -> bool {
        let Some(key) = KEYS.iter().find(|known| **known == key) else {
            return false;
        };
        self.handed.iter().any(|(call, index)| {
            let Some(module) = self.code.program.module(call.file) else {
                return false;
            };
            let tree = &module.tree;
            let called = tree.child(call.node, "function");
            let by_name = called
                .filter(|called| tree.is(*called, "identifier"))
                .and_then(|called| module.key_of(tree.text(called), called))
                .map(|name| module.places_of(name))
                .unwrap_or_default();
            let by_name = by_name.iter().filter_map(|place| {
                let up = tree.parent(*place);
                (tree.child(up, "function") == Some(*place)).then_some(At {
                    file: call.file,
                    node: up,
                })
            });
            let function = self.code.program.callee(*call);
            let more = function.and_then(|function| self.code.callers_of(function));
            let more = more.into_iter().flat_map(|(calls, _)| calls);
            let mut others = by_name.chain(more).filter(|other| other != call);
            others.any(|other| {
                let given = self.code.argument(other, *index);
                let is_object = |at: &At| self.code.program.kind(*at) == "object";
                given.filter(is_object).is_some_and(|given| {
                    let names = self.code.names_of_member(given, key);
                    let mut names = names.into_iter().flatten();
                    names.any(|n| n.pattern.plain() == Some(name))
                })
            })
        })
    }

    /// The names that this table is asked for by themselves.
    fn fixed_in(&self, table: At) -> BTreeSet<String> {
        let text = |at: At| {
            Some((
                at.file,
                self.code.program.module(at.file)?.tree.text(at.node),
            ))
        };
        let mut found = self.code.asked_by_name(table);
        let more = self.fixed.iter().filter(|(at, _)| text(*at) == text(table));
        found.extend(more.map(|(_, name)| name.clone()));
        found
    }

    /// `on.has(msg.type)` beside `on.get(msg.type)`.
    fn is_a_known_table(&self, call: At) -> bool {
        let text = |at: At| {
            let module = self.code.program.module(at.file)?;
            Some((at.file, module.tree.text(at.node)))
        };
        let table = self.code.method(call).and_then(|(table, _)| text(table));
        let mut known = self.asked.values().filter(|asked| asked.complete);
        table.is_some() && known.any(|asked| text(asked.table) == table)
    }

    fn is_in_a_list(&self, call: At) -> bool {
        let list = self.code.method(call).map(|(list, _)| self.listed(list));
        list.is_some_and(|list| !list.is_empty())
    }

    /// The items of a list or a set that is written out.
    fn listed(&self, list: At) -> Vec<At> {
        let program = self.code.program;
        let crate::client_server::syntax::Value::Code(made) = program.value(list) else {
            return Vec::new();
        };
        let made = match program.kind(made) {
            "new_expression" => self.code.argument(made, 0).unwrap_or(made),
            _ => made,
        };
        self.code.items(made).unwrap_or_default()
    }

    /// The keys of a table of functions, each with its function.
    fn keys_of(&self, table: At) -> Vec<(At, String, At)> {
        let entries = self.entries(table);
        let object = self.code.object(table).filter(|_| !entries.is_empty());
        let Some((object, module)) =
            object.and_then(|o| Some((o, self.code.program.module(o.file)?)))
        else {
            return Vec::new();
        };
        let tree = &module.tree;
        let keys = tree.children(object.node);
        let keys = keys.filter(|e| !tree.is(*e, "comment")).map(|entry| {
            let key = tree
                .child(entry, "key")
                .or_else(|| tree.child(entry, "name"));
            At {
                file: object.file,
                node: key.unwrap_or(entry),
            }
        });
        let all = keys.zip(entries);
        all.map(|(at, (key, function))| (at, key, function))
            .collect()
    }

    /// What is read when the message has this name.
    pub(super) fn taken_of(&self, key: &str, name: &str) -> Taken {
        let mut taken = Taken {
            names: vec![String::new()],
            ..Taken::default()
        };
        for (read, depends_on) in &self.raw {
            let is_of_it = read.path.value == 0 && !is_at(&read.path, key);
            let Some(left) = self.left_of(depends_on, key, name).filter(|_| is_of_it) else {
                continue;
            };
            // Another name may be the one that it is read for.
            let is_passed = |c: &Condition| c.way == Way::Passed;
            if left.iter().any(|c| !is_passed(c) && self.asks_for(c, key)) {
                continue;
            }
            let when = match left.is_empty() {
                true => When::Always,
                false if left.iter().any(|c| !is_passed(c) && self.is_of_message(c)) => {
                    When::ByMessage
                }
                false => When::Sometimes,
            };
            let read = Read {
                under: Vec::new(),
                is_ahead: !depends_on.iter().any(|c| self.asks_for(c, key)),
                when,
                ..read.clone()
            };
            if !taken.reads.contains(&read) {
                taken.reads.push(read);
            }
        }
        for (path, depends_on) in &self.went {
            let is_open = path.value == 0 && !is_at(path, key);
            if is_open && self.left_of(depends_on, key, name).is_some() {
                taken.goes_on.insert(path.clone());
            }
        }
        taken
    }

    /// Whether a condition asks something of the name.
    fn asks_for(&self, condition: &Condition, key: &str) -> bool {
        let Some(on) = condition.on else {
            return false;
        };
        let Some(module) = self.code.program.module(on.file) else {
            return false;
        };
        let (from, to) = module.tree.span(on.node);
        self.parts.iter().any(|(at, path)| {
            let is_name = path.value == 0 && is_at(path, key);
            is_name && at.file == on.file && {
                let (start, end) = module.tree.span(at.node);
                from <= start && end <= to
            }
        })
    }

    /// The conditions that the name says nothing about, or `None` when it doesn't get there.
    fn left_of<'c>(
        &self,
        depends_on: &'c [Condition],
        key: &str,
        name: &str,
    ) -> Option<Vec<&'c Condition>> {
        let mut left = Vec::new();
        for condition in depends_on {
            match self.is_met(condition, key, name) {
                Some(true) => {}
                Some(false) => return None,
                None => left.push(condition),
            }
        }
        Some(left)
    }

    /// What is done with a name that the receiver doesn't mention.
    fn others(&self, key: &str) -> Others {
        // No name is empty.
        const NO_NAME: &str = "";
        let is_name = |path: &Path| is_at(path, key);
        let prepared = self.prepared(key);
        let reads = self.raw.iter().filter(|(read, _)| {
            let is_name = is_on_the_way(&read.path, key);
            let is_one = !read.path.fields.is_empty() && !prepared.contains(&read.path);
            read.need != Need::Asked && is_one && !is_name
        });
        let reads = reads.map(|(read, depends_on)| (&read.path, depends_on));
        let went = self.went.iter();
        let went = went.filter(|(path, _)| !is_name(path) && !prepared.contains(path));
        let went = went.map(|(path, depends_on)| (path, depends_on));
        let all = reads
            .chain(went)
            .filter(|(path, _)| path.value == 0)
            .filter_map(|(path, depends_on)| {
                let left = self.left_of(depends_on, key, NO_NAME)?;
                // `last = message.id` for all of them may be all that is done with this one, or
                // something beside it.
                let takes_all = depends_on.iter().any(|c| c.way == Way::Every);
                let is_part = !path.fields.is_empty() && !key.is_empty() && !takes_all;
                Some(
                    match is_part || left.iter().any(|c| self.is_of_message(c)) {
                        true => Others::NotKnown,
                        false => Others::Every,
                    },
                )
            });
        let named = match self.name_goes_on(key) {
            true => Others::NotKnown,
            false => Others::Nothing,
        };
        all.max().unwrap_or(Others::Nothing).max(named)
    }

    /// `this.dispatch(msg.type)`, `handlers[msg.type]` with a table that isn't shown.
    fn name_goes_on(&self, key: &str) -> bool {
        self.parts.iter().any(|(at, path)| {
            if path.value != 0 || !is_at(path, key) {
                return false;
            }
            if let Some(asked) = self.asked.get(at) {
                return !asked.complete;
            }
            let Some(module) = self.code.program.module(at.file) else {
                return false;
            };
            let tree = &module.tree;
            let up = tree.parent(at.node);
            let here = |node| At {
                file: at.file,
                node,
            };
            match tree.kind(up) {
                "subscript_expression" if tree.child(up, "index") == Some(at.node) => {
                    let table = tree.child(up, "object").map(here);
                    table.is_none_or(|table| self.entries(table).is_empty())
                }
                // `msg.type.split(".")`, `msg.type.match(/^order/)`
                "member_expression" if tree.child(up, "object") == Some(at.node) => {
                    let property = tree.child(up, "property").map_or("", |p| tree.text(p));
                    !matches!(property, "startsWith" | "length" | "trim" | "toString")
                }
                "arguments" => {
                    let call = here(tree.parent(up));
                    let of = tree
                        .child(call.node, "function")
                        .map_or("", |f| tree.text(f));
                    let method = of.rsplit('.').next().unwrap_or(of);
                    let is_harmless = method.contains("rror")
                        || super::taken::is_log(of)
                        || method == "String"
                        || method == "includes" && self.is_in_a_list(call)
                        || method == "has" && self.is_a_known_table(call)
                        || tree.is(call.node, "new_expression")
                            && tree
                                .child(call.node, "constructor")
                                .is_some_and(|c| tree.text(c).contains("rror"));
                    !is_harmless && self.code.program.callee(call).is_none()
                }
                _ => false,
            }
        })
    }

    /// Whether a condition holds for a message with this name. `None` when the name doesn't say.
    fn is_met(&self, condition: &Condition, key: &str, name: &str) -> Option<bool> {
        let on = condition.on?;
        match &condition.way {
            Way::Every => Some(true),
            Way::Passed => (self.holds(on, key, name) == Some(false)).then_some(true),
            Way::NotKnown | Way::Tried => None,
            Way::True => self.holds(on, key, name),
            Way::False => self.holds(on, key, name).map(|holds| !holds),
            Way::Named(named) => self.is_key(on, key).then(|| named == name),
            Way::Rest => {
                let asked = self.asked.get(&on).filter(|_| self.is_key(on, key))?;
                match asked.all.iter().any(|(_, known, _)| known == name) {
                    true => Some(false),
                    false => asked.complete.then_some(true),
                }
            }
            Way::Case(case) => {
                if !self.is_key(on, key) {
                    return None;
                }
                let module = self.code.program.module(case.file)?;
                let tree = &module.tree;
                let cases: Vec<_> = tree.children(tree.parent(case.node)).collect();
                let at = cases.iter().position(|c| *c == case.node)?;
                let names = |node| {
                    let value = tree.child(node, "value")?;
                    self.is_one_of(
                        &[At {
                            node: value,
                            ..*case
                        }],
                        name,
                    )
                };
                if tree.is(case.node, "switch_default") {
                    let mut others = cases.iter().filter(|c| tree.is(**c, "switch_case"));
                    return others
                        .all(|c| names(*c) == Some(false))
                        .then_some(true)
                        .or(Some(false));
                }
                // The cases before it that go on into it.
                let mut from = at;
                while from > 0 {
                    let before = cases[from - 1];
                    let value = tree.child(before, "value");
                    let last = tree.children(before).last().filter(|p| Some(*p) != value);
                    let ends = last.is_some_and(|last| {
                        matches!(
                            tree.kind(last),
                            "break_statement"
                                | "return_statement"
                                | "throw_statement"
                                | "continue_statement"
                                | "statement_block"
                        )
                    });
                    if ends {
                        break;
                    }
                    from -= 1;
                }
                let of: Option<Vec<bool>> = cases[from..=at].iter().map(|c| names(*c)).collect();
                Some(of?.contains(&true))
            }
        }
    }

    fn is_key(&self, at: At, key: &str) -> bool {
        let Some(module) = self.code.program.module(at.file) else {
            return false;
        };
        let bare = At {
            node: module.bare(at.node),
            ..at
        };
        let is_it = |path: &Path| path.value == 0 && is_at(path, key);
        self.parts.get(&at).is_some_and(is_it) || self.parts.get(&bare).is_some_and(is_it)
    }

    /// Whether the name is one that these expressions stand for.
    fn is_one_of(&self, all: &[At], name: &str) -> Option<bool> {
        let names = all.iter().flat_map(|at| self.code.names(*at));
        let names: Vec<Written> = names.collect();
        let names: Option<Vec<&str>> = names.iter().map(|n| n.pattern.plain()).collect();
        names.map(|names| names.contains(&name))
    }

    fn holds(&self, at: At, key: &str, name: &str) -> Option<bool> {
        let module = self.code.program.module(at.file)?;
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        let child = |field: &str| tree.child(node, field).map(here);
        match tree.kind(node) {
            "unary_expression" if tree.text(node).starts_with('!') => {
                self.holds(child("argument")?, key, name).map(|h| !h)
            }
            "binary_expression" => {
                let (left, right) = (child("left")?, child("right")?);
                let of = |at: At| self.holds(at, key, name);
                match tree.child(node, "operator").map_or("", |o| tree.text(o)) {
                    "&&" => match (of(left), of(right)) {
                        (Some(false), _) | (_, Some(false)) => Some(false),
                        (Some(true), Some(true)) => Some(true),
                        _ => None,
                    },
                    "||" => match (of(left), of(right)) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    },
                    sign @ ("===" | "==" | "!==" | "!=") => {
                        let other = match (self.is_key(left, key), self.is_key(right, key)) {
                            (true, false) => right,
                            (false, true) => left,
                            _ => return None,
                        };
                        if matches!(tree.text(other.node), "null" | "undefined") {
                            return Some(sign.starts_with('!'));
                        }
                        let is_it = self.is_one_of(&[other], name)?;
                        Some(is_it != sign.starts_with('!'))
                    }
                    _ => None,
                }
            }
            "call_expression" => {
                let call = here(node);
                let (object, method) = self.code.method(call)?;
                let first = self.code.argument(call, 0)?;
                match method {
                    "includes" | "has" if self.is_key(first, key) => {
                        let items = self.listed(object);
                        (!items.is_empty()).then(|| self.is_one_of(&items, name))?
                    }
                    "startsWith" if self.is_key(object, key) => {
                        let starts = self.code.names(first);
                        let start = starts.first()?.pattern.plain()?;
                        Some(name.starts_with(start))
                    }
                    _ => None,
                }
            }
            _ => self.is_key(here(node), key).then_some(true),
        }
    }
}
