//! Messages that are objects of a class of the repository: `Paid(order=1).model_dump()` of a
//! pydantic model, `asdict(Paid(1))` of a dataclass, `Paid(type="paid")` of a `TypedDict`.

use super::callers::In;
use super::onward::Needs;
use super::unions::last_word;
use super::uses::last_key;
use super::*;
use crate::message_ends::fields::{Fields, Shape, What};

/// Classes of classes.
const MAX_BASES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pydantic,
    Dataclass,
    TypedDict,
}

struct Field<'t> {
    name: &'t str,
    /// The file of the class, and what stands behind the `:`.
    kind: In<'t>,
    default: Option<In<'t>>,
}

/// A field that takes only some names.
pub(super) struct FixedField<'t> {
    pub(super) name: &'t str,
    pub(super) names: Vec<In<'t>>,
    pub(super) default: Option<In<'t>>,
}

/// What a class says of its objects.
struct Model<'t> {
    kind: Kind,
    fields: Vec<Field<'t>>,
    /// Whether an object may be sent with other fields than these.
    is_open: bool,
    /// Whether a function of the class changes what it gets before the fields are looked at.
    fills_first: bool,
    /// The fields that a function of the class writes in its own way.
    written: Vec<String>,
}

/// How the fields of an object are made a message: `None` when a call does nothing of the kind.
pub(super) enum Dump {
    /// All of them.
    Whole,
    /// Some may be left out: `model_dump(exclude_none=True)`.
    Partly,
}

impl<'t> Walk<'t> {
    /// The object in `paid.model_dump()`, `paid.json()`, `asdict(paid)`.
    pub(super) fn dumped(&self, (at, call): In<'t>) -> Option<(Node<'t>, Dump)> {
        let file = &self.files[at];
        let function = call.child_by_field_name("function")?;
        let arguments = Arguments::of(file, call);
        let is_whole = !arguments.is_open
            && arguments.named.iter().all(|(name, _)| {
                matches!(
                    *name,
                    "mode" | "indent" | "round_trip" | "warnings" | "ensure_ascii"
                )
            });
        let dump = if is_whole { Dump::Whole } else { Dump::Partly };
        if function.kind() == "attribute" {
            let method = file.text(function.child_by_field_name("attribute")?);
            if matches!(method, "model_dump" | "model_dump_json" | "dict" | "json") {
                return Some((function.child_by_field_name("object")?, dump));
            }
        }
        let is_it = file.outside(function).is_some_and(|(module, name, _)| {
            module == "dataclasses" && name == "asdict"
                || module.starts_with("fastapi") && name == "jsonable_encoder"
        });
        let [object] = arguments.plain.as_slice() else {
            return None;
        };
        is_it.then_some((*object, dump))
    }

    /// Whether a call makes an object of a class whose fields are shown.
    pub(super) fn is_a_model(&self, at: usize, call: Node<'t>) -> bool {
        self.model_made_by(at, call).is_some()
    }

    fn model_made_by(&self, at: usize, call: Node<'t>) -> Option<Model<'t>> {
        (call.kind() == "call").then_some(())?;
        let class = call.child_by_field_name("function")?;
        matches!(class.kind(), "identifier" | "attribute").then_some(())?;
        let class = self.class_named(at, class)?;
        self.model(class, MAX_BASES)
    }

    /// `Config(...)` of `self.config = Config(...)`, the only one that the class keeps there.
    pub(super) fn kept_model(&self, at: usize, node: Node<'t>) -> Option<Node<'t>> {
        let file = &self.files[at];
        let object = node.child_by_field_name("object")?;
        (file.text(object) == "self").then_some(())?;
        let class = file.above(node, &["class_definition"])?;
        let places = file
            .names
            .get(file.text(node.child_by_field_name("attribute")?))?;
        let mut values = places.iter().filter_map(|place| {
            let member = file.up(*place)?;
            let set = file.up(member)?;
            let is_set = file.text(member) == file.text(node)
                && set.child_by_field_name("left") == Some(member)
                && file.above(member, &["class_definition"]) == Some(class);
            is_set.then(|| set.child_by_field_name("right"))
        });
        let (Some(Some(value)), None) = (values.next(), values.next()) else {
            return None;
        };
        self.is_a_model(at, value).then_some(value)
    }

    /// The one class of the repository that an expression names.
    pub(super) fn class_named(&self, at: usize, node: Node<'t>) -> Option<In<'t>> {
        let (file, name) = self.definition(at, node)?;
        self.class_called(file, name)
    }

    /// The one class of a file with this name.
    pub(super) fn class_called(&self, file: usize, name: &str) -> Option<In<'t>> {
        let of = &self.files[file];
        let mut classes = of.names.get(name)?.iter().filter_map(|n| {
            let class = of.up(*n)?;
            let is_it =
                class.kind() == "class_definition" && class.child_by_field_name("name") == Some(*n);
            is_it.then_some(class)
        });
        match (classes.next(), classes.next()) {
            (Some(class), None) => Some((file, class)),
            _ => None,
        }
    }

    fn model(&self, (at, class): In<'t>, left: usize) -> Option<Model<'t>> {
        let left = left.checked_sub(1)?;
        let file = &self.files[at];
        let mut model: Option<Model<'t>> = None;
        let mut is_open = false;
        let whole = file
            .up(class)
            .filter(|up| up.kind() == "decorated_definition");
        for decorator in whole.into_iter().flat_map(named_children) {
            if decorator.kind() != "decorator" {
                continue;
            }
            let named = named_children(decorator).first().copied()?;
            let named = named.child_by_field_name("function").unwrap_or(named);
            match file.outside(named) {
                Some((module, "dataclass", _)) if module.ends_with("dataclasses") => {
                    model = Some(Model {
                        kind: Kind::Dataclass,
                        fields: Vec::new(),
                        is_open: false,
                        fills_first: false,
                        written: Vec::new(),
                    });
                }
                _ => is_open = true,
            }
        }
        let bases = class.child_by_field_name("superclasses");
        for base in bases.map(named_children).unwrap_or_default() {
            if matches!(base.kind(), "keyword_argument" | "comment") {
                is_open |= !file.text(base).starts_with("total");
                continue;
            }
            // `Frame(BaseModel, Generic[T])`
            let named = base.child_by_field_name("value").unwrap_or(base);
            let empty = |kind| Model {
                kind,
                fields: Vec::new(),
                is_open: false,
                fills_first: false,
                written: Vec::new(),
            };
            let of = match file.outside(named) {
                Some((module, "BaseModel", _)) if module.starts_with("pydantic") => {
                    Some(empty(Kind::Pydantic))
                }
                Some((module, "TypedDict", _)) if module.starts_with("typing") => {
                    Some(empty(Kind::TypedDict))
                }
                Some((module, "Generic" | "Protocol", _)) if module.starts_with("typing") => {
                    continue
                }
                Some(("abc", "ABC", _)) => continue,
                _ => {
                    let of = self.class_named(at, named);
                    of.and_then(|of| self.model(of, left))
                }
            };
            match (of, &mut model) {
                (None, _) => is_open = true,
                (Some(of), Some(model)) => {
                    model.is_open |= of.is_open;
                    model.fills_first |= of.fills_first;
                    model.written.extend(of.written);
                    model.fields.splice(0..0, of.fields);
                }
                (Some(of), None) => model = Some(of),
            }
        }
        let mut model = model?;
        model.is_open |= is_open;
        for part in class.child_by_field_name("body").map(named_children)? {
            self.take_part(at, part, &mut model);
        }
        Some(model)
    }

    /// One line of the class.
    fn take_part(&self, at: usize, part: Node<'t>, model: &mut Model<'t>) {
        let file = &self.files[at];
        match part.kind() {
            "expression_statement" => {}
            // `@computed_field`, `@model_serializer`; `@property` and `@validator` send nothing.
            "decorated_definition" => {
                let decorators = named_children(part).into_iter();
                for decorator in decorators.filter(|d| d.kind() == "decorator") {
                    model.is_open |= !sends_nothing(file, decorator);
                    let says = file.text(decorator);
                    // `@model_validator(mode="before")`, `@root_validator(pre=True)`
                    let words = ["before", "wrap", "pre=True"];
                    model.fills_first |= words.iter().any(|word| says.contains(word));
                    if says.contains("field_serializer") {
                        let named = named_children(decorator).first().copied();
                        let names = named.map(|call| Arguments::of(file, call).plain);
                        let names = names.into_iter().flatten();
                        let names = names.filter_map(|name| file.plain_text(name));
                        model.written.extend(names);
                    }
                }
                return;
            }
            "function_definition" => {
                let name = part
                    .child_by_field_name("name")
                    .map_or("", |n| file.text(n));
                let is_changed = matches!(
                    name,
                    "model_dump" | "model_dump_json" | "dict" | "json" | "__iter__" | "__init__"
                );
                model.is_open |= is_changed;
                return;
            }
            "comment" | "pass_statement" => return,
            // `class Config:`
            _ => {
                let text = file.text(part);
                // `class Config(Shared):` has more than what stands here.
                let has_more = part.child_by_field_name("superclasses").is_some();
                model.is_open |= has_more || says_more(text);
                return;
            }
        }
        let children = named_children(part);
        let Some(assignment) = children.first().filter(|n| n.kind() == "assignment") else {
            return;
        };
        let Some(name) = assignment.child_by_field_name("left") else {
            return;
        };
        let value = assignment.child_by_field_name("right");
        let Some(kind) = assignment.child_by_field_name("type") else {
            let name = file.text(name);
            // `model_config = ConfigDict(extra="allow")`
            model.is_open |= says_more(file.text(*assignment));
            model.is_open |= name == "model_config" && !is_written_out(file, value);
            // `type = "paid"` gives a field of the class below another default.
            let of = model.fields.iter_mut().find(|field| field.name == name);
            if let Some(field) = of {
                field.default = value.map(|value| (at, value));
            }
            return;
        };
        let (name, text) = (file.text(name), file.text(kind));
        if name.starts_with('_') || text.contains("ClassVar") || text.contains("InitVar") {
            return;
        }
        if name == "model_config" {
            model.is_open |= says_more(file.text(*assignment)) || !is_written_out(file, value);
            return;
        }
        let says = file.text(*assignment);
        // `order: int = Field(alias="orderId")`
        if says.contains("alias") || says.contains("exclude") || says.contains("erializer") {
            model.is_open = true;
        }
        let field = Field {
            name,
            kind: (at, kind),
            default: value.map(|value| (at, self.default_in(at, value))),
        };
        match model.fields.iter_mut().find(|known| known.name == name) {
            Some(known) => *known = field,
            None => model.fields.push(field),
        }
    }

    /// `"paid"` of `Field("paid")`, `Field(default="paid", description="...")`.
    fn default_in(&self, at: usize, value: Node<'t>) -> Node<'t> {
        let file = &self.files[at];
        let called = value.child_by_field_name("function");
        let is_field = called.is_some_and(|f| matches!(file.text(f), "Field" | "field"));
        let inner = is_field.then(|| Arguments::of(file, value).get(0, "default"));
        inner.flatten().unwrap_or(value)
    }

    /// The value that a field of the object gets, in `Paid(order=1)` or from its class.
    /// `None` when the class has no such field.
    pub(super) fn value_in_model(&self, (at, call): In<'t>, key: &str) -> Option<Option<In<'t>>> {
        let model = self.model_made_by(at, call)?;
        let given = Arguments::of(&self.files[at], call);
        let index = model.fields.iter().position(|field| field.name == key);
        let by_place = index.filter(|_| model.kind == Kind::Dataclass);
        let own = by_place.and_then(|index| given.plain.get(index).copied());
        let own = own.or_else(|| {
            let mut named = given.named.iter();
            named
                .find(|(name, _)| *name == key)
                .map(|(_, value)| *value)
        });
        if let Some(own) = own {
            return Some(Some((at, own)));
        }
        if given.is_open || index.is_none() {
            // `Paid(**row)` may give it.
            return (given.is_open || model.is_open).then_some(None);
        }
        let default = model.fields[index?].default;
        match (default, model.kind) {
            (_, Kind::TypedDict) => None,
            (default, _) => Some(default),
        }
    }

    /// The fields of the object that a call makes.
    pub(super) fn shape_of_model(
        &self,
        (at, call): In<'t>,
        by: Option<In<'t>>,
        left: usize,
    ) -> Option<Fields> {
        let model = self.model_made_by(at, call)?;
        let given = Arguments::of(&self.files[at], call);
        let mut fields = Fields {
            open: model.is_open || given.is_open && model.kind == Kind::TypedDict,
            ..Fields::default()
        };
        for (index, field) in model.fields.iter().enumerate() {
            let by_place = given
                .plain
                .get(index)
                .filter(|_| model.kind == Kind::Dataclass);
            let named = given.named.iter().find(|(name, _)| *name == field.name);
            let own = by_place.or(named.map(|(_, value)| value));
            if own.is_none() && model.kind == Kind::TypedDict {
                continue;
            }
            // Its class says what it is, whatever it is made of.
            let of_class = (model.kind == Kind::Pydantic)
                .then(|| self.shape_of_class(field.kind, left))
                .flatten();
            let shape = match (self.shape_of_kind(field.kind), own) {
                (Shape::Unknown, Some(_)) if of_class.is_some() => {
                    of_class.map_or(Shape::Unknown, Shape::Fields)
                }
                (Shape::Unknown, Some(own)) => match self.shape((at, *own), by, left) {
                    // A model may turn a dictionary into an object with more.
                    Shape::Fields(fields) if model.kind != Kind::Pydantic => Shape::Fields(fields),
                    Shape::Fields(_) => Shape::Unknown,
                    shape => shape,
                },
                (shape, _) => shape,
            };
            let is_written = |name: &String| name == field.name || name == "*";
            let shape = match model.written.iter().any(is_written) {
                true => Shape::Unknown,
                false => shape,
            };
            fields.all.insert(field.name.to_string(), shape);
        }
        Some(fields)
    }

    /// Whether objects of a class have exactly the fields that it names.
    pub(super) fn has_fields(&self, class: In<'t>) -> bool {
        self.model(class, MAX_BASES).is_some()
    }

    /// The fields of a class that take only some names, `type: Literal["paid"] = "paid"`: the
    /// field, the names, and what it has by itself.
    pub(super) fn fixed_fields(&self, class: In<'t>) -> Vec<FixedField<'t>> {
        let model = self.model(class, MAX_BASES);
        let model = model.filter(|model| model.kind == Kind::Pydantic);
        let fields = model.map(|model| model.fields).unwrap_or_default();
        let fixed = fields.into_iter().filter_map(|field| {
            let (at, kind) = field.kind;
            let inner = named_children(kind);
            let kind = inner.first().filter(|_| kind.kind() == "type");
            let parts = named_children(*kind?);
            let (name, parts) = parts.split_first()?;
            (last_word(self.files[at].text(*name)) == "Literal").then_some(())?;
            let mut open: Vec<Node<'t>> = parts.to_vec();
            let mut names = Vec::new();
            while let Some(part) = open.pop() {
                match part.kind() {
                    "type_parameter" | "type" => open.extend(named_children(part)),
                    _ => names.push((at, part)),
                }
            }
            names.reverse();
            Some(FixedField {
                name: field.name,
                names,
                default: field.default,
            })
        });
        fixed.collect()
    }

    /// The names that a class takes in the field `key`.
    pub(super) fn names_taken(&self, class: In<'t>, key: &str) -> Option<Vec<In<'t>>> {
        let mut fields = self.fixed_fields(class).into_iter();
        fields.find(|field| field.name == key).map(|f| f.names)
    }

    /// The fields that `Paid(**message)` fails without. `None` when the class doesn't say it all.
    pub(super) fn needs_of(&self, class: In<'t>) -> Option<Needs> {
        let mut found = Needs::new();
        self.add_needs(class, &mut Vec::new(), &mut found)?;
        Some(found)
    }

    fn add_needs(&self, class: In<'t>, way: &mut Vec<String>, found: &mut Needs) -> Option<()> {
        let model = self.model(class, MAX_BASES)?;
        let is_shown = !model.is_open && !model.fills_first && model.kind != Kind::TypedDict;
        if !is_shown || way.len() > MAX_BASES {
            return None;
        }
        for field in model
            .fields
            .iter()
            .filter(|f| self.is_needed(f, model.kind))
        {
            way.push(field.name.to_string());
            let inner = self
                .class_of_kind(field.kind)
                .filter(|_| model.kind == Kind::Pydantic);
            let what = inner.map(|_| What::Fields);
            found.push((way.clone(), what));
            if let Some(inner) = inner {
                // What it can't read there it just doesn't name.
                let _ = self.add_needs(inner, way, found);
            }
            way.pop();
        }
        Some(())
    }

    /// Whether an object can't be made without the field: `id: str`, `id: str = Field(...)`.
    fn is_needed(&self, field: &Field<'t>, kind: Kind) -> bool {
        let Some((at, value)) = field.default else {
            // `str | None` was optional by itself before version 2.
            let says = self.files[field.kind.0].text(field.kind.1);
            let may_be_none = ["Optional", "None", "Any"].iter().any(|w| says.contains(w));
            return !(may_be_none && kind == Kind::Pydantic && self.has_old_pydantic());
        };
        let file = &self.files[at];
        let called = value.child_by_field_name("function");
        let is_field = called.is_some_and(|f| matches!(file.text(f), "Field" | "field"));
        let has_own = || {
            let named = Arguments::of(file, value).named;
            // `field(init=False)`
            let is_own = |name: &str| name.starts_with("default") || name == "init";
            named.iter().any(|(name, _)| is_own(name))
        };
        value.kind() == "ellipsis" || is_field && !has_own()
    }

    /// Whether the app uses a `pydantic` before version 2, or its way of working in the new one.
    fn has_old_pydantic(&self) -> bool {
        self.is_old_pydantic
            || self.files.iter().any(|file| {
                let mut imports = file.scopes.imports();
                imports.any(|(_, _, (module, _))| module.starts_with("pydantic.v1"))
            })
    }

    /// `Order` of `order: Order`.
    fn class_of_kind(&self, (at, kind): In<'t>) -> Option<In<'t>> {
        let name = match named_children(kind).as_slice() {
            [only] if kind.kind() == "type" => *only,
            _ => kind,
        };
        let class = self.class_named(at, name)?;
        self.model(class, MAX_BASES).map(|_| class)
    }

    /// The fields of `order: Order`, when `Order` is such a class too.
    fn shape_of_class(&self, (at, kind): In<'t>, left: usize) -> Option<Fields> {
        let left = left.checked_sub(1)?;
        let name = match named_children(kind).as_slice() {
            [only] if kind.kind() == "type" => *only,
            _ => kind,
        };
        let model = self.model(self.class_named(at, name)?, MAX_BASES)?;
        // A dictionary may leave out what its type names.
        if model.kind == Kind::TypedDict {
            return None;
        }
        let shape = |kind: In<'t>| match self.shape_of_kind(kind) {
            Shape::One(What::List) => {
                let parts = descendants(kind.1).into_iter();
                let mut rows = parts.filter(|part| part.kind() == "type" && *part != kind.1);
                let row = rows.next();
                let row = row.map(|row| match self.shape_of_kind((kind.0, row)) {
                    Shape::Unknown => self
                        .shape_of_class((kind.0, row), left)
                        .map_or(Shape::Unknown, Shape::Fields),
                    shape => shape,
                });
                Shape::rows(row.unwrap_or(Shape::Unknown))
            }
            Shape::Unknown => self
                .shape_of_class(kind, left)
                .map_or(Shape::Unknown, Shape::Fields),
            shape => shape,
        };
        let all = model.fields.iter();
        let all = all.map(|field| (field.name.to_string(), shape(field.kind)));
        Some(Fields {
            all: all.collect(),
            open: model.is_open,
            ..Fields::default()
        })
    }

    fn shape_of_kind(&self, (at, kind): In<'t>) -> Shape {
        match self.files[at].text(kind) {
            "str" => Shape::One(What::Text),
            "int" | "float" => Shape::One(What::Number),
            "bool" => Shape::One(What::Truth),
            text if text.starts_with("list[") || text.starts_with("List[") || text == "list" => {
                Shape::One(What::List)
            }
            _ => Shape::Unknown,
        }
    }

    /// Whether a field of the object that a name holds gets another value: `paid.type = kind()`.
    pub(super) fn sets_a_field(&self, at: usize, name: Node<'t>, keys: &[&str]) -> bool {
        let file = &self.files[at];
        let of = file.text(name);
        let scope = file.scopes.around(name, of);
        file.names.get(of).into_iter().flatten().any(|place| {
            let Some(up) = file.up(*place).filter(|up| up.kind() == "attribute") else {
                return false;
            };
            let key = up
                .child_by_field_name("attribute")
                .map_or("", |k| file.text(k));
            let is_set = file.up(up).is_some_and(|outer| {
                matches!(outer.kind(), "assignment" | "augmented_assignment")
                    && outer.child_by_field_name("left") == Some(up)
            });
            is_set && keys.contains(&key) && file.scopes.around(*place, of) == scope
        })
    }
}

/// Whether a file that names packages asks for a `pydantic` before version 2.
pub(super) fn asks_for_old_pydantic(path: &str, text: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_list = name.contains("requirements") && !name.ends_with(".py")
        || matches!(
            name,
            "pyproject.toml" | "setup.py" | "setup.cfg" | "Pipfile" | "constraints.txt"
        );
    is_list
        && text.lines().any(|line| {
            let mut parts = line.split("pydantic").skip(1);
            parts.any(|rest| {
                let is_name = !rest.starts_with(['-', '_', '.']);
                let rest: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
                let rest = rest.split(',').take(3).collect::<Vec<_>>().join(",");
                let old = ["<2", "==1", "~=1", "\"1", "^1", "<=1"];
                is_name && old.iter().any(|sign| rest.contains(sign))
            })
        })
}

/// Whether all settings of a class stand here: `ConfigDict(frozen=True)`, and not `CAMEL` or
/// `ConfigDict(**CAMEL)`.
fn is_written_out(file: &File<'_>, value: Option<Node<'_>>) -> bool {
    let Some(value) = value else {
        return true;
    };
    let is_one = |node: &Node<'_>| matches!(node.kind(), "pair" | "keyword_argument" | "comment");
    match value.kind() {
        "dictionary" => named_children(value).iter().all(is_one),
        "call" => {
            let called = value.child_by_field_name("function");
            let called = called.map_or("", |f| last_key(file.text(f)));
            let given = value.child_by_field_name("arguments");
            let given = given.map(named_children).unwrap_or_default();
            called.ends_with("ConfigDict") && given.iter().all(is_one)
        }
        _ => false,
    }
}

/// Whether a method with this decorator adds nothing to what is sent, under any name that the
/// decorator is imported with.
fn sends_nothing(file: &File<'_>, decorator: Node<'_>) -> bool {
    let Some(named) = named_children(decorator).first().copied() else {
        return false;
    };
    let named = named.child_by_field_name("function").unwrap_or(named);
    let name = match file.outside(named) {
        Some((_, name, _)) => name,
        None => last_key(file.text(named)),
    };
    matches!(
        name,
        "property"
            | "cached_property"
            | "setter"
            | "classmethod"
            | "staticmethod"
            | "abstractmethod"
            | "override"
            | "validator"
            | "field_validator"
            | "model_validator"
            | "root_validator"
            | "validate_call"
            | "overload"
    )
}

/// Whether the settings of a class change what is sent.
fn says_more(text: &str) -> bool {
    ["alias", "allow", "erializ", "encoders"]
        .iter()
        .any(|word| text.contains(word))
}
