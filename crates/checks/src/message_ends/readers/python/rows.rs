//! The rows of a list in Python: `[{"id": order.id} for order in orders]` on the side that sends,
//! and `for order in data["orders"]: show(order["id"])` on the one that receives.

use super::callers::In;
use super::changes::Runs;
use super::look::{Condition, From, Look, Way};
use super::*;
use crate::message_ends::fields::rows::EACH;
use crate::message_ends::fields::{Shape, What};

/// What gives a list with the same rows.
const SAME_ROWS: &[&str] = &["list", "reversed", "sorted", "tuple"];

const COMPREHENSIONS: &[&str] = &["generator_expression", "list_comprehension"];

impl<'t> Walk<'t> {
    /// A list that is written out, or made for each of something else.
    pub(super) fn list(&self, (at, node): In<'t>, by: Option<In<'t>>, left: usize) -> Shape {
        let mut rows: Option<Shape> = None;
        for row in self.rows_of((at, node), by, left) {
            rows = Some(match rows.take() {
                Some(others) => others.beside(row),
                None => row,
            });
        }
        Shape::rows(rows.unwrap_or(Shape::Unknown))
    }

    fn rows_of(&self, (at, node): In<'t>, by: Option<In<'t>>, left: usize) -> Vec<Shape> {
        let mut parts = named_children(node);
        parts.retain(|part| part.kind() != "comment");
        match node.kind() {
            kind if COMPREHENSIONS.contains(&kind) => {
                let row = parts.first().map(|row| self.shape((at, *row), by, left));
                row.into_iter().collect()
            }
            // `list(... for ...)`, `sorted(rows)`
            "call" => {
                let given = node.child_by_field_name("arguments");
                let first = given.and_then(|given| match COMPREHENSIONS.contains(&given.kind()) {
                    true => Some(given),
                    false => named_children(given).first().copied(),
                });
                match first {
                    Some(first) => vec![self.row_in((at, first), by, left)],
                    None => Vec::new(),
                }
            }
            _ => {
                let rows = parts.into_iter().map(|part| match part.kind() {
                    "list_splat" => match named_children(part).as_slice() {
                        [from] => self.row_in((at, *from), by, left),
                        _ => Shape::Unknown,
                    },
                    _ => self.shape((at, part), by, left),
                });
                rows.collect()
            }
        }
    }

    /// A row of the list that an expression holds.
    fn row_in(&self, (at, list): In<'t>, by: Option<In<'t>>, left: usize) -> Shape {
        let shape = match list.kind() {
            "generator_expression" => self.list((at, list), by, left),
            _ => self.shape((at, list), by, left),
        };
        match shape {
            Shape::Rows(row) => *row,
            _ => Shape::Unknown,
        }
    }

    /// The list `value` after what is done with its name before `name` sends it. Whatever may
    /// change a row opens all of them.
    pub(super) fn list_by_name(
        &self,
        (at, name): In<'t>,
        value: Node<'t>,
        by: Option<In<'t>>,
        left: usize,
    ) -> Shape {
        let file = &self.files[at];
        let of = file.text(name);
        let scope = file.scopes.around(name, of);
        let mut rows = match value.kind() {
            "identifier" => vec![self.row_in((at, value), by, left)],
            _ => self.rows_of((at, value), by, left),
        };
        // Another file adds to it: `from store import rows`.
        let importers = self.importers.get(&at).filter(|_| scope.is_none());
        let mut importers = importers.into_iter().flatten();
        if importers.any(|other| self.files[*other].names.contains_key(of)) {
            return Shape::One(What::List);
        }
        let mut may_get_more = false;
        for place in file.names.get(of).into_iter().flatten() {
            let is_it = file.is_name(*place) && file.scopes.around(*place, of) == scope;
            if !is_it || *place == name || self.runs(at, *place, name) == Runs::After {
                continue;
            }
            let Some(up) = file.up(*place) else {
                continue;
            };
            let outer = file.up(up);
            let call = outer.filter(|outer| outer.child_by_field_name("function") == Some(up));
            match up.kind() {
                "attribute" => {
                    let key = up.child_by_field_name("attribute");
                    let given = call.map(|call| Arguments::of(file, call).plain);
                    let last = given.as_ref().and_then(|given| given.last().copied());
                    match (key.map_or("", |k| file.text(k)), last) {
                        ("append" | "insert", Some(row)) => {
                            rows.push(self.shape((at, row), by, left));
                        }
                        ("extend", Some(more)) => rows.push(self.row_in((at, more), by, left)),
                        (
                            "clear" | "copy" | "count" | "index" | "pop" | "remove" | "reverse"
                            | "sort",
                            _,
                        ) => may_get_more = true,
                        _ => rows.push(Shape::Unknown),
                    }
                }
                "argument_list" => {
                    let called = outer.and_then(|call| call.child_by_field_name("function"));
                    let called = called.map_or("", |f| file.text(f));
                    let last = called.rsplit('.').next().unwrap_or(called);
                    if !changes::is_quiet(last) && !SAME_ROWS.contains(&last) {
                        rows.push(Shape::Unknown);
                    }
                }
                "assignment" if up.child_by_field_name("left") == Some(*place) => {}
                "pair"
                | "return_statement"
                | "if_statement"
                | "not_operator"
                | "comparison_operator"
                | "boolean_operator" => {}
                // `for row in rows:`, `[row for row in rows]`
                "for_statement" | "for_in_clause" => {
                    may_get_more = true;
                    let around = match up.kind() {
                        "for_in_clause" => outer,
                        _ => Some(up),
                    };
                    let target = up.child_by_field_name("left").filter(|l| l != place);
                    let is_safe = target
                        .zip(around)
                        .is_some_and(|(target, around)| self.only_reads_a_row(at, target, around));
                    if !is_safe {
                        rows.push(Shape::Unknown);
                    }
                }
                "subscript" => {
                    may_get_more = true;
                    if !self.is_harmless_for_a_row(at, up) {
                        rows.push(Shape::Unknown);
                    }
                }
                _ => rows.push(Shape::Unknown),
            }
        }
        let mut row = rows.into_iter().reduce(Shape::beside);
        if let (Some(Shape::Fields(fields)), true) = (&mut row, may_get_more) {
            let more = self.put_in_later().iter();
            let more = more.filter(|key| !fields.all.contains_key(*key));
            fields.may.extend(more.cloned());
        }
        Shape::rows(row.unwrap_or(Shape::Unknown))
    }

    /// The keys that some code of the app puts into a dictionary that is there already. A row that
    /// is taken out of a list may get each of them.
    fn put_in_later(&self) -> &BTreeSet<String> {
        self.put_in.get_or_init(|| {
            let mut found = BTreeSet::new();
            for file in &self.files {
                for node in file.nodes.iter().copied() {
                    match node.kind() {
                        "subscript" => {
                            let is_set = file.up(node).is_some_and(|up| {
                                matches!(up.kind(), "assignment" | "augmented_assignment")
                                    && up.child_by_field_name("left") == Some(node)
                            });
                            let key = node.child_by_field_name("subscript").filter(|_| is_set);
                            found.extend(key.and_then(|key| file.plain_text(key)));
                        }
                        "call" => {
                            let called = node.child_by_field_name("function");
                            let called = called.map_or("", |called| file.text(called));
                            let is_it = [".update", ".setdefault"];
                            if !is_it.iter().any(|name| called.ends_with(name)) {
                                continue;
                            }
                            let given = Arguments::of(file, node);
                            found.extend(given.named.iter().map(|(name, _)| name.to_string()));
                            for one in given.plain {
                                found.extend(file.plain_text(one));
                                for pair in named_children(one) {
                                    let key = pair.child_by_field_name("key");
                                    found.extend(key.and_then(|key| file.plain_text(key)));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            found
        })
    }

    /// Whether nothing in `around` hands the row `target` to code that may add to it.
    fn only_reads_a_row(&self, at: usize, target: Node<'t>, around: Node<'t>) -> bool {
        let file = &self.files[at];
        let mut parts = descendants(target);
        parts.push(target);
        parts.retain(|part| part.kind() == "identifier");
        parts.into_iter().all(|name| {
            let of = file.text(name);
            let scope = file.scopes.around(name, of);
            let places = file.names.get(of).into_iter().flatten();
            let mut places = places.filter(|place| {
                around.start_byte() <= place.start_byte()
                    && place.end_byte() <= around.end_byte()
                    && file.scopes.around(**place, of) == scope
            });
            places.all(|place| self.is_harmless_for_a_row(at, *place))
        })
    }

    /// `row["id"]`, `print(row)`, `rows.remove(row)`. A key that is put in is one of [`Self::put_in_later`].
    fn is_harmless_for_a_row(&self, at: usize, row: Node<'t>) -> bool {
        let file = &self.files[at];
        let Some(up) = file.up(row) else {
            return false;
        };
        match up.kind() {
            "argument_list" => {
                let called = file
                    .up(up)
                    .and_then(|call| call.child_by_field_name("function"));
                let called = called.map_or("", |f| file.text(f));
                let last = called.rsplit('.').next().unwrap_or(called);
                changes::is_quiet(last) || matches!(last, "append" | "index" | "remove")
            }
            "attribute" => {
                let key = up.child_by_field_name("attribute");
                let key = key.map_or("", |key| file.text(key));
                let given = file.up(up).filter(|call| call.kind() == "call");
                let given = given.map(|call| Arguments::of(file, call));
                match key {
                    "update" => given.is_some_and(|given| {
                        let mut plain = given.plain.iter();
                        !given.is_open && plain.all(|one| one.kind() == "dictionary")
                    }),
                    _ => true,
                }
            }
            "assignment" if up.child_by_field_name("left") == Some(row) => {
                // `rows[0] = load()`; the name of a row alone may get another value.
                row.kind() == "identifier"
            }
            _ => true,
        }
    }

    /// Whether a value is a list that the code writes out.
    pub(super) fn is_a_list(&self, (at, value): In<'t>) -> bool {
        match value.kind() {
            "list" | "list_comprehension" => true,
            "call" => {
                let called = value.child_by_field_name("function");
                called.is_some_and(|f| matches!(self.files[at].text(f), "list" | "sorted"))
            }
            _ => false,
        }
    }
}

impl<'t> Look<'_, 't> {
    /// `for order in orders:` and `... for order in orders`: what is done with each `order`.
    /// `around` is the loop or the whole expression. `false` when it gives the rows no name.
    pub(super) fn each_row(
        &mut self,
        (at, target): In<'t>,
        around: Node<'t>,
        function: Node<'t>,
        from: &From<'t>,
    ) -> bool {
        if target.kind() != "identifier" || from.is_object {
            return false;
        }
        let file = &self.walk.files[at];
        let name = file.text(target);
        let Some(scope) = file.scopes.around(target, name) else {
            return false;
        };
        let mut row = from.clone();
        row.path = row.path.with(EACH);
        let is_inside = |place: &Node<'t>| {
            around.start_byte() <= place.start_byte() && place.end_byte() <= around.end_byte()
        };
        let places = file.names.get(name).into_iter().flatten().copied();
        let places: Vec<Node<'t>> = places
            .filter(|place| *place != target && is_inside(place) && file.is_name(*place))
            .filter(|place| file.scopes.around(*place, name) == Some(scope))
            .collect();
        // `order = load(order)`: from here on it holds something else.
        let is_set = |place: &Node<'t>| {
            file.up(*place).is_some_and(|up| {
                up.kind() == "assignment" && up.child_by_field_name("left") == Some(*place)
            })
        };
        let last = places.iter().copied().find(|place| is_set(place));
        let end = last.and_then(|place| Some(file.up(place)?.end_byte()));
        self.is_held((at, scope, name), &row);
        for place in places {
            if !is_set(&place) && end.is_none_or(|end| place.start_byte() < end) {
                self.place((at, place), function, &row);
            }
        }
        true
    }

    /// The name and the loop that a list is gone through with, when `node` is that list:
    /// `for order in node:`, `for at, order in enumerate(node):`
    pub(super) fn gone_through(&self, at: usize, node: Node<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let file = &self.walk.files[at];
        let up = file.up(node)?;
        let is_list = up.child_by_field_name("right") == Some(node);
        let whole = |of: Node<'t>| match of.kind() {
            "for_statement" => Some(of),
            "for_in_clause" => file.up(of),
            _ => None,
        };
        if let Some(whole) = whole(up).filter(|_| is_list) {
            return Some((up.child_by_field_name("left")?, whole));
        }
        let call = file.up(up).filter(|_| up.kind() == "argument_list")?;
        let of = file.up(call)?;
        let is_counted = file.text(call.child_by_field_name("function")?) == "enumerate"
            && of.child_by_field_name("right") == Some(call);
        let whole = whole(of).filter(|_| is_counted)?;
        let names = named_children(of.child_by_field_name("left")?);
        match names.as_slice() {
            [_, row] => Some((*row, whole)),
            _ => None,
        }
    }

    /// `sorted(orders)`: the call, when it has the same rows.
    pub(super) fn same_rows(&self, at: usize, node: Node<'t>) -> Option<Node<'t>> {
        let file = &self.walk.files[at];
        let given = file.up(node).filter(|up| up.kind() == "argument_list")?;
        let call = file.up(given)?;
        let called = file.text(call.child_by_field_name("function")?);
        let is_first = named_children(given).first() == Some(&node);
        (is_first && SAME_ROWS.contains(&called)).then_some(call)
    }

    /// `orders[0]["id"]`, `orders[0].get("id")`
    pub(super) fn is_a_row_of(&self, at: usize, part: Node<'t>) -> bool {
        let file = &self.walk.files[at];
        let index = part.child_by_field_name("subscript");
        let is_first = index.is_some_and(|index| index.kind() == "integer");
        is_first
            && file.up(part).is_some_and(|up| match up.kind() {
                "subscript" => {
                    let key = up.child_by_field_name("subscript");
                    key.is_some_and(|key| file.plain_text(key).is_some())
                }
                "attribute" => {
                    let key = up.child_by_field_name("attribute");
                    key.is_some_and(|key| file.text(key) == "get")
                }
                _ => false,
            })
    }
}

/// `[... for order in orders if order["paid"]]`: what has to be so for each of them.
pub(super) fn asked_in_a_comprehension<'t>(at: usize, whole: Node<'t>) -> Vec<Condition<'t>> {
    let parts = named_children(whole).into_iter();
    let asked = parts.filter(|part| part.kind() == "if_clause");
    let asked = asked.filter_map(|part| named_children(part).first().copied());
    let asked = asked.map(|on| Condition {
        on: Some((at, on)),
        way: Way::True,
    });
    asked.collect()
}
