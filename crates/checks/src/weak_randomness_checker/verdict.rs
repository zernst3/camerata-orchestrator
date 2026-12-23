//! Whether a weak random or time value becomes something that grants access. The names around it
//! say so, and only the whole of its uses ([`super::uses`]) speaks against them.

use super::credential::{read_name, Access};
use super::uses::{Correct, Uses};
use super::{
    assignment_target, declaration_name, enclosing_call_name, enclosing_function_name, find_word,
};
use crate::arch_checker::{SEVERITY_HIGH, SEVERITY_MEDIUM};
use crate::query_grammar_injection_checker::text::closing_bracket;

/// How many lines after the call its value is followed through.
const LINES_AHEAD: usize = 40;

/// What a weak call turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    /// The value around `name` grants access.
    Defect {
        name: String,
        severity: &'static str,
    },
    /// The name measures a credential, and nothing else in the file uses the value.
    Open {
        name: String,
        severity: &'static str,
    },
    /// It does not, and the file shows why.
    Correct(Correct),
    /// No name here speaks of access.
    Nothing,
}

/// The file and the place of one weak call.
pub(super) struct Call<'a> {
    pub(super) lines: &'a [&'a str],
    pub(super) stripped: &'a [String],
    pub(super) idx: usize,
    pub(super) needle: &'static str,
    pub(super) at: usize,
}

pub(super) fn judge(call: &Call<'_>) -> Verdict {
    let code = call.stripped[call.idx].as_str();
    let before = &code[..call.at];
    let uses = Uses {
        code: call.stripped,
        is_time: reads_a_clock(call.needle),
    };
    let open = call.at + call.needle.len() - 1;
    let end = closing_bracket(&code[open..]).map(|close| open + close + 1);
    if let Some(why) = end.and_then(|end| uses.why_correct(call.idx, call.at, end)) {
        return Verdict::Correct(why);
    }
    let target = assignment_target(before);
    let ahead = target
        .iter()
        .flat_map(|name| uses_ahead(call.stripped, call.idx, name))
        .flat_map(|line| {
            let before = &line.code[..line.at];
            [assignment_target(before), enclosing_call_name(before)]
        });
    let names = [
        target.clone(),
        enclosing_call_name(before),
        enclosing_function_name(call.lines, call.idx),
    ];
    let found: Vec<(String, Access)> = names
        .into_iter()
        .chain(ahead)
        .flatten()
        .filter_map(|name| read_name(&name).map(|access| (name, access)))
        .collect();
    let worst = found.iter().find(|(_, access)| access.alone);
    let Some((name, access)) = worst.or(found.first()) else {
        return Verdict::Nothing;
    };
    let name = name.clone();
    let severity = if access.alone {
        SEVERITY_HIGH
    } else {
        SEVERITY_MEDIUM
    };
    let is_unused_measure = found.len() == 1
        && access.measures
        && target.as_ref() == Some(&name)
        && end.is_some_and(|end| uses.is_kept_and_unused(call.idx, call.at, end));
    if is_unused_measure {
        Verdict::Open { name, severity }
    } else {
        Verdict::Defect { name, severity }
    }
}

pub(super) struct Ahead<'a> {
    pub(super) code: &'a str,
    pub(super) at: usize,
}

/// The lines after `from` in the same function that use `name`. Lexical, not AST: a line that
/// declares a function ends the search, so an unrelated sibling that uses the same short local
/// name is not read.
pub(super) fn uses_ahead<'a>(stripped: &'a [String], from: usize, name: &str) -> Vec<Ahead<'a>> {
    let end = (from + 1 + LINES_AHEAD).min(stripped.len());
    stripped[from + 1..end]
        .iter()
        .take_while(|line| declaration_name(line).is_none())
        .filter_map(|line| {
            let at = find_word(line, name)?;
            Some(Ahead { code: line, at })
        })
        .collect()
}

pub(super) fn reads_a_clock(needle: &str) -> bool {
    matches!(
        needle,
        "Date.now(" | "performance.now(" | "new Date().getTime(" | "time.time("
    )
}
