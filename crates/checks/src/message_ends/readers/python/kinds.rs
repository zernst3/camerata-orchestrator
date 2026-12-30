//! What Python code does with a message that says itself what it is: which names it tells apart,
//! and which fields it reads for each of them. The same as `fields::kinds` for JavaScript.

use super::callers::In;
use super::look::{Condition, From, Look, Way, Went};
use super::onward::{Entries, Entry, Key};
use super::unions::Taker;
use super::*;
use crate::message_ends::fields::kinds::{is_at, is_on_the_way, key_of, Others, KEYS};
use crate::message_ends::fields::{Need, Path, Read as Reads, Taken, When};
use crate::message_ends::pattern::Piece;

/// What a receiver makes of messages.
pub(super) struct Kinds<'t> {
    pub(super) key: Option<String>,
    pub(super) all: Vec<Kind<'t>>,
    pub(super) others: Others,
    /// What it takes of every message, when it tells no names apart.
    pub(super) of_every: Option<Taken>,
}

/// One name it knows.
pub(super) struct Kind<'t> {
    pub(super) name: String,
    pub(super) at: In<'t>,
    pub(super) leads_to: In<'t>,
    pub(super) taken: Taken,
    /// Whether something is wrong when nobody sends it. Not for a method that begins like the
    /// others, or for the name of everything else in a table.
    pub(super) needs_a_sender: bool,
    /// Whether each name that begins like it is meant.
    is_start: bool,
}

impl Kind<'_> {
    pub(super) fn pattern(&self) -> Pattern {
        match self.is_start {
            true => Pattern::new([Piece::Text(self.name.clone()), Piece::Any]),
            false => Pattern::text(&self.name),
        }
    }
}

/// What was seen of the message, without the code around it.
pub(super) struct Told<'t> {
    raw: Vec<(Reads, Vec<Condition<'t>>)>,
    went: Vec<Went<'t>>,
    names: HashMap<(usize, usize, &'t str), Path>,
    objects: HashSet<(usize, usize, &'t str)>,
    takers: Vec<Taker<'t>>,
    named: HashSet<usize>,
    /// The expression that gives the message.
    start: Option<In<'t>>,
}

impl<'t> Told<'t> {
    pub(super) fn of(look: Look<'_, 't>, start: Option<In<'t>>) -> Self {
        Told {
            raw: look.raw,
            went: look.went,
            names: look.names,
            objects: look.objects,
            takers: look.takers,
            named: look.named,
            start,
        }
    }
}

/// One comparison with the name.
struct Test<'t> {
    names: In<'t>,
    /// The name itself, when no expression gives it.
    name: Option<String>,
    leads_to: In<'t>,
    needs_a_sender: bool,
    /// `data["type"].startswith("order.")`
    is_start: bool,
}

impl<'t> Walk<'t> {
    /// The names it tells apart by a field of the message, or by one of an `inner` object.
    pub(super) fn kinds(&mut self, told: &Told<'t>, inner: bool) -> Kinds<'t> {
        let mut tests = self.tests(told);
        tests.retain(|key, _| key.contains('.') == inner);
        let best = tests.iter().max_by_key(|(key, tests)| {
            let last = key.rsplit('.').next().unwrap_or(key);
            let known = KEYS.iter().position(|k| *k == last);
            let rank = known.map(|at| KEYS.len() - at);
            (known.is_some(), tests.len(), rank)
        });
        let best =
            best.filter(|(key, tests)| inner || KEYS.contains(&key.as_str()) || tests.len() > 1);
        let key = best.map(|(key, _)| key.clone());
        let mut others = self.others(told, key.as_deref().unwrap_or_default());
        if key.as_ref().is_some_and(|key| self.has_more(told, key)) {
            others = others.max(Others::NotKnown);
        }
        let mut all: Vec<Kind<'t>> = Vec::new();
        let of_key = key.as_ref().and_then(|key| tests.remove(key));
        for taker in &told.takers {
            self.mark_taker(taker.class);
        }
        for test in of_key.unwrap_or_default() {
            let names = match test.name {
                Some(name) => vec![(Pattern::text(&name), None)],
                None => self.names_of(test.names.0, test.names.1),
            };
            for (name, _) in names {
                let Some(name) = name.plain().map(ToString::to_string) else {
                    others = others.max(Others::NotKnown);
                    continue;
                };
                if all.iter().any(|kind| kind.name == name) {
                    continue;
                }
                let mut taken = self.taken_of(told, key.as_deref().unwrap_or_default(), &name);
                for class in self.of_function(told, test.leads_to, &mut taken) {
                    self.mark_taker(class);
                }
                all.push(Kind {
                    name,
                    at: test.names,
                    leads_to: test.leads_to,
                    needs_a_sender: test.needs_a_sender,
                    taken,
                    is_start: test.is_start,
                });
            }
        }
        let of_every = key.is_none().then(|| self.taken_of(told, "", ""));
        Kinds {
            key,
            all,
            others,
            of_every,
        }
    }

    /// `type: Literal["paid"] = "paid"` of a class that takes a message is no other end.
    fn mark_taker(&mut self, class: In<'t>) {
        for field in self.fixed_fields(class) {
            if KEYS.contains(&field.name) {
                for (at, name) in field.names.into_iter().chain(field.default) {
                    self.names_of(at, name);
                }
            }
        }
    }

    /// Whether an expression is an object that a class made of the message, or a part of one.
    fn is_object(&self, told: &Told<'t>, (at, node): In<'t>) -> bool {
        let file = &self.files[at];
        let mut node = node;
        while let Some(object) = node.child_by_field_name("object") {
            node = object;
        }
        let name = file.text(node);
        let scope = file.scopes.around(node, name).map(|s| s.start_byte());
        node.kind() == "identifier"
            && scope.is_some_and(|scope| told.objects.contains(&(at, scope, name)))
    }

    /// The part of the message that an expression stands for.
    pub(super) fn path_of(&self, told: &Told<'t>, (at, node): In<'t>) -> Option<Path> {
        if told.start == Some((at, node)) {
            return Some(Path::of(0));
        }
        let file = &self.files[at];
        let field = |name: &str| node.child_by_field_name(name);
        match node.kind() {
            "parenthesized_expression" | "await" => match named_children(node).as_slice() {
                [inner] => self.path_of(told, (at, *inner)),
                _ => None,
            },
            "identifier" => {
                let name = file.text(node);
                let scope = file.scopes.around(node, name)?.start_byte();
                told.names.get(&(at, scope, name)).cloned()
            }
            // `message.type` of an object that a class made of it
            "attribute" if self.is_object(told, (at, node)) => {
                let path = self.path_of(told, (at, field("object")?))?;
                let is_whole = path.fields.is_empty();
                match (file.text(field("attribute")?), is_whole) {
                    ("root" | "__root__", true) | ("value", false) => Some(path),
                    (key, _) => Some(path.with(key)),
                }
            }
            // `kind := data["type"]`
            "named_expression" => self.path_of(told, (at, field("value")?)),
            "subscript" => {
                let path = self.path_of(told, (at, field("value")?))?;
                Some(path.with(&file.plain_text(field("subscript")?)?))
            }
            "call" => {
                let called = field("function")?;
                if self.is_an_enum(at, called) {
                    let first = *Arguments::of(file, node).plain.first()?;
                    return self.path_of(told, (at, first));
                }
                let function = Some(called).filter(|f| f.kind() == "attribute")?;
                let method = file.text(function.child_by_field_name("attribute")?);
                matches!(method, "get" | "pop").then_some(())?;
                let object = function.child_by_field_name("object")?;
                let path = self.path_of(told, (at, object))?;
                let key = *Arguments::of(file, node).plain.first()?;
                Some(path.with(&file.plain_text(key)?))
            }
            _ => None,
        }
    }

    /// The one field that an expression stands for.
    pub(super) fn key_at(&self, told: &Told<'t>, node: In<'t>) -> Option<String> {
        key_of(&self.path_of(told, node)?)
    }

    pub(super) fn files_of(told: &Told<'t>) -> BTreeSet<usize> {
        let named = told.names.keys().map(|(at, ..)| *at);
        named.chain(told.start.map(|(at, _)| at)).collect()
    }

    /// The comparisons with a field of the message, by the field.
    fn tests(&self, told: &Told<'t>) -> BTreeMap<String, Vec<Test<'t>>> {
        let mut found: BTreeMap<String, Vec<Test<'t>>> = BTreeMap::new();
        for at in Self::files_of(told) {
            let file = &self.files[at];
            for node in &file.nodes {
                match node.kind() {
                    "comparison_operator" => {
                        let Some((left, sign, right)) = compared(*node) else {
                            continue;
                        };
                        // `event == {"type": "ping"}`
                        let is_whole = self.path_of(told, (at, left)) == Some(Path::of(0));
                        if is_whole && matches!(sign, "==" | "!=") {
                            for (key, name) in names_in_table(file, right) {
                                found.entry(key).or_default().push(Test {
                                    names: (at, name),
                                    leads_to: (at, *node),
                                    is_start: false,
                                    name: None,
                                    needs_a_sender: true,
                                });
                            }
                            continue;
                        }
                        let of = |node| self.key_at(told, (at, node));
                        let (key, other) = match (of(left), of(right)) {
                            (Some(key), None) => (key, right),
                            (None, Some(key)) if matches!(sign, "==" | "!=") => (key, left),
                            _ => continue,
                        };
                        let names = match sign {
                            "==" | "!=" => vec![other],
                            "is" | "is not" if other.kind() == "attribute" => vec![other],
                            "in" | "not in" if self.is_a_table(at, other) => continue,
                            "in" | "not in" => {
                                self.listed(at, other).unwrap_or_else(|| vec![other])
                            }
                            _ => continue,
                        };
                        for name in names.into_iter().filter(|name| !is_no_text(*name)) {
                            found.entry(key.clone()).or_default().push(Test {
                                names: (at, name),
                                leads_to: (at, *node),
                                is_start: false,
                                name: None,
                                needs_a_sender: true,
                            });
                        }
                    }
                    "case_clause" => {
                        let whole = file.above(*node, &["match_statement"]);
                        let subject = whole.and_then(|w| w.child_by_field_name("subject"));
                        // `match message:` with `case {"type": "paid"}:`
                        if subject.and_then(|s| self.path_of(told, (at, s))) == Some(Path::of(0)) {
                            for key in KEYS {
                                let names = self.names_in_case(at, *node, key);
                                for name in names.unwrap_or_default() {
                                    found.entry(key.to_string()).or_default().push(Test {
                                        names: name,
                                        leads_to: (at, *node),
                                        is_start: false,
                                        name: None,
                                        needs_a_sender: true,
                                    });
                                }
                            }
                            continue;
                        }
                        let key = subject.and_then(|s| self.key_at(told, (at, s)));
                        let Some(key) = key else {
                            continue;
                        };
                        for name in names_of_case(*node) {
                            found.entry(key.clone()).or_default().push(Test {
                                names: (at, name),
                                leads_to: (at, *node),
                                is_start: false,
                                name: None,
                                needs_a_sender: true,
                            });
                        }
                    }
                    // `handlers[data["type"]]`, `handlers.get(data["type"])`
                    "subscript" | "call" => {
                        if let Some((key, starts)) = self.starts_of(told, (at, *node)) {
                            let all = found.entry(key).or_default();
                            all.extend(starts.into_iter().map(|start| Test {
                                names: (at, start),
                                leads_to: (at, *node),
                                is_start: true,
                                name: None,
                                needs_a_sender: true,
                            }));
                            continue;
                        }
                        let Some((table, key)) = self.looked_up(told, (at, *node)) else {
                            continue;
                        };
                        let of = node.child_by_field_name("value").or_else(|| {
                            let called = node.child_by_field_name("function")?;
                            called.child_by_field_name("object")
                        });
                        let fixed = of.map(|of| self.asked_by_name(at, of)).unwrap_or_default();
                        for Entry { key: of, value } in table.all {
                            let (names, name) = match of {
                                Key::At(names) => (names, None),
                                Key::Name(name) => (value, Some(name)),
                            };
                            let written = self.files[names.0].plain_text(names.1);
                            let is_other = written.is_some_and(|name| fixed.contains(&name));
                            found.entry(key.clone()).or_default().push(Test {
                                names,
                                needs_a_sender: name.is_none() && !is_other,
                                name,
                                leads_to: value,
                                is_start: false,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
        // What is done for a name says more than the class of its message.
        for taker in &told.takers {
            for field in self.fixed_fields(taker.class) {
                let all = found.entry(field.name.to_string()).or_default();
                all.extend(field.names.into_iter().map(|names| Test {
                    names,
                    leads_to: taker.class,
                    is_start: false,
                    name: None,
                    needs_a_sender: true,
                }));
            }
        }
        found
    }

    /// `data["type"].startswith("order.")`: the field, and what it may begin with.
    fn starts_of(&self, told: &Told<'t>, (at, call): In<'t>) -> Option<(String, Vec<Node<'t>>)> {
        let file = &self.files[at];
        let function = call.child_by_field_name("function")?;
        let method = function.child_by_field_name("attribute")?;
        (file.text(method) == "startswith").then_some(())?;
        let key = self.key_at(told, (at, function.child_by_field_name("object")?))?;
        let first = *Arguments::of(file, call).plain.first()?;
        let starts = match first.kind() {
            "tuple" => named_children(first),
            _ => vec![first],
        };
        Some((key, starts))
    }

    /// The entries of a table that a field of the message is the key for, and the field.
    fn looked_up(&self, told: &Told<'t>, (at, node): In<'t>) -> Option<(Entries<'t>, String)> {
        let file = &self.files[at];
        if node.kind() == "call" {
            if let Some((all, kind)) = self.by_its_name((at, node)) {
                return Some((all, self.key_at(told, (at, kind))?));
            }
        }
        let (table, index) = self.asks_a_table((at, node))?;
        let called = index.child_by_field_name("function");
        if called.is_some_and(|called| file.text(called) == "type") {
            return self.looked_up_by_class(told, (at, table), index);
        }
        let key = self.key_at(told, (at, index))?;
        Some((self.all_entries((at, table))?, key))
    }

    /// `ON[type(message)]` with `ON = {Paid: on_paid}`: the names stand in the classes.
    fn looked_up_by_class(
        &self,
        told: &Told<'t>,
        (at, table): In<'t>,
        index: Node<'t>,
    ) -> Option<(Entries<'t>, String)> {
        let object = *Arguments::of(&self.files[at], index).plain.first()?;
        let is_it = self.is_object(told, (at, object))
            && self.path_of(told, (at, object)) == Some(Path::of(0));
        is_it.then_some(())?;
        let by_class = self.all_entries((at, table))?;
        let mut found = Entries {
            all: Vec::new(),
            complete: by_class.complete,
        };
        let mut key = None;
        for Entry { key: of, value } in by_class.all {
            let Key::At((at, class)) = of else {
                return None;
            };
            let fields = self.fixed_fields(self.class_named(at, class)?);
            let field = fields.into_iter().find(|f| KEYS.contains(&f.name))?;
            (*key.get_or_insert(field.name) == field.name).then_some(())?;
            found.all.extend(field.names.into_iter().map(|name| Entry {
                key: Key::At(name),
                value,
            }));
        }
        Some((found, key?.to_string()))
    }

    /// The list or the table that an expression stands for.
    pub(super) fn written_out(&self, (at, node): In<'t>) -> Option<In<'t>> {
        let file = &self.files[at];
        match node.kind() {
            "dictionary" | "list" | "tuple" | "set" => Some((at, node)),
            "identifier" => {
                let name = file.text(node);
                let scope = file.scopes.around(node, name).map(|s| s.start_byte());
                let here = scope.and_then(|scope| file.scopes.value_in(Some(scope), name));
                let found = match here {
                    Some(value) => (at, value),
                    None => {
                        let (target, name) = self.names_in(at, node)?;
                        let value = self.files[target].scopes.constant(None, name)?;
                        (target, value)
                    }
                };
                (found.1.kind() != "identifier").then(|| self.written_out(found))?
            }
            _ => None,
        }
    }

    /// `if kind in ON:` beside `ON[kind]`: the table says the names itself.
    fn is_a_table(&self, at: usize, node: Node<'t>) -> bool {
        self.entries((at, node)).is_some_and(|all| all.complete)
    }

    fn listed(&self, at: usize, node: Node<'t>) -> Option<Vec<Node<'t>>> {
        let (of, list) = self.written_out((at, node))?;
        (of == at && list.kind() != "dictionary").then(|| named_children(list))
    }

    /// What is read when the message has this name.
    fn taken_of(&mut self, told: &Told<'t>, key: &str, name: &str) -> Taken {
        let mut taken = Taken {
            names: vec![String::new()],
            answers_itself: true,
            ..Taken::default()
        };
        for (read, depends_on) in &told.raw {
            if is_at(&read.path, key) {
                continue;
            }
            let Some(left) = self.left_of(told, depends_on, key, name) else {
                continue;
            };
            // Another name may be the one that it is read for.
            if left.iter().any(|c| self.asks_for(told, c, key)) {
                continue;
            }
            let when = match left.is_empty() {
                true => When::Always,
                false if left.iter().any(|c| self.is_of(told, c)) => When::ByMessage,
                false => When::Sometimes,
            };
            let read = Reads {
                when,
                ..read.clone()
            };
            if !taken.reads.contains(&read) {
                taken.reads.push(read);
            }
        }
        for went in &told.went {
            // What the function of a table does is read by itself.
            let is_read = self.of_table(told, went.to).is_some();
            let is_read = is_read || went.is_object || is_at(&went.path, key);
            if !is_read && self.left_of(told, &went.depends_on, key, name).is_some() {
                taken.goes_on.insert(went.path.clone());
            }
        }
        taken
    }

    /// Whether a condition asks something of the name.
    fn asks_for(&self, told: &Told<'t>, condition: &Condition<'t>, key: &str) -> bool {
        let Some((at, node)) = condition.on else {
            return false;
        };
        let mut parts = descendants(node).into_iter();
        parts.any(|part| self.key_at(told, (at, part)).as_deref() == Some(key))
    }

    /// Whether a condition asks something of the message.
    fn is_of(&self, told: &Told<'t>, condition: &Condition<'t>) -> bool {
        let Some((at, node)) = condition.on else {
            return false;
        };
        let mut parts = descendants(node).into_iter();
        parts.any(|part| part.kind() == "identifier" && self.path_of(told, (at, part)).is_some())
    }

    /// The conditions that the name says nothing about, or `None` when it doesn't get there.
    fn left_of(
        &mut self,
        told: &Told<'t>,
        depends_on: &[Condition<'t>],
        key: &str,
        name: &str,
    ) -> Option<Vec<Condition<'t>>> {
        let mut left = Vec::new();
        for condition in depends_on {
            match self.is_met(told, condition, key, name) {
                Some(true) => {}
                Some(false) => return None,
                None => left.push(*condition),
            }
        }
        Some(left)
    }

    /// What is done with a name that the receiver doesn't mention.
    fn others(&mut self, told: &Told<'t>, key: &str) -> Others {
        let is_name = |path: &Path| is_at(path, key);
        let prepared = match key.is_empty() {
            true => HashSet::new(),
            false => self.prepared(told, key),
        };
        let mut found = Others::Nothing;
        // That a class of the message has a field does nothing with it.
        let made: Vec<Place> = told
            .takers
            .iter()
            .map(|taker| self.place(taker.call.0, taker.call.1))
            .collect();
        let reads = told.raw.iter().enumerate();
        let reads = reads.filter(|(index, _)| !told.named.contains(index));
        let reads = reads.map(|(_, read)| read);
        let reads = reads.filter(|(read, _)| !made.contains(&read.place));
        let reads = reads.filter(|(read, _)| {
            let is_name = is_on_the_way(&read.path, key);
            let is_one = !read.path.fields.is_empty() && !prepared.contains(&read.path);
            read.need != Need::Asked && is_one && !is_name
        });
        let reads = reads.map(|(_, depends_on)| (false, true, depends_on));
        if told.went.iter().any(|w| self.takes_the_rest(told, w, key)) {
            return Others::Every;
        }
        let went = told.went.iter();
        let went = went.filter(|went| self.of_table(told, went.to).is_none());
        let went = went.filter(|went| !prepared.contains(&went.path));
        let went: Vec<_> = went
            .map(|went| {
                let is_part = !went.path.fields.is_empty();
                (is_name(&went.path), is_part, &went.depends_on)
            })
            .collect();
        let mut has_table = None;
        for (is_name, is_part, depends_on) in reads.chain(went) {
            // No name is empty.
            let Some(left) = self.left_of(told, depends_on, key, "") else {
                continue;
            };
            // `last = message["id"]` for all of them may be all that is done with this one, or
            // something beside it.
            let is_part = is_part && !key.is_empty();
            let every = !is_part && !left.iter().any(|condition| self.is_of(told, condition));
            let of = match (is_name, every) {
                // A table that is shown tells the names itself.
                (true, _) if *has_table.get_or_insert_with(|| self.has_table(told)) => {
                    Others::Nothing
                }
                (false, true) => Others::Every,
                _ => Others::NotKnown,
            };
            found = found.max(of);
        }
        found
    }

    /// Where the message stands in a call of what a table holds: `HANDLERS[data["type"]](data)`.
    fn of_table(&self, told: &Told<'t>, call: Option<In<'t>>) -> Option<usize> {
        self.table_called(told, call).map(|(index, _)| index)
    }

    /// The same, and what is called for a name that the table doesn't have.
    fn table_called(
        &self,
        told: &Told<'t>,
        call: Option<In<'t>>,
    ) -> Option<(usize, Vec<Node<'t>>)> {
        let (at, call) = call?;
        let file = &self.files[at];
        let called = call.child_by_field_name("function")?;
        let is_it = |node: Node<'t>| self.looked_up(told, (at, node)).is_some();
        let mut others = Vec::new();
        match called.kind() {
            // `for f in ON[data["type"]]: await f(data)`
            "identifier" if self.looped_over(at, called).is_some() => {
                let over = self.looped_over(at, called)?;
                others.extend(self.asked(at, over, &is_it)?);
            }
            "identifier" => {
                let values = self.local_values(at, called)?;
                let mut is_asked = false;
                for value in values {
                    match self.asked(at, value, &is_it) {
                        Some(more) => {
                            is_asked = true;
                            others.extend(more);
                        }
                        // `if f is None: f = other`
                        None => others.push(value),
                    }
                }
                is_asked.then_some(())?;
            }
            _ => others.extend(self.asked(at, called, &is_it)?),
        }
        others.retain(|other| {
            let is_empty =
                matches!(other.kind(), "list" | "tuple") && named_children(*other).is_empty();
            other.kind() != "none" && !is_empty
        });
        let mut plain = Arguments::of(file, call).plain.into_iter();
        let index = plain.position(|a| self.path_of(told, (at, a)) == Some(Path::of(0)))?;
        Some((index, others))
    }

    /// Whether the function for all other names does something with the message. One that only
    /// logs it doesn't.
    fn takes_the_rest(&self, told: &Told<'t>, went: &Went<'t>, key: &str) -> bool {
        let Some((index, others)) = self.table_called(told, went.to) else {
            return false;
        };
        let at = went.to.map_or(0, |(at, _)| at);
        others.into_iter().any(|other| {
            let known = self
                .function_at((at, other))
                .and_then(|(at, function, skip)| {
                    let list = named_children(function.child_by_field_name("parameters")?);
                    let name = self.files[at].name_of_parameter(*list.get(index + skip)?)?;
                    let mut look = Look::new(self);
                    look.name(at, function, name, &From::start());
                    Some(look.done())
                });
            known.is_none_or(|taken| {
                let is_of_name = |path: &Path| {
                    path.fields.is_empty() || is_on_the_way(path, key) || is_at(path, key)
                };
                let mut reads = taken.reads.iter();
                !taken.goes_on.is_empty() || reads.any(|read| !is_of_name(&read.path))
            })
        })
    }

    /// What the function that a table has for a name takes out of the message.
    /// Gives the classes that it makes of the message.
    fn of_function(&self, told: &Told<'t>, (at, value): In<'t>, taken: &mut Taken) -> Vec<In<'t>> {
        let mut calls = told.went.iter().map(|went| {
            let index = self.of_table(told, went.to)?;
            Some((index, went.is_object))
        });
        let Some((index, is_object)) = calls.find_map(|index| index) else {
            return Vec::new();
        };
        let from = From {
            is_object,
            ..From::start()
        };
        let known = self.function_at((at, value));
        let known = known.map(|(target, function, skip)| (target, function, index + skip));
        let read = known.and_then(|(target, function, index)| {
            let list = named_children(function.child_by_field_name("parameters")?);
            let name = self.files[target].name_of_parameter(*list.get(index)?)?;
            let mut look = Look::new(self);
            look.name(target, function, name, &from);
            let classes = look.takers.iter().map(|taker| taker.class).collect();
            Some((look.done(), classes))
        });
        match read {
            Some((read, classes)) => {
                taken.reads.extend(read.reads);
                taken.goes_on.extend(read.goes_on);
                classes
            }
            None => {
                taken.goes_on.insert(Path::of(0));
                Vec::new()
            }
        }
    }

    /// Whether a table for this field has entries that the code doesn't show.
    fn has_more(&self, told: &Told<'t>, key: &str) -> bool {
        Self::files_of(told).into_iter().any(|at| {
            let mut nodes = self.files[at].nodes.iter();
            nodes.any(|node| {
                let is_it = matches!(node.kind(), "subscript" | "call");
                let table = is_it.then(|| self.looked_up(told, (at, *node))).flatten();
                table.is_some_and(|(entries, of)| of == key && !entries.complete)
            })
        })
    }

    fn has_table(&self, told: &Told<'t>) -> bool {
        Self::files_of(told).into_iter().any(|at| {
            let mut nodes = self.files[at].nodes.iter();
            nodes.any(|node| {
                matches!(node.kind(), "subscript" | "call")
                    && self
                        .looked_up(told, (at, *node))
                        .is_some_and(|(entries, _)| entries.complete)
            })
        })
    }

    /// Whether a condition holds for a message with this name. `None` when the name doesn't say.
    fn is_met(
        &mut self,
        told: &Told<'t>,
        condition: &Condition<'t>,
        key: &str,
        name: &str,
    ) -> Option<bool> {
        let on = condition.on?;
        match condition.way {
            Way::NotKnown => None,
            Way::True => self.is_so(told, on, key, name),
            Way::False => self.is_so(told, on, key, name).map(|holds| !holds),
            Way::Is(name_at) => {
                (self.key_at(told, on)? == key).then_some(())?;
                self.is_one_of(&[name_at], name)
            }
            Way::Member(class) => {
                let names = self.names_taken(class, key)?;
                self.is_one_of(&names, name)
            }
            Way::Made => {
                let takers = told.takers.iter().filter(|taker| taker.call == on);
                let mut names = Vec::new();
                for taker in takers {
                    names.extend(self.names_taken(taker.class, key)?);
                }
                self.is_one_of(&names, name)
            }
            Way::Case(case) => {
                if self.path_of(told, on) == Some(Path::of(0)) {
                    return self.gets_to_case(on.0, case, key, name);
                }
                (self.key_at(told, on)? == key).then_some(())?;
                let whole = self.files[on.0].above(case, &["match_statement"])?;
                let cases = descendants(whole).into_iter();
                let cases = cases.filter(|c| c.kind() == "case_clause");
                for other in cases {
                    let names = names_of_case(other);
                    // `case _:`, `case other:`
                    let is_it = match names.is_empty() {
                        true => return Some(other == case),
                        false => self.is_one_in(on.0, &names, name)?,
                    };
                    if is_it || other == case {
                        return Some(is_it && other == case);
                    }
                }
                None
            }
        }
    }

    /// Whether the name is one that these expressions stand for.
    fn is_one_in(&mut self, at: usize, all: &[Node<'t>], name: &str) -> Option<bool> {
        let all: Vec<In<'t>> = all.iter().map(|node| (at, *node)).collect();
        self.is_one_of(&all, name)
    }

    /// The same, of any file.
    pub(super) fn is_one_of(&mut self, all: &[In<'t>], name: &str) -> Option<bool> {
        let mut found = false;
        for (at, node) in all {
            for (pattern, _) in self.names_of(*at, *node) {
                found |= pattern.plain()? == name;
            }
        }
        Some(found)
    }

    fn is_so(
        &mut self,
        told: &Told<'t>,
        (at, node): In<'t>,
        key: &str,
        name: &str,
    ) -> Option<bool> {
        let field = |name: &str| node.child_by_field_name(name);
        let is_key = |walk: &Self, node| walk.key_at(told, (at, node)).as_deref() == Some(key);
        match node.kind() {
            "parenthesized_expression" => match named_children(node).as_slice() {
                [inner] => self.is_so(told, (at, *inner), key, name),
                _ => None,
            },
            "not_operator" => {
                let inner = self.is_so(told, (at, field("argument")?), key, name)?;
                Some(!inner)
            }
            "boolean_operator" => {
                let left = self.is_so(told, (at, field("left")?), key, name);
                let right = self.is_so(told, (at, field("right")?), key, name);
                match field("operator")?.kind() {
                    "and" => match (left, right) {
                        (Some(false), _) | (_, Some(false)) => Some(false),
                        (Some(true), Some(true)) => Some(true),
                        _ => None,
                    },
                    _ => match (left, right) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    },
                }
            }
            "comparison_operator" => {
                let (left, sign, right) = compared(node)?;
                if self.path_of(told, (at, left)) == Some(Path::of(0)) {
                    let table = names_in_table(&self.files[at], right).into_iter();
                    let mut of_key = table.filter(|(of, _)| of == key);
                    let (_, value) = of_key.next()?;
                    let is_it = self.is_one_in(at, &[value], name)?;
                    // The other fields have to be the same too.
                    return match sign {
                        "==" => (!is_it).then_some(false),
                        "!=" => (!is_it).then_some(true),
                        _ => None,
                    };
                }
                let other = match (is_key(self, left), is_key(self, right)) {
                    (true, false) => right,
                    (false, true) if matches!(sign, "==" | "!=") => left,
                    _ => return None,
                };
                if other.kind() == "none" {
                    return Some(matches!(sign, "!=" | "is not"));
                }
                let names = match sign {
                    "==" | "!=" => vec![other],
                    "is" | "is not" if other.kind() == "attribute" => vec![other],
                    "in" | "not in" => self.listed(at, other)?,
                    _ => return None,
                };
                let is_it = self.is_one_in(at, &names, name)?;
                Some(is_it != matches!(sign, "!=" | "not in" | "is not"))
            }
            // `isinstance(message, Paid)`
            "call" if field("function").map(|f| self.files[at].text(f)) == Some("isinstance") => {
                let arguments = Arguments::of(&self.files[at], node).plain;
                let [object, classes] = arguments[..] else {
                    return None;
                };
                let is_it = self.is_object(told, (at, object))
                    && self.path_of(told, (at, object)) == Some(Path::of(0));
                is_it.then_some(())?;
                let mut names = Vec::new();
                let classes = match classes.kind() {
                    "tuple" | "binary_operator" => named_children(classes),
                    _ => vec![classes],
                };
                for class in classes {
                    let class = self.class_named(at, class)?;
                    names.extend(self.names_taken(class, key)?);
                }
                self.is_one_of(&names, name)
            }
            "call" => {
                let function = field("function").filter(|f| f.kind() == "attribute")?;
                let method = function.child_by_field_name("attribute")?;
                let object = function.child_by_field_name("object")?;
                let is_it = self.files[at].text(method) == "startswith" && is_key(self, object);
                if !is_it {
                    return is_key(self, node).then_some(true);
                }
                let first = *Arguments::of(&self.files[at], node).plain.first()?;
                let starts = match first.kind() {
                    "tuple" => named_children(first),
                    _ => vec![first],
                };
                let starts = starts.into_iter().map(|s| self.files[at].plain_text(s));
                let starts: Option<Vec<String>> = starts.collect();
                Some(starts?.iter().any(|start| name.starts_with(start)))
            }
            _ => is_key(self, node).then_some(true),
        }
    }
}

/// The fields of a dictionary that may hold the name of a message.
fn names_in_table<'t>(file: &File<'t>, table: Node<'t>) -> Vec<(String, Node<'t>)> {
    if table.kind() != "dictionary" {
        return Vec::new();
    }
    let pairs = named_children(table).into_iter().filter_map(|pair| {
        let key = file.plain_text(pair.child_by_field_name("key")?)?;
        let value = pair.child_by_field_name("value")?;
        (KEYS.contains(&key.as_str()) && value.kind() == "string").then_some((key, value))
    });
    pairs.collect()
}

/// `a == b`: both sides and the sign.
fn compared(node: Node<'_>) -> Option<(Node<'_>, &'static str, Node<'_>)> {
    let mut walk = node.walk();
    let parts: Vec<Node<'_>> = node.children(&mut walk).collect();
    let (first, last) = (*parts.first()?, *parts.last()?);
    let sign = match parts[1..parts.len() - 1] {
        [sign] => sign.kind(),
        _ => return None,
    };
    let known = ["==", "!=", "in", "not in", "is", "is not"];
    let sign = known.into_iter().find(|known| *known == sign)?;
    Some((first, sign, last))
}

fn is_no_text(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "none" | "true" | "false" | "integer" | "float" | "comment"
    )
}

/// The names of `case "paid" | "sent":`. Empty for one that takes everything.
pub(super) fn names_of_case(case: Node<'_>) -> Vec<Node<'_>> {
    let body = case.child_by_field_name("consequence");
    let guard = case.child_by_field_name("guard");
    let patterns = named_children(case).into_iter();
    let patterns = patterns.filter(|p| Some(*p) != body && Some(*p) != guard);
    let mut found = Vec::new();
    let mut open: Vec<Node<'_>> = patterns.collect();
    while let Some(node) = open.pop() {
        match node.kind() {
            "string" => found.push(node),
            "case_pattern" | "union_pattern" => open.extend(named_children(node)),
            // `case Kind.PAID:`; one word alone is a name for everything.
            "dotted_name" if named_children(node).len() > 1 => found.push(node),
            _ => {}
        }
    }
    found.reverse();
    found
}
