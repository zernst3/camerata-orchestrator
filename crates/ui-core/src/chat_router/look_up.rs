//! Look-ups in the inspected code: the two markers the answering model may write, what stays of an
//! answer without them and the places an answer names.
//!
//! Markers are read from the model's own answer and from nothing else. What a look-up brings back
//! is never searched for one.

use camerata_api_types::chat_look_up::{
    CodeAccess, LookUp, LookedUp, Place, LOOK_UPS_PER_QUESTION, LOOK_UP_ROUNDS, OPEN_MAX_LINES,
};

const FIND: &str = "[[find:";
const OPEN: &str = "[[open:";
const END: &str = "]]";

/// The look-ups an answer asks for, in order and each once. One that is not written as told is
/// left out. The server judges the names and the paths.
pub fn parse_look_ups(answer: &str) -> Vec<LookUp> {
    let mut found: Vec<LookUp> = Vec::new();
    for (_, _, kind, inner) in markers(answer) {
        let look_up = match kind {
            FIND => (!inner.is_empty()).then(|| LookUp::Find {
                name: inner.to_string(),
            }),
            _ => open_of(inner),
        };
        if let Some(look_up) = look_up.filter(|l| !found.contains(l)) {
            found.push(look_up);
        }
    }
    found
}

/// The answer without its look-up markers.
pub fn strip_look_ups(answer: &str) -> String {
    let mut out = String::with_capacity(answer.len());
    let mut at = 0;
    for (start, end, _, _) in markers(answer) {
        out.push_str(&answer[at..start]);
        at = end;
    }
    out.push_str(&answer[at..]);
    out
}

/// Every marker of `answer`: where it starts and ends, which one it is and what stands in it. A
/// marker ends on its own line.
fn markers(answer: &str) -> Vec<(usize, usize, &'static str, &str)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some((start, kind)) = [FIND, OPEN]
        .into_iter()
        .filter_map(|k| Some((at + answer[at..].find(k)?, k)))
        .min()
    {
        let inner = start + kind.len();
        let line = answer[inner..].lines().next().unwrap_or_default();
        match line.find(END) {
            Some(len) => {
                at = inner + len + END.len();
                out.push((start, at, kind, line[..len].trim()));
            }
            None => at = inner,
        }
    }
    out
}

/// `path 10-60`, `path 10` or a path alone (its first lines). Never more than
/// [`OPEN_MAX_LINES`].
fn open_of(inner: &str) -> Option<LookUp> {
    let (path, lines) = match inner.rsplit_once(char::is_whitespace) {
        Some((path, last)) if last.starts_with(|c: char| c.is_ascii_digit()) => {
            (path.trim(), Some(last))
        }
        _ => (inner, None),
    };
    let (from, to) = match lines {
        None => (1, OPEN_MAX_LINES),
        Some(lines) => match lines.split_once('-') {
            Some((from, to)) => (from.parse().ok()?, to.parse().ok()?),
            None => {
                let from: usize = lines.parse().ok()?;
                (from, from.saturating_add(OPEN_MAX_LINES - 1))
            }
        },
    };
    if path.is_empty() || from == 0 || to < from {
        return None;
    }
    Some(LookUp::Open {
        path: path.to_string(),
        from,
        to: to.min(from.saturating_add(OPEN_MAX_LINES - 1)),
    })
}

/// How the answering model may look things up for this finding, or why it cannot. It stands with
/// the finding, so it is the same for every question about it.
pub fn look_up_guide(code: &CodeAccess) -> String {
    if let Some(why) = &code.refused {
        return format!(
            "You cannot look anything up in the code of this finding: {why} Say so when the answer \
             depends on code that you were not given.\n"
        );
    }
    if !code.is_open() {
        return String::new();
    }
    format!(
        "You can look things up in this finding's repository, as it was at the inspected commit. \
         When the answer depends on code that you were not given, do not say that you don't have \
         it: reply with ONLY one or more of these lines:\n\
         [[find: name]] the lines on which exactly this name stands\n\
         [[open: path/to/file 10-60]] these lines of a file, at most {OPEN_MAX_LINES}\n\
         The results come with the question again. One question has at most \
         {LOOK_UPS_PER_QUESTION} look-ups, in at most {LOOK_UP_ROUNDS} rounds. A search finds the \
         word and not the meaning: a value that is put together under another name is not found. \
         Say so when your answer rests on finding no other place, and say that there is no use of \
         the name in the files the inspection covers, never that it is not used. A look-up that \
         did not run found nothing out: say what stays open.\n\
         Put the place behind each fact from the code, as path:line. When you looked something up, \
         say what the code shows, what it does not show and what would settle it.\n"
    )
}

/// What the model is told of its look-ups so far; empty before the first. `last` when no further
/// round comes.
pub fn look_up_note(used: usize, not_run: usize, last: bool) -> String {
    if used == 0 {
        return String::new();
    }
    let mut out = format!(
        "\n\nLOOK-UPS: {used} of {LOOK_UPS_PER_QUESTION} for this question are used. What they \
         brought back is in the pieces called look-up.\n"
    );
    if not_run > 0 {
        out.push_str(&format!(
            "{not_run} more that you asked for did not run, because of this limit.\n"
        ));
    }
    if last {
        out.push_str(
            "There are no further look-ups for this question. Answer now with what you have. Say \
             what is still open and what would settle it.\n",
        );
    }
    out
}

// ── The places an answer names ────────────────────────────────────────────────────────────

/// A place an answer names, and whether the model was shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub place: Place,
    pub shown: bool,
}

/// Every `path:line` of `answer`, in order and each once. It counts as shown only when all its
/// lines stand in `code` or in what a look-up showed.
pub fn named_places(answer: &str, code: &CodeAccess, looked_up: &[LookedUp]) -> Vec<Named> {
    let mut lines: Vec<&Place> = code.shown.iter().collect();
    lines.extend(looked_up.iter().flat_map(|l| &l.places));
    let mut out: Vec<Named> = Vec::new();
    for word in answer.split(|c: char| c.is_whitespace() || "()[]{}<>`'\"*,;|".contains(c)) {
        let Some(place) = place_of(word) else {
            continue;
        };
        if out.iter().any(|n| n.place == place) {
            continue;
        }
        let shown = (place.from..=place.to).all(|n| {
            lines
                .iter()
                .any(|p| p.path == place.path && (p.from..=p.to).contains(&n))
        });
        out.push(Named { place, shown });
    }
    out
}

/// `src/a.rs:12` or `src/a.rs:12-20`. An address, a time and a rule are none.
fn place_of(word: &str) -> Option<Place> {
    let word = word.trim_end_matches(['.', ':', '!', '?']);
    let (path, lines) = word.rsplit_once(':')?;
    if path.contains("://") || path.contains(':') || !path.contains(['.', '/']) {
        return None;
    }
    let (from, to) = match lines.split_once('-') {
        Some((from, to)) => (from.parse().ok()?, to.parse().ok()?),
        None => {
            let line: usize = lines.parse().ok()?;
            (line, line)
        }
    };
    // A range nobody could have been shown is not walked line by line.
    (from > 0 && to >= from && to - from < 100_000).then(|| Place {
        path: path.trim_start_matches("./").to_string(),
        from,
        to,
    })
}
