//! Whether the values a description allows are the ones the code can take: a field that may be
//! missing, a kind of value without the method that is called on it, and a text the model may
//! never give.

use std::collections::BTreeSet;

use super::compare::Kind;
use super::form::{About, Described, FieldUse, How, Insists, Need, Run, ValueKind};
use super::inside;
use super::reasons::set_on_call;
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
    /// `None`: certain.
    pub(super) unless: Option<Unless>,
}

impl Misfit {
    fn is_like(&self, other: &Misfit) -> bool {
        self.kind == other.kind && self.place == other.place
    }
}

pub(super) enum Unless {
    /// What a person may want to know, and no more.
    Known(String),
    /// The model gets to read what was wrong, so somebody may want it so. A person decides.
    Wanted,
    /// Nobody can tell, for this reason.
    Open(String),
}

/// The misfits of the fields that every description of the tool has.
pub(super) fn misfits(same_name: &[&Described], runs: &[&Run]) -> Vec<Misfit> {
    let mut found: Vec<Misfit> = Vec::new();
    for run in runs {
        for (field, uses) in &run.uses {
            let is_asked = runs
                .iter()
                .any(|run| run.reads.get(field).is_some_and(|read| read.is_asked));
            let Some(about) = said(same_name, field) else {
                continue;
            };
            let copes = runs.iter().any(|run| {
                run.reads
                    .get(field)
                    .is_none_or(|read| read.need == Need::Copes && !read.leaves_nothing)
            });
            // Two ways to the same code have the same misfit.
            let mut one = misfit(field, about, uses, (copes, is_asked));
            if runs.iter().any(|run| run.set_on_call.contains(field)) {
                let open = Some(Unless::Open(set_on_call(field)));
                one = one.map(|one| Misfit {
                    unless: open,
                    ..one
                });
            }
            let is_known = |one: &Misfit| found.iter().any(|known| known.is_like(one));
            found.extend(one.filter(|one| !is_known(one)));
        }
    }
    found.extend(inside::misfits(same_name, runs));
    let mut left_out = used_as_given(same_name, runs);
    left_out.retain(|(field, _)| {
        !found
            .iter()
            .any(|one| about_field(&one.kind) == Some(field))
    });
    if let Some((field, place)) = left_out.first() {
        let names: Vec<String> = left_out
            .iter()
            .map(|(name, _)| format!("`{name}`"))
            .collect();
        let (them, are) = match names.len() {
            1 => ("it", "it is"),
            _ => ("them", "they are"),
        };
        let reason = format!(
            "the model may leave out {}, and the code uses {them} without asking whether {are} there",
            names.join(", ")
        );
        found.push(Misfit {
            kind: Kind::MayBeMissing {
                field: (*field).to_string(),
            },
            place: (*place).clone(),
            unless: Some(Unless::Open(reason)),
        });
    }
    found
}

/// The fields that the model may leave out and that the code uses all the same, each with the first
/// place. What comes of it there is not known: `url.searchParams.append("q", args.q)`.
fn used_as_given<'a>(same_name: &[&Described], runs: &[&'a Run]) -> Vec<(&'a str, &'a Place)> {
    let mut found: Vec<(&str, &Place)> = Vec::new();
    for (field, read) in runs.iter().flat_map(|run| &run.reads) {
        let may_miss = said(same_name, field).is_some_and(|about| about.may_miss);
        let everywhere = || {
            let mut reads = runs.iter().filter_map(|run| run.reads.get(field));
            reads.all(|read| read.need == Need::Taken && !read.is_asked)
        };
        let is_new = !found.iter().any(|(known, _)| known == field);
        if may_miss && read.need == Need::Taken && is_new && everywhere() {
            found.push((field, &read.place));
        }
    }
    found
}

/// The field a misfit is about.
fn about_field(kind: &Kind) -> Option<&str> {
    match kind {
        Kind::MayBeMissing { field }
        | Kind::RefusedWithout { field }
        | Kind::OtherKind { field, .. }
        | Kind::KindRefused { field, .. }
        | Kind::ValueRefused { field, .. }
        | Kind::NoSuchValue { field, .. } => Some(field),
        _ => None,
    }
}

/// What the descriptions say about a field, when they all say the same.
fn said<'a>(same_name: &[&'a Described], field: &str) -> Option<&'a About> {
    let mut all = same_name.iter().map(|d| d.fields.about.get(field));
    let first = all.next().flatten()?;
    all.all(|other| other.is_some_and(|other| other.is_like(first)))
        .then_some(first)
}

fn misfit(
    field: &str,
    about: &About,
    uses: &[FieldUse],
    (copes, is_asked): (bool, bool),
) -> Option<Misfit> {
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
    // A list of what is left out does no harm with one text more, as long as it has a known one.
    let left_out = uses.iter().filter_map(|one| match &one.how {
        How::LeavesOut(text) => Some((text, &one.place)),
        _ => None,
    });
    let mut unknown = None;
    if let Some(values) = &about.values {
        let (known, others): (Vec<_>, Vec<_>) =
            left_out.partition(|(text, _)| values.contains(*text));
        match others.first() {
            Some((value, place)) if known.is_empty() => {
                let kind = Kind::NoSuchValue {
                    field,
                    value: (*value).clone(),
                    allowed: values.clone(),
                };
                return certain(kind, place);
            }
            other => unknown = other.copied(),
        }
    }
    let goes_on = |one: &FieldUse| match one.how {
        How::Checked { goes_on, .. } => goes_on,
        _ => None,
    };
    let open = uses.iter().find_map(|one| Some((one, goes_on(one)?)));
    if let Some((kind, place)) = refused(&field, about, uses) {
        return Some(Misfit {
            kind,
            place: open.map_or(place, |(one, _)| &one.place).clone(),
            unless: open.map(|(_, reason)| Unless::Open(reason.to_string())),
        });
    }
    let refused_text = about.values.as_ref().and_then(|values| {
        uses.iter().filter(|one| one.always).find_map(|one| {
            let How::Refuses(texts) = &one.how else {
                return None;
            };
            Some((texts.of(values)?, &one.place))
        })
    });
    if let Some(((value, allowed), place)) = refused_text {
        let kind = Kind::ValueRefused {
            field,
            value,
            allowed,
        };
        return certain(kind, place);
    }
    let refused_by_hand = uses.iter().find_map(|one| {
        let How::Insists(Insists {
            kind: Some(kind), ..
        }) = &one.how
        else {
            return None;
        };
        let given = about
            .kind
            .as_ref()
            .filter(|given| told(given) != told(kind))?;
        // To JavaScript a list is an object, too.
        let is_list = matches!((given, kind), (ValueKind::List, ValueKind::Object(_)));
        if is_list {
            return None;
        }
        one.always.then(|| (told(given), told(kind), &one.place))
    });
    if let Some((told, takes, place)) = refused_by_hand {
        return certain(Kind::KindRefused { field, told, takes }, place);
    }
    let takes = |one: &&FieldUse| {
        matches!(
            one.how,
            How::Takes { guarded: false, .. } | How::Checked { needed: true, .. }
        ) || (one.how == How::Wants && !is_asked)
    };
    let gives_up = uses
        .iter()
        .filter(|one| matches!(&one.how, How::Insists(at) if at.missing));
    let is_at_times =
        |one: &FieldUse| matches!(&one.how, How::Insists(insists) if insists.at_times);
    let mut without = gives_up.filter(|one| one.always && about.may_miss);
    if let Some(first) = without.next() {
        let every_time = std::iter::once(first)
            .chain(without)
            .find(|one| !is_at_times(one));
        // A schema cannot say what holds beside the arguments.
        let unless = every_time.map_or_else(
            || {
                Unless::Known(format!(
                    "at times the code refuses the call without `{field}`, which the model may leave out"
                ))
            },
            |_| Unless::Wanted,
        );
        return Some(Misfit {
            kind: Kind::RefusedWithout { field },
            place: every_time.unwrap_or(first).place.clone(),
            unless: Some(unless),
        });
    }
    // `if (!args.sure) throw ..`: often meant so, and the model can hardly know.
    let mut never = uses
        .iter()
        .filter(|one| matches!(&one.how, How::Insists(at) if at.no));
    let is_yes_or_no = about.kind == Some(ValueKind::YesOrNo);
    if let Some(one) = never.find(|one| one.always && is_yes_or_no) {
        let reason = format!("the code gives up when `{field}` is false");
        return Some(Misfit {
            kind: Kind::RefusedWithout { field },
            place: one.place.clone(),
            unless: Some(Unless::Known(reason)),
        });
    }
    let mut fails = uses.iter().filter(takes);
    let first = fails.clone().next().filter(|_| about.may_miss && !copes);
    let Some(first) = first else {
        let (value, place) = unknown?;
        return Some(Misfit {
            unless: Some(Unless::Known(format!(
                "the code leaves out `{value}` in `{field}`, which the description does not allow"
            ))),
            kind: Kind::NoSuchValue {
                field,
                value: value.clone(),
                allowed: about.values.clone().unwrap_or_default(),
            },
            place: place.clone(),
        });
    };
    let always = fails
        .clone()
        .find(|one| one.always && goes_on(one).is_none());
    let reason = goes_on(first);
    let open = reason
        .filter(|_| fails.all(|one| goes_on(one).is_some()))
        .map(|reason| Unless::Open(reason.to_string()));
    let unless = always.is_none().then(|| match open {
        Some(open) => open,
        None => Unless::Known(behind_another(&field)),
    });
    Some(Misfit {
        kind: Kind::MayBeMissing { field },
        place: always.unwrap_or(first).place.clone(),
        unless,
    })
}

/// What a check of the arguments refuses though the description allows it. Where the code checks
/// them more than once, one check may stand in for another, so all of them have to refuse it.
fn refused<'u>(field: &str, about: &About, uses: &'u [FieldUse]) -> Option<(Kind, &'u Place)> {
    let field = field.to_string();
    let checks: Vec<_> = uses
        .iter()
        .filter_map(|one| match &one.how {
            How::Checked {
                kind,
                values,
                converts,
                ..
            } => Some((kind, values, *converts, &one.place)),
            _ => None,
        })
        .collect();
    let (kind, values, _, place) = checks.first()?;
    if let (Some(given), Some(taken)) = (&about.kind, kind) {
        let is_made_of_parts =
            |kind: &ValueKind| matches!(kind, ValueKind::List | ValueKind::Object(_));
        let is_refused = |(kind, _, converts, _): &(&Option<ValueKind>, _, bool, _)| {
            kind.as_ref().is_some_and(|kind| {
                let stays = !converts || is_made_of_parts(kind) || is_made_of_parts(given);
                stays && told(kind) != told(given)
            })
        };
        if checks.iter().all(is_refused) {
            let (told, takes) = (told(given), told(taken));
            return Some((Kind::KindRefused { field, told, takes }, place));
        }
    }
    let (given, allowed) = (about.values.as_ref()?, values.as_ref()?);
    let is_refused = |value: &&String| {
        let mut checks = checks.iter();
        checks.all(|(_, values, ..)| values.as_ref().is_some_and(|v| !v.contains(*value)))
    };
    let value = given.iter().find(is_refused)?.clone();
    let allowed = allowed.clone();
    Some((
        Kind::ValueRefused {
            field,
            value,
            allowed,
        },
        place,
    ))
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
