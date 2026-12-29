//! Trace open questions: the step that settles what the agent of a part could not
//! (`CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS`, off by default).
//!
//! An agent reads one part. A job that trusts its event is a fault when somebody outside can put
//! the value in, and none when the app builds it. Who fills the event in often stands in another
//! part, so the agent marks the problem `unsure` and says why, and the question used to go to the
//! person who decides. This step follows the value back instead.
//!
//! 1. [`collect`] takes the unsure rows whose reason is about code and joins equal questions.
//! 2. One agent call for each [`PER_SHEET`] questions reads the code of all repositories
//!    ([`sheet`], [`in_scan`]).
//! 3. Code holds each answer against the files and against its own search for the suppliers
//!    ([`judge`], [`suppliers`]). What doesn't hold is asked for once more; after that the question
//!    stays open and the rows stay as they are.
//! 4. A second agent, which never sees the answer, tries to show that a finding which would leave
//!    the list or be rated lower can still happen ([`second`]). Only when it can't does that count.
//! 5. What was settled goes onto the rows ([`apply`]).
//!
//! In doubt a question stays open: a weakness is never lost for being unlikely. The design is
//! `docs/design/2026-12-29_trace-open-questions.md`.

pub mod answers;
pub(crate) mod apply;
mod asked;
mod checkers;
mod column_changes;
mod columns;
mod conditions;
mod constants;
mod definitions;
mod entire;
mod helpers;
pub(crate) mod in_scan;
pub mod judge;
mod known;
mod made;
mod origin;
mod others;
mod patterns;
mod proof;
mod rating;
pub mod record;
mod refusal;
mod reported;
pub mod saved;
mod schemas;
pub(crate) mod second;
pub mod second_says;
mod secrets;
mod settings;
pub mod sheet;
mod signatures;
mod source;
mod starts;
mod stores;
pub mod suppliers;
#[cfg(test)]
mod tests;
mod ties;
mod wording;

use std::collections::HashMap;

use crate::ai_audit::agent_finder::reply::{
    FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::onboard::Finding;

/// How many questions one call is given. Each leads through several files, so fewer than the
/// comparisons have.
pub const PER_SHEET: usize = camerata_ui_core::scan::AGENT_FINDER_QUESTIONS_PER_TRACE_CALL;

/// One question, with every row that waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// What the agent of the part could not settle, in its words.
    pub open: String,
    /// The rows, by their place in the list the questions were collected from.
    pub rows: Vec<usize>,
}

/// The questions the rows of `findings` leave open, in the order of the rows.
///
/// Rows ask the same when they are the places of one problem, or when their reason is the same and
/// it speaks of the same thing: it names it (`file/uploaded`), or both rows stand in one file. "The
/// producers of this event are not here" about two events in two files is two questions.
pub fn collect(findings: &[Finding]) -> Vec<Question> {
    let mut questions: Vec<Question> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    for (row, f) in findings.iter().enumerate() {
        let Some(open) = open_question(f) else {
            continue;
        };
        let words = normal(&open);
        let of = |key: &str| f.captures.get(key).map_or("", String::as_str);
        let (piece, problem) = (of(FINDER_PIECE_CAPTURE), of(FINDER_PROBLEM_CAPTURE));
        let about = if names_code(&open) { "" } else { &f.path };
        let mut keys = vec![format!("words\n{}\n{about}\n{words}", f.repo)];
        if !problem.is_empty() {
            keys.push(format!("problem\n{}\n{piece}\n{problem}\n{words}", f.repo));
        }
        let at = keys.iter().find_map(|key| known.get(key)).copied();
        let at = at.unwrap_or_else(|| {
            questions.push(Question {
                open: open.clone(),
                rows: Vec::new(),
            });
            questions.len() - 1
        });
        questions[at].rows.push(row);
        for key in keys {
            known.entry(key).or_insert(at);
        }
    }
    questions
}

/// What the row leaves open, when it is something that code may settle: the reason why its own agent
/// was not sure, or a place that one part noted in another part's file and nobody looked at.
fn open_question(f: &Finding) -> Option<String> {
    if f.path.is_empty()
        || crate::engine_discard::is_discarded(f)
        || crate::app_server::earlier::is_of_the_comparison(f)
    {
        return None;
    }
    let open = match crate::ai_audit::agent_finder::unsettled::asked(f) {
        Some(asked) => asked,
        None => {
            let of = |key: &str| f.captures.get(key).map(String::as_str);
            // Only a problem an agent wrote has a number. What the engine holds for a person has
            // none.
            of(FINDER_PROBLEM_CAPTURE)?;
            if of(FINDER_SURE_CAPTURE) != Some("unsure") {
                return None;
            }
            of(FINDER_UNSURE_WHY_CAPTURE)?.trim().to_string()
        }
    };
    may_be_about_code(&open).then_some(open)
}

/// Whether the row is a question that nobody reported as a problem yet.
fn is_a_lead(f: &Finding) -> bool {
    crate::ai_audit::agent_finder::unsettled::asked(f).is_some()
}

/// Whether a reason may be about code in the repositories. A reason that speaks only of what no
/// repository holds (a dashboard, the settings of the running app) is left to the person. In doubt
/// it is asked: an answer that the code doesn't tell costs little, a question nobody asks stays
/// with the person.
fn may_be_about_code(open: &str) -> bool {
    /// What stands outside every repository.
    const OUTSIDE: &[&str] = &[
        "dashboard",
        "console",
        "production setting",
        "production value",
        "deployed",
        "deployment setting",
        "hosting",
        "at runtime",
        "business decision",
        "intended",
        "intentional",
        "by design",
        "policy of",
        "contract with",
    ];
    /// What stands in code.
    const CODE: &[&str] = &[
        "part",
        "file",
        "caller",
        "called",
        "call",
        "producer",
        "sender",
        "sent",
        "send",
        "publish",
        "enqueue",
        "emit",
        "trigger",
        "supplie",
        "import",
        "function",
        "helper",
        "service",
        "route",
        "endpoint",
        "handler",
        "middleware",
        "gateway",
        "webhook",
        "payload",
        "event",
        "job",
        "queue",
        "migration",
        "schema",
        "repository",
        "component",
        "elsewhere",
        "validated",
        "checked",
    ];
    let lower = open.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    !open.is_empty() && (names_code(open) || has(CODE) || !has(OUTSIDE))
}

/// Whether a sentence names a piece of code: something in quotes or backticks, a path, an event
/// (`file/uploaded`), or a name such as `buildPath` or `build_path`.
fn names_code(text: &str) -> bool {
    text.contains('`')
        || text.contains('"')
        || text.split_whitespace().any(|word| {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            let letters: Vec<char> = word.chars().collect();
            letters.windows(3).any(|w| {
                w[0].is_alphanumeric()
                    && w[2].is_alphanumeric()
                    && (matches!(w[1], '_' | '.') || (w[1] == '/' && letters.len() > 6))
            }) || letters
                .windows(2)
                .any(|w| w[0].is_lowercase() && w[1].is_uppercase())
        })
}

/// A reason without what doesn't change its sense: case, spaces and signs.
fn normal(text: &str) -> String {
    let words: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    words.join(" ")
}
