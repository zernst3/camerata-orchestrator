//! A text for each place of a problem (`CAMERATA_FEATURE_TEXT_PER_PLACE`, off by default).
//!
//! The finder lists the further places of a problem in `places`, and each becomes a row with the
//! problem's title and text, also where those are true for the main place only. With the switch on
//! it writes a title and a text for every place, may rate a place apart, and names the places it
//! looked at and left out. Off, no word of this reaches the model and none of it is read from a
//! reply. The design is `docs/design/2026-12-29_a-text-per-place.md`; the rows are made in
//! [`super::run`].

use super::reply::{lead_text, Lead, Problem, ProblemPlace};
use camerata_rules::severity_bounds::severity_rank;

/// Where [`PLACES_STEP`] goes into both briefs: right after what an entry of `places` is.
const PLACES_ARE: &str = "Each entry of `places` is an object with `path`, `line` and `end_line`. ";

const PLACES_STEP: &str = "Each entry also needs a `title` and a `what` of its own, written like those of a problem. They are true for that place and name what is there: the fields, the function, the data. Do not copy them from the problem or from another place, and do not write about another place in them. The `title` and the `what` of the problem are about its own `path` and `line` only. What all places share, such as the cause, goes into `why`. When the problem is more or less severe at a place, add `severity` to its entry. When the code you could see does not settle it at that place, add `sure` with `unsure` and `unsure_why`. Read the lines of a place before you list it. When they show that the problem does not hold there, do not list it in `places`: name it in `left_out` of the problem, a list of objects with `path`, `line` and `why`. When you are not certain that it does not hold, list it in `places` with `sure` as `unsure`. ";

/// What the checklist and the request to write a file again say of it.
const PLACES_REMINDER: &str = "Every entry of `places` needs a `title` and a `what` of its own, true for that place, also when you add a place to a problem you wrote before. A place that you read and where the problem does not hold goes into the problem's `left_out`, with `path`, `line` and `why`.";

/// `brief` (of a piece, or of the joints) asking for a text for each place, when `on`.
pub(super) fn asked<'a>(brief: std::borrow::Cow<'a, str>, on: bool) -> std::borrow::Cow<'a, str> {
    if !on {
        return brief;
    }
    brief
        .replacen(PLACES_ARE, &format!("{PLACES_ARE}{PLACES_STEP}"), 1)
        .into()
}

/// The start of `checklist.md` with the reminder before the list of the rules, which begins with
/// `list_heading`.
pub(super) fn reminded(start: String, list_heading: &str, on: bool) -> String {
    if !on {
        return start;
    }
    start.replacen(
        list_heading,
        &format!("{PLACES_REMINDER}\n\n{list_heading}"),
        1,
    )
}

/// The line for the request to write a problems file again. Empty when off.
pub(super) fn repair_line(on: bool) -> String {
    if on {
        format!("{PLACES_REMINDER}\n")
    } else {
        String::new()
    }
}

/// What the agent wrote about one further place of a problem.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaceText {
    /// Empty together with `what` when the entry holds no text that says anything.
    pub title: String,
    pub what: String,
    /// The severity named for this place. `None` takes the problem's.
    pub severity: Option<String>,
    /// Whether the agent is sure at this place. `None` takes the problem's.
    pub sure: Option<bool>,
    pub unsure_why: String,
    /// The titles and texts of other entries for the same place, behind `what` in the row.
    pub beside: Vec<(String, String)>,
    /// One of the entries that this one was joined from ([`join`]) says or rates nothing itself, so it
    /// stands for the problem.
    pub like_the_problem: bool,
}

impl PlaceText {
    /// What an entry of `places` says of its own. `None` when that is nothing.
    pub(super) fn read(entry: &serde_json::Value) -> Option<Self> {
        let text = |key: &str| {
            entry
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or_default()
        };
        let mut title = said(text("title")).to_string();
        let mut what = said(text("what")).to_string();
        if title.is_empty() {
            let (first, rest) = first_sentence(&what);
            (title, what) = (first.to_string(), rest.to_string());
        }
        let own = Self {
            title,
            what,
            severity: super::reply::one_of(entry, "severity", &super::reply::SEVERITIES).ok(),
            sure: entry
                .get("sure")
                .and_then(|v| super::reply::read_sure(v).ok()),
            unsure_why: said(text("unsure_why")).to_string(),
            ..Self::default()
        };
        (own != Self::default()).then_some(own)
    }

    pub(super) fn has_text(&self) -> bool {
        !self.title.is_empty()
    }

    /// Whether the place, or one entry for it, has no text or no severity of its own. The row then ends no
    /// lower than it would with the text of the problem.
    pub(super) fn is_like_the_problem(&self) -> bool {
        self.like_the_problem || !self.has_text() || self.severity.is_none()
    }

    /// Every title and text for this place, the leading one first.
    fn texts(&self) -> Vec<(String, String)> {
        let own = (self.title.clone(), self.what.clone());
        let own = Some(own).filter(|_| self.has_text());
        own.into_iter().chain(self.beside.iter().cloned()).collect()
    }

    /// The text behind the title: its own, then the other entries.
    pub(super) fn whole_text(&self) -> String {
        let mut whole = self.what.clone();
        for (title, what) in &self.beside {
            if !whole.is_empty() && !whole.ends_with(['.', '!', '?']) {
                whole.push('.');
            }
            whole = format!("{whole} {title}. {what}").trim().to_string();
        }
        whole
    }

    /// This place with each of its texts alone.
    pub(super) fn one_by_one(&self) -> Vec<Self> {
        let alone = |(title, what)| Self {
            title,
            what,
            beside: Vec::new(),
            ..self.clone()
        };
        self.texts().into_iter().map(alone).collect()
    }
}

/// Whether two texts are alike but for spaces and case.
fn same_words(a: &str, b: &str) -> bool {
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    words(a).eq_ignore_ascii_case(&words(b))
}

/// Two statements about one place of `p` as one. The more severe one counts, or the first one when they
/// are rated alike, and gives the title. The text of the other one comes behind it. A doubt of either
/// stays. A statement that names no severity or no doubt stands for what the problem has.
pub(super) fn join(first: PlaceText, second: PlaceText, p: &Problem) -> PlaceText {
    let rank = |one: &PlaceText| severity_rank(one.severity.as_deref().unwrap_or(&p.severity));
    let like_the_problem = first.is_like_the_problem() || second.is_like_the_problem();
    let (mut lead, other) = if rank(&second) < rank(&first) {
        (second, first)
    } else {
        (first, second)
    };
    let whys: Vec<&str> = [&lead, &other]
        .into_iter()
        .filter(|one| !one.sure.unwrap_or(p.sure))
        .map(|one| match one.sure {
            Some(_) => one.unsure_why.as_str(),
            None => p.unsure_why.as_str(),
        })
        .collect();
    let is_named = [&lead, &other].iter().any(|one| one.sure == Some(false));
    (lead.sure, lead.unsure_why) = match whys.as_slice() {
        [] => (lead.sure.or(other.sure), String::new()),
        _ if !is_named => (None, String::new()),
        [a, b] if !same_words(a, b) => (Some(false), format!("{a} {b}").trim().to_string()),
        [a, ..] => (Some(false), (*a).to_string()),
    };
    let mut texts = other.texts();
    if !lead.has_text() && !texts.is_empty() {
        (lead.title, lead.what) = texts.remove(0);
    }
    for text in texts {
        let is_there = |(title, what): &(String, String)| {
            same_words(title, &text.0) && same_words(what, &text.1)
        };
        if !lead.texts().iter().any(is_there) {
            lead.beside.push(text);
        }
    }
    lead.like_the_problem = like_the_problem;
    lead
}

/// Add `place` to the places of `p`. A place that is listed already is not added again, and what
/// both entries say of it is joined. An entry without a line names no place, so it is only the same
/// as one that says the same.
pub(super) fn add_place(p: &mut Problem, mut place: ProblemPlace, with_texts: bool) {
    let is_here = |q: &ProblemPlace| {
        let same_lines = if !with_texts {
            q.end_line == place.end_line
        } else {
            place.line > 0 || q.own == place.own
        };
        (&q.path, q.line) == (&place.path, place.line) && same_lines
    };
    let Some(at) = p.places.iter().position(is_here) else {
        p.places.push(place);
        return;
    };
    if !with_texts {
        return;
    }
    p.places[at].own = match (p.places[at].own.take(), place.own.take()) {
        (None, None) => None,
        (first, second) => {
            let (first, second) = (first.unwrap_or_default(), second.unwrap_or_default());
            Some(join(first, second, p))
        }
    };
}

/// The lead that `place` of `p` becomes, which lies outside the agent's part.
pub(super) fn lead_of(p: &Problem, place: ProblemPlace) -> Lead {
    let own = place.own.unwrap_or_default();
    let (title, what) = if own.has_text() {
        (&own.title, &own.what)
    } else {
        (&p.title, &p.what)
    };
    let mut text = format!("{title}. {what}");
    if own.sure == Some(false) && !own.unsure_why.is_empty() {
        text = format!("{text} Not certain: {}", own.unsure_why);
    }
    Lead {
        n: 0,
        path: place.path,
        line: place.line,
        what: lead_text(&text),
        source_problem: Some(p.n),
        severity: Some(own.severity.unwrap_or_else(|| p.severity.clone())),
    }
}

/// `text`, or nothing when it only fills the field ("n/a") or says to throw the row away.
fn said(text: &str) -> &str {
    if crate::junk_finding::is_filler(text)
        || crate::junk_finding::is_junk_invented_row("", text, "")
    {
        ""
    } else {
        text
    }
}

/// The first sentence of `text`, without its full stop, and what follows it.
fn first_sentence(text: &str) -> (&str, &str) {
    let end = text
        .match_indices(['.', '!', '?'])
        .map(|(at, _)| at)
        .find(|at| {
            let rest = &text[at + 1..];
            let next = rest.trim_start();
            rest.len() != next.len() && next.starts_with(|c: char| !c.is_lowercase())
        });
    match end {
        Some(at) => (text[..at].trim_end(), text[at + 1..].trim_start()),
        None => (text.trim_end_matches('.'), ""),
    }
}

/// A place the agent looked at and did not list, because the problem does not hold there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOutPlace {
    pub path: String,
    pub line: usize,
    pub why: String,
    /// Where the problem stands: its main place.
    pub problem_at: String,
}

/// The `left_out` list of `entry`, the problem `p` with its places. A place that is in `places`
/// too stays a place: `notes` gets a line on it.
pub(super) fn read_left_out(
    entry: &serde_json::Value,
    p: &Problem,
    notes: &mut Vec<String>,
) -> Vec<LeftOutPlace> {
    let mut out: Vec<LeftOutPlace> = Vec::new();
    let entries = entry.get("left_out").and_then(serde_json::Value::as_array);
    for item in entries.into_iter().flatten() {
        let Some((path, line, _)) = super::reply::entry_place(item, true) else {
            notes.push(format!(
                "problem {}: a place that was left out has no path",
                p.n
            ));
            continue;
        };
        let why = item.get("why").and_then(serde_json::Value::as_str);
        let one = LeftOutPlace {
            why: super::reply::lead_text(why.unwrap_or_default()),
            problem_at: format!("{}:{}", p.path, p.line),
            path,
            line,
        };
        let here = (one.path.as_str(), one.line);
        if here == (p.path.as_str(), p.line)
            || p.places.iter().any(|q| (q.path.as_str(), q.line) == here)
        {
            notes.push(format!(
                "problem {}: {}:{} is listed and left out at once, so it stays",
                p.n, one.path, one.line
            ));
        } else if !out.iter().any(|q| (q.path.as_str(), q.line) == here) {
            out.push(one);
        }
    }
    out
}

/// The agent rated a problem again and higher: what it said earlier of a place that is now lower
/// than the problem no longer counts, so the new rating reaches every place.
pub(super) fn drop_older_lower_ratings(p: &mut Problem, before: &str) {
    if severity_rank(&p.severity) >= severity_rank(before) {
        return;
    }
    for own in p.places.iter_mut().filter_map(|q| q.own.as_mut()) {
        let lower = own
            .severity
            .as_deref()
            .is_some_and(|s| severity_rank(s) > severity_rank(&p.severity));
        if lower {
            own.severity = None;
        }
    }
}

/// How the places of an inspection were written, for the operator's notes.
#[derive(Debug, Default)]
pub(super) struct Counts {
    places: usize,
    own: usize,
    repeated: usize,
    lower: usize,
    higher: usize,
    unsure: usize,
}

impl Counts {
    pub(super) fn add(&mut self, problems: &[Problem]) {
        for p in problems {
            let mut seen: Vec<(&str, &str)> = vec![(&p.title, &p.what)];
            for place in &p.places {
                self.places += 1;
                let Some(own) = &place.own else { continue };
                if let Some(severity) = &own.severity {
                    let (here, there) = (severity_rank(severity), severity_rank(&p.severity));
                    self.lower += usize::from(here > there);
                    self.higher += usize::from(here < there);
                }
                self.unsure += usize::from(own.sure == Some(false) && p.sure);
                if !own.has_text() {
                    continue;
                }
                self.own += 1;
                let repeats = seen.iter().any(|(title, what)| {
                    same_words(title, &own.title) && same_words(what, &own.what)
                });
                self.repeated += usize::from(repeats);
                seen.push((&own.title, &own.what));
            }
        }
    }

    /// The operator's notes on `repo`: the counts, and each place that was left out.
    pub(super) fn notes(&self, repo: &str, left_out: &[LeftOutPlace]) -> Vec<String> {
        let mut notes = Vec::new();
        if self.places > 0 {
            notes.push(format!(
                "{repo}: {} further place(s) of problems, {} with a text of their own ({} of these \
                 repeat the text of another place) and {} with the text of their problem. {} \
                 rated lower than their problem, {} higher, {} unsure where the problem is sure.",
                self.places,
                self.own,
                self.repeated,
                self.places - self.own,
                self.lower,
                self.higher,
                self.unsure,
            ));
        }
        if !left_out.is_empty() {
            let list: Vec<String> = left_out
                .iter()
                .map(|p| {
                    let why = match p.why.as_str() {
                        "" => "no reason given",
                        why => why,
                    };
                    format!("{}:{} (problem at {}): {why}", p.path, p.line, p.problem_at)
                })
                .collect();
            notes.push(format!(
                "{repo}: {} place(s) were looked at and left out, because the agent saw that the \
                 problem does not hold there: {}",
                left_out.len(),
                list.join("; ")
            ));
        }
        notes
    }
}

#[cfg(test)]
#[path = "place_texts_tests.rs"]
mod tests;
