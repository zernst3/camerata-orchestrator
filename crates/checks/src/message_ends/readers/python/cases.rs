//! `match message:` with a dictionary in each `case`: which names it tells apart, and which fields
//! it takes out.

use super::callers::In;
use super::look::{Condition, From, Look, Way};
use super::*;
use crate::message_ends::fields::{Need, What};

/// One dictionary of a `case`: its fields with the pattern of each, and whether the rest of the
/// message goes on (`**rest`).
struct Table<'t> {
    fields: Vec<(Node<'t>, Node<'t>)>,
    has_rest: bool,
}

impl<'t> Table<'t> {
    fn of(node: Node<'t>) -> Self {
        let mut found = Table {
            fields: Vec::new(),
            has_rest: false,
        };
        let mut key = None;
        for part in named_children(node) {
            match (part.kind(), key.take()) {
                ("comment", before) => key = before,
                ("splat_pattern", _) => found.has_rest = true,
                (_, None) => key = Some(part),
                (_, Some(before)) => found.fields.push((before, part)),
            }
        }
        found
    }
}

/// `{"type": "paid"}` and `{"type": "a"} | {"type": "b"}` of a `case`. `None` when it takes
/// something that is no dictionary.
fn tables_of(case: Node<'_>) -> Option<Vec<Table<'_>>> {
    let mut found = Vec::new();
    let mut open: Vec<Node<'_>> = patterns_of(case);
    while let Some(node) = open.pop() {
        match node.kind() {
            "case_pattern" | "union_pattern" => open.extend(named_children(node)),
            // `{...} as message`
            "as_pattern" => open.extend(named_children(node).first().copied()),
            "dict_pattern" => found.push(Table::of(node)),
            _ => return None,
        }
    }
    found.reverse();
    (!found.is_empty()).then_some(found)
}

/// Whether a later `case` takes a message that lacks some field of this one:
/// `{"type": "paid"}` below `{"type": "paid", "code": code}`.
fn takes_more<'t>(file: &File<'t>, later: &Table<'t>, this: &Table<'t>) -> bool {
    let fits = |(key, value): &(Node<'t>, Node<'t>)| {
        let mut own = this.fields.iter();
        let own = own.find(|(k, _)| file.text(*k) == file.text(*key));
        own.is_some_and(|(_, own)| {
            file.text(*own) == file.text(*value)
                || name_in(file, *value).is_some()
                || file.text(*value) == "_"
        })
    };
    later.fields.len() < this.fields.len() && later.fields.iter().all(fits)
}

/// `Paid(id=order) as paid` of a `case`.
struct Class<'t> {
    name: Node<'t>,
    alias: Option<Node<'t>>,
    fields: Vec<(Node<'t>, Node<'t>)>,
}

/// The classes that a `case` takes, `case Paid() | Left():`. `None` when it takes something else.
fn classes_of(case: Node<'_>) -> Option<Vec<Class<'_>>> {
    let mut found = Vec::new();
    let mut open: Vec<_> = patterns_of(case).into_iter().map(|p| (p, None)).collect();
    while let Some((node, alias)) = open.pop() {
        let parts = named_children(node);
        match (node.kind(), parts.as_slice()) {
            ("case_pattern" | "union_pattern", _) => {
                open.extend(parts.into_iter().map(|part| (part, alias)));
            }
            ("as_pattern", [inner, name]) => open.push((*inner, Some(*name))),
            ("class_pattern", [name, fields @ ..]) => {
                let fields = fields.iter().map(|field| {
                    let inner = named_children(*field).first().copied()?;
                    let (key, value) = match named_children(inner)[..] {
                        [key, value] if inner.kind() == "keyword_pattern" => (key, value),
                        _ => return None,
                    };
                    Some((key, value))
                });
                found.push(Class {
                    name: *name,
                    alias,
                    fields: fields.collect::<Option<_>>()?,
                });
            }
            _ => return None,
        }
    }
    found.reverse();
    (!found.is_empty()).then_some(found)
}

fn patterns_of(case: Node<'_>) -> Vec<Node<'_>> {
    let of = |name: &str| case.child_by_field_name(name);
    let others = [of("consequence"), of("guard")];
    let all = named_children(case).into_iter();
    all.filter(|p| !others.contains(&Some(*p)) && p.kind() != "comment")
        .collect()
}

/// `order` of `"order": order`, and nothing for `_`.
fn name_in<'t>(file: &File<'t>, pattern: Node<'t>) -> Option<&'t str> {
    let mut node = pattern;
    while let ("case_pattern" | "dotted_name", [inner]) =
        (node.kind(), named_children(node).as_slice())
    {
        node = *inner;
    }
    (node.kind() == "identifier").then(|| file.text(node))
}

impl<'t> Walk<'t> {
    /// The class that `Paid` or `models.Paid` of a `case` names.
    fn class_named_in_case(&self, at: usize, name: Node<'t>) -> Option<In<'t>> {
        let parts = named_children(name);
        if let [only] = parts[..] {
            return self.class_named(at, only);
        }
        // Of another module: the only one in the repository with this name.
        let name = self.files[at].text(*parts.last()?);
        let mut all = (0..self.files.len()).filter_map(|file| self.class_called(file, name));
        let (only, None) = (all.next()?, all.next()) else {
            return None;
        };
        Some(only)
    }

    /// The names that a `case` has for the field `key` of the whole message. `None` when it says
    /// nothing of that field.
    pub(super) fn names_in_case(
        &self,
        at: usize,
        case: Node<'t>,
        key: &str,
    ) -> Option<Vec<In<'t>>> {
        let mut names = Vec::new();
        // `case Paid():`
        if let Some(classes) = classes_of(case) {
            for class in classes {
                let class = self.class_named_in_case(at, class.name)?;
                names.extend(self.names_taken(class, key)?);
            }
            return Some(names);
        }
        for table in tables_of(case)? {
            let mut fields = table.fields.into_iter();
            let is_it = |(k, _): &(Node<'t>, Node<'t>)| {
                self.files[at].plain_text(*k).as_deref() == Some(key)
            };
            let (_, value) = fields.find(is_it)?;
            let mut open = vec![value];
            while let Some(node) = open.pop() {
                match node.kind() {
                    "string" => names.push((at, node)),
                    "case_pattern" | "union_pattern" => open.extend(named_children(node)),
                    "as_pattern" => open.extend(named_children(node).first().copied()),
                    // `Kind.PAID`
                    "dotted_name" if named_children(node).len() > 1 => names.push((at, node)),
                    _ => return None,
                }
            }
        }
        names.reverse();
        Some(names)
    }

    /// Whether a message whose `key` has this name gets to `case`, when `match` has the message.
    pub(super) fn gets_to_case(
        &mut self,
        at: usize,
        case: Node<'t>,
        key: &str,
        name: &str,
    ) -> Option<bool> {
        let whole = self.files[at].above(case, &["match_statement"])?;
        let cases = descendants(whole).into_iter();
        for other in cases.filter(|c| c.kind() == "case_clause") {
            let is_it = match self.names_in_case(at, other, key) {
                Some(names) => self.is_one_of(&names, name)?,
                None if other == case => return self.takes_all(at, case).then_some(true),
                None => return None,
            };
            if other == case {
                return Some(is_it);
            }
            if is_it {
                // It may ask for more fields.
                let own = self.names_in_case(at, case, key);
                let may_be = match own {
                    Some(own) => self.is_one_of(&own, name)?,
                    None => true,
                };
                return (!may_be).then_some(false);
            }
        }
        None
    }

    /// `case _:`, `case other:`
    fn takes_all(&self, at: usize, case: Node<'t>) -> bool {
        let file = &self.files[at];
        let has_guard = case.child_by_field_name("guard").is_some();
        let all = patterns_of(case);
        let is_open = |p: &Node<'t>| file.text(*p) == "_" || name_in(file, *p).is_some();
        !has_guard && all.len() == 1 && all.iter().all(is_open)
    }
}

impl<'t> Look<'_, 't> {
    /// Everything that the cases of `match message:` take out of it.
    pub(super) fn cases(
        &mut self,
        (at, whole): In<'t>,
        subject: Node<'t>,
        function: Node<'t>,
        from: &From<'t>,
    ) {
        let file = &self.walk.files[at];
        let before = self.around_now();
        let cases = descendants(whole).into_iter().filter(|c| {
            c.kind() == "case_clause" && file.above(*c, &["match_statement"]) == Some(whole)
        });
        let cases: Vec<Node<'t>> = cases.collect();
        for (index, case) in cases.iter().copied().enumerate() {
            let mut around = before.clone();
            around.push(Condition {
                on: Some((at, subject)),
                way: Way::Case(case),
            });
            let inside = From {
                depends_on: [from.depends_on.as_slice(), &around].concat(),
                ..from.clone()
            };
            match tables_of(case) {
                Some(tables) => {
                    for table in tables {
                        let mut later = cases[index + 1..].iter();
                        let has_other = later.any(|other| {
                            let others = tables_of(*other).unwrap_or_default();
                            others.iter().any(|other| takes_more(file, other, &table))
                        });
                        let need = match has_other {
                            true => Need::Asked,
                            false => Need::Needed,
                        };
                        self.table((at, case), function, &table, (&inside, need), 0);
                    }
                }
                None if inside.is_object && classes_of(case).is_some() => {
                    for class in classes_of(case).into_iter().flatten() {
                        self.class_in_case((at, case), function, &class, &inside);
                    }
                }
                None => {
                    for name in patterns_of(case)
                        .into_iter()
                        .filter_map(|p| name_in(file, p))
                        .filter(|name| *name != "_")
                    {
                        self.bound((at, case), function, name, &inside);
                    }
                }
            }
        }
    }

    /// `case Paid(id=order) as paid:`
    fn class_in_case(
        &mut self,
        case: In<'t>,
        function: Node<'t>,
        class: &Class<'t>,
        from: &From<'t>,
    ) {
        let file = &self.walk.files[case.0];
        if let Some(name) = class.alias {
            self.bound(case, function, file.text(name), from);
        }
        for (field, value) in &class.fields {
            let mut inner = from.clone();
            inner.path = inner.path.with(file.text(*field));
            match name_in(file, *value) {
                Some("_") => {}
                Some(name) => self.bound(case, function, name, &inner),
                None => self.goes_on(&inner),
            }
        }
    }

    fn table(
        &mut self,
        (at, case): In<'t>,
        function: Node<'t>,
        table: &Table<'t>,
        (from, need): (&From<'t>, Need),
        depth: usize,
    ) {
        let file = &self.walk.files[at];
        if table.has_rest {
            self.goes_on(from);
        }
        for (key, value) in &table.fields {
            let Some(field) = file.plain_text(*key) else {
                self.goes_on(from);
                continue;
            };
            let mut inner = from.clone();
            inner.path = inner.path.with(&field);
            let mut value = *value;
            while let ("case_pattern", [only]) = (value.kind(), named_children(value).as_slice()) {
                value = *only;
            }
            let is_table = value.kind() == "dict_pattern";
            let what = is_table.then_some(What::Fields);
            // Without the field the message doesn't get to this `case`.
            self.read((at, *key), &inner, need, what, &[]);
            match name_in(file, value) {
                Some("_") => {}
                Some(name) => self.bound((at, case), function, name, &inner),
                None if is_table && depth < 8 => {
                    let table = Table::of(value);
                    self.table((at, case), function, &table, (&inner, need), depth + 1);
                }
                None if value.kind() == "string" => {}
                None => self.goes_on(&inner),
            }
        }
    }

    /// What one `case` does with a name that it gives.
    fn bound(&mut self, (at, case): In<'t>, function: Node<'t>, name: &'t str, from: &From<'t>) {
        let file = &self.walk.files[at];
        let known = (at, function.start_byte(), name);
        match self.names.get(&known) {
            // Another `case` has something else under this name.
            Some(path) if *path != from.path => {
                self.names.remove(&known);
            }
            _ => {
                self.names.insert(known, from.path.clone());
                if from.is_object {
                    self.objects.insert(known);
                }
            }
        }
        let inside = ["consequence", "guard"];
        let inside = inside.map(|field| case.child_by_field_name(field));
        let places = file.names.get(name).into_iter().flatten().copied();
        let places = places.filter(|place| {
            let is_inside = |part: &Node<'t>| part.byte_range().contains(&place.start_byte());
            file.is_name(*place) && inside.iter().flatten().any(is_inside)
        });
        for place in places {
            self.place((at, place), function, from);
        }
    }
}
