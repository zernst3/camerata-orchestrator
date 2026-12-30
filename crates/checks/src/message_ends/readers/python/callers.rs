//! What a function gets from those who call it: `emit_to_users("paid", data)` for a helper that
//! sends `event`.

use super::*;
use crate::message_ends::pattern::Piece;

/// Helpers followed from the library to the code that writes the name.
const MAX_HELPERS: usize = 5;
/// Names of one place. Past them it counts as put together at run time.
const MAX_NAMES: usize = 200;
/// Methods that many classes have. A call of one says nothing about whose it is.
const COMMON: &[&str] = &[
    "emit", "send", "call", "on", "get", "set", "add", "run", "publish", "update", "push", "write",
];

/// An expression in a file.
pub(super) type In<'t> = (usize, Node<'t>);

/// A name, and the call of a helper that gives it.
pub(super) type Named<'t> = (Pattern, Option<In<'t>>);

/// What the callers of a function give one of its parameters.
pub(super) struct GivenBy<'t> {
    /// The argument and the call. The default of the parameter stands for one that is not given.
    pub(super) all: Vec<(In<'t>, In<'t>)>,
    /// Whether nothing else may call it.
    pub(super) complete: bool,
}

impl<'t> Walk<'t> {
    /// Every name an expression may be.
    pub(super) fn names_of(&mut self, file: usize, node: Node<'t>) -> Vec<Named<'t>> {
        let mut found = Vec::new();
        self.names_in_helpers(file, node, None, MAX_HELPERS, &mut found);
        if found.is_empty() || found.len() > MAX_NAMES {
            return vec![(Pattern::open(), None)];
        }
        found.sort_by_key(|(name, by)| {
            (
                by.map(|(file, call)| (file, call.start_byte())),
                name.clone(),
            )
        });
        found.dedup();
        found
    }

    fn names_in_helpers(
        &mut self,
        file: usize,
        node: Node<'t>,
        by: Option<In<'t>>,
        left: usize,
        found: &mut Vec<Named<'t>>,
    ) {
        if found.len() > MAX_NAMES {
            return;
        }
        let plain = self.name_of(file, node);
        if !plain.pieces().contains(&Piece::Open) {
            return found.push((plain, by));
        }
        match node.kind() {
            "conditional_expression" => {
                let parts = named_children(node);
                if let [yes, _, no] = parts.as_slice() {
                    self.names_in_helpers(file, *yes, by, left, found);
                    self.names_in_helpers(file, *no, by, left, found);
                    return;
                }
            }
            // `f"room:{action}"` with a name that is known.
            "string" => {
                let parts = named_children(node).into_iter();
                let mut parts = parts.filter(|part| part.kind() == "interpolation");
                let inner = parts
                    .next()
                    .and_then(|part| named_children(part).first().copied());
                if let (Some(inner), None) = (inner, parts.next()) {
                    let mut names = Vec::new();
                    self.names_in_helpers(file, inner, by, left, &mut names);
                    let filled = names.into_iter().map(|(name, by)| {
                        let pieces = plain.pieces().iter().flat_map(|piece| match piece {
                            Piece::Open => name.pieces().to_vec(),
                            other => vec![other.clone()],
                        });
                        (Pattern::new(pieces), by)
                    });
                    found.extend(filled);
                    return;
                }
            }
            "identifier" => {
                if let Some(values) = self.local_values(file, node) {
                    // `name = name.lower()` leads back to itself.
                    let is_its_own = values.iter().any(|value| self.holds(file, *value, node));
                    match left.checked_sub(1).filter(|_| !is_its_own) {
                        Some(left) => {
                            for value in values {
                                self.names_in_helpers(file, value, by, left, found);
                            }
                        }
                        None => found.push((plain, by)),
                    }
                    return;
                }
                if let Some(items) = self.items_of_a_loop(file, node) {
                    for item in items {
                        self.names_in_helpers(file, item, by, left, found);
                    }
                    return;
                }
                let given = left.checked_sub(1);
                let given = given.and_then(|left| Some((left, self.given_by_callers(file, node)?)));
                if let Some((left, given)) = given {
                    for ((at, argument), call) in given.all {
                        let by = Some(self.through(call, by));
                        self.names_in_helpers(at, argument, by, left, found);
                    }
                    if !given.complete {
                        found.push((plain, by));
                    }
                    return;
                }
            }
            _ => {}
        }
        found.push((plain, by));
    }

    /// The values that a function gives a name of its own.
    pub(super) fn local_values(&self, file: usize, node: Node<'t>) -> Option<Vec<Node<'t>>> {
        let file = &self.files[file];
        let name = file.text(node);
        let scope = file.scopes.around(node, name)?;
        file.scopes.values_in(Some(scope.start_byte()), name)
    }

    /// Whether an expression uses the name `name`.
    fn holds(&self, file: usize, value: Node<'t>, name: Node<'t>) -> bool {
        let file = &self.files[file];
        let name = file.text(name);
        let mut parts = descendants(value).into_iter();
        parts.any(|part| part.kind() == "identifier" && file.text(part) == name)
    }

    /// `for action in ("join", "leave"):`
    fn items_of_a_loop(&self, file: usize, node: Node<'t>) -> Option<Vec<Node<'t>>> {
        let of = &self.files[file];
        let name = of.text(node);
        let mut at = of.above(node, &["for_statement"]);
        while let Some(around) = at {
            let left = around.child_by_field_name("left")?;
            if left.kind() == "identifier" && of.text(left) == name {
                let mut over = around.child_by_field_name("right")?;
                if over.kind() == "identifier" {
                    let scope = of.scopes.around(over, of.text(over));
                    let scope = scope.map(|scope| scope.start_byte());
                    over = of.scopes.value_in(scope, of.text(over))?;
                }
                let is_list = matches!(over.kind(), "tuple" | "list" | "set");
                return is_list.then(|| named_children(over));
            }
            at = of
                .up(around)
                .and_then(|up| of.above(up, &["for_statement"]));
        }
        None
    }

    /// What the callers give the parameter that `node` is a name for. `None` when it is none.
    pub(super) fn given_by_callers(&self, file: usize, node: Node<'t>) -> Option<GivenBy<'t>> {
        let of = &self.files[file];
        let name = of.text(node);
        let function = of.scopes.around(node, name)?;
        if function.kind() != "function_definition" {
            return None;
        }
        let parameters = named_children(function.child_by_field_name("parameters")?);
        let index = parameters
            .iter()
            .position(|p| of.name_of_parameter(*p) == Some(name))?;
        let default = parameters[index].child_by_field_name("value");
        let calls = self.calls_of(file, function)?;
        let first = usize::from(calls.of_object);
        let mut found = GivenBy {
            all: Vec::new(),
            complete: calls.complete && !calls.all.is_empty(),
        };
        let is_named_only = parameters[..index]
            .iter()
            .any(|p| matches!(p.kind(), "keyword_separator" | "list_splat_pattern"));
        for (at, call) in calls.all {
            let arguments = Arguments::of(&self.files[at], call);
            let place = match is_named_only {
                true => usize::MAX,
                false => index.checked_sub(first)?,
            };
            if let Some((all, complete)) = self.out_of_a_queue(at, call) {
                found.complete &= complete;
                for (at, put, items) in all {
                    match (items.get(place), default) {
                        (Some(item), _) => found.all.push(((at, *item), (at, put))),
                        (None, Some(default)) => found.all.push(((file, default), (at, put))),
                        (None, None) => found.complete = false,
                    }
                }
                continue;
            }
            // `tell("paid", **parts)` with `parts` written out in place.
            let given = arguments.get(place, name).or_else(|| {
                let mut spread = arguments.spread.iter();
                spread.find_map(|parts| self.value_in((at, *parts), name))
            });
            match (given, default) {
                (Some(argument), _) if !arguments.has_list => {
                    found.all.push(((at, argument), (at, call)));
                }
                (None, Some(default)) if !arguments.is_open => {
                    found.all.push(((file, default), (at, call)));
                }
                _ => found.complete = false,
            }
        }
        Some(found)
    }

    /// The call that gives a name, and that it was found through `inner`.
    pub(super) fn through(&self, call: In<'t>, inner: Option<In<'t>>) -> In<'t> {
        let key = |(at, node): In<'t>| (at, node.start_byte());
        if let Some(inner) = inner.map(key) {
            let mut passed = self.passed.borrow_mut();
            let before = passed.get(&inner).cloned().unwrap_or_default();
            let all = passed.entry(key(call)).or_default();
            for one in std::iter::once(inner).chain(before) {
                if !all.contains(&one) {
                    all.push(one);
                }
            }
        }
        call
    }

    /// Whether `call` is `by`, or one that was passed on the way to it.
    pub(super) fn is_on_the_way(&self, call: In<'t>, by: In<'t>) -> bool {
        let key = |(at, node): In<'t>| (at, node.start_byte());
        let passed = self.passed.borrow();
        let before = passed.get(&key(by));
        call == by || before.is_some_and(|before| before.contains(&key(call)))
    }

    /// `message = await self.messages.get()` and `await self.send(*message)`: the calls that put
    /// something into the queue, each with what it puts there. And whether these are all.
    #[allow(clippy::type_complexity)]
    fn out_of_a_queue(
        &self,
        at: usize,
        call: Node<'t>,
    ) -> Option<(Vec<(usize, Node<'t>, Vec<Node<'t>>)>, bool)> {
        let list = named_children(call.child_by_field_name("arguments")?);
        let [only] = list.as_slice() else {
            return None;
        };
        let name = *named_children(*only).first()?;
        (only.kind() == "list_splat" && name.kind() == "identifier").then_some(())?;
        let (all, mut complete) = self.out_of_its_queue(at, name)?;
        let count = all.len();
        let all = all
            .into_iter()
            .filter(|(_, _, item)| item.kind() == "tuple");
        let all: Vec<_> = all
            .map(|(at, put, item)| (at, put, named_children(item)))
            .collect();
        complete &= all.len() == count;
        (!all.is_empty()).then_some((all, complete))
    }

    /// Everything that was put into the queue that `name` comes out of: the file, the call and
    /// the item. And whether these are all.
    #[allow(clippy::type_complexity)]
    pub(super) fn out_of_its_queue(
        &self,
        at: usize,
        name: Node<'t>,
    ) -> Option<(Vec<(usize, Node<'t>, Node<'t>)>, bool)> {
        let [value] = self.local_values(at, name)?[..] else {
            return None;
        };
        self.put_in_queue(at, value)
    }

    /// The same for the call that takes it out: `await self.messages.get()`.
    #[allow(clippy::type_complexity)]
    pub(super) fn put_in_queue(
        &self,
        at: usize,
        value: Node<'t>,
    ) -> Option<(Vec<(usize, Node<'t>, Node<'t>)>, bool)> {
        let queue = self.queue_of(at, value)?;
        let mut found = Vec::new();
        let mut complete = true;
        for (other, file) in self.files.iter().enumerate() {
            for node in file.names.get(queue).into_iter().flatten() {
                let object = match file.up(*node) {
                    Some(up) if up.child_by_field_name("attribute") == Some(*node) => up,
                    _ => *node,
                };
                let method = file.up(object).filter(|up| {
                    up.kind() == "attribute" && up.child_by_field_name("object") == Some(object)
                });
                let Some(method) = method else {
                    continue;
                };
                let key = method.child_by_field_name("attribute");
                let is_put = matches!(
                    key.map(|key| file.text(key)),
                    Some("put" | "put_nowait" | "append" | "appendleft" | "extend")
                );
                if !is_put {
                    continue;
                }
                // Another file may have another queue of this name, or fill this one.
                let put = self.put_into(other, method).filter(|_| other == at);
                match put {
                    Some((put, item)) => found.push((at, put, item)),
                    None => complete = false,
                }
            }
        }
        (!found.is_empty()).then_some((found, complete))
    }

    /// The call that puts something into a queue, and what: `queue.put(item)`, and
    /// `loop.call_soon_threadsafe(queue.put_nowait, item)`.
    fn put_into(&self, at: usize, method: Node<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let file = &self.files[at];
        let up = file.up(method)?;
        if up.kind() == "call" {
            return Some((up, *Arguments::of(file, up).plain.first()?));
        }
        let call = file.up(up).filter(|call| call.kind() == "call")?;
        let function = call.child_by_field_name("function")?;
        let name = file.text(function.child_by_field_name("attribute")?);
        let plain = Arguments::of(file, call).plain;
        let is_it = matches!(name, "call_soon_threadsafe" | "call_soon");
        (is_it && plain.first() == Some(&method)).then_some((call, *plain.get(1)?))
    }

    /// `messages` of `await self.messages.get()`.
    pub(super) fn queue_of(&self, at: usize, value: Node<'t>) -> Option<&'t str> {
        let file = &self.files[at];
        if value.kind() == "await" || value.kind() == "parenthesized_expression" {
            return self.queue_of(at, *named_children(value).first()?);
        }
        let function = value.child_by_field_name("function")?;
        let method = file.text(function.child_by_field_name("attribute")?);
        let object = function.child_by_field_name("object")?;
        if method == "wait_for" {
            return self.queue_of(at, *Arguments::of(file, value).plain.first()?);
        }
        let is_get = matches!(method, "get" | "get_nowait" | "popleft");
        let named = object.child_by_field_name("attribute").unwrap_or(object);
        (is_get && named.kind() == "identifier").then(|| file.text(named))
    }

    /// Every call of a function of the repository.
    pub(super) fn calls_of(&self, file: usize, function: Node<'t>) -> Option<Calls<'t>> {
        let of = &self.files[file];
        let name = of.text(function.child_by_field_name("name")?);
        let up = of.up(function)?;
        let is_started_elsewhere = up.kind() == "decorated_definition"
            && named_children(up).iter().any(|part| {
                part.kind() == "decorator"
                    && !matches!(of.text(*part), "@staticmethod" | "@classmethod")
            });
        let around = of.above(up, &["class_definition", "function_definition"]);
        let class = around.filter(|around| around.kind() == "class_definition");
        let mut found = Calls {
            all: Vec::new(),
            complete: !is_started_elsewhere,
            of_object: false,
        };
        if class.is_some() {
            let first = named_children(function.child_by_field_name("parameters")?);
            let first = first.first().and_then(|p| of.name_of_parameter(*p));
            found.of_object = matches!(first, Some("self" | "cls"));
        } else if let Some(around) = around {
            self.runs_inside(file, function, around, name, &mut found);
            return (!found.all.is_empty()).then_some(found);
        }
        let is_one_of_many = class.is_some() && self.is_one_of_many(name);
        let importers = self.importers.get(&file).into_iter().flatten().copied();
        let files: Vec<usize> = match class {
            None => std::iter::once(file).chain(importers).collect(),
            Some(_) => (0..self.files.len()).collect(),
        };
        for at in files {
            let here = &self.files[at];
            for node in here.names.get(name).into_iter().flatten() {
                let Some(up) = here.up(*node) else {
                    continue;
                };
                let is_key =
                    up.kind() == "attribute" && up.child_by_field_name("attribute") == Some(*node);
                let whole = if is_key { up } else { *node };
                if !is_key && (!here.is_name(*node) || up.kind() == "function_definition") {
                    continue;
                }
                // `line.send("paid")` after `line = Line(ws)`.
                let known = class
                    .filter(|_| is_key && (is_one_of_many || COMMON.contains(&name)))
                    .and_then(|_| self.method_of(at, whole));
                if known.is_some_and(|known| known != (file, function)) {
                    continue;
                }
                let is_it = match class {
                    None => self.names_in(at, whole) == Some((file, name)),
                    Some(class) => {
                        let object = whole.child_by_field_name("object");
                        let object = object.map(|o| here.text(o));
                        let is_own = matches!(object, Some("self" | "cls"))
                            && at == file
                            && here.above(whole, &["class_definition"]) == Some(class);
                        let is_rare = !is_one_of_many && !COMMON.contains(&name);
                        is_own || known.is_some() || is_key && is_rare
                    }
                };
                if !is_it {
                    // Another object may have a method of this name, and it may be this one.
                    let call = here.up(whole).filter(|call| call.kind() == "call");
                    let fits = call.is_none_or(|call| self.fits((at, call), (file, function)));
                    found.complete &= !(is_key && class.is_some() && fits);
                    continue;
                }
                let call = here.up(whole).filter(|call| {
                    call.kind() == "call" && call.child_by_field_name("function") == Some(whole)
                });
                match call {
                    Some(call) if self.gives_its_own((at, call), (file, function)) => {}
                    Some(call) => found.all.push((at, call)),
                    None => found.complete = false,
                }
            }
        }
        Some(found)
    }

    /// `self.ws.send_json(data)` inside `def send_json(self, data)`: it gives what it was given,
    /// so it brings nothing new, whatever it calls.
    fn gives_its_own(&self, (at, call): In<'t>, (file, function): In<'t>) -> bool {
        let here = &self.files[at];
        if at != file || here.above(call, &["function_definition"]) != Some(function) {
            return false;
        }
        let list = function.child_by_field_name("parameters");
        let own: Vec<&str> = list
            .into_iter()
            .flat_map(named_children)
            .filter_map(|p| here.name_of_parameter(p))
            .filter(|name| !matches!(*name, "self" | "cls"))
            .collect();
        let given = Arguments::of(here, call);
        let is_same = |(index, value): (usize, &Node<'t>)| {
            let name = here.text(*value);
            value.kind() == "identifier"
                && own.get(index) == Some(&name)
                && here
                    .scopes
                    .value_in(Some(function.start_byte()), name)
                    .is_none()
        };
        !given.is_open
            && !given.plain.is_empty()
            && given
                .named
                .iter()
                .all(|(name, value)| here.text(*value) == *name)
            && given.plain.iter().enumerate().all(is_same)
    }

    /// The calls of a function that stands in another one: by its name, and where it is handed
    /// to: `await work(tell)` with `async def work(tell): await tell(...)`.
    fn runs_inside(
        &self,
        at: usize,
        function: Node<'t>,
        around: Node<'t>,
        name: &'t str,
        found: &mut Calls<'t>,
    ) {
        let here = &self.files[at];
        for node in here.names.get(name).into_iter().flatten() {
            let is_it = here.is_name(*node) && here.scopes.around(*node, name) == Some(around);
            let Some(up) = here.up(*node).filter(|up| is_it && *up != function) else {
                continue;
            };
            let call = match up.kind() {
                "call" if up.child_by_field_name("function") == Some(*node) => {
                    found.all.push((at, up));
                    continue;
                }
                "argument_list" => here.up(up),
                "keyword_argument" => here.up(up).and_then(|list| here.up(list)),
                _ => None,
            };
            match call.and_then(|call| self.runs_of_a_parameter((at, call), *node)) {
                Some(runs) => found.all.extend(runs),
                None => found.complete = false,
            }
        }
    }

    /// The calls of the parameter that `call` gives the value `node`. `None` when the code
    /// doesn't show all that is done with it.
    fn runs_of_a_parameter(&self, (at, call): In<'t>, node: Node<'t>) -> Option<Vec<In<'t>>> {
        let called = call.child_by_field_name("function")?;
        let (target, function) = self.function_behind(at, called)?;
        let of = &self.files[target];
        let parameters = named_children(function.child_by_field_name("parameters")?);
        let is_object = |p: &Node<'t>| matches!(of.name_of_parameter(*p), Some("self" | "cls"));
        let first = usize::from(parameters.first().is_some_and(is_object));
        let given = Arguments::of(&self.files[at], call);
        let name = match given.plain.iter().position(|one| *one == node) {
            Some(index) => of.name_of_parameter(*parameters.get(index + first)?)?,
            None => given.named.iter().find(|(_, one)| *one == node)?.0,
        };
        let mut found = Vec::new();
        for place in of.names.get(name)? {
            if !of.is_name(*place) || of.scopes.around(*place, name) != Some(function) {
                continue;
            }
            let up = of.up(*place)?;
            match up.kind() {
                "call" if up.child_by_field_name("function") == Some(*place) => {
                    found.push((target, up));
                }
                "if_statement" | "comparison_operator" | "not_operator" | "boolean_operator" => {}
                _ if of.up(up).is_some_and(|list| list == function) || up == function => {}
                "parameters"
                | "typed_parameter"
                | "default_parameter"
                | "typed_default_parameter" => {}
                _ => return None,
            }
        }
        (!found.is_empty()).then_some(found)
    }

    /// Whether a method can take the values of a call.
    fn fits(&self, (at, call): In<'t>, (file, function): In<'t>) -> bool {
        let given = Arguments::of(&self.files[at], call);
        let list = function.child_by_field_name("parameters");
        let list = list.map(named_children).unwrap_or_default();
        let takes_any = list
            .iter()
            .any(|p| self.files[file].name_of_parameter(*p).is_none());
        // The first one is the object itself.
        let of_values = list.get(1..).unwrap_or_default();
        let needed = of_values.iter();
        let needed = needed.filter(|p| p.child_by_field_name("value").is_none());
        let given_now = given.plain.len() + given.named.len();
        given.is_open || takes_any || (needed.count()..=of_values.len()).contains(&given_now)
    }

    /// Whether functions of this name take different values. Those that take the same ones are
    /// one thing with several bodies.
    fn is_one_of_many(&self, name: &str) -> bool {
        let mut known: BTreeSet<Vec<&str>> = BTreeSet::new();
        for file in &self.files {
            for node in file.names.get(name).into_iter().flatten() {
                let function = file.up(*node).filter(|up| {
                    up.kind() == "function_definition"
                        && up.child_by_field_name("name") == Some(*node)
                });
                let list = function.and_then(|f| f.child_by_field_name("parameters"));
                let names = list.into_iter().flat_map(named_children);
                if list.is_some() {
                    known.insert(names.filter_map(|p| file.name_of_parameter(p)).collect());
                }
            }
        }
        known.len() > 1
    }
}

/// The calls of a function.
pub(super) struct Calls<'t> {
    pub(super) all: Vec<In<'t>>,
    pub(super) complete: bool,
    /// Whether its first parameter is the object it is called on.
    pub(super) of_object: bool,
}

impl<'t> File<'t> {
    pub(super) fn name_of_parameter(&self, node: Node<'t>) -> Option<&'t str> {
        match node.kind() {
            "identifier" => Some(self.text(node)),
            "typed_parameter" => named_children(node).first().map(|n| self.text(*n)),
            "default_parameter" | "typed_default_parameter" => {
                node.child_by_field_name("name").map(|n| self.text(n))
            }
            _ => None,
        }
    }
}
