//! What a description in Python says about one field beyond its name: whether the code may find
//! nothing there, what kind of value it is, and which values are allowed.

use std::collections::BTreeSet;

use super::choices;
use super::dicts::{dict, members};
use super::inside::with_fields;
use super::makers::filled_by_the_model;
use super::schema::json;
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Star, Value};
use crate::tool_ends::form::{About, DescribedFields, ValueKind};
use crate::tool_ends::inside::Inside;

/// What `{"type": "string", "enum": [..]}` says. `may_miss`: the schema does not ask for the
/// field.
pub(super) fn of_json(program: &PythonProgram<'_>, schema: At, may_miss: bool) -> About {
    let mut about = About {
        may_miss,
        ..About::default()
    };
    let Some(schema) = dict(program, schema) else {
        return about;
    };
    let parts = members(program, schema);
    about.is_set = parts.get("const").is_some();
    let Some(kind) = parts.get("type").and_then(|kind| program.text(kind)) else {
        return about;
    };
    about.kind = match kind.as_str() {
        "string" => Some(ValueKind::Text),
        "number" | "integer" => Some(ValueKind::Number),
        "boolean" => Some(ValueKind::YesOrNo),
        "array" => Some(ValueKind::List),
        "object" => Some(ValueKind::Object(None)),
        _ => None,
    };
    about.inside = match about.kind {
        Some(ValueKind::Object(_)) => Inside::of(json(program, schema), false),
        Some(ValueKind::List) => {
            let items = parts.get("items").and_then(|items| dict(program, items));
            items.and_then(|items| Inside::of(json(program, items), true))
        }
        _ => None,
    };
    if about.kind == Some(ValueKind::Text) {
        about.values = parts.get("enum").and_then(|list| texts(program, list));
    }
    about
}

/// What the type written at `kind` says beside its name: the values of an `Enum`, the fields of a
/// class.
pub(super) fn typed(program: &PythonProgram<'_>, kind: At, about: About) -> About {
    let about = choices::with_choices(program, kind, about);
    with_fields(program, kind, about)
}

/// Every text of a list the code writes out in full.
pub(super) fn texts(program: &PythonProgram<'_>, list: At) -> Option<BTreeSet<String>> {
    let Value::Code(list) = program.value(list) else {
        return None;
    };
    let tree = program.tree(list.file)?;
    if tree.is(list.node, "list_comprehension") {
        return choices::of_each(program, list);
    }
    if !matches!(tree.kind(list.node), "list" | "tuple" | "set")
        || !program.changes(list).is_empty()
    {
        return None;
    }
    let items = tree.children(list.node);
    items
        .map(|node| program.text(At { node, ..list }))
        .collect()
}

/// The fields a library makes from the parameters of a function.
pub(super) fn of_signature(program: &PythonProgram<'_>, function: At) -> DescribedFields {
    let mut fields = DescribedFields::none();
    for (_, parameter) in filled_by_the_model(program, function) {
        if parameter.star != Star::None {
            fields.whole = false;
            continue;
        }
        let here = |node| At { node, ..function };
        let kind = parameter
            .annotation
            .map_or("", |node| program.source(here(node)));
        let default = parameter.default.map(|node| program.source(here(node)));
        let about = of_type(kind, default.is_some_and(|default| default != "None"));
        let about = match parameter.annotation {
            Some(kind) => typed(program, here(kind), about),
            None => about,
        };
        let name = parameter.name.to_string();
        fields.needed.insert(name.clone(), default.is_none());
        fields.about.insert(name, about);
    }
    fields
}

/// What the type of a field says, as it is written: `Optional[Literal["a", "b"]]`.
pub(super) fn of_type(written: &str, has_value: bool) -> About {
    let mut may_miss = false;
    let mut kinds = Vec::new();
    alternatives(written, &mut may_miss, &mut kinds);
    let mut about = match kinds.as_slice() {
        [one] => plain(one),
        _ => About::default(),
    };
    about.may_miss = may_miss && !has_value;
    about
}

/// The types beside one another in a union, without `None`.
fn alternatives<'t>(written: &'t str, none: &mut bool, kinds: &mut Vec<&'t str>) {
    let written = written.trim().trim_matches(['"', '\'']).trim();
    for part in split(written, '|') {
        let (name, inner) = generic(part);
        match (name, inner) {
            ("None", _) => *none = true,
            ("Optional", Some(inner)) => {
                *none = true;
                alternatives(inner, none, kinds);
            }
            ("Union", Some(inner)) => {
                for one in split(inner, ',') {
                    alternatives(one, none, kinds);
                }
            }
            ("Annotated", Some(inner)) => {
                if let Some(first) = split(inner, ',').first() {
                    alternatives(first, none, kinds);
                }
            }
            _ => kinds.push(part),
        }
    }
}

fn plain(kind: &str) -> About {
    let (name, inner) = generic(kind);
    let (kind, values) = match name {
        "str" => (Some(ValueKind::Text), None),
        "int" | "float" => (Some(ValueKind::Number), None),
        "bool" => (Some(ValueKind::YesOrNo), None),
        "list" | "List" | "Sequence" | "tuple" | "Tuple" => (Some(ValueKind::List), None),
        "dict" | "Dict" | "Mapping" => (Some(ValueKind::Object(None)), None),
        "Literal" => {
            let texts: Option<BTreeSet<String>> = split(inner.unwrap_or_default(), ',')
                .into_iter()
                .map(|one| {
                    let quote = one.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                    let text = one.strip_prefix(quote)?.strip_suffix(quote)?;
                    (!text.contains('\\')).then(|| text.to_string())
                })
                .collect();
            (texts.as_ref().map(|_| ValueKind::Text), texts)
        }
        _ => (None, None),
    };
    About {
        is_set: name == "Literal" && inner.is_some_and(|inner| split(inner, ',').len() == 1),
        kind,
        values,
        ..About::default()
    }
}

/// `typing.List[str]` as `List` and `str`.
fn generic(written: &str) -> (&str, Option<&str>) {
    let written = written.trim();
    let (name, inner) = match written.split_once('[') {
        Some((name, inner)) => (name, inner.strip_suffix(']')),
        None => (written, None),
    };
    (name.trim().rsplit('.').next().unwrap_or_default(), inner)
}

/// The parts between `by` that stand in no bracket and no text.
fn split(written: &str, by: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut from, mut depth, mut quote) = (0, 0_i32, None);
    for (at, c) in written.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[' | '(' | '{') => depth += 1,
            (None, ']' | ')' | '}') => depth -= 1,
            (None, c) if c == by && depth == 0 => {
                parts.push(written[from..at].trim());
                from = at + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(written[from..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_is_read_as_it_is_written() {
        let said = |written: &str| {
            let about = of_type(written, false);
            let values = about
                .values
                .map(|v| v.into_iter().collect::<Vec<_>>().join(","));
            (about.may_miss, about.kind, values.unwrap_or_default())
        };
        let text = || Some(ValueKind::Text);
        assert_eq!(said("str"), (false, text(), String::new()));
        assert_eq!(said("\"str | None\""), (true, text(), String::new()));
        assert_eq!(
            said("typing.Optional[Literal[\"a|b\", 'c']]"),
            (true, text(), "a|b,c".to_string())
        );
        assert_eq!(
            said("Annotated[list[str], Field(description=\"a, b | c\")] | None"),
            (true, Some(ValueKind::List), String::new())
        );
        assert_eq!(
            said("Union[int, None]"),
            (true, Some(ValueKind::Number), String::new())
        );
        for open in ["", "int | str", "Literal[1, 2]", "Order", "set[str]"] {
            assert_eq!(said(open), (false, None, String::new()), "{open}");
        }
        assert!(!of_type("str | None", true).may_miss);
    }
}
