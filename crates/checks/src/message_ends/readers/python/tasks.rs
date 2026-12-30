//! Celery: a task is defined with a decorator, and started by its function or by its name.
//!
//! A task that nobody starts in the code is no fault: a schedule in a database, a person or another
//! program may start it. A name that no task has is one, and so are values that the function
//! doesn't take.

use super::callers::In;
use super::started::Started;
use super::*;
use crate::message_ends::fields::{Given, Need, Shape, What};

pub(in crate::message_ends) const TASKS: Road = Road {
    name: "Celery tasks",
    back: None,
    any_case: false,
    takes_whole_channels: false,
    names_say_enough: true,
    signs: &["celery"],
};

/// Imports that lead to other imports.
const MAX_HOPS: usize = 5;
const NOT_NEEDED: OtherEnd = OtherEnd::NotNeeded;
const UNSEEN: &str = "a task is started here, and the code does not show which one";
const ELSEWHERE: &str = "the task may belong to another package or program";

/// A function that is a task.
struct Task<'t> {
    file: usize,
    function: Node<'t>,
    name: String,
    /// Texts in the classes the task is based on. They may take a value of this name or give it.
    of_base: HashSet<String>,
    body: Body,
}

/// What the class of a task makes of the values it is started with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Values {
    Same,
    /// It isn't shown.
    NotShown,
    Changed,
}

/// Whether the text of a file has to do with Celery.
pub(super) fn is_named_in(text: &str) -> bool {
    text.contains("celery") || text.contains("Celery")
}

/// Whether a file may define a task, start one, or hand one on.
pub(super) fn may_hold_one(path: &str, text: &str) -> bool {
    const SIGNS: &[&str] = &[
        "elery",
        "task",
        "Task",
        ".delay",
        ".apply_async",
        ".s(",
        ".si(",
        ".signature(",
        ".subtask(",
    ];
    path.ends_with("__init__.py") || SIGNS.iter().any(|sign| text.contains(sign))
}

impl<'t> Walk<'t> {
    pub(super) fn tasks(&mut self) {
        let tasks = self.all_tasks();
        if tasks.is_empty() {
            return;
        }
        let mut by_function: HashMap<(usize, &'t str), usize> = HashMap::new();
        for (at, task) in tasks.iter().enumerate() {
            let name = task.function.child_by_field_name("name");
            let name = name.map_or("", |name| self.files[task.file].text(name));
            by_function.insert((task.file, name), at);
            self.ends.push(End {
                side: Side::Receives,
                road: TASKS,
                channel: Pattern::any(),
                name: Pattern::text(&task.name),
                other_end: NOT_NEEDED,
                handler: None,
                proven: !self.files[task.file].is_broken(),
                not_shown: None,
                body: task.body.clone(),
                repo: self.repo.to_string(),
                place: self.place(task.file, name_or(task.function)),
            });
        }
        for at in 0..self.files.len() {
            self.starts_by_function(at, &tasks, &by_function);
            self.starts_by_name(at, &tasks);
        }
    }

    // ── tasks ────────────────────────────────────────────────────────────────

    fn all_tasks(&self) -> Vec<Task<'t>> {
        let is_every_changed = self.changes_every_task();
        let mut found = Vec::new();
        for (at, file) in self.files.iter().enumerate() {
            let whole = file.nodes.iter();
            for whole in whole.filter(|node| node.kind() == "decorated_definition") {
                let function = whole.child_by_field_name("definition");
                let function = function.filter(|f| f.kind() == "function_definition");
                let Some(function) = function else {
                    continue;
                };
                let decorators = named_children(*whole).into_iter();
                let decorators = decorators.filter(|d| d.kind() == "decorator");
                let decorators: Vec<Node<'t>> = decorators
                    .filter_map(|d| named_children(d).first().copied())
                    .collect();
                let of = decorators.iter().find(|d| self.makes_a_task(at, **d));
                if let Some(of) = of {
                    found.push(self.task(at, function, *of, &decorators, is_every_changed));
                }
            }
        }
        found
    }

    /// `@app.task`, `@shared_task(bind=True)`.
    fn makes_a_task(&self, at: usize, decorator: Node<'t>) -> bool {
        let file = &self.files[at];
        let called = decorator
            .child_by_field_name("function")
            .unwrap_or(decorator);
        if let Some((module, name, _)) = file.outside(called) {
            if module.split('.').next() == Some("celery") {
                return matches!(name, "shared_task" | "task" | "periodic_task");
            }
        }
        if called.kind() != "attribute" {
            return false;
        }
        let key = called.child_by_field_name("attribute");
        let key = key.map_or("", |k| file.text(k));
        let object = called.child_by_field_name("object");
        matches!(key, "task" | "periodic_task") && object.is_some_and(|o| self.is_celery(at, o))
    }

    /// Whether an object is the app of Celery: it is made by something that is called so.
    fn is_celery(&self, at: usize, object: Node<'t>) -> bool {
        let is_so = |text: &str| text.contains("celery") || text.contains("Celery");
        let file = &self.files[at];
        if file
            .outside(object)
            .is_some_and(|(module, ..)| is_so(module))
        {
            return true;
        }
        let Some((target, name)) = self.definition(at, object) else {
            return is_so(file.text(object));
        };
        let value = self.files[target].scopes.value_in(None, name);
        let made = value.and_then(|value| value.child_by_field_name("function"));
        is_so(name) || made.is_some_and(|made| is_so(self.files[target].text(made)))
    }

    /// Where a name that may be imported on the way is defined.
    pub(super) fn definition(&self, at: usize, node: Node<'t>) -> Option<(usize, &'t str)> {
        let (mut at, mut name) = self.names_in(at, node)?;
        for _ in 0..MAX_HOPS {
            let file = &self.files[at];
            let mut imports = file.scopes.imports();
            let next = imports.find(|(scope, local, _)| scope.is_none() && *local == name);
            let Some((_, _, (module, Some(of)))) = next else {
                // `from .orders import *`
                let mut stars = file.stars.iter().filter_map(|m| self.file_of(at, m));
                let has_it = |file: &usize| self.files[*file].names.contains_key(name);
                let from = match file.names.contains_key(name) {
                    true => None,
                    false => stars.find(has_it),
                };
                match from {
                    Some(from) => at = from,
                    None => return Some((at, name)),
                }
                continue;
            };
            let (file, false) = self.imported(at, module, of)? else {
                return None;
            };
            (at, name) = (file, *of);
        }
        None
    }

    fn task(
        &self,
        at: usize,
        function: Node<'t>,
        of: Node<'t>,
        decorators: &[Node<'t>],
        is_every_changed: bool,
    ) -> Task<'t> {
        let file = &self.files[at];
        let options = Arguments::of(file, of);
        let option = |name: &str| {
            let mut all = options.named.iter();
            all.find(|(key, _)| *key == name).map(|(_, value)| *value)
        };
        let own = file.text(name_or(function));
        let name = option("name").and_then(|name| match name.kind() {
            "string" => file.plain_text(name),
            _ => None,
        });
        let name = name.unwrap_or_else(|| format!("{}.{own}", self.module_of(file.path)));
        // A decorator of our own may give the function other values.
        let is_ours = decorators.iter().any(|other| {
            let called = other.child_by_field_name("function").unwrap_or(*other);
            let known = self.definition(at, called).filter(|_| *other != of);
            known.is_some_and(|(file, name)| {
                let of = &self.files[file];
                let mut made = of.functions_called(name);
                made.any(|function| !is_a_plain_wrapper(of, function))
            })
        });
        let is_bound = option("bind").is_some_and(|value| file.text(value) == "True");
        let first = function
            .child_by_field_name("parameters")
            .and_then(|list| named_children(list).first().copied())
            .and_then(|first| file.name_of_parameter(first));
        let skip = usize::from(is_bound && first != Some("self"));
        let mut of_base = HashSet::new();
        let mut values = Values::Same;
        if let Some(base) = option("base") {
            values = self.texts_of_class(at, base, &mut of_base, MAX_HOPS);
        }
        let body = match is_ours || values != Values::Same || is_every_changed {
            true => Body::NotShown,
            false => self.taken(at, function, skip),
        };
        Task {
            file: at,
            function,
            name,
            body: without(body, &of_base),
            of_base,
        }
    }

    /// `app.Task = Own`, `Celery(task_cls=Own)` with a class that changes the values.
    fn changes_every_task(&self) -> bool {
        self.files.iter().enumerate().any(|(at, file)| {
            file.nodes.iter().any(|node| {
                let field = |name: &str| node.child_by_field_name(name);
                let class = match node.kind() {
                    "assignment" => {
                        let key = field("left").and_then(|l| l.child_by_field_name("attribute"));
                        let is_it = key.is_some_and(|key| file.text(key) == "Task");
                        field("right").filter(|_| is_it)
                    }
                    "keyword_argument" => {
                        let is_it = field("name").is_some_and(|n| file.text(n) == "task_cls");
                        field("value").filter(|_| is_it)
                    }
                    _ => None,
                };
                let mut texts = HashSet::new();
                let class = class.filter(|class| self.definition(at, *class).is_some());
                let values = class.map(|c| self.texts_of_class(at, c, &mut texts, MAX_HOPS));
                values == Some(Values::Changed)
            })
        })
    }

    /// The texts in a class of the repository and in those it is based on, and what they make of the
    /// values of a start.
    fn texts_of_class(
        &self,
        at: usize,
        class: Node<'t>,
        found: &mut HashSet<String>,
        left: usize,
    ) -> Values {
        let known = self.definition(at, class).zip(left.checked_sub(1));
        let Some(((file, name), left)) = known else {
            // Of a package only the one of Celery itself is known.
            let of = self.files[at].outside(class);
            let is_known = of.is_some_and(|(module, ..)| is_named_in(module));
            return match is_known || self.is_task_of_celery(at, class) {
                true => Values::Same,
                false => Values::NotShown,
            };
        };
        let of = &self.files[file];
        let class = of.nodes.iter().find(|n| {
            n.kind() == "class_definition"
                && n.child_by_field_name("name").map(|n| of.text(n)) == Some(name)
        });
        let Some(class) = class else {
            // `Base = app.Task`
            let value = of.scopes.value_in(None, name);
            return match value.is_some_and(|value| self.is_task_of_celery(file, value)) {
                true => Values::Same,
                false => Values::NotShown,
            };
        };
        let texts = descendants(*class).into_iter();
        found.extend(texts.filter_map(|node| of.plain_text(node)));
        let bases = class.child_by_field_name("superclasses");
        let mut values = match changes_values(of, *class) {
            true => Values::Changed,
            false => Values::Same,
        };
        for base in bases.into_iter().flat_map(named_children) {
            if base.kind() != "keyword_argument" && of.text(base) != "object" {
                values = values.max(self.texts_of_class(file, base, found, left));
            }
        }
        values
    }

    /// `Task` of Celery, `app.Task`, `celery.Task`.
    fn is_task_of_celery(&self, at: usize, class: Node<'t>) -> bool {
        let file = &self.files[at];
        let object = class.child_by_field_name("object");
        let key = class.child_by_field_name("attribute");
        key.is_some_and(|key| file.text(key) == "Task")
            && object.is_some_and(|object| self.is_celery(at, object))
    }

    /// `shop.orders.tasks` for `src/shop/orders/tasks.py`: the folders that are packages.
    pub(super) fn module_of(&self, path: &str) -> String {
        let path = path.strip_suffix(".py").unwrap_or(path);
        let parts: Vec<&str> = path.split('/').collect();
        let mut first = parts.len() - 1;
        while first > 0
            && self
                .paths
                .contains(format!("{}/__init__.py", parts[..first].join("/")).as_str())
        {
            first -= 1;
        }
        let parts = parts[first..].iter().filter(|part| **part != "__init__");
        parts.copied().collect::<Vec<&str>>().join(".")
    }

    // ── what starts them ─────────────────────────────────────────────────────

    /// `send_receipt.delay(order.id)` and its relatives.
    fn starts_by_function(
        &mut self,
        at: usize,
        tasks: &[Task<'t>],
        by_function: &HashMap<(usize, &'t str), usize>,
    ) {
        const STARTS: &[&str] = &[
            "delay",
            "apply_async",
            "delay_on_commit",
            "apply_async_on_commit",
            "apply",
            "s",
            "si",
            "signature",
            "subtask",
        ];
        for method in STARTS {
            let named = self.files[at].names.get(method);
            for node in named.cloned().unwrap_or_default() {
                let file = &self.files[at];
                let member = file.up(node).filter(|up| {
                    up.kind() == "attribute" && up.child_by_field_name("attribute") == Some(node)
                });
                let object = member.and_then(|m| m.child_by_field_name("object"));
                let call = member.and_then(|m| file.up(m)).filter(|call| {
                    call.kind() == "call" && call.child_by_field_name("function") == member
                });
                // `partial(send_receipt.delay, order.id)`
                let later = member.and_then(|member| {
                    let call = file.up(file.up(member)?)?;
                    let of = call.child_by_field_name("function").map(|f| file.text(f));
                    let is_first = Arguments::of(file, call).plain.first() == Some(&member);
                    (is_first && matches!(of, Some("partial" | "functools.partial")))
                        .then_some(call)
                });
                let started = object.filter(|_| call.or(later).is_some());
                let started = started.map(|object| self.started(at, object, by_function));
                let mut started = started.unwrap_or_default();
                // `text.s(1)` may be anything, unless a chain or a start is around it.
                let is_signature =
                    || call.is_some_and(|call| self.given_before(at, call, MAX_HOPS).is_some());
                if matches!(*method, "s" | "si" | "signature" | "subtask" | "apply")
                    && !started.iter().any(|one| matches!(one, Started::Task(_)))
                    && !is_signature()
                {
                    started.clear();
                }
                let is_seen = is_start(method) || matches!(*method, "s" | "si") && is_signature();
                if call.is_some() && started.is_empty() && is_seen {
                    // `pay.s(1).delay()`, `(pay.s(1) | tell.s()).delay()`
                    let is_signature = object.is_some_and(|object| {
                        let of = object.child_by_field_name("function").unwrap_or(object);
                        let of = of
                            .child_by_field_name("attribute")
                            .map(|key| file.text(key));
                        object.kind() == "parenthesized_expression"
                            && file.text(object).contains('|')
                            || matches!(of, Some("s" | "si" | "signature"))
                                && object.kind() == "call"
                    });
                    let object = object.map_or("", |object| file.text(object));
                    // `super().apply_async(..)`, `chain(..).delay()`: what they start is seen.
                    let is_seen = ["super(", "chain(", "group(", "chord("];
                    if !is_signature
                        && object != "self"
                        && !is_seen.iter().any(|of| object.starts_with(of))
                    {
                        self.starts_unseen(at, node);
                    }
                }
                let Some(call) = call.or(later) else {
                    continue;
                };
                let none = HashSet::new();
                for one in started {
                    let (name, of_base) = match &one {
                        Started::Task(task) => (&tasks[*task].name, &tasks[*task].of_base),
                        Started::Gone(name) => (name, &none),
                    };
                    let given = self.values_of_start((at, call), later.is_some(), method, of_base);
                    self.starts((at, call), name, given, OtherEnd::InTheCode);
                }
            }
        }
    }

    /// A start of which the code does not show the task.
    fn starts_unseen(&mut self, at: usize, node: Node<'t>) {
        self.gaps.push(Gap {
            repo: self.repo.to_string(),
            place: self.place(at, node),
            why: UNSEEN.to_string(),
            side: Some(Side::Sends),
            road: Some(TASKS.name),
            channel: Pattern::any(),
            name: Pattern::any(),
            is_channel_in_text: false,
            is_built: false,
        });
    }

    fn starts(&mut self, (at, node): In<'t>, name: &str, given: Given, other_end: OtherEnd) {
        self.ends.push(End {
            side: Side::Sends,
            road: TASKS,
            channel: Pattern::any(),
            name: Pattern::text(name),
            other_end,
            handler: None,
            proven: !self.files[at].is_broken(),
            not_shown: None,
            body: Body::Given(given),
            repo: self.repo.to_string(),
            place: self.place(at, node),
        });
    }

    fn values_of_start(
        &self,
        (at, call): In<'t>,
        is_later: bool,
        method: &str,
        of_base: &HashSet<String>,
    ) -> Given {
        let mut arguments = Arguments::of(&self.files[at], call);
        if is_later {
            // The first one is the start itself.
            arguments.plain.remove(0);
        }
        let mut given = match method {
            "delay" | "delay_on_commit" | "s" | "si" => {
                let mut given = Given {
                    open: arguments.is_open,
                    ..Given::default()
                };
                for value in arguments.plain {
                    given.values.push(self.shape((at, value), None, 4));
                }
                for (name, value) in arguments.named {
                    let shape = self.shape((at, value), None, 4);
                    given.named.insert(name.to_string(), shape);
                }
                given
            }
            _ => self.values_apart(at, arguments.get(0, "args"), arguments.get(1, "kwargs")),
        };
        given.open |= arguments.is_open;
        // What came before it in a chain is given too, ahead of its own values.
        if matches!(method, "s" | "signature" | "subtask") {
            match self.given_before(at, call, MAX_HOPS) {
                Some(before) if !given.open => {
                    let own = std::mem::take(&mut given.values);
                    given.values = vec![Shape::Unknown; before];
                    given.values.extend(own);
                }
                _ => given.open = true,
            }
        }
        given.named.retain(|name, _| !of_base.contains(name));
        given
    }

    /// How many values a signature gets before its own when it runs, or `None` when its place
    /// doesn't say: `chain(load.s(1), mail.s())`, `load.s(1) | mail.s()`, `mail.s(1).delay()`.
    fn given_before(&self, at: usize, signature: Node<'t>, left: usize) -> Option<usize> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        let mut node = signature;
        let mut up = file.up(node)?;
        while up.kind() == "parenthesized_expression" {
            (node, up) = (up, file.up(up)?);
        }
        let plain = |call: Node<'t>| {
            let given = Arguments::of(file, call);
            (!given.is_open && given.named.is_empty()).then_some(given.plain.len())
        };
        match up.kind() {
            "call" if up.child_by_field_name("function") == Some(node) => plain(up),
            "attribute" => {
                let method = file.text(up.child_by_field_name("attribute")?);
                let call = file.up(up)?;
                (call.kind() == "call").then_some(())?;
                let given = plain(call)?;
                match method {
                    "delay" => Some(given),
                    "apply_async" if given == 0 => Some(0),
                    _ => None,
                }
            }
            "binary_operator" if file.text(up.child_by_field_name("operator")?) == "|" => {
                match up.child_by_field_name("right") == Some(node) {
                    true => Some(1),
                    false => self.given_before(at, up, left),
                }
            }
            "keyword_argument" => {
                (file.text(up.child_by_field_name("name")?) == "link").then_some(1)
            }
            // `group(pay.s(order) for order in orders)`
            "generator_expression" | "list_comprehension"
                if up.child_by_field_name("body") == Some(node) =>
            {
                let over = file.up(up)?;
                let is_only = match over.kind() {
                    "call" => over.child_by_field_name("arguments") == Some(up),
                    _ => named_children(over).first() == Some(&up),
                };
                let call = file.above(over, &["call"]).filter(|_| is_only)?;
                let called = file.text(call.child_by_field_name("function")?);
                match called.rsplit('.').next()? {
                    "group" => self.given_before(at, call, left),
                    "chord" => Some(0),
                    _ => None,
                }
            }
            // `chain([load.s(1), mail.s()])`, `chain(*[..])`
            "list" | "tuple" => {
                let mut over = file.up(up)?;
                if over.kind() == "list_splat" {
                    over = file.up(over)?;
                }
                let is_only = over.kind() == "argument_list" && named_children(over).len() == 1;
                let is_first = over.kind() == "argument_list"
                    && file.text(file.up(over)?.child_by_field_name("function")?) == "chord"
                    && file.up(up) == Some(over)
                    && named_children(over).first() == Some(&up);
                if is_first {
                    return Some(0);
                }
                let index = named_children(up).into_iter().position(|one| one == node)?;
                let all_plain = named_children(up)
                    .iter()
                    .all(|one| one.kind() != "list_splat");
                (is_only && all_plain).then_some(())?;
                self.given_in(at, file.up(over)?, index, left)
            }
            "argument_list" => {
                let given = named_children(up);
                let index = given.iter().position(|given| *given == node)?;
                let is_known = !given[..index].iter().any(|one| one.kind() == "list_splat");
                is_known.then_some(())?;
                self.given_in(at, file.up(up)?, index, left)
            }
            _ => None,
        }
    }

    /// The same for the signature with this number in a chain, a group or a chord.
    fn given_in(&self, at: usize, call: Node<'t>, index: usize, left: usize) -> Option<usize> {
        let called = call.child_by_field_name("function")?;
        let name = |node: Node<'t>| self.files[at].text(node).rsplit('.').next().unwrap_or("");
        // `chord(header)(mail.s())`
        if called.kind() == "call" {
            let of = name(called.child_by_field_name("function")?);
            return (of == "chord" && index == 0).then_some(1);
        }
        match name(called) {
            "chain" if index > 0 => Some(1),
            "chain" | "group" => self.given_before(at, call, left),
            "chord" if index == 1 => Some(1),
            _ => None,
        }
    }

    /// `args=(1, 2), kwargs={"to": 3}`
    fn values_apart(&self, at: usize, args: Option<Node<'t>>, kwargs: Option<Node<'t>>) -> Given {
        let mut given = Given::default();
        let file = &self.files[at];
        let args = args.map(|args| match args.kind() {
            "identifier" => {
                let name = file.text(args);
                let scope = file.scopes.around(args, name).map(|s| s.start_byte());
                file.scopes.value_in(scope, name).unwrap_or(args)
            }
            _ => args,
        });
        match args {
            None => {}
            Some(args) if matches!(args.kind(), "tuple" | "list") => {
                for value in named_children(args) {
                    given.open |= value.kind() == "list_splat";
                    given.values.push(self.shape((at, value), None, 4));
                }
            }
            Some(args) => given.open = args.kind() != "none",
        }
        match kwargs.map(|kwargs| self.shape((at, kwargs), None, 4)) {
            None | Some(Shape::Nothing) => {}
            Some(Shape::Fields(fields)) => {
                given.open |= fields.open;
                given.named = fields.all;
            }
            Some(_) => given.open = true,
        }
        given
    }

    /// `app.send_task("shop.tasks.pay")`, `signature("shop.tasks.pay")` and the entries of a
    /// schedule: `{"task": "shop.tasks.pay", "schedule": 30}`.
    fn starts_by_name(&mut self, at: usize, tasks: &[Task<'t>]) {
        for index in 0..self.files[at].nodes.len() {
            let node = self.files[at].nodes[index];
            let file = &self.files[at];
            let mut is_sent = false;
            let (name, given) = match node.kind() {
                "call" => {
                    let Some(called) = node.child_by_field_name("function") else {
                        continue;
                    };
                    let is_it = match called.kind() {
                        "attribute" => {
                            let key = called.child_by_field_name("attribute");
                            matches!(key.map(|k| file.text(k)), Some("send_task" | "signature"))
                        }
                        _ => file.outside(called).is_some_and(|(module, name, _)| {
                            is_named_in(module) && matches!(name, "signature" | "subtask")
                        }),
                    };
                    let arguments = Arguments::of(file, node);
                    let name = arguments.plain.first().copied().filter(|_| is_it);
                    let Some(name) = name else {
                        continue;
                    };
                    let mut given =
                        self.values_apart(at, arguments.get(1, "args"), arguments.get(2, "kwargs"));
                    is_sent = file.text(called).ends_with("send_task");
                    given.open |= arguments.is_open || !is_sent;
                    (name, given)
                }
                "dictionary" => {
                    let field = |name: &str| {
                        let mut pairs = named_children(node).into_iter();
                        let pair = pairs.find(|pair| {
                            let key = pair.child_by_field_name("key");
                            key.and_then(|key| file.plain_text(key)).as_deref() == Some(name)
                        });
                        pair?.child_by_field_name("value")
                    };
                    let (Some(name), Some(_)) = (field("task"), field("schedule")) else {
                        continue;
                    };
                    (name, self.values_apart(at, field("args"), field("kwargs")))
                }
                _ => continue,
            };
            let Some(text) = self.name_of(at, name).plain().map(ToString::to_string) else {
                if is_sent {
                    self.starts_unseen(at, name);
                }
                continue;
            };
            self.mark_read(at, name);
            let (known, other_end) = self.task_called(&text, tasks);
            self.starts((at, name), &known, given, other_end);
        }
    }

    /// The name of the task that a text means, and whether it has to be in the code.
    fn task_called(&self, text: &str, tasks: &[Task<'t>]) -> (String, OtherEnd) {
        let is_end = |whole: &str, end: &str| {
            whole
                .strip_suffix(end)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        };
        let mut known = tasks.iter().map(|task| &task.name);
        if let Some(name) = known.find(|name| is_end(name, text) || is_end(text, name)) {
            return (name.clone(), OtherEnd::InTheCode);
        }
        // A function that is there and is made a task in a way that isn't read.
        let (module, function) = text.rsplit_once('.').unwrap_or(("", text));
        let is_function = self
            .texts
            .iter()
            .any(|(path, text)| is_end(&self.module_of(path), module) && defines(text, function));
        // The module is ours, and it has nothing of this name.
        let of = self.file_of_module(module).map(|file| &self.files[file]);
        let is_gone = of.is_some_and(|file| {
            file.stars.is_empty() && !file.is_broken() && !file.names.contains_key(function)
        });
        let first = |name: &str| name.split('.').next().unwrap_or(name).to_string();
        let is_ours = is_gone
            || tasks.iter().any(|task| {
                first(&task.name) == first(text) || near::distance(&task.name, text).is_some()
            });
        let other_end = match is_ours && !is_function {
            true => OtherEnd::InTheCode,
            false => OtherEnd::Outside(ELSEWHERE),
        };
        (text.to_string(), other_end)
    }
}

/// Whether a class of tasks gives the function other values than those of the start.
/// `super().delay(*args, **kwargs)` and `self.run(*args, **kwargs)` hand them on as they are.
fn changes_values<'t>(file: &File<'t>, class: Node<'t>) -> bool {
    const WAYS: &[&str] = &[
        "delay",
        "apply_async",
        "apply",
        "__call__",
        "s",
        "si",
        "signature",
        "subtask",
        "delay_on_commit",
        "apply_async_on_commit",
    ];
    let functions = descendants(class).into_iter();
    let mut functions = functions.filter(|node| {
        let name = node.child_by_field_name("name");
        node.kind() == "function_definition" && name.is_some_and(|n| WAYS.contains(&file.text(n)))
    });
    functions.any(|function| !hands_values_on(file, function, false))
}

/// Whether a function hands the values it gets on as they are: `run(*args, **kwargs)`.
fn hands_values_on<'t>(file: &File<'t>, function: Node<'t>, is_wrapper: bool) -> bool {
    let list = function.child_by_field_name("parameters");
    let mut list = list.map(named_children).unwrap_or_default();
    let is_self = |node: &Node<'t>| file.name_of_parameter(*node) == Some("self");
    if !is_wrapper || list.first().is_some_and(is_self) {
        list = list.split_off(list.len().min(1));
    }
    // `def delay(self, order)` says what comes first itself.
    if list.iter().any(|node| node.kind() == "identifier") {
        return false;
    }
    let names = list.iter().filter_map(|p| file.name_of_parameter(*p));
    let names: Vec<&str> = names.collect();
    let is_value = |name: &str| names.contains(&name) || matches!(name, "args" | "kwargs");
    let Some(body) = function.child_by_field_name("body") else {
        return false;
    };
    let mut is_handed_on = false;
    for node in descendants(body) {
        if node.kind() != "identifier" || !is_value(file.text(node)) {
            continue;
        }
        match use_of_values(file, node, &is_value) {
            Use::Asks => {}
            Use::HandsOn => is_handed_on = true,
            Use::Changes => return false,
        }
    }
    is_handed_on
}

/// Whether a file has a function, a class or a value of this name.
fn defines(text: &str, name: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start();
        let line = line.strip_prefix("async ").unwrap_or(line);
        let of = ["def ", "class "]
            .iter()
            .find_map(|word| line.strip_prefix(word));
        let is_set = of.is_none();
        let rest = of.unwrap_or(line).strip_prefix(name).map(str::trim_start);
        rest.is_some_and(|rest| match is_set {
            true => rest.starts_with(['=', ':']),
            false => rest.starts_with(['(', ':', '[']),
        })
    })
}

/// Whether the function that a decorator makes of another one hands its values on as they are.
fn is_a_plain_wrapper<'t>(file: &File<'t>, decorator: Node<'t>) -> bool {
    let inner = decorator.child_by_field_name("body").map(descendants);
    let mut inner = inner.into_iter().flatten().filter(|node| {
        let list = node.child_by_field_name("parameters");
        let list = list.map(named_children).unwrap_or_default();
        node.kind() == "function_definition"
            && list.iter().any(|p| p.kind() == "list_splat_pattern")
    });
    match (inner.next(), inner.next()) {
        (Some(only), None) => hands_values_on(file, only, true),
        _ => false,
    }
}

/// The same, and it leaves what is in the values alone too: `args[0]["trace"] = 1` puts a field in
/// the message, and `enrich(args[0])` may.
pub(super) fn leaves_the_message<'t>(file: &File<'t>, decorator: Node<'t>) -> bool {
    let all = decorator.child_by_field_name("body").map(descendants);
    let mut all = all.into_iter().flatten().filter(|node| {
        let of = file.up(*node).map_or("", |up| up.kind());
        let is_value = matches!(file.text(*node), "args" | "kwargs");
        let is_declared = matches!(of, "list_splat_pattern" | "dictionary_splat_pattern");
        node.kind() == "identifier" && is_value && !is_declared
    });
    is_a_plain_wrapper(file, decorator) && all.all(|node| only_looks(file, node))
}

fn only_looks<'t>(file: &File<'t>, node: Node<'t>) -> bool {
    let mut node = node;
    while let Some(up) = file.up(node) {
        let is = |field: &str| up.child_by_field_name(field) == Some(node);
        match up.kind() {
            // `f(*args, **kwargs)`
            "list_splat" | "dictionary_splat" => return true,
            "subscript" if is("value") => {}
            // `args[0].get("room")`
            "attribute" if is("object") => {
                let key = up.child_by_field_name("attribute");
                return key.is_some_and(|key| file.text(key) == "get");
            }
            "comparison_operator" | "if_statement" | "not_operator" | "boolean_operator" => {
                return true
            }
            "argument_list" => {
                let call = file.up(up);
                let called = call.and_then(|call| call.child_by_field_name("function"));
                let called = called.map_or("", |called| file.text(called));
                return matches!(called, "print" | "len" | "repr" | "str" | "isinstance")
                    || called.contains("log");
            }
            _ => return false,
        }
        node = up;
    }
    false
}

/// What a class of tasks does with the values of a start in one place.
enum Use {
    Asks,
    HandsOn,
    Changes,
}

fn use_of_values<'t>(file: &File<'t>, node: Node<'t>, is_value: &dyn Fn(&str) -> bool) -> Use {
    let mut node = node;
    loop {
        let Some(up) = file.up(node) else {
            return Use::Changes;
        };
        let field = |name: &str| up.child_by_field_name(name);
        match up.kind() {
            "list_splat" | "dictionary_splat" | "parenthesized_expression" => node = up,
            // `args[0] = event`, `del kwargs["event_id"]`: as many as before, or under a name
            // that the class has as a text.
            "subscript" => {
                let key = field("subscript");
                let is_known = key
                    .is_some_and(|key| key.kind() == "integer" || file.plain_text(key).is_some());
                return if is_known { Use::Asks } else { Use::Changes };
            }
            // `kwargs.get("shop")`
            "attribute" => {
                let key = field("attribute").map_or("", |key| file.text(key));
                let is_known = matches!(key, "get" | "pop" | "items" | "keys" | "values");
                return if is_known { Use::Asks } else { Use::Changes };
            }
            "comparison_operator" | "if_statement" | "not_operator" | "boolean_operator" => {
                return Use::Asks
            }
            // `args = list(args)`. The other side is looked at where the name stands in it.
            "assignment" => {
                let holds_one = |side| {
                    let side: Option<Node<'_>> = field(side);
                    let mut all = side.into_iter().flat_map(descendants);
                    all.any(|part| part.kind() == "identifier" && is_value(file.text(part)))
                };
                let is_known = holds_one("left") && holds_one("right");
                return if is_known { Use::Asks } else { Use::Changes };
            }
            "argument_list" => {
                let Some(call) = file.up(up) else {
                    return Use::Changes;
                };
                let called = call.child_by_field_name("function");
                let called = called.map_or("", |called| file.text(called));
                match called {
                    "list" | "tuple" | "dict" | "cast" => {
                        node = call;
                        continue;
                    }
                    "print" | "len" | "repr" | "str" => return Use::Asks,
                    called if called.contains("log") => return Use::Asks,
                    _ => {}
                }
                // Something of its own beside them comes before or after the values.
                let is_all = named_children(up)
                    .into_iter()
                    .all(|given| match given.kind() {
                        "list_splat" | "dictionary_splat" => true,
                        "identifier" => {
                            let name = file.text(given);
                            name == "self" || is_value(name)
                        }
                        // `partial(self.delay, *args)`
                        "attribute" => file.text(given).starts_with("self."),
                        _ => false,
                    });
                return if is_all { Use::HandsOn } else { Use::Changes };
            }
            _ => return Use::Changes,
        }
    }
}

/// The name of a function, for its line.
fn name_or(function: Node<'_>) -> Node<'_> {
    function.child_by_field_name("name").unwrap_or(function)
}

/// The class of a task may give the function a value itself.
fn without(body: Body, of_base: &HashSet<String>) -> Body {
    let Body::Taken(mut taken) = body else {
        return body;
    };
    for read in &mut taken.reads {
        let name = taken.names.get(read.path.value);
        let is_given = read.path.fields.is_empty() && name.is_some_and(|n| of_base.contains(n));
        if is_given {
            read.need = Need::Asked;
        }
    }
    // Nothing is sent as code, and a dictionary may become anything on the way.
    taken.reads.retain(|read| read.what != Some(What::Function));
    Body::Taken(taken)
}

/// Whether a method of this name starts a task, and is nothing else.
fn is_start(method: &str) -> bool {
    method.starts_with("delay") || method.starts_with("apply_async")
}
