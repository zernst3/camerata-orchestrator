//! Names of a request or an answer that differ only in their spelling (#1776): the places that could
//! change them on the way, and the one check that settles it. See [`crate::two_ends::spelling`].

mod start;

use camerata_api_types::app_server::{Difference, What};

use super::RepoCode;
use crate::app_server::entries::spells_name;
use crate::two_ends::spelling::{lines_of, signs, Spelling, Spot};

/// What a question about the spelling of the names of `d` needs.
pub fn of(d: &Difference, app: &RepoCode, server: &RepoCode) -> Spelling {
    let sides = match app.repo == server.repo {
        true => vec![app],
        false => vec![app, server],
    };
    let mut found: Vec<Spot> = Vec::new();
    for side in &sides {
        found.extend(lines_of(side, signs::certain));
    }
    found.extend(lines_of(server, start::starts));
    // A mapper holds both spellings, and the one of the other side stands out.
    let holding = |side: &RepoCode, names: &[String]| {
        lines_of(side, |_, text| {
            let lines = (1usize..).zip(text.lines());
            let holds = |line: &str| names.iter().any(|name| spells_name(line, name));
            lines.filter(|(_, l)| holds(l)).map(|(n, _)| n).collect()
        })
    };
    if sides.len() == 2 {
        found.extend(holding(app, &d.other_spelling));
        found.extend(holding(server, &d.names));
    }
    Spelling::new(found, converts_by_itself(d))
}

/// The one check that settles such a difference.
pub fn check(d: &Difference) -> String {
    let names: Vec<String> = d.names.iter().map(|n| format!("`{n}`")).collect();
    let names = names.join(", ");
    let call = d.method.as_deref().unwrap_or_default();
    let call = format!("`{}`", format!("{call} {}", d.address).trim());
    match d.what {
        What::NotSent => format!(
            "Look at one real request {call} in the browser's network view: when the server accepts \
             it, nothing is wrong."
        ),
        _ => format!(
            "Look at one real answer of {call} in the browser's network view, and at the page that \
             shows it: when the answer holds {names}, or the page shows the value, nothing is wrong."
        ),
    }
}

/// What a framework does without a line in the code. ASP.NET Core writes the names of an answer in
/// camelCase, and like Go it reads them whatever their case.
fn converts_by_itself(d: &Difference) -> Option<&'static str> {
    let mut pairs = d.names.iter().zip(&d.other_spelling);
    if !pairs.all(|(one, other)| one.eq_ignore_ascii_case(other)) {
        return None;
    }
    let path = &d.compared_with.as_ref()?.place.path;
    let kind = path.rsplit_once('.').map_or("", |(_, kind)| kind);
    let does = matches!(kind, "cs" | "vb" | "fs") || (kind == "go" && d.what == What::NotSent);
    does.then_some(
        "the names differ only in upper and lower case, which the framework of the server changes \
         or accepts without a line in the code",
    )
}
