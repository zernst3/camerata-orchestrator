//! The fix of a row answers the row's heading (#1772): one pass over the rows both export
//! builders read, so the PDF, the workbook, the JSON, the CSV and the tickets print the same text.
//!
//! The text written for a row stays the row's first text, always. Two things are put right around
//! it. Nothing is removed and the stored run does not change:
//!
//! * the heading may be about another rule than the row's own ([`crate::heading_rule`]). Only
//!   words say so, and words prove nothing: a heading in other words than its rule's title is as
//!   right. So that rule's fix is printed after the row's own, never before it or in place of it,
//!   and each of the two says which problem it answers;
//! * the text was written for another place ([`WRITTEN_FOR_CAPTURE`]). The rule's own fix is
//!   printed instead, or the text says which place it was written for.
//!
//! A fix the reviewer wrote is never touched.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::heading_rule::{common_words, shared_words, CLEARLY};
use camerata_api_types::edits::EditField;

/// Capture key: the place (`path:line`) a row's `fix_specific` was written for, on a row that was
/// copied from another place's. Bookkeeping, never identity.
pub const WRITTEN_FOR_CAPTURE: &str = "fix-written-for";

/// Capture key: the rule a row's heading may be about when that is not the row's own rule. Written
/// on the export's own copy of the rows only, like the two below.
pub(crate) const HEADING_RULE_CAPTURE: &str = "heading-rule";
/// Capture key: the row's own fix text on a row with [`HEADING_RULE_CAPTURE`].
const OWN_FIX_CAPTURE: &str = "heading-own-fix";
/// Capture key: the fix text for the rule of [`HEADING_RULE_CAPTURE`].
const OTHER_FIX_CAPTURE: &str = "heading-other-fix";

const WRITTEN_FOR: &str = "Written for ";
/// Opens the row's own text where a text for another rule follows it.
const FLAGGED_AS: &str = "Flagged as ";
/// Opens a text for another rule than the row's own.
const ALSO_FLAGGED_AS: &str = "Also flagged as ";
/// Between two texts: a blank line, then the name of the next one's rule.
const NEXT_TEXT: &str = "\n\nAlso flagged as ";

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

/// `text`, saying that it answers another problem of the heading's own rule: naming the rule would
/// name the one in the heading.
pub(crate) fn for_another_problem(text: &str) -> String {
    format!("{WRITTEN_FOR}another problem of this rule: {text}")
}

/// `text`, saying which other rule it is for. The words the export has always used for a rule
/// merged into a row.
pub(crate) fn for_another_rule(rule_name: &str, text: &str) -> String {
    format!("{ALSO_FLAGGED_AS}{rule_name}: {text}")
}

/// `text`, the row's own, saying which problem it answers: for a place where another text follows.
fn for_the_own_rule(rule_name: &str, text: &str) -> String {
    format!("{FLAGGED_AS}{rule_name}: {text}")
}

/// The row's own text and what other rules ask for (`others`, each with its name already), as one.
/// Alone, the own text needs no name.
pub(crate) fn own_then_others(
    own_name: &str,
    own: Option<String>,
    others: Vec<String>,
) -> Option<String> {
    let own = own.map(|t| {
        if others.is_empty() {
            t
        } else {
            for_the_own_rule(own_name, &t)
        }
    });
    let all: Vec<String> = own.into_iter().chain(others).collect();
    (!all.is_empty()).then(|| all.join("\n\n"))
}

/// The row's own part of a text [`own_then_others`] made. A text that holds only what other rules
/// ask for is given back whole: it says whose it is.
pub(crate) fn own_part<'a>(own_name: &str, text: &'a str) -> &'a str {
    let Some(named) = text
        .strip_prefix(FLAGGED_AS)
        .and_then(|t| t.strip_prefix(own_name)?.strip_prefix(": "))
    else {
        return text;
    };
    named.split(NEXT_TEXT).next().unwrap_or(named)
}

/// The name client text gives a rule: its title, or its id in plain words when the library does
/// not have it.
pub(crate) fn rule_name(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> String {
    corpus_rule_for(rule_id, corpus)
        .map(|r| r.title.clone())
        .unwrap_or_else(|| crate::client_text::plain_rule_name(rule_id))
}

/// The name of the rule a row stands under, in the words of the row's Rule column.
pub(crate) fn own_name(f: &Finding, corpus: Option<&camerata_rules::RuleSet>) -> String {
    match crate::rule_fit::fitted_rule(f) {
        Some(id) => rule_name(id, corpus),
        None => title_for_finding(f, corpus),
    }
}

/// One text of a joined fix.
struct Block {
    /// The rule it is for; `None` when `text` already opens with the name.
    rule: Option<String>,
    text: String,
    /// It is for the rule whose heading stands above.
    own: bool,
}

impl Block {
    /// Whether it says `text` already.
    fn says(&self, other: &Block) -> bool {
        match (&self.rule, &other.rule) {
            (Some(_), None) => other.text.ends_with(&format!(": {}", self.text)),
            _ => self.text.contains(&other.text),
        }
    }

    fn is_for(&self, rule: &str) -> bool {
        match &self.rule {
            Some(own) => own == rule,
            None => self
                .text
                .strip_prefix(rule)
                .is_some_and(|t| t.starts_with(": ")),
        }
    }

    fn named(&self) -> String {
        match &self.rule {
            Some(rule) => format!("{rule}: {}", self.text),
            None => self.text.clone(),
        }
    }
}

/// Several fix texts as one. `parts` are (rule name, text), the first one the rule whose heading
/// stands above, with or without a text. A text for that rule leads. When texts of several rules
/// are printed each one names its rule, the first too, so none is read as the answer to another
/// problem. One text for the heading's own rule needs no name. A text is printed once.
pub(crate) fn join_fixes<'a>(parts: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut heading: Option<&str> = None;
    let mut blocks: Vec<Block> = Vec::new();
    for (i, (rule, text)) in parts.into_iter().enumerate() {
        let heading = *heading.get_or_insert(rule);
        if text.trim().is_empty() {
            continue;
        }
        let own_opening = text.strip_prefix(FLAGGED_AS);
        let new: Vec<Block> = match own_opening.or_else(|| text.strip_prefix(ALSO_FLAGGED_AS)) {
            Some(named) => named
                .split(NEXT_TEXT)
                .enumerate()
                .map(|(n, t)| Block {
                    rule: None,
                    text: t.to_string(),
                    own: i == 0 && n == 0 && own_opening.is_some(),
                })
                .collect(),
            None => vec![Block {
                rule: Some(rule.to_string()),
                text: text.to_string(),
                own: rule == heading,
            }],
        };
        for block in new {
            if blocks.iter().any(|b| b.says(&block)) {
                continue;
            }
            let same_rule = block
                .rule
                .as_deref()
                .and_then(|rule| blocks.iter_mut().find(|b| b.is_for(rule)));
            match same_rule {
                Some(b) => {
                    b.text.push_str("\n\n");
                    b.text.push_str(&block.text);
                }
                None => blocks.push(block),
            }
        }
    }
    blocks.sort_by_key(|b| !b.own);
    if let [only] = blocks.as_slice() {
        if only.own && only.rule.is_some() {
            return only.text.clone();
        }
    }
    blocks
        .iter()
        .map(|b| {
            let opening = if b.own { FLAGGED_AS } else { ALSO_FLAGGED_AS };
            format!("{opening}{}", b.named())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The two texts of a row whose heading may be about another rule, each with the name of its rule:
/// the row's own first. `None` for every other row.
pub(crate) fn texts_in_doubt(
    f: &Finding,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Option<[(String, String); 2]> {
    let rule = f.captures.get(HEADING_RULE_CAPTURE)?;
    Some([
        (
            own_name(f, corpus),
            f.captures.get(OWN_FIX_CAPTURE)?.clone(),
        ),
        (
            rule_name(rule, corpus),
            f.captures.get(OTHER_FIX_CAPTURE)?.clone(),
        ),
    ])
}

/// The two texts as a list of the PDF prints them for a problem of `severity`, each under the name
/// of its rule: whole for a critical or high problem, else the start of each, so a long first text
/// never hides that there is a second one.
pub(crate) fn short_in_doubt(texts: &[(String, String)], severity: &str) -> Vec<fix_text::Seg> {
    let mut out: Vec<fix_text::Seg> = Vec::new();
    for (i, (rule, text)) in texts.iter().enumerate() {
        let opening = if i == 0 {
            for_the_own_rule(rule, "")
        } else {
            format!(" {}", for_another_rule(rule, ""))
        };
        out.push(fix_text::Seg::Text(opening));
        out.extend(what_to_do_runs(text, severity, 1, 240));
    }
    out
}

fn has_text(f: &Finding) -> bool {
    f.fix_specific
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty())
}

/// The rule the heading of `f` may be about by its words, when it is clearly not the row's own: one
/// of the rules `f` cites or `others` (rows at the same place) stand under. With the heading.
fn rule_of_heading(
    f: &Finding,
    others: &[&Finding],
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
) -> Option<(String, String)> {
    // An outside tool writes heading and rule together, and an authored heading is the rule's own.
    if f.preview_tool.is_some() {
        return None;
    }
    let chosen = crate::run_options::of(chosen_options, &f.repo, &f.rule_id);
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
    let id = id.to_string();
    (!already).then_some((id, heading))
}

/// Whether the fix of `f` is a copy of its rule's guidance, made by the inspection.
pub(crate) fn is_copied_guidance(f: &Finding) -> bool {
    let marked = f
        .captures
        .get(super::FIX_SOURCE_CAPTURE)
        .is_some_and(|v| v == super::STANDARD_FIX);
    marked && has_text(f) && !overlay::reviewer_edited_field(f, EditField::Fix)
}

/// A row the inspection wrote no fix of its own for keeps a copy of its rule's guidance, in the
/// words of the build that made the inspection. The guidance printed is the one worked out now, so
/// a saved inspection gets texts with no gap and for its own stack too. What a reviewer wrote stays.
fn drop_the_copied_guidance(
    report: &mut ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
) {
    for f in &mut report.findings {
        if !is_copied_guidance(f) {
            continue;
        }
        let chosen = crate::run_options::of(chosen_options, &f.repo, &f.rule_id);
        if resolve_fix_for_row_chosen(&f.rule_id, corpus, f, chosen, chosen_options).is_some() {
            f.fix_specific = None;
        }
    }
}

/// Put the fix of every row of `report` in step with its heading and its place. `ruled_out` says
/// whether the reviewer ruled a row out: its text answers no heading.
pub(crate) fn answer_the_headings(
    report: &mut ScanReport,
    ruled_out: impl Fn(&Finding) -> bool,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
) {
    super::fix_fit::note_the_stack(report);
    drop_the_copied_guidance(report, corpus, chosen_options);
    let mut at_place: HashMap<(&str, &str, usize), Vec<usize>> = HashMap::new();
    for (i, f) in report.findings.iter().enumerate() {
        if f.rule_id != crate::dep_audit::DEP_AUDIT_RULE_ID && !ruled_out(f) {
            at_place
                .entry((f.repo.as_str(), f.path.as_str(), f.line))
                .or_default()
                .push(i);
        }
    }
    type Doubt = (String, String, String);
    let mut changes: Vec<(usize, Option<String>, Option<Doubt>)> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for members in at_place.values() {
        for &i in members {
            let f = &report.findings[i];
            if !seen.insert(i) || overlay::reviewer_edited_field(f, EditField::Fix) {
                continue;
            }
            if let Some(place) = f.captures.get(WRITTEN_FOR_CAPTURE) {
                if let Some(text) = f.fix_specific.as_deref().filter(|t| !t.trim().is_empty()) {
                    let chosen = crate::run_options::of(chosen_options, &f.repo, &f.rule_id);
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
            let Some((rule, heading)) = rule_of_heading(f, &others, corpus, chosen_options) else {
                continue;
            };
            // The text of the row that stands for that rule here, else the rule's own fix.
            let other = others
                .iter()
                .filter(|o| o.rule_id.eq_ignore_ascii_case(&rule) && has_text(o))
                .find(|o| !o.captures.contains_key(WRITTEN_FOR_CAPTURE))
                .and_then(|o| o.fix_specific.clone())
                .or_else(|| {
                    let chosen = crate::run_options::of(chosen_options, &f.repo, &rule);
                    resolve_fix_inner(&rule, corpus, &as_row_of(f), chosen, true)
                });
            let written = f.fix_specific.clone().filter(|t| !t.trim().is_empty());
            let chosen = crate::run_options::of(chosen_options, &f.repo, &f.rule_id);
            let own = written
                .clone()
                .or_else(|| resolve_fix(&f.rule_id, corpus, f, chosen));
            let (Some(own), Some(other)) = (own, other) else {
                continue;
            };
            // The fix written for the row is about its heading more than the other one is: that
            // settles it.
            if common_words(&heading, &own) > common_words(&heading, &other) {
                continue;
            }
            // A row with no text of its own keeps none: its rule's fix is the `fix` of the row,
            // which names both rules too (`resolve_fix_for_row_chosen`).
            let text = written.map(|t| {
                format!(
                    "{}\n\n{}",
                    for_the_own_rule(&own_name(f, corpus), &t),
                    for_another_rule(&rule_name(&rule, corpus), &other)
                )
            });
            changes.push((i, text, Some((rule, own, other))));
        }
    }
    for (i, text, doubt) in changes {
        let f = &mut report.findings[i];
        f.fix_specific = text;
        if let Some((rule, own, other)) = doubt {
            for (key, value) in [
                (HEADING_RULE_CAPTURE, rule),
                (OWN_FIX_CAPTURE, own),
                (OTHER_FIX_CAPTURE, other),
            ] {
                f.captures.insert(key.to_string(), value);
            }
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
    fn every_text_names_its_rule_when_there_are_several() {
        assert_eq!(
            join_fixes([("A", "Do a."), ("B", "Do b."), ("A", "Do more."), ("C", "")]),
            "Flagged as A: Do a.\n\nDo more.\n\nAlso flagged as B: Do b."
        );
        // One rule at the place: nothing to tell apart.
        assert_eq!(
            join_fixes([("A", "Do a."), ("A", "Do more.")]),
            "Do a.\n\nDo more."
        );
        assert_eq!(join_fixes([]), "");
    }

    /// The rule of the heading has no text: what another rule asks for says so.
    #[test]
    fn a_text_for_another_rule_alone_names_that_rule() {
        assert_eq!(
            join_fixes([("A", ""), ("B", "Do b.")]),
            "Also flagged as B: Do b."
        );
        assert_eq!(
            join_fixes([("A", ""), ("B", "Do b."), ("A", "Do a.")]),
            "Flagged as A: Do a.\n\nAlso flagged as B: Do b."
        );
    }

    #[test]
    fn a_text_already_printed_is_not_printed_again() {
        let both = "Flagged as A: Do a.\n\nAlso flagged as B: Do b.";
        assert_eq!(join_fixes([("A", both), ("B", "Do b.")]), both);
        assert_eq!(
            join_fixes([("B", "Do b."), ("A", both)]),
            "Flagged as B: Do b.\n\nAlso flagged as A: Do a."
        );
        assert_eq!(join_fixes([("A", "Do a."), ("B", "Do a.")]), "Do a.");
    }

    #[test]
    fn the_own_part_of_a_joined_text_is_the_rows_own() {
        let joined = own_then_others(
            "A: a rule",
            Some("Do a.\n\nThen test.".to_string()),
            vec![for_another_rule("B", "Do b.")],
        )
        .unwrap();
        assert_eq!(own_part("A: a rule", &joined), "Do a.\n\nThen test.");
        assert_eq!(own_part("A", "Do a."), "Do a.");
        let other = own_then_others("A", None, vec![for_another_rule("B", "Do b.")]).unwrap();
        assert_eq!(own_part("A", &other), "Also flagged as B: Do b.");
        assert_eq!(own_then_others("A", None, Vec::new()), None);
    }
}
