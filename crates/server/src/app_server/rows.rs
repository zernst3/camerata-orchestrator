//! The text of a row about an app and its server (#1776). It names both places, and it does not say
//! which side is wrong, because the comparison cannot know. [`crate::two_ends::rows`] makes the row.

use camerata_api_types::app_server::{ComparedWith, Difference, What};

use super::methods;
use super::review::Confirmed;
use super::stage::RULE;
use crate::ai_audit::agent_finder::reply::Problem;
use crate::two_ends::spelling::Spelled;

pub mod about;
mod level;

pub fn other_place(d: &Difference) -> Option<ComparedWith> {
    d.compared_with.as_ref().map(|to| ComparedWith {
        repo: d.server.clone(),
        path: to.place.path.clone(),
        line: to.place.line,
    })
}

/// Whether two calls show one problem: the same thing differs at the same address of the server.
pub fn is_one_problem(a: &Difference, b: &Difference) -> bool {
    (a.what, &a.repo, &a.server, &a.method, &a.address, &a.names)
        == (b.what, &b.repo, &b.server, &b.method, &b.address, &b.names)
        && (&a.compared_with, &a.other_level, a.whole_moved)
            == (&b.compared_with, &b.other_level, b.whole_moved)
}

/// Where a call writes names in another way than the server, and both ways.
pub fn spelled(d: &Difference) -> Spelled {
    let pairs = d.names.iter().zip(&d.other_spelling);
    let pairs: Vec<String> = pairs.map(|(a, b)| format!("`{a}` and `{b}`")).collect();
    let there = d.compared_with.as_ref().map_or(String::new(), |to| {
        format!(" (`{}`, line {})", to.place.path, to.place.line)
    });
    Spelled {
        call: format!("{} in `{}`", call(d), d.place.path),
        line: d.place.line,
        names: pairs.join(", "),
        there,
    }
}

/// What the app sends and what it reads go two ways, so one line may change the one and not the
/// other.
pub fn kind(d: &Difference) -> &'static str {
    match d.what {
        What::NotSent => "what the app sends",
        What::NotGiven => "what the app reads from the answers",
        What::MissingAddress | What::WrongMethod => "addresses",
    }
}

/// One check for what the app sends and one for what it reads: each has a way of its own.
pub fn check(all: &[&Difference]) -> String {
    let first = |what: What| all.iter().find(|d| d.what == what);
    let checks = [What::NotGiven, What::NotSent]
        .into_iter()
        .filter_map(first);
    let checks: Vec<String> = checks.map(|d| super::review::spelling::check(d)).collect();
    checks.join(" ")
}

fn call(d: &Difference) -> String {
    match &d.method {
        Some(method) => format!("`{method} {}`", d.address),
        None => format!("`{}`", d.address),
    }
}

/// What the report calls such a problem.
pub fn title(one: &Confirmed) -> &'static str {
    if one.held.is_some() {
        return "The app and the server may write a name differently";
    }
    if level::only(&one.difference) {
        return "The app and the server do not agree where a name stands";
    }
    match one.difference.what {
        What::MissingAddress => "The app calls an address the server does not have",
        What::WrongMethod => "The app calls the server with a method it does not answer",
        What::NotSent => "The app leaves out what the server asks for",
        What::NotGiven => "The app reads what the server does not send",
    }
}

/// The same as a question, for a difference that an earlier inspection found and nobody has looked at
/// since. A title from another build becomes the one that fits them all.
pub fn asking_title(title: &str) -> &'static str {
    const ASKING: [(&str, &str); 5] = [
        (
            "The app calls an address the server does not have",
            "The app may call an address the server does not have",
        ),
        (
            "The app calls the server with a method it does not answer",
            "The app may call the server with a method it does not answer",
        ),
        (
            "The app leaves out what the server asks for",
            "The app may leave out what the server asks for",
        ),
        (
            "The app reads what the server does not send",
            "The app may read what the server does not send",
        ),
        (
            "The app and the server do not agree where a name stands",
            "The app and the server may not agree where a name stands",
        ),
    ];
    const SPELLING: &str = "The app and the server may write a name differently";
    if title == SPELLING {
        return SPELLING;
    }
    let mut known = ASKING.iter();
    known
        .find(|(said, asks)| [said, asks].contains(&&title))
        .map_or("The app and the server may not agree", |(_, asks)| asks)
}

pub fn as_problem(n: u32, one: &Confirmed, line: usize, code: String) -> Problem {
    let d = &one.difference;
    let stands = one.read_at.as_ref().unwrap_or(&d.place);
    let call = call(d);
    let names: Vec<String> = d.names.iter().map(|name| format!("`{name}`")).collect();
    let names = names.join(", ");
    let there = d.compared_with.as_ref();
    let at = there.map_or_else(
        || format!("the server in {}", d.server),
        |to| {
            format!(
                "the server in {} (`{}`, line {})",
                d.server, to.place.path, to.place.line
            )
        },
    );
    let called = match one.read_at {
        Some(_) => format!(" The call is in `{}`, line {}.", d.place.path, d.place.line),
        None => String::new(),
    };
    let (what, why) = match d.what {
        What::MissingAddress => {
            let closest = there.map_or_else(String::new, |to| {
                let method = to
                    .method
                    .as_deref()
                    .map_or(String::new(), |m| format!("{m} "));
                format!(
                    " The closest one is `{method}{}` in `{}`, line {}.",
                    to.address, to.place.path, to.place.line
                )
            });
            (
                format!(
                    "The app calls {call}. The server in {} has no such address.{closest}",
                    d.server
                ),
                "The request fails every time the app sends it.",
            )
        }
        What::WrongMethod => (
            format!("The app calls {call}. At this address {at} answers only {names}."),
            "The server refuses the request every time the app sends it.",
        ),
        What::NotSent => (
            match level::sentence(d, &at) {
                None => format!(
                    "The app calls {call} without {names}. For this request {at} asks for it."
                ),
                Some(where_it_is) => format!(
                    "The app calls {call}. For this request {at} asks for {names}. {where_it_is}"
                ),
            },
            "The server refuses the request when it is missing.",
        ),
        What::NotGiven => (
            match level::sentence(d, &at) {
                None => format!(
                    "The app calls {call} and reads {names} from the answer. The answer of {at} \
                     does not hold it.{called}"
                ),
                Some(where_it_is) => format!(
                    "The app calls {call} and reads {names} from the answer. {where_it_is}{called}"
                ),
            },
            "Where the app uses it, it shows nothing or a wrong value.",
        ),
    };
    let spelled: Vec<String> = d.other_spelling.iter().map(|n| format!("`{n}`")).collect();
    let spelled = match spelled.is_empty() {
        true => String::new(),
        false => format!(" The server writes it {}.", spelled.join(", ")),
    };
    let check = super::review::spelling::check(d);
    let (held, unsure_why) = match &one.held {
        None => (String::new(), String::new()),
        Some(held) => (
            format!(
                " Only the spelling differs, and something on the way may change it. {} {check}",
                held.in_words("The call and the address of the server")
            ),
            format!(
                "Only the spelling of the names differs, and the code cannot show that nothing on \
                 the way changes it. {check}"
            ),
        ),
    };
    let file = &stands.path;
    let fix = match d.what {
        What::MissingAddress => format!(
            "Make the two sides agree: either the call in `{file}`, line {line}, uses an address \
             the server has, or {at} gets the address {call}."
        ),
        // Only a method that does the work of the call is named as the way out.
        What::WrongMethod => match there.and_then(|to| to.method.as_deref()).filter(|to| {
            let own = d.method.as_deref().unwrap_or_default();
            methods::fits(own, to).is_some()
        }) {
            Some(method) => format!(
                "Make the two sides agree: either the call in `{file}`, line {line}, uses \
                 `{method}`, or {at} answers {call}."
            ),
            None => format!(
                "No method that the server answers here does what this call is for. Either {at} \
                 answers {call}, or the call in `{file}`, line {line}, uses the address that does \
                 it."
            ),
        },
        What::NotSent | What::NotGiven if !d.other_level.is_empty() => {
            level::fix(d, &at, &format!("`{file}`, line {line}"), &call)
        }
        What::NotSent => format!(
            "Make the two sides agree: either the call in `{file}`, line {line}, sends {names}, or \
             {at} no longer asks for it."
        ),
        What::NotGiven => format!(
            "Make the two sides agree: either {at} sends {names}, or the code in `{file}`, line \
             {line}, no longer reads it."
        ),
    };
    Problem {
        n,
        path: file.clone(),
        line,
        end_line: Some(stands.end_line.max(line)),
        severity: one.severity.clone(),
        title: title(one).to_string(),
        code,
        what: format!("{what}{spelled}{held}"),
        why: why.to_string(),
        fix: match one.held {
            None => fix,
            Some(_) => format!("When the check shows that the names do differ: {fix}"),
        },
        sure: one.held.is_none(),
        effort: "low".to_string(),
        label: RULE.to_string(),
        business: String::new(),
        unsure_why,
        only_another_way: false,
        named_by: Vec::new(),
        places: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
