//! The words for a name that both sides have, one of them at another level (`items` and
//! `data.items`). They say where it stands. Only a name that is nowhere is called missing.

use camerata_api_types::app_server::{Difference, What};

/// How the other side has the names, when that is one and the same for all of them.
#[derive(Debug, PartialEq, Eq)]
struct Shift {
    levels: usize,
    deeper: bool,
}

/// Whether every name of the difference stands at another level.
pub fn only(d: &Difference) -> bool {
    !d.other_level.is_empty() && gone(d).is_empty()
}

fn gone(d: &Difference) -> Vec<&String> {
    let elsewhere = |name: &&String| d.other_level.iter().any(|l| l.name == **name);
    d.names.iter().filter(|name| !elsewhere(name)).collect()
}

fn list<'a>(names: impl IntoIterator<Item = &'a String>) -> String {
    let names: Vec<String> = names.into_iter().map(|n| format!("`{n}`")).collect();
    names.join(", ")
}

/// The shift of the whole group. `None` when a name stands in several places, when the names moved in
/// different ways or when one that is missing belongs to the same group: then nothing says that the
/// places hold the values that are meant.
fn shift(d: &Difference) -> Option<Shift> {
    fn parts(name: &str) -> usize {
        name.split('.').count()
    }
    let mut group: Option<(Shift, String)> = None;
    for one in &d.other_level {
        let [at] = &one.at[..] else {
            return None;
        };
        if one.inside_not_shown {
            return None;
        }
        let (own, there) = (parts(&one.name), parts(at));
        let (levels, deeper) = (own.abs_diff(there), there > own);
        let long = if deeper { at } else { &one.name };
        let outer: Vec<&str> = long.split('.').take(levels).collect();
        let this = (Shift { levels, deeper }, format!("{}.", outer.join(".")));
        if group.as_ref().is_some_and(|known| *known != this) {
            return None;
        }
        group = Some(this);
    }
    let (shift, outer) = group?;
    let whole = shift.deeper || gone(d).iter().all(|name| !name.starts_with(&outer));
    whole.then_some(shift)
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
    } else if let Some(shift) = shift(d) {
        let levels = match shift.levels {
            1 => "one level".to_string(),
            n => format!("{n} levels"),
        };
        let way = if shift.deeper { "deeper" } else { "higher" };
        format!("{has} holds {names} {levels} {way}, as {places}.")
    } else {
        format!(
            "{has} holds {} at another level: {places}. The code does not show whether that is the \
             value that is meant.",
            it("this name", "these names"),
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
    let sure = shift(d).is_some();
    let mut fix = match (sends, sure) {
        (true, true) => format!(
            "Make the two sides agree on one level: either the call in {here}, sends {names} at the \
             level where the server asks for it, or {at} reads {places}."
        ),
        (false, true) => format!(
            "Make the two sides agree on one level: either the code in {here}, reads {places}, or \
             {at} sends {names} at the level where the app reads it."
        ),
        (true, false) => format!(
            "Look at one real request {call} to see where the value stands. Then change the level on \
             one side: either the call in {here}, sends {names} where the server asks for it, or \
             {at} reads it where the app sends it."
        ),
        (false, false) => format!(
            "Look at one real answer of {call} to see where the value stands. Then change the level \
             on one side: either the code in {here}, reads it there, or {at} sends {names} where the \
             app reads it."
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
