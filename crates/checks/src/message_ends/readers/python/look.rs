//! Everything that Python code does with a message or a part of it, each with what decides whether
//! the code gets there.

use super::callers::In;
use super::unions::Taker;
use super::*;
use crate::message_ends::fields::rows::EACH;
use crate::message_ends::fields::{Need, Path, Read as Reads, Taken, What, When};

/// Functions of the repository that a message goes on to, one after the other.
const MAX_CALLS: usize = 4;
/// Places looked at for one receiver. Past them the message goes on whole.
const MAX_STEPS: usize = 2000;

/// What decides whether the code gets to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Condition<'t> {
    pub(super) on: Option<In<'t>>,
    pub(super) way: Way<'t>,
}

/// What has to become of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way<'t> {
    True,
    False,
    /// It is what this `case` names.
    Case(Node<'t>),
    /// It is this name.
    Is(In<'t>),
    /// The message has a name that this class takes.
    Member(In<'t>),
    /// One of the classes that this call makes takes it.
    Made,
    NotKnown,
}

#[derive(Clone)]
pub(super) struct From<'t> {
    pub(super) path: Path,
    pub(super) depends_on: Vec<Condition<'t>>,
    pub(super) calls: usize,
    /// It is the object that a class made of the message: `message.id` is a field.
    pub(super) is_object: bool,
    /// A class of the object doesn't say all it needs.
    pub(super) is_open: bool,
}

/// A part of the message that goes on whole.
pub(super) struct Went<'t> {
    pub(super) path: Path,
    pub(super) depends_on: Vec<Condition<'t>>,
    /// The call that gets it.
    pub(super) to: Option<In<'t>>,
    /// The class of the object says what is needed of it.
    pub(super) is_object: bool,
}

/// Everything that is done with a message, each with what decides about it.
pub(super) struct Look<'w, 't> {
    pub(super) walk: &'w Walk<'t>,
    pub(super) found: Taken,
    /// The names that hold the message or a part of it, by file and function.
    pub(super) names: HashMap<(usize, usize, &'t str), Path>,
    pub(super) raw: Vec<(Reads, Vec<Condition<'t>>)>,
    pub(super) went: Vec<Went<'t>>,
    /// Those of the names that hold an object of a class.
    pub(super) objects: HashSet<(usize, usize, &'t str)>,
    /// The classes that take the whole message.
    pub(super) takers: Vec<Taker<'t>>,
    /// The reads that only give a field a name: `order = message["order"]`.
    pub(super) named: HashSet<usize>,
    around: Vec<Condition<'t>>,
    left: usize,
}

impl<'t> From<'t> {
    pub(super) fn start() -> Self {
        From {
            path: Path::of(0),
            depends_on: Vec::new(),
            calls: 0,
            is_object: false,
            is_open: false,
        }
    }
}

impl<'w, 't> Look<'w, 't> {
    pub(super) fn new(walk: &'w Walk<'t>) -> Self {
        Look {
            walk,
            found: Taken {
                answers_itself: true,
                ..Taken::default()
            },
            names: HashMap::new(),
            raw: Vec::new(),
            went: Vec::new(),
            objects: HashSet::new(),
            takers: Vec::new(),
            named: HashSet::new(),
            around: Vec::new(),
            left: MAX_STEPS,
        }
    }

    pub(super) fn around_is(&mut self, around: &[Condition<'t>]) {
        self.around = around.to_vec();
    }

    /// What decides about the place that is looked at.
    pub(super) fn around_now(&self) -> Vec<Condition<'t>> {
        self.around.clone()
    }

    pub(super) fn read(
        &mut self,
        (at, node): In<'t>,
        from: &From<'t>,
        need: Need,
        what: Option<What>,
        around: &[Condition<'t>],
    ) {
        let read = Reads {
            under: Vec::new(),
            is_ahead: false,
            path: from.path.clone(),
            need,
            what,
            when: When::Always,
            place: self.walk.place(at, node),
        };
        let is_asked = need == Need::Asked && from.calls == 0 && !from.path.fields.is_empty();
        if is_asked && self.walk.is_a_way_out((at, node)) {
            self.found.gives_up.insert(from.path.clone());
        }
        let depends_on = [from.depends_on.as_slice(), around].concat();
        self.raw.push((read, depends_on));
    }

    pub(super) fn done(mut self) -> Taken {
        // The only class for a message says no more than that it fits.
        let is_only = |condition: &Condition<'t>| {
            let is_it = |taker: &&Taker<'t>| Some(taker.call) == condition.on;
            matches!(condition.way, Way::Member(_)) && self.takers.iter().filter(is_it).count() == 1
        };
        for (_, depends_on) in &mut self.raw {
            depends_on.retain(|condition| condition.way != Way::Made && !is_only(condition));
        }
        for (mut read, depends_on) in std::mem::take(&mut self.raw) {
            read.when = match depends_on.is_empty() {
                true => When::Always,
                false if depends_on.iter().any(|on| self.is_of_message(*on)) => When::ByMessage,
                false => When::Sometimes,
            };
            if !self.found.reads.contains(&read) {
                self.found.reads.push(read);
            }
        }
        self.found
    }

    fn is_of_message(&self, condition: Condition<'t>) -> bool {
        let Some((at, node)) = condition.on else {
            return false;
        };
        let file = &self.walk.files[at];
        descendants(node).into_iter().any(|node| {
            let name = file.text(node);
            let scope = (node.kind() == "identifier").then(|| file.scopes.around(node, name));
            let scope = scope.flatten().map(|scope| scope.start_byte());
            scope.is_some_and(|scope| self.names.contains_key(&(at, scope, name)))
        })
    }

    pub(super) fn goes_on(&mut self, from: &From<'t>) {
        self.goes_to(from, None);
    }

    fn goes_to(&mut self, from: &From<'t>, to: Option<In<'t>>) {
        if !from.is_object {
            self.found.goes_on.insert(from.path.clone());
        }
        let depends_on = [from.depends_on.as_slice(), &self.around].concat();
        self.went.push(Went {
            path: from.path.clone(),
            depends_on,
            to,
            is_object: from.is_object,
        });
    }

    /// Every use of a name of `function` that holds the message or a part of it.
    pub(super) fn name(&mut self, at: usize, function: Node<'t>, name: &'t str, from: &From<'t>) {
        let file = &self.walk.files[at];
        let scope = function.start_byte();
        self.around.clear();
        let known = self.names.insert((at, scope, name), from.path.clone());
        if from.is_object {
            self.objects.insert((at, scope, name));
        }
        if known.is_some() {
            return self.goes_on(from);
        }
        let places: Vec<Node<'t>> = file
            .names
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|place| {
                file.is_name(*place)
                    && file.scopes.around(*place, name).map(|s| s.start_byte()) == Some(scope)
            })
            .collect();
        let is_target = |place: &Node<'t>| {
            file.up(*place).is_some_and(|up| {
                matches!(up.kind(), "assignment" | "augmented_assignment")
                    && up.child_by_field_name("left") == Some(*place)
            })
        };
        // `data = data or {}`: what it holds changes on the way.
        let is_parameter = file.scopes.value_in(Some(scope), name).is_none();
        let mut others = places.iter().filter(|place| is_target(place));
        let last = others.nth(usize::from(!is_parameter));
        let last = last.and_then(|place| file.up(*place));
        if last.is_some() {
            self.goes_on(from);
        }
        for place in places {
            let Some(left) = self.left.checked_sub(1) else {
                return self.goes_on(from);
            };
            self.left = left;
            let is_declared = is_target(&place)
                || file
                    .above(place, &["parameters", "block"])
                    .is_some_and(|up| up.kind() == "parameters");
            let is_later = last.is_some_and(|last| place.start_byte() > last.end_byte());
            if !is_declared && !is_later {
                self.place((at, place), function, from);
            }
        }
    }

    /// From here on the name holds a part of the message.
    pub(super) fn is_held(&mut self, (at, scope, name): (usize, Node<'t>, &'t str), from: &From) {
        let known = self.names.entry((at, scope.start_byte(), name));
        known.or_insert_with(|| from.path.clone());
    }

    /// Whether a list that is gone through is a part of the message.
    fn is_a_part(&self, at: usize, list: Option<Node<'t>>) -> bool {
        list.is_some_and(|list| {
            self.is_of_message(Condition {
                on: Some((at, list)),
                way: Way::NotKnown,
            })
        })
    }

    pub(super) fn place(&mut self, (at, node): In<'t>, function: Node<'t>, from: &From<'t>) {
        let file = &self.walk.files[at];
        let around = self.conditions(at, node, function);
        self.around.clone_from(&around);
        let mut from = from.clone();
        let mut node = node;
        loop {
            let Some(up) = file.up(node) else {
                return;
            };
            let is = |field: &str| up.child_by_field_name(field) == Some(node);
            match up.kind() {
                "parenthesized_expression" | "await" => {}
                "subscript" if is("value") => {
                    let what = |is_key: bool| is_key.then_some(What::Fields);
                    let key = up.child_by_field_name("subscript");
                    let key = key.and_then(|key| file.plain_text(key));
                    self.read((at, up), &from, Need::Needed, what(key.is_some()), &around);
                    if key.is_none() && self.is_a_row_of(at, up) && !from.is_object {
                        from.path = from.path.with(EACH);
                        node = up;
                        continue;
                    }
                    let Some(key) = key else {
                        return self.goes_on(&from);
                    };
                    from.path = from.path.with(&key);
                    let is_written = file.up(up).is_some_and(|outer| {
                        outer.kind() == "assignment"
                            && outer.child_by_field_name("left") == Some(up)
                    });
                    let need = match is_written {
                        true => Need::Set,
                        false => self.without_the_key(at, up, function),
                    };
                    self.read((at, up), &from, need, None, &around);
                    let is_named = file.up(up).is_some_and(|outer| {
                        let left = outer.child_by_field_name("left");
                        outer.kind() == "assignment"
                            && left.is_some_and(|left| left.kind() == "identifier")
                    });
                    if is_named {
                        self.named.insert(self.raw.len() - 1);
                    }
                    if is_written {
                        return;
                    }
                }
                "attribute" if is("object") => {
                    let key = up.child_by_field_name("attribute");
                    let key = key.map_or("", |k| file.text(k));
                    let call = file
                        .up(up)
                        .filter(|call| call.child_by_field_name("function") == Some(up));
                    let first = call.and_then(|call| {
                        let arguments = Arguments::of(file, call);
                        arguments.plain.first().and_then(|a| file.plain_text(*a))
                    });
                    match (key, call, first) {
                        ("get" | "pop" | "setdefault", Some(call), Some(field)) => {
                            let what = Some(What::Fields);
                            self.read((at, up), &from, Need::Needed, what, &around);
                            from.path = from.path.with(&field);
                            self.read((at, up), &from, Need::Asked, None, &around);
                            node = call;
                            continue;
                        }
                        (key, Some(_), _) if text_has(key) => {
                            let what = Some(What::Text);
                            return self.read((at, up), &from, Need::Needed, what, &around);
                        }
                        ("append" | "extend" | "sort", Some(_), _) => {
                            let what = Some(What::List);
                            return self.read((at, up), &from, Need::Needed, what, &around);
                        }
                        // `message.root` of a `RootModel`, `message.type.value` of an enum
                        ("root" | "__root__", None, _) if is_whole_object(&from) => {}
                        ("value", None, _) if from.is_object && !is_whole_object(&from) => {}
                        (key, None, _) if from.is_object => {
                            from.path = from.path.with(key);
                            if from.is_open {
                                self.read((at, up), &from, Need::Asked, None, &around);
                            }
                        }
                        _ => return self.goes_on(&from),
                    }
                }
                "comparison_operator" => {
                    let parts = named_children(up);
                    let is_in = file.text(up).contains(" in ");
                    if let ([first, _], true) = (parts.as_slice(), is_in) {
                        match file.plain_text(*first) {
                            Some(key) => {
                                from.path = from.path.with(&key);
                                self.read((at, up), &from, Need::Asked, None, &around);
                            }
                            None if *first != node => self.goes_on(&from),
                            None => {}
                        }
                    }
                    return;
                }
                // `user = data["user"]`
                "assignment" if is("right") => {
                    let left = up.child_by_field_name("left");
                    let left = left.filter(|left| left.kind() == "identifier");
                    let Some(name) = left.map(|left| file.text(left)) else {
                        return self.goes_on(&from);
                    };
                    let scope = left.and_then(|left| file.scopes.around(left, name));
                    let is_one = scope == Some(function)
                        && file
                            .scopes
                            .value_in(Some(function.start_byte()), name)
                            .is_some();
                    if !is_one {
                        return self.goes_on(&from);
                    }
                    let from = From {
                        depends_on: [from.depends_on.as_slice(), &around].concat(),
                        ..from
                    };
                    return self.name(at, function, name, &from);
                }
                // `Kind(data["type"])` of an enum stands for the same.
                "argument_list" if self.is_made_an_enum(at, up) => {
                    node = file.up(up).unwrap_or(up);
                    continue;
                }
                "argument_list" if self.same_rows(at, node).is_some() => {
                    node = self.same_rows(at, node).unwrap_or(up);
                    continue;
                }
                "argument_list" if self.gone_through(at, node).is_some() => {
                    if let Some((row, whole)) = self.gone_through(at, node) {
                        if !self.each_row((at, row), whole, function, &from) {
                            self.goes_on(&from);
                        }
                    }
                    return;
                }
                "argument_list" => return self.argument(at, node, up, &from, &around),
                // `Paid(**data)`
                "dictionary_splat" => {
                    let call = file.up(up).and_then(|list| file.up(list));
                    let call = call.filter(|call| {
                        let made = self.walk.makes(at, *call);
                        made.is_some_and(|(_, of)| of.is_none())
                    });
                    if call.is_some_and(|call| self.made_a_model((at, call), function, &from)) {
                        return;
                    }
                    return self.goes_on(&from);
                }
                "return_statement" => {
                    let from = From {
                        depends_on: [from.depends_on.as_slice(), &around].concat(),
                        ..from
                    };
                    if !self.given_back(at, function, &from) {
                        self.goes_on(&from);
                    }
                    return;
                }
                "for_statement" if is("left") => return,
                "for_statement" | "for_in_clause" if is("right") => {
                    if up.kind() == "for_statement" {
                        self.read((at, node), &from, Need::Needed, None, &around);
                    }
                    if let Some((row, whole)) = self.gone_through(at, node) {
                        if self.each_row((at, row), whole, function, &from) {
                            return;
                        }
                    }
                    return self.goes_on(&from);
                }
                // `match data["type"]:`
                "match_statement" => return self.cases((at, up), node, function, &from),
                "expression_statement"
                | "if_statement"
                | "not_operator"
                | "elif_clause"
                | "interpolation" => return,
                "boolean_operator" => {}
                _ => return self.goes_on(&from),
            }
            node = up;
        }
    }

    /// `save(data)`: what the function does with it, when the repository has it.
    fn argument(
        &mut self,
        at: usize,
        node: Node<'t>,
        arguments: Node<'t>,
        from: &From<'t>,
        around: &[Condition<'t>],
    ) {
        let walk = self.walk;
        let file = &walk.files[at];
        let call = file.up(arguments);
        let called = call.and_then(|call| call.child_by_field_name("function"));
        let name = called.map_or("", |f| file.text(f));
        if name.ends_with("json.loads") {
            self.read((at, node), from, Need::Needed, Some(What::Text), around);
            return self.goes_on(from);
        }
        let is_quiet = matches!(
            name,
            "print" | "len" | "str" | "isinstance" | "bool" | "set" | "type" | "repr" | "id"
        );
        if is_quiet || is_log(name) {
            return;
        }
        let index = named_children(arguments).iter().position(|a| *a == node);
        let own = called.and_then(|f| walk.own_method(at, f));
        let own = own.map(|method| (at, method, 1));
        let own = own.or_else(|| {
            let (target, method) = walk.method_of(at, called?)?;
            Some((target, method, 1))
        });
        let known = called.filter(|f| f.kind() == "identifier");
        let known = known.and_then(|f| walk.names_in(at, f));
        let known = known.and_then(|(target, name)| {
            let mut all = walk.files[target].functions_called(name);
            let (Some(function), None) = (all.next(), all.next()) else {
                return None;
            };
            Some((target, function, 0))
        });
        let next = own
            .or(known)
            .zip(index)
            .and_then(|((target, function, skip), index)| {
                let index = index + skip;
                let of = &walk.files[target];
                let parameters = named_children(function.child_by_field_name("parameters")?);
                let name = of.name_of_parameter(*parameters.get(index)?)?;
                let is_plain = named_children(arguments)
                    .iter()
                    .all(|a| !matches!(a.kind(), "list_splat" | "dictionary_splat"));
                is_plain.then_some((target, function, name))
            });
        match next {
            Some((target, function, name)) if from.calls < MAX_CALLS => {
                let inner = From {
                    path: from.path.clone(),
                    depends_on: [from.depends_on.as_slice(), around].concat(),
                    calls: from.calls + 1,
                    ..from.clone()
                };
                self.name(target, function, name, &inner);
            }
            _ => {
                let inner = From {
                    depends_on: [from.depends_on.as_slice(), around].concat(),
                    ..from.clone()
                };
                if !call.is_some_and(|call| self.onward((at, call), node, &inner)) {
                    self.goes_to(from, call.map(|call| (at, call)));
                }
            }
        }
    }

    fn is_made_an_enum(&self, at: usize, arguments: Node<'t>) -> bool {
        let call = self.walk.files[at].up(arguments);
        let called = call.and_then(|call| call.child_by_field_name("function"));
        called.is_some_and(|called| self.walk.is_an_enum(at, called))
    }

    /// What becomes of `data["id"]` without an `id`: a `try` around it may have something else for
    /// it, or only say that it failed.
    fn without_the_key(&self, at: usize, node: Node<'t>, function: Node<'t>) -> Need {
        let file = &self.walk.files[at];
        let mut node = node;
        while let Some(up) = file.up(node).filter(|up| *up != function) {
            if up.kind() == "try_statement" && up.child_by_field_name("body") == Some(node) {
                let mut clauses = named_children(up).into_iter();
                let first = clauses.find_map(|c| of_a_missing_key(file, c, node));
                if let Some(need) = first {
                    return need;
                }
            }
            node = up;
        }
        Need::Needed
    }

    /// What decides whether `function` gets to a place.
    fn conditions(&self, at: usize, node: Node<'t>, function: Node<'t>) -> Vec<Condition<'t>> {
        let file = &self.walk.files[at];
        let mut found = Vec::new();
        let not_known = Condition {
            on: None,
            way: Way::NotKnown,
        };
        let on = |node: Option<Node<'t>>, way: Way<'t>| Condition {
            on: node.map(|node| (at, node)),
            way,
        };
        let mut node = node;
        while let Some(up) = file.up(node) {
            let of = |name: &str| up.child_by_field_name(name);
            let is = |name: &str| of(name) == Some(node);
            match up.kind() {
                "if_statement" if !is("condition") => {
                    if is("consequence") {
                        found.push(on(of("condition"), Way::True));
                    } else {
                        // `elif` and `else`: all before it are false.
                        found.push(on(of("condition"), Way::False));
                        let before = named_children(up).into_iter();
                        let before = before.take_while(|other| *other != node);
                        let before = before.filter(|other| other.kind() == "elif_clause");
                        let all = before.map(|b| b.child_by_field_name("condition"));
                        found.extend(all.map(|condition| on(condition, Way::False)));
                    }
                }
                "elif_clause" | "while_statement" if is("body") || is("consequence") => {
                    // `while True:`
                    let condition = of("condition");
                    let condition = condition.filter(|c| c.kind() != "true");
                    found.extend(condition.map(|c| on(Some(c), Way::True)));
                }
                "conditional_expression" => {
                    if let [yes, condition, no] = named_children(up).as_slice() {
                        if *yes == node {
                            found.push(on(Some(*condition), Way::True));
                        } else if *no == node {
                            found.push(on(Some(*condition), Way::False));
                        }
                    }
                }
                "boolean_operator" if is("right") => {
                    let is_and = up
                        .child_by_field_name("operator")
                        .is_some_and(|o| o.kind() == "and");
                    let way = if is_and { Way::True } else { Way::False };
                    found.push(on(of("left"), way));
                }
                // `for order in data["orders"]`: each row of the message gets there.
                "for_statement" if !is("right") && self.is_a_part(at, of("right")) => {}
                "for_statement" if !is("right") => found.push(not_known),
                "list_comprehension" | "generator_expression"
                    if node.kind() != "for_in_clause" && node.kind() != "if_clause" =>
                {
                    found.extend(rows::asked_in_a_comprehension(at, up));
                }
                "except_clause" => found.push(not_known),
                "case_clause" if is("consequence") => {
                    let whole = file.above(up, &["match_statement"]);
                    let subject = whole.and_then(|w| w.child_by_field_name("subject"));
                    found.push(on(subject, Way::Case(up)));
                }
                // `if "id" not in data: return` before it.
                "block" => {
                    let before = named_children(up).into_iter();
                    let before = before.take_while(|c| *c != node);
                    for before in before.filter(|b| b.kind() == "if_statement") {
                        found.extend(self.passed_by(at, before));
                    }
                }
                "function_definition" | "lambda" => {
                    if up == function {
                        return found;
                    }
                    found.push(not_known);
                }
                _ => {}
            }
            node = up;
        }
        found
    }

    /// What is so after an `if`, because the function ends in some of its branches.
    fn passed_by(&self, at: usize, statement: Node<'t>) -> Vec<Condition<'t>> {
        let leaves = |node: &Node<'t>| {
            matches!(
                node.kind(),
                "return_statement" | "raise_statement" | "continue_statement" | "break_statement"
            )
        };
        let ends = |branch: Node<'t>| {
            let body = branch
                .child_by_field_name("consequence")
                .or_else(|| branch.child_by_field_name("body"));
            let parts = body.map(named_children).unwrap_or_default();
            let last = parts.into_iter().rfind(|part| part.kind() != "comment");
            last.is_some_and(|last| leaves(&last))
        };
        if !descendants(statement).iter().any(leaves) {
            return Vec::new();
        }
        let mut found = Vec::new();
        let others = named_children(statement).into_iter();
        let others = others.filter(|other| other.kind() == "elif_clause");
        for branch in std::iter::once(statement).chain(others) {
            // A branch that goes on says nothing of those after it.
            let is_end = ends(branch);
            found.push(Condition {
                on: branch
                    .child_by_field_name("condition")
                    .map(|condition| (at, condition)),
                way: if is_end { Way::False } else { Way::NotKnown },
            });
            if !is_end {
                break;
            }
        }
        found
    }
}

fn is_whole_object(from: &From<'_>) -> bool {
    from.is_object && from.path.fields.is_empty()
}

/// `log.debug(data)`: it is only written down.
pub(super) fn is_log(name: &str) -> bool {
    let Some((object, method)) = name.rsplit_once('.') else {
        return false;
    };
    let object = object.rsplit('.').next().unwrap_or(object);
    object.trim_matches('_').to_lowercase().starts_with("log")
        && matches!(
            method,
            "debug" | "info" | "warning" | "warn" | "error" | "exception" | "critical" | "trace"
        )
}

/// What an `except` makes of a missing key in `body`. `None` when it doesn't catch that.
fn of_a_missing_key<'t>(file: &File<'t>, clause: Node<'t>, body: Node<'t>) -> Option<Need> {
    if !matches!(clause.kind(), "except_clause" | "except_group_clause") {
        return None;
    }
    let parts = named_children(clause);
    let (block, caught) = parts.split_last()?;
    let caught: Vec<&str> = caught
        .iter()
        .flat_map(|node| descendants(*node))
        .filter(|node| node.kind() == "identifier")
        .map(|node| file.text(node))
        .collect();
    let has = |names: &[&str]| caught.iter().any(|name| names.contains(name));
    if has(&["KeyError", "LookupError"]) {
        return Some(Need::Asked);
    }
    if !caught.is_empty() && !has(&["Exception", "BaseException"]) {
        return None;
    }
    // It catches everything. Does it have something else for the field, or go on without it?
    let set = |node: Node<'t>| -> Vec<&'t str> {
        let all = descendants(node).into_iter();
        let all = all.filter(|node| node.kind() == "assignment");
        all.filter_map(|node| Some(file.text(node.child_by_field_name("left")?)))
            .collect()
    };
    let known = set(body);
    let has_another = set(*block).iter().any(|name| known.contains(name));
    let is_quiet = named_children(*block).iter().all(|line| {
        let is_plain = |value: &Node<'t>| {
            matches!(
                value.kind(),
                "string" | "integer" | "float" | "true" | "false" | "dictionary" | "list" | "tuple"
            )
        };
        match line.kind() {
            "pass_statement" | "continue_statement" | "comment" => true,
            "return_statement" => named_children(*line).first().is_some_and(is_plain),
            _ => false,
        }
    });
    Some(match has_another || is_quiet {
        true => Need::Asked,
        false => Need::Used,
    })
}

/// Methods that a text has and a dictionary doesn't.
fn text_has(method: &str) -> bool {
    matches!(
        method,
        "strip" | "split" | "lower" | "upper" | "startswith" | "endswith" | "encode" | "replace"
    )
}

impl<'t> File<'t> {
    /// A text without holes in it.
    pub(super) fn plain_text(&self, node: Node<'t>) -> Option<String> {
        if node.kind() != "string" {
            return None;
        }
        super::names::pieces(self, node)
            .plain()
            .map(ToString::to_string)
    }

    /// The functions of the file, not of a class or another function, that have this name.
    pub(super) fn functions_called(
        &self,
        name: &str,
    ) -> impl Iterator<Item = Node<'t>> + use<'_, 't> {
        let all = self.names.get(name).into_iter().flatten();
        all.filter_map(|node| {
            let up = self.up(*node)?;
            let is_it = up.kind() == "function_definition"
                && up.child_by_field_name("name") == Some(*node)
                && self.scopes.upward.scope(up).is_none();
            is_it.then_some(up)
        })
    }
}
