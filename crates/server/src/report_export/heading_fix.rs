//! The fix of a row answers the row's heading (#1772): one pass over the rows both export
//! builders read, so the PDF, the workbook, the JSON, the CSV and the tickets print the same text.
//!
//! Two faults of a stored row are put right here. Nothing is removed and the stored run does not
//! change:
//!
//! * the heading answers another rule than the row's own ([`crate::heading_rule`]). The fix for
//!   that rule leads, and the row's own text follows under the name of its rule;
//! * the text was written for another place ([`WRITTEN_FOR_CAPTURE`]). The rule's own fix is
//!   printed instead, or the text says which place it was written for.
//!
//! A fix the reviewer wrote is never touched.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::heading_rule::{shared_words, CLEARLY};
use camerata_api_types::edits::EditField;

/// Capture key: the place (`path:line`) a row's `fix_specific` was written for, on a row that was
/// copied from another place's. Bookkeeping, never identity.
pub const WRITTEN_FOR_CAPTURE: &str = "fix-written-for";

/// Capture key: the rule a row's heading answers when that is not the row's own rule. Written on
/// the export's own copy of the rows only.
pub(crate) const HEADING_RULE_CAPTURE: &str = "heading-rule";

const WRITTEN_FOR: &str = "Written for ";

/// A place as a fix text names it: `src/a.ts:3`, or the file alone for a whole-file place.
pub(crate) fn place_name(repo: &str, path: &str, line: usize, multi_repo: bool) -> String {
    let at = if line > 0 {
        format!("{path}:{line}")
    } else {
        path.to_string()
    };
    if multi_repo && !repo.is_empty() {
        format!("{repo}/{at}")
    } else {
        at
    }
}

/// `text`, saying that it was written for `place`.
pub(crate) fn written_for(place: &str, text: &str) -> String {
    format!("{WRITTEN_FOR}{place}: {text}")
}

pub(crate) fn is_written_for_another_place(text: &str) -> bool {
    text.starts_with(WRITTEN_FOR)
}

/// `text`, saying which other rule it is for. The words the export has always used for a rule
/// merged into a row.
pub(crate) fn for_another_rule(rule_name: &str, text: &str) -> String {
    format!("Also flagged as {rule_name}: {text}")
}

/// The name client text gives a rule: its title, or its id in plain words when the library does
/// not have it.
pub(crate) fn rule_name(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> String {
    corpus_rule_for(rule_id, corpus)
        .map(|r| r.title.clone())
        .unwrap_or_else(|| crate::client_text::plain_rule_name(rule_id))
}

/// Several fix texts as one: the first as it is, then each other one that is not already there,
/// under the name of its rule. `parts` are (rule name, text). A text for the first one's own rule
/// needs no name.
pub(crate) fn join_fixes<'a>(parts: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut parts = parts.into_iter().filter(|(_, t)| !t.trim().is_empty());
    let Some((first_rule, first)) = parts.next() else {
        return String::new();
    };
    let mut out = first.to_string();
    let mut leads: Vec<&str> = vec![first];
    for (rule, text) in parts {
        if out.contains(text) {
            continue;
        }
        // A text that opens with one already printed adds only what follows it, which names its
        // own rule.
        let rest = leads
            .iter()
            .find_map(|l| text.strip_prefix(*l)?.strip_prefix("\n\n"));
        let more = match rest {
            Some(rest) if out.contains(rest) => continue,
            Some(rest) => rest.to_string(),
            None if rule == first_rule => text.to_string(),
            None => for_another_rule(rule, text),
        };
        out.push_str("\n\n");
        out.push_str(&more);
        leads.push(text);
    }
    out
}

fn has_text(f: &Finding) -> bool {
    f.fix_specific
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty())
}

/// The rule the heading of `f` answers, when it is clearly not the row's own: one of the rules
/// `f` cites or `others` (rows at the same place) stand under. `None` leaves the row as it is.
fn rule_of_heading(
    f: &Finding,
    others: &[&Finding],
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
) -> Option<String> {
    // An outside tool writes heading and rule together, and an authored heading is the rule's own.
    if f.preview_tool.is_some() {
        return None;
    }
    let chosen = chosen_options
        .get(&f.rule_id.to_ascii_uppercase())
        .map(String::as_str);
    if resolve_floor_finding_text(&f.rule_id, corpus, f, chosen).is_some() {
        return None;
    }
    let own_name = rule_name(&f.rule_id, corpus);
    let (heading, _) = client_headline_and_detail(f, corpus, &own_name, chosen);
    let own = shared_words(&heading, &f.rule_id, &own_name);
    // A row fitted to a library rule counts under that rule, which is as much its own.
    let own = crate::rule_fit::fitted_rule(f)
        .map(|id| shared_words(&heading, id, &rule_name(id, corpus)))
        .unwrap_or_default()
        .max(own);
    let cited = f
        .captures
        .get(crate::ai_audit::agent_finder::reply::FINDER_RULES_CAPTURE)
        .map(String::as_str)
        .unwrap_or_default();
    let candidates = others
        .iter()
        .map(|o| o.rule_id.as_str())
        .chain(f.also_matches.iter().map(String::as_str))
        .chain(f.flagged_by.iter().map(|b| b.rule_id.as_str()))
        .chain(cited.split(',').map(str::trim))
        .filter(|id| !id.is_empty() && !id.eq_ignore_ascii_case(&f.rule_id));
    let mut best: Option<(usize, &str)> = None;
    for id in candidates {
        let score = shared_words(&heading, id, &rule_name(id, corpus));
        if score >= own + CLEARLY && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, id));
        }
    }
    let (_, id) = best?;
    // The row's own text may answer the heading although the row's rule does not.
    let name = rule_name(id, corpus);
    let already = f.fix_specific.as_deref().is_some_and(|text| {
        shared_words(text, id, &name) > shared_words(text, &f.rule_id, &own_name)
    });
    (!already).then(|| id.to_string())
}

/// Put the fix of every row of `report` in step with its heading and its place. `ruled_out` says
/// whether the reviewer ruled a row out: its text answers no heading.
pub(crate) fn answer_the_headings(
    report: &mut ScanReport,
    ruled_out: impl Fn(&Finding) -> bool,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
) {
    let mut at_place: HashMap<(&str, &str, usize), Vec<usize>> = HashMap::new();
    for (i, f) in report.findings.iter().enumerate() {
        if f.rule_id != crate::dep_audit::DEP_AUDIT_RULE_ID && !ruled_out(f) {
            at_place
                .entry((f.repo.as_str(), f.path.as_str(), f.line))
                .or_default()
                .push(i);
        }
    }
    let mut changes: Vec<(usize, Option<String>, Option<String>)> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for members in at_place.values() {
        for &i in members {
            let f = &report.findings[i];
            if !seen.insert(i) || overlay::reviewer_edited_field(f, EditField::Fix) {
                continue;
            }
            if let Some(place) = f.captures.get(WRITTEN_FOR_CAPTURE) {
                if let Some(text) = f.fix_specific.as_deref().filter(|t| !t.trim().is_empty()) {
                    let chosen = chosen_options
                        .get(&f.rule_id.to_ascii_uppercase())
                        .map(String::as_str);
                    let own = resolve_fix(&f.rule_id, corpus, f, chosen);
                    let text = own.is_none().then(|| written_for(place, text));
                    changes.push((i, text, None));
                }
                continue;
            }
            let others: Vec<&Finding> = members
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| &report.findings[j])
                .collect();
            let Some(rule) = rule_of_heading(f, &others, corpus, chosen_options) else {
                continue;
            };
            // The text of the row that stands for that rule here, else the rule's own fix.
            let answer = others
                .iter()
                .filter(|o| o.rule_id.eq_ignore_ascii_case(&rule) && has_text(o))
                .find(|o| !o.captures.contains_key(WRITTEN_FOR_CAPTURE))
                .and_then(|o| o.fix_specific.clone())
                .or_else(|| {
                    let chosen = chosen_options
                        .get(&rule.to_ascii_uppercase())
                        .map(String::as_str);
                    resolve_fix_inner(&rule, corpus, &as_row_of(f), chosen, true)
                });
            let own_name = rule_name(&f.rule_id, corpus);
            let own = f
                .fix_specific
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| for_another_rule(&own_name, t));
            let text = match (answer, own) {
                (Some(answer), Some(own)) => Some(format!("{answer}\n\n{own}")),
                (Some(answer), None) => Some(answer),
                (None, own) => own,
            };
            changes.push((i, text, Some(rule)));
        }
    }
    for (i, text, rule) in changes {
        let f = &mut report.findings[i];
        f.fix_specific = text;
        if let Some(rule) = rule {
            f.captures.insert(HEADING_RULE_CAPTURE.to_string(), rule);
        }
    }
}

/// `f` as another rule's row at its place: the option the row was judged under is its own rule's.
pub(crate) fn as_row_of(f: &Finding) -> Finding {
    Finding {
        evaluated_option_id: None,
        ..f.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_text_stands_as_it_is_and_the_others_name_their_rule() {
        assert_eq!(
            join_fixes([("A", "Do a."), ("B", "Do b."), ("A", "Do more."), ("C", "")]),
            "Do a.\n\nAlso flagged as B: Do b.\n\nDo more."
        );
        assert_eq!(join_fixes([("A", ""), ("B", "Do b.")]), "Do b.");
        assert_eq!(join_fixes([]), "");
    }

    #[test]
    fn a_text_already_printed_is_not_printed_again() {
        let both = "Do b.\n\nAlso flagged as A: Do a.";
        assert_eq!(join_fixes([("A", both), ("B", "Do b.")]), both);
        assert_eq!(join_fixes([("B", "Do b."), ("A", both)]), both);
    }
}
