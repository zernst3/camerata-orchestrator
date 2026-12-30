//! A message that a model of `pydantic` takes over: one class, or the one of a union that fits
//! (`TypeAdapter(Union[Paid, Left]).validate_python(message)`). The classes say themselves which
//! names they take: `type: Literal["paid"]`.

use super::callers::In;
use super::look::{Condition, From, Look, Way};
use super::onward::Key;
use super::*;

/// Names and unions in a union, one in the other.
const MAX_INSIDE: usize = 12;

/// Which classes a call makes of a message.
pub(super) enum Makes<'t> {
    /// The one that fits.
    OneOf(Vec<In<'t>>),
    /// `MODELS[message["type"]]`: the expression that asks, and each class with its name.
    Asked(In<'t>, Vec<(In<'t>, In<'t>)>),
}

/// A class that takes a message, and the call that makes it.
pub(super) struct Taker<'t> {
    pub(super) class: In<'t>,
    pub(super) call: In<'t>,
}

impl<'t> Walk<'t> {
    /// The classes that a type stands for. `None` when one of them isn't shown.
    fn classes_of(&self, (at, node): In<'t>, left: usize) -> Option<Vec<In<'t>>> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        let of_all = |nodes: Vec<Node<'t>>| {
            let mut found = Vec::new();
            for node in nodes.into_iter().filter(|n| file.text(*n) != "None") {
                found.extend(self.classes_of((at, node), left)?);
            }
            (!found.is_empty()).then_some(found)
        };
        match node.kind() {
            "type" | "parenthesized_expression" => of_all(named_children(node)),
            "binary_operator" | "union_type" => of_all(named_children(node)),
            "subscript" | "generic_type" => {
                let mut parts = named_children(node).into_iter();
                let name = last_word(file.text(parts.next()?));
                let inside = parts.flat_map(|part| match part.kind() {
                    "type_parameter" => named_children(part),
                    _ => vec![part],
                });
                match name {
                    "Annotated" => of_all(inside.take(1).collect()),
                    "Union" | "Optional" => of_all(inside.collect()),
                    _ => None,
                }
            }
            "identifier" | "attribute" => {
                if let Some(class) = self.class_named(at, node) {
                    return match self.root_of(class) {
                        Some(root) => self.classes_of(root, left),
                        None => Some(vec![class]),
                    };
                }
                let (home, name) = self.definition(at, node)?;
                let of = &self.files[home];
                let value = of.scopes.constant(None, name).or_else(|| {
                    // `type Message = Paid | Left`
                    let mut places = of.names.get(name)?.iter();
                    places.find_map(|place| {
                        let alias = of.above(*place, &["type_alias_statement"])?;
                        let [left, right] = named_children(alias)[..] else {
                            return None;
                        };
                        (of.text(left) == name).then_some(right)
                    })
                })?;
                self.classes_of((home, value), left)
            }
            _ => None,
        }
    }

    /// What `class Message(RootModel[Paid | Left])` or `root: Paid | Left` in it stands for.
    fn root_of(&self, (at, class): In<'t>) -> Option<In<'t>> {
        let file = &self.files[at];
        let bases = named_children(class.child_by_field_name("superclasses")?);
        for base in bases {
            if let ("subscript", [of, inner]) = (base.kind(), named_children(base).as_slice()) {
                if last_word(file.text(*of)) == "RootModel" {
                    return Some((at, *inner));
                }
            }
        }
        let body = named_children(class.child_by_field_name("body")?);
        body.into_iter().find_map(|line| {
            let line = named_children(line).first().copied()?;
            let name = file.text(line.child_by_field_name("left")?);
            let is_root = matches!(name, "root" | "__root__");
            let kind = line.child_by_field_name("type").filter(|_| is_root)?;
            Some((at, kind))
        })
    }

    /// What a call makes of the message it gets, and where the message stands in it: `None` for
    /// `**message`.
    pub(super) fn makes(&self, at: usize, call: Node<'t>) -> Option<(Makes<'t>, Option<Node<'t>>)> {
        let file = &self.files[at];
        let called = call.child_by_field_name("function")?;
        let arguments = Arguments::of(file, call);
        let first = arguments.plain.first().copied();
        if last_word(file.text(called)) == "parse_obj_as" {
            let [of, message] = arguments.plain.as_slice() else {
                return None;
            };
            let all = self.classes_of((at, *of), MAX_INSIDE)?;
            return Some((Makes::OneOf(all), Some(*message)));
        }
        let method = called.child_by_field_name("attribute");
        let method = method.map_or("", |method| file.text(method));
        let object = called.child_by_field_name("object");
        let of = match (method, object) {
            ("validate_python" | "validate_json", Some(object)) => self.adapts((at, object))?,
            (
                "model_validate" | "model_validate_json" | "parse_obj" | "parse_raw",
                Some(object),
            ) => (at, object),
            _ => {
                let has_splat = named_children(call.child_by_field_name("arguments")?)
                    .iter()
                    .any(|part| part.kind() == "dictionary_splat");
                has_splat.then_some(())?;
                return Some((self.made_by((at, called))?, None));
            }
        };
        Some((self.made_by(of)?, Some(first?)))
    }

    fn made_by(&self, (at, of): In<'t>) -> Option<Makes<'t>> {
        if let Some(all) = self.classes_of((at, of), MAX_INSIDE) {
            return Some(Makes::OneOf(all));
        }
        // `MODELS[message["type"]]`, `MODELS.get(message["type"])`, also through a name.
        let mut of = of;
        if of.kind() == "identifier" {
            let [value] = self.local_values(at, of)?[..] else {
                return None;
            };
            of = value;
        }
        let (table, index) = self.asks_a_table((at, of))?;
        let entries = self.all_entries((at, table))?;
        entries.complete.then_some(())?;
        let all = entries.all.into_iter().map(|entry| {
            let Key::At(name) = entry.key else {
                return None;
            };
            let (at, class) = entry.value;
            Some((name, self.class_named(at, class)?))
        });
        Some(Makes::Asked((at, index), all.collect::<Option<_>>()?))
    }

    /// `Message` of `TypeAdapter(Message)`, also when a name holds the adapter.
    fn adapts(&self, (at, node): In<'t>) -> Option<In<'t>> {
        let file = &self.files[at];
        if node.kind() == "call" {
            let called = node.child_by_field_name("function")?;
            let is_it = last_word(file.text(called)).starts_with("TypeAdapter");
            let first = Arguments::of(file, node).plain.first().copied();
            return is_it.then_some((at, first?));
        }
        let value = match self.local_values(at, node) {
            Some(values) => match values[..] {
                [only] => (at, only),
                _ => return None,
            },
            None => {
                let (home, name) = self.names_in(at, node)?;
                (home, self.files[home].scopes.constant(None, name)?)
            }
        };
        (value.1.kind() == "call").then(|| self.adapts(value))?
    }
}

impl<'t> Look<'_, 't> {
    /// Follows a message into the classes that `call` makes of it, and what is done with the
    /// object. `false` when a class doesn't say what it takes.
    pub(super) fn made_a_model(
        &mut self,
        (at, call): In<'t>,
        function: Node<'t>,
        from: &From<'t>,
    ) -> bool {
        let Some((makes, _)) = self.walk.makes(at, call) else {
            return false;
        };
        let takers: Vec<(In<'t>, Option<Condition<'t>>)> = match makes {
            Makes::OneOf(all) => {
                let is_one = all.len() == 1;
                let all = all.into_iter().map(|class| {
                    let has_names = !self.walk.fixed_fields(class).is_empty();
                    let way = match has_names {
                        true => Way::Member(class),
                        false => Way::NotKnown,
                    };
                    let on = has_names.then_some((at, call));
                    // One without names takes every message.
                    let is_open = is_one && !has_names;
                    (class, (!is_open).then_some(Condition { on, way }))
                });
                all.collect()
            }
            Makes::Asked(asked, all) => {
                let all = all.into_iter().map(|(name, class)| {
                    let (on, way) = (Some(asked), Way::Is(name));
                    (class, Some(Condition { on, way }))
                });
                all.collect()
            }
        };
        if !takers.iter().all(|(class, _)| self.walk.has_fields(*class)) {
            return false;
        }
        let around = self.around_now();
        let mut is_open = false;
        for (class, condition) in &takers {
            let mut inner = from.clone();
            inner.depends_on.extend(*condition);
            self.around_is(&around);
            if !self.taken_by_a_model(*class, (at, call), &inner) {
                self.goes_on(&inner);
                is_open = true;
            }
            if from.path.fields.is_empty() {
                self.takers.push(Taker {
                    class: *class,
                    call: (at, call),
                });
            }
        }
        let mut inner = from.clone();
        if from.path.fields.is_empty() {
            inner.depends_on.push(Condition {
                on: Some((at, call)),
                way: Way::Made,
            });
        }
        inner.is_object = true;
        inner.is_open = is_open;
        inner.calls += 1;
        self.place((at, call), function, &inner);
        true
    }
}

/// `Union` of `typing.Union`.
pub(super) fn last_word(text: &str) -> &str {
    text.rsplit('.').next().unwrap_or(text)
}
