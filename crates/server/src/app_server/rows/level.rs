//! The words for a name that both sides have, one of them at another level (`items` and
//! `data.items`). They say where it stands when the whole answer or request moved. In any other case
//! the name is not there at that level, and a like-named field elsewhere is only a hint: a fix never
//! names it as the answer, because it may belong to another record.

use camerata_api_types::app_server::{Difference, OtherLevel, What};

/// Whether the row is about the level alone: every name stands at another one, or may stand in the
/// one name the other side has. A like-named field elsewhere is no such thing.
pub fn only(d: &Difference) -> bool {
    let held = d.other_level.iter().all(|l| l.inside_not_shown);
    !d.other_level.is_empty() && gone(d).is_empty() && (d.whole_moved || held)
}

fn gone(d: &Difference) -> Vec<&String> {
    let elsewhere = |name: &&String| d.other_level.iter().any(|l| l.name == **name);
    d.names.iter().filter(|name| !elsewhere(name)).collect()
}

fn list<'a>(names: impl IntoIterator<Item = &'a String>) -> String {
    let mut listed: Vec<String> = Vec::new();
    for name in names.into_iter().map(|n| format!("`{n}`")) {
        if !listed.contains(&name) {
            listed.push(name);
        }
    }
    listed.join(", ")
}

/// How far the names stand from where they are looked for: how many levels, and which way.
fn shift(first: &OtherLevel) -> String {
    let parts = |name: &str| name.split('.').count();
    let (own, there) = (
        parts(&first.name),
        first.at.first().map_or(0, |at| parts(at)),
    );
    let levels = match own.abs_diff(there) {
        1 => "one level".to_string(),
        n => format!("{n} levels"),
    };
    format!("{levels} {}", if there > own { "deeper" } else { "higher" })
}

/// Where the names are that stand at another level, and which are nowhere. `None` when none does.
pub fn sentence(d: &Difference, at: &str) -> Option<String> {
    let first = d.other_level.first()?;
    let names = list(d.other_level.iter().map(|l| &l.name));
    let places = list(d.other_level.iter().flat_map(|l| &l.at));
    let sends = d.what == What::NotSent;
    let has = match sends {
        true => "The request".to_string(),
        false => format!("The answer of {at}"),
    };
    let it = |one: &'static str, many: &'static str| match d.other_level.len() {
        1 => one,
        _ => many,
    };
    let there = if first.inside_not_shown {
        format!(
            "{has} holds `{}`, and the code that was read does not show whether {names} {} inside \
             it.",
            first.at.join("`, `"),
            it("stands", "stand"),
        )
    } else if d.whole_moved {
        format!("{has} holds {names} {}, as {places}.", shift(first))
    } else {
        // The place is a hint and no answer: `customer.id` is not the order's `id`.
        format!(
            "{has} does not hold {names} at that level. {} at {places}, and the code does not show \
             whether that is the value that is meant.",
            it(
                "A field with this name stands",
                "Fields with these names stand"
            ),
        )
    };
    Some(match &gone(d)[..] {
        [] => there,
        gone => format!("{there} It does not hold {}.", list(gone.iter().copied())),
    })
}

/// The way out: one of the two sides changes its level. `here` is the line of the app.
pub fn fix(d: &Difference, at: &str, here: &str, call: &str) -> String {
    let names = list(d.other_level.iter().map(|l| &l.name));
    let places = list(d.other_level.iter().flat_map(|l| &l.at));
    let sends = d.what == What::NotSent;
    let mut fix = match (sends, d.whole_moved) {
        (true, true) => format!(
            "Make the two sides agree on one level: either the call in {here}, sends {names} at the \
             level where the server asks for it, or {at} reads {places}."
        ),
        (false, true) => format!(
            "Make the two sides agree on one level: either the code in {here}, reads {places}, or \
             {at} sends {names} at the level where the app reads it."
        ),
        (true, false) => format!(
            "Look at one real request {call} first. If it holds the value that is meant, {at} reads it \
             where the app sends it. If it does not, the call in {here}, sends {names} where the \
             server asks for it."
        ),
        (false, false) => format!(
            "Look at one real answer of {call} first. If it holds the value that is meant, the code in \
             {here}, reads it there. If it does not, {at} sends {names} where the app reads it."
        ),
    };
    let gone = gone(d);
    if !gone.is_empty() {
        let gone = list(gone);
        fix.push_str(&match sends {
            true => format!(
                " For {gone}: either the call sends it, or the server no longer asks for it."
            ),
            false => {
                format!(" For {gone}: either the server sends it, or the app no longer reads it.")
            }
        });
    }
    fix
}
