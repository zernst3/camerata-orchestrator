//! The fields a schema names: a JSON schema written as a dict, or a model of pydantic.

use std::collections::{BTreeSet, HashSet, VecDeque};

use super::about;
use super::dicts::{dict, first_argument, members};
use super::named::named;
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};
use crate::tool_ends::form::DescribedFields;

/// Keys of a JSON schema that say nothing about which fields there are.
const PLAIN_KEYS: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "description",
    "title",
    "examples",
    "default",
    "$schema",
    "$id",
    "$defs",
    "definitions",
    "strict",
];

/// The fields of what a tool's description holds as its schema.
pub(super) fn fields(program: &PythonProgram<'_>, at: At) -> DescribedFields {
    if let Some(schema) = dict(program, at) {
        return json(program, schema);
    }
    match program.value(at) {
        Value::Code(code) if program.kind(code) == "class_definition" => of_model(program, code),
        Value::Code(code) => match converted(program, code) {
            Some(class) => of_model(program, class),
            None => DescribedFields::not_shown(),
        },
        _ => DescribedFields::not_shown(),
    }
}

/// Whether an expression is a schema of the fields of an object, not any other value a key of the
/// same name may hold.
pub(super) fn is_schema(program: &PythonProgram<'_>, at: At) -> bool {
    if let Some(schema) = dict(program, at) {
        let members = members(program, schema);
        return members.get("properties").is_some()
            || members
                .get("type")
                .is_some_and(|t| program.text(t).as_deref() == Some("object"));
    }
    match program.value(at) {
        Value::Code(code) => matches!(program.kind(code), "call" | "subscript" | "attribute"),
        Value::Module(_) => false,
        Value::Param { .. } | Value::Outside(_) | Value::Unknown => true,
    }
}

pub(super) fn json(program: &PythonProgram<'_>, schema: At) -> DescribedFields {
    let parts = members(program, schema);
    let is_plain = |(key, _): &(String, At)| PLAIN_KEYS.contains(&key.as_str());
    let mut fields = DescribedFields {
        whole: parts.whole && parts.list.iter().all(is_plain),
        ..DescribedFields::none()
    };
    let needed = match parts.get("required") {
        Some(list) => about::texts(program, list),
        None => parts.whole.then(BTreeSet::new),
    };
    if let Some(properties) = parts.get("properties") {
        match named(program, properties) {
            Some(named) => {
                let at_times = named.at_times.into_iter();
                fields.needed.extend(at_times.map(|key| (key, false)));
                fields.whole &= named.whole;
                for (key, at) in named.list {
                    // A list of the needed ones that is not shown in full may name any.
                    let may_miss = needed.as_ref().is_some_and(|needed| !needed.contains(&key));
                    let about = about::of_json(program, at, may_miss);
                    fields.about.insert(key.clone(), about);
                    fields.needed.insert(key, false);
                }
            }
            None => fields.whole = false,
        }
    }
    if let Some(more) = parts.get("additionalProperties") {
        fields.takes_more = program.source(more) == "True";
        fields.whole &= matches!(program.source(more), "False" | "True");
    }
    let described = fields.needed.keys().cloned().collect();
    if let Some(Value::Code(list)) = parts.get("required").map(|r| program.value(r)) {
        let names = program
            .tree(list.file)
            .filter(|tree| tree.is(list.node, "list"))
            .into_iter()
            .flat_map(|tree| tree.children(list.node))
            .filter_map(|node| program.text(At { node, ..list }));
        fields.needed.extend(names.map(|name| (name, true)));
    }
    fields.note_only_required(&described);
    fields
}

/// The class in `Model.model_json_schema()`, or `Model.schema()` of pydantic 1.
fn converted(program: &PythonProgram<'_>, call: At) -> Option<At> {
    let method = program.child(call, "function")?;
    let name = program.source(program.child(method, "attribute")?);
    match program.value(program.child(method, "object")?) {
        Value::Code(class)
            if matches!(name, "model_json_schema" | "schema")
                && program.kind(class) == "class_definition" =>
        {
            Some(class)
        }
        _ => None,
    }
}

/// The fields of a class whose fields are written `name: type`: a model of pydantic, a
/// `TypedDict` or a dataclass, with the ones of the classes it is made from.
fn of_model(program: &PythonProgram<'_>, class: At) -> DescribedFields {
    fields_of(program, class).0
}

/// The fields an object of `class` is made from. `None`: the class may take other keys than its
/// fields say, or not all of it is shown.
pub(super) fn checked_by(program: &PythonProgram<'_>, class: At) -> Option<DescribedFields> {
    let (fields, takes_only_these) = fields_of(program, class);
    (fields.whole && takes_only_these).then_some(fields)
}

/// Whether an object of `class` is refused when a value is of another kind: a model of pydantic
/// whose own code does not change the values first.
pub(super) fn refuses(program: &PythonProgram<'_>, class: At) -> bool {
    let bases = program
        .child(class, "superclasses")
        .map_or("", |bases| program.source(bases));
    let is_model = matches!(
        bases.trim_matches(['(', ')', ' ', ',']),
        "BaseModel" | "pydantic.BaseModel"
    );
    let written = program.source(class);
    let changes = [
        "\"before\"",
        "'before'",
        "\"wrap\"",
        "'wrap'",
        "\"plain\"",
        "'plain'",
    ];
    let changes = changes.iter().chain(&["pre=True", "Validator(", "Json"]);
    is_model
        && !changes.into_iter().any(|word| written.contains(word))
        && !names_a_validator(program, class, MAX_TYPES)
}

/// Names of types followed out of a class: `Text = Annotated[str, BeforeValidator(to_text)]`.
const MAX_TYPES: usize = 3;

/// Whether the code at `at` uses something that changes a value before it is checked, under
/// whatever name it is imported or kept.
fn names_a_validator(program: &PythonProgram<'_>, at: At, left: usize) -> bool {
    let (Some(tree), Some(left)) = (program.tree(at.file), left.checked_sub(1)) else {
        return false;
    };
    let mut names = tree
        .subtree(at.node)
        .filter(|node| matches!(tree.kind(*node), "identifier" | "attribute"));
    names.any(|node| match program.value(At { node, ..at }) {
        Value::Outside(name) => {
            let last = name.rsplit('.').next().unwrap_or_default();
            name.starts_with("pydantic") && (last.ends_with("Validator") || last == "Json")
        }
        // The class of another field checks that one itself.
        Value::Code(code) if matches!(program.kind(code), "subscript" | "call") => {
            code.node != node && names_a_validator(program, code, left)
        }
        _ => false,
    })
}

/// The fields of a class, and whether nothing in it changes the keys it is given.
fn fields_of(program: &PythonProgram<'_>, class: At) -> (DescribedFields, bool) {
    let mut fields = DescribedFields::none();
    let mut is_plain = true;
    let mut open = VecDeque::from([class]);
    let mut seen = HashSet::from([class]);
    while let Some(class) = open.pop_front() {
        let Some(tree) = program.tree(class.file) else {
            fields.whole = false;
            continue;
        };
        let here = |node| At { node, ..class };
        is_plain &= program.decorators(class).iter().all(|d| {
            let text = program.source(*d);
            let name = text.split('(').next().unwrap_or_default();
            name.rsplit('.').next() == Some("dataclass") && !text.contains("init=False")
        });
        let bases = tree.child(class.node, "superclasses");
        let options = bases.map_or("", |bases| tree.text(bases));
        fields.whole &= !changes_keys(options);
        let is_partial = options.contains("total=False");
        let body = tree.child(class.node, "body");
        for line in body.into_iter().flat_map(|body| tree.children(body)) {
            match tree.kind(line) {
                "expression_statement" => {}
                "decorated_definition" => {
                    is_plain &= !tree
                        .children(line)
                        .filter(|n| tree.is(*n, "decorator"))
                        .any(|n| gets_the_keys(tree.text(n)));
                    continue;
                }
                "function_definition" => {
                    let name = tree.child(line, "name").map(|n| tree.text(n));
                    is_plain &= name != Some("__init__");
                    continue;
                }
                // `class Config:` of pydantic 1.
                "class_definition" => {
                    fields.whole &= !changes_keys(tree.text(line));
                    continue;
                }
                _ => continue,
            }
            let line = tree.children(line).next();
            let Some(line) = line.filter(|n| tree.is(*n, "assignment")) else {
                continue;
            };
            let name = tree.child(line, "left").map_or("", |n| tree.text(n));
            let given = tree.child(line, "right").map(here);
            let Some(kind) = tree.child(line, "type").map(|t| tree.text(t)) else {
                // `model_config = ConfigDict(extra="allow")` changes what the fields mean.
                fields.whole &= name != "model_config" || !changes_keys(tree.text(line));
                continue;
            };
            let is_worked_out = given.is_some_and(|given| {
                let arguments = program.arguments(given);
                arguments.iter().any(|a| {
                    let value = here(a.value);
                    a.name == Some("init") && program.source(value) == "False"
                })
            });
            if kind.contains("ClassVar") || name.starts_with('_') || is_worked_out {
                continue;
            }
            if tree.text(line).contains("alias") {
                // The model is told another name.
                fields.whole = false;
                continue;
            }
            // The class itself comes before the ones it is made from.
            let needed = !is_partial && given.is_none_or(|given| !has_default(program, given));
            if !fields.needed.contains_key(name) {
                // What fills it when the model gives nothing is not worked out for `Field(..)`.
                let is_none = given.is_some_and(|given| program.source(given) == "None");
                let about = about::of_type(kind, !needed && !is_none);
                let written = tree.child(line, "type").map(here);
                let about = match written {
                    Some(kind) => about::typed(program, kind, about),
                    None => about,
                };
                fields.about.insert(name.to_string(), about);
                fields.needed.insert(name.to_string(), needed);
            }
        }
        for base in bases.into_iter().flat_map(|bases| tree.children(bases)) {
            if tree.is(base, "keyword_argument") {
                continue;
            }
            match program.value(here(base)) {
                Value::Code(base) if program.kind(base) == "class_definition" => {
                    if seen.insert(base) {
                        open.push_back(base);
                    }
                }
                Value::Outside(name) => {
                    fields.whole &= matches!(
                        name.rsplit('.').next(),
                        Some("BaseModel" | "TypedDict" | "object" | "ABC")
                    );
                }
                _ => fields.whole = false,
            }
        }
    }
    (fields, is_plain)
}

/// Whether the options of a class let it take other keys than the names of its fields.
fn changes_keys(options: &str) -> bool {
    ["allow", "alias"].iter().any(|word| options.contains(word))
}

/// Whether a decorator gives a method the keys before the fields are filled, so it may take other
/// ones: `@model_validator(mode="before")`, `@root_validator(pre=True)`.
fn gets_the_keys(decorator: &str) -> bool {
    let is_after = decorator.contains("after");
    (decorator.contains("model_validator") && !is_after)
        || (decorator.contains("root_validator") && decorator.contains("pre"))
}

/// Whether what a field is set to gives it a value: not for `...` and for a `Field(..)` without a
/// default.
fn has_default(program: &PythonProgram<'_>, given: At) -> bool {
    if program.kind(given) == "ellipsis" {
        return false;
    }
    let is_field = program.child(given, "function").is_some_and(|f| {
        matches!(
            program.source(f).rsplit('.').next(),
            Some("Field" | "field")
        )
    });
    if !is_field {
        return true;
    }
    if let Some(first) = first_argument(program, given) {
        return program.kind(first) != "ellipsis";
    }
    let arguments = program.arguments(given);
    arguments.iter().any(|a| {
        matches!(a.name, Some("default" | "default_factory"))
            && program.kind(At {
                node: a.value,
                ..given
            }) != "ellipsis"
    })
}
