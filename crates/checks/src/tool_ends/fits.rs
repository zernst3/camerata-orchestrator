//! Whether the values a description allows are the ones the code can take: a field that may be
//! missing, a kind of value without the method that is called on it, and a text the model may
//! never give.

use std::collections::BTreeSet;

use super::compare::Kind;
use super::form::{About, Described, FieldUse, How, Need, Run, ValueKind};
use crate::client_server::Place;

const TEXT: &[&str] = &[
    "trim",
    "trimStart",
    "trimEnd",
    "toLowerCase",
    "toUpperCase",
    "split",
    "replace",
    "replaceAll",
    "startsWith",
    "endsWith",
    "padStart",
    "padEnd",
    "charAt",
    "charCodeAt",
    "substring",
    "substr",
    "match",
    "matchAll",
    "normalize",
    "localeCompare",
    "strip",
    "lstrip",
    "rstrip",
    "lower",
    "upper",
    "startswith",
    "endswith",
    "splitlines",
    "encode",
];
const LIST: &[&str] = &[
    "map",
    "filter",
    "forEach",
    "push",
    "unshift",
    "shift",
    "findIndex",
    "some",
    "every",
    "reduce",
    "flatMap",
    "splice",
    "toSorted",
    "append",
    "extend",
];
const NUMBER: &[&str] = &["toFixed", "toPrecision", "toExponential"];
/// The methods of a dict that nothing else has.
const DICT: &[&str] = &["get", "items", "setdefault"];
/// A text and a list have these.
const BOTH: &[&str] = &["slice", "includes", "indexOf", "concat"];

/// What is wrong between one field's description and the code of its tool.
pub(super) struct Misfit {
    pub(super) kind: Kind,
    pub(super) place: Place,
    /// `None`: certain. Otherwise what a person may want to know, and no more.
    pub(super) unless: Option<String>,
}

/// The misfits of the fields that every description of the tool has.
pub(super) fn misfits(same_name: &[&Described], runs: &[&Run]) -> Vec<Misfit> {
    let mut found = Vec::new();
    for run in runs {
        for (field, uses) in &run.uses {
            let Some(about) = said(same_name, field) else {
                continue;
            };
            let copes = runs.iter().any(|run| {
                run.reads
                    .get(field)
                    .is_none_or(|read| read.need == Need::Copes && !read.leaves_nothing)
            });
            found.extend(misfit(field, about, uses, copes));
        }
    }
    found
}

/// What the descriptions say about a field, when they all say the same.
fn said<'a>(same_name: &[&'a Described], field: &str) -> Option<&'a About> {
    let mut all = same_name.iter().map(|d| d.fields.about.get(field));
    let first = all.next().flatten()?;
    all.all(|other| other == Some(first)).then_some(first)
}

fn misfit(field: &str, about: &About, uses: &[FieldUse], copes: bool) -> Option<Misfit> {
    let field = field.to_string();
    let certain = |kind, place: &Place| {
        Some(Misfit {
            kind,
            place: place.clone(),
            unless: None,
        })
    };
    let asks_kind = uses.iter().any(|one| one.how == How::AsksKind);
    if let Some(kind) = about.kind.as_ref().filter(|_| !asks_kind) {
        for one in uses {
            let How::Takes {
                name: Some(name),
                is_call: true,
                ..
            } = &one.how
            else {
                continue;
            };
            if lacks(kind, name) {
                let does = name.clone();
                let told = told(kind);
                return certain(Kind::OtherKind { field, told, does }, &one.place);
            }
        }
    }
    if let Some(values) = &about.values {
        for one in uses {
            let How::Is(text) = &one.how else { continue };
            if !text.trim().is_empty() && !values.contains(text) {
                let kind = Kind::NoSuchValue {
                    field,
                    value: text.clone(),
                    allowed: values.clone(),
                };
                return certain(kind, &one.place);
            }
        }
    }
    let takes = |one: &&FieldUse| matches!(one.how, How::Takes { guarded: false, .. });
    let mut fails = uses.iter().filter(takes);
    if !about.may_miss || copes {
        return None;
    }
    let first = fails.clone().next()?;
    let always = fails.find(|one| one.always);
    let unless = always.is_none().then(|| behind_another(&field));
    Some(Misfit {
        kind: Kind::MayBeMissing { field },
        place: always.unwrap_or(first).place.clone(),
        unless,
    })
}

pub(super) fn behind_another(field: &str) -> String {
    format!(
        "the model may leave out `{field}`, and the code uses it once another field has some value"
    )
}

fn lacks(kind: &ValueKind, method: &str) -> bool {
    let is_in = |lists: &[&[&str]]| lists.iter().any(|list| list.contains(&method));
    let lacks = match kind {
        ValueKind::Text => is_in(&[LIST, NUMBER]),
        ValueKind::Number => is_in(&[TEXT, LIST, BOTH]),
        ValueKind::YesOrNo => is_in(&[TEXT, LIST, NUMBER, BOTH]),
        ValueKind::List => is_in(&[TEXT, NUMBER]),
        // What a model writes holds no functions, whatever the keys are.
        ValueKind::Object(_) => return is_in(&[TEXT, LIST, NUMBER, BOTH]),
    };
    lacks || DICT.contains(&method)
}

fn told(kind: &ValueKind) -> &'static str {
    match kind {
        ValueKind::Text => "a text",
        ValueKind::Number => "a number",
        ValueKind::YesOrNo => "a yes or no",
        ValueKind::List => "a list",
        ValueKind::Object(_) => "an object",
    }
}

/// `"a"`, `"b"` or `"c"`, for the reader.
pub(super) fn listed(values: &BTreeSet<String>) -> String {
    let all: Vec<String> = values.iter().map(|v| format!("`{v}`")).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => "nothing".to_string(),
    }
}
