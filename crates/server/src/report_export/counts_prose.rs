//! Every sentence of the client package that carries a count, built from the counts object and
//! nothing else (single counts, design 5.6).
//!
//! A builder here takes `&ReportCounts` (and, where the wording needs it, the review state or
//! whether the project has several repositories), never a loose integer. The PDF data, the
//! workbook and the machine files print these strings as they are; the Typst template does no
//! arithmetic. The release gate rebuilds each one from its own recount of the package's files
//! with these same functions, so the gate shares the TEXT with the surfaces and nothing else: the
//! numbers it feeds in are its own.
//!
//! No em dashes, en dashes or serial commas (client text).

use super::{ReportCounts, ReviewState};

/// A count with thousands commas: `7981` is `7,981`.
pub(crate) fn n(x: usize) -> String {
    let digits = x.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The one plural rule of the client text (#1223): `one` for a count of 1, `many` for any other,
/// 0 included. Every noun, verb and pronoun that must agree with a count is chosen here.
pub(crate) fn word<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 {
        one
    } else {
        many
    }
}

/// A count and its noun: `"1 file"` or `"2,793 files"`.
pub(crate) fn noun(count: usize, one: &str, many: &str) -> String {
    format!("{} {}", n(count), word(count, one, many))
}

fn is_are(count: usize) -> &'static str {
    word(count, "is", "are")
}

fn needs_need(count: usize) -> &'static str {
    word(count, "needs", "need")
}

/// `a`, `b` and `c`: commas between, "and" before the last, no serial comma.
pub(crate) fn join_and(parts: &[String]) -> String {
    match parts.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// The sentence of the executive summary: the problems and how they divide (design 5.6). Both
/// review states state the same numbers; a draft says first that nobody has reviewed it, and a
/// reviewed report says how many source rows a reviewer ruled out.
pub(crate) fn narrative(c: &ReportCounts, state: ReviewState) -> String {
    if c.rows.total == 0 {
        return format!(
            "The inspection found no problems to review in this run.{}",
            no_problem_caveat(c)
        );
    }
    let p = &c.problems;
    let found = if p.total == 0 {
        "no problems".to_string()
    } else {
        noun(p.total, "problem", "problems")
    };
    let mut s = String::new();
    if state.is_draft() {
        s.push_str("This is a draft export: no problem in this run has had a human review. ");
    }
    s.push_str(&format!(
        "The engine analyzed {} and found {found}.",
        noun(c.other.files_scanned, "file", "files")
    ));
    if p.total > 0 {
        s.push_str(&format!(
            " {} {} for action ({} First, {} Next, {} Later), {} {} a reviewer's decision, {} {} information only and {} {} accepted risk.",
            n(p.for_action),
            is_are(p.for_action),
            n(p.first),
            n(p.next),
            n(p.later),
            n(p.needs_decision),
            needs_need(p.needs_decision),
            n(p.information_only),
            is_are(p.information_only),
            n(p.accepted),
            is_are(p.accepted),
        ));
    }
    s.push_str(&format!(
        " {} {} listed separately.",
        noun(
            c.rows.dependency,
            "dependency advisory",
            "dependency advisories"
        ),
        is_are(c.rows.dependency),
    ));
    s.push_str(&fix_headline_sentence(c));
    if !state.is_draft() && c.rows.ruled_out > 0 {
        let ruled_out = c.rows.ruled_out;
        s.push_str(&format!(
            " {} {} ruled out after review; {} listed with the reason on the {} sheet.",
            noun(ruled_out, "source row", "source rows"),
            word(ruled_out, "was", "were"),
            word(ruled_out, "it is", "each is"),
            crate::xlsx_export::vocabulary::RULED_OUT,
        ));
    }
    s.push_str(&no_problem_caveat(c));
    s
}

/// The Fixes by severity as a phrase: `1 critical, 3 high and 2 medium`. Empty when there is no
/// Fix.
pub(crate) fn fix_severity_phrase(by: &super::counts::SeverityCounts) -> String {
    let items: Vec<String> = [
        ("critical", by.critical),
        ("high", by.high),
        ("medium", by.medium),
        ("low", by.low),
    ]
    .iter()
    .filter(|(_, count)| *count > 0)
    .map(|(sev, count)| format!("{} {sev}", n(*count)))
    .collect();
    join_and(&items)
}

/// The Fixes the headline leaves out, in plain words: `1 Fix whose problems are all accepted as
/// risk or covered by a waiver or a baseline record`. Empty when there are none.
pub(crate) fn fix_not_counted_phrase(c: &ReportCounts) -> String {
    match c.fixes.accepted {
        0 => String::new(),
        n_fixes => format!(
            "{} whose problems are all accepted as risk or covered by a waiver or a baseline record",
            noun(n_fixes, "Fix", "Fixes")
        ),
    }
}

/// The sentences that state the headline in Tasks (#690; in Fixes before, #626): the Tasks by
/// severity, the Fixes they cover (those that wait for a decision included, as the Fix plan lists
/// them), what a Task is, and the Fixes that are not counted because nothing is left to do in
/// them. With nothing to do the last sentence says so on its own. Empty when there is no Fix.
pub(crate) fn fix_headline_sentence(c: &ReportCounts) -> String {
    use crate::xlsx_export::vocabulary as v;
    let by = &c.tasks.by_severity;
    let total = by.sum();
    let mut s = String::new();
    if total > 0 {
        s.push_str(&format!(
            " The work is {} ({}), covering {}. {}",
            v::tasks_count(total),
            fix_severity_phrase(by),
            noun(c.fixes.to_do, "Fix", "Fixes"),
            v::task_definition(),
        ));
    }
    let apart = fix_not_counted_phrase(c);
    if !apart.is_empty() {
        if total > 0 {
            s.push_str(&format!(" Not counted above: {apart}."));
        } else {
            s.push_str(&format!(" No Fix is left to do: {apart}."));
        }
    }
    s
}

/// The clause of the next steps (and the only one the gate looks for) that states how many
/// problems need a decision.
pub(crate) fn decision_sentence(c: &ReportCounts) -> String {
    if c.problems.total == 0 {
        return "no problems need a reviewer's decision".to_string();
    }
    // The verb follows the count, and the noun beside it when that is one: "0 of 1 problem needs".
    let (waiting, total) = (c.problems.needs_decision, c.problems.total);
    format!(
        "{} of {} {} a reviewer's decision",
        n(waiting),
        noun(total, "problem", "problems"),
        needs_need(if total == 1 { total } else { waiting }),
    )
}

/// Whether the next steps state the decision count and how many rows are ruled out so far. Only a
/// draft and an internal package do: a released client package reads as finished and states
/// neither, whatever the counts say (the release gate does not force every held row to a
/// decision). The gate asks this same function.
pub(crate) fn states_decision_count(state: ReviewState, internal: bool) -> bool {
    state.is_draft() || internal
}

/// The methodology line: the source rows reconciled once, in row words (design 5.6).
pub(crate) fn methodology_line(c: &ReportCounts, state: ReviewState) -> String {
    let (r, p) = (&c.rows, &c.problems);
    // A problem that no row of its own stands for (a place another rule's ruled-out row carries)
    // is not one of the places the problem rows are at.
    let at_rows = p.total.saturating_sub(p.beside_ruled_out);
    let mut problem_rows = format!(
        "{} at {}",
        noun(r.problem, "problem row", "problem rows"),
        noun(at_rows, "place", "places"),
    );
    if p.beside_ruled_out > 0 {
        problem_rows.push_str(&format!(
            " and {} carried by a ruled out row",
            noun(p.beside_ruled_out, "place", "places")
        ));
    }
    let parts = vec![
        problem_rows,
        noun(r.dependency, "dependency advisory", "dependency advisories"),
        noun(r.convention, "convention row", "convention rows"),
        noun(
            r.not_checked,
            "row for a rule that could not be completed",
            "rows for rules that could not be completed",
        ),
        format!("{} ruled out", n(r.ruled_out)),
    ];
    let core = format!(
        "{}: {}.",
        noun(r.total, "source row", "source rows"),
        join_and(&parts)
    );
    let review = if state.is_draft() {
        "This export has not yet had a human review."
    } else if c.review.reviewed_in_person == 0 {
        "No place was reviewed in person among those on the All problems sheet."
    } else {
        // Not "reviewed by a human reviewer": a person read only part of the places, and the
        // method text states how many.
        "A person has ruled on part of this export; the Reviewed in person column of the All \
         problems sheet shows which places."
    };
    format!("{core} {review}{}", suppressions_sentence(c))
}

/// What follows "found no problems" when rules were not checked in full; empty when a problem was
/// found or every rule was checked.
fn no_problem_caveat(c: &ReportCounts) -> String {
    let gaps = c.other.rules_with_gap;
    if gaps == 0 || c.problems.total > 0 {
        return String::new();
    }
    format!(
        " {} {} not fully checked, so there may be problems this report does not show. The {} \
         sheet names {}.",
        noun(gaps, "rule", "rules"),
        word(gaps, "was", "were"),
        crate::xlsx_export::vocabulary::NOT_CHECKED,
        word(gaps, "it", "them"),
    )
}

/// The sentence that says how many waivers and baseline entries the client's repository held and
/// that none was honoured; empty when it held none.
pub(crate) fn suppressions_sentence(c: &ReportCounts) -> String {
    let found = c.other.client_suppressions_found;
    if found == 0 {
        return String::new();
    }
    format!(
        " The inspected code held {}; this first inspection did not honour {}, so every problem {} is open.",
        noun(found, "waiver or baseline entry", "waivers and baseline entries"),
        word(found, "it", "them"),
        word(found, "it covers", "they cover"),
    )
}

/// The three steps from here, with the decision sentence in the first. Client text says
/// "inspection", never "scan", and nobody "signs" the addendum (#1107, PO 2026-12-12).
pub(crate) fn next_steps(
    c: &ReportCounts,
    multi_repo: bool,
    state: ReviewState,
    internal: bool,
) -> String {
    let (rescan_object, introduces) = if multi_repo {
        ("repos", "the codebases introduce")
    } else {
        ("repo", "the codebase introduces")
    };
    let stated = states_decision_count(state, internal);
    let mut status = if !stated {
        if c.problems.total == 0 {
            " This run produced no problems.".to_string()
        } else {
            String::new()
        }
    } else if c.problems.total == 0 {
        " This run produced no problems, so there is no fix rate to report and no problems need a reviewer's decision.".to_string()
    } else {
        format!(" {}.", decision_sentence(c))
    };
    if stated && !state.is_draft() && c.rows.ruled_out > 0 {
        status.push_str(&format!(
            " {} {} ruled out so far.",
            noun(c.rows.ruled_out, "source row", "source rows"),
            is_are(c.rows.ruled_out),
        ));
    }
    if c.tasks.by_severity.sum() == 0 && c.problems.for_action + c.problems.needs_decision == 0 {
        return format!(
            "There are three steps from here. First, the fixes: this inspection leaves no fix to \
             do.{status} Second, a retest: the reviewing engineer re-inspects the {rescan_object} \
             after a later fix and writes a short addendum showing which items are closed. Third, \
             ongoing coverage: a monthly inspection of what changed plus on-call architect \
             availability for anything new {introduces} between engagements."
        );
    }
    format!(
        "There are three steps from here. First, the fixes above get done, by the \
         client's own team, an outside contractor or the reviewing engineer.{status} Second, a \
         retest: the reviewing engineer re-inspects the {rescan_object} once the fixes are in and \
         writes a short addendum showing which items are closed. Third, ongoing coverage: a \
         monthly inspection of what changed plus on-call architect availability for anything new \
         {introduces} between engagements."
    )
}

/// The strip under the cover title: the Tasks by severity (#690: the top level of the package,
/// each Task once at its highest severity), the Fixes accepted as risk and the dependency
/// advisories. The dependency upgrades of a repository are one Task here and their advisories are
/// counted beside the Tasks.
pub(crate) fn cover_strip(c: &ReportCounts) -> String {
    let s = &c.tasks.by_severity;
    let accepted = if c.fixes.accepted > 0 {
        format!(
            " · {} with nothing left to do",
            noun(c.fixes.accepted, "Fix", "Fixes")
        )
    } else {
        String::new()
    };
    format!(
        "{}: {} critical · {} high · {} medium · {} low{accepted} · {}",
        crate::xlsx_export::vocabulary::tasks_count(s.sum()),
        n(s.critical),
        n(s.high),
        n(s.medium),
        n(s.low),
        noun(
            c.rows.dependency,
            "dependency advisory",
            "dependency advisories"
        ),
    )
}

/// The package's own counts under the Key terms diagram (#743), the same in the PDF and on the
/// Glossary sheet: "This report: 14 Tasks covering 31 Fixes. It has 412 problems in all, not
/// counting dependency advisories." The Tasks are the cover's, the Fixes are the Fixes to do (each
/// is in exactly one Task) and the problems are every problem of the package: accepted, information
/// only and needing a decision included, ruled out rows and dependency advisories not. Problems
/// that are accepted, or that sit beside a ruled out row, are in no Task, so the sentence says "in
/// all" and not that the Tasks cover them.
pub(crate) fn key_terms_diagram_line(c: &ReportCounts) -> String {
    use crate::xlsx_export::vocabulary as v;
    format!(
        "{} {} {} {}. {} {} {}, {}.",
        v::KEY_TERMS_COUNTS_LEAD,
        v::tasks_count(c.tasks.total),
        v::KEY_TERMS_COUNTS_COVERING,
        noun(c.fixes.to_do, v::H_FIX, v::H_FIXES),
        v::KEY_TERMS_COUNTS_HAS,
        noun(c.problems.total, v::problems_word(1), v::problems_word(2)),
        v::KEY_TERMS_COUNTS_IN_ALL,
        v::KEY_TERMS_COUNTS_NOT_COUNTING,
    )
}

/// The grid's note on the problems that are accepted risk; empty when there are none.
pub(crate) fn grid_accepted_line(c: &ReportCounts) -> String {
    let a = c.problems.accepted;
    if a == 0 {
        return String::new();
    }
    format!(
        "{} {} accepted risk and out of scope for this grid.",
        noun(a, "problem", "problems"),
        is_are(a),
    )
}

/// The grid's note on the problems it leaves out, by severity, so the grid closes to the cover;
/// empty when nothing is left out.
pub(crate) fn grid_left_out(c: &ReportCounts) -> String {
    let p = &c.problems;
    let part = |by: &super::counts::SeverityCounts| -> String {
        let items: Vec<String> = [
            ("critical", by.critical),
            ("high", by.high),
            ("medium", by.medium),
            ("low", by.low),
        ]
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(sev, count)| format!("{} {sev}", n(*count)))
        .collect();
        join_and(&items)
    };
    let (decide, info) = (
        part(&p.needs_decision_by_severity),
        part(&p.information_only_by_severity),
    );
    // The noun and the verb agree with the number of problems, not with the severities listed.
    let (decide_n, info_n) = (
        p.needs_decision_by_severity.sum(),
        p.information_only_by_severity.sum(),
    );
    let (decide_noun, decide_verb) = (word(decide_n, "problem", "problems"), needs_need(decide_n));
    let (info_noun, info_verb) = (word(info_n, "problem", "problems"), is_are(info_n));
    let decide_part = format!("{decide} {decide_noun} that {decide_verb} a decision first");
    let info_part = format!("{info} {info_noun} that {info_verb} information only");
    let mut out = match (decide.is_empty(), info.is_empty()) {
        (true, true) => return String::new(),
        (false, true) => format!("Not in this grid: {decide_part}."),
        (true, false) => format!("Not in this grid: {info_part}."),
        (false, false) => format!("Not in this grid: {decide_part} and {info_part}."),
    };
    out.push_str(" The cover counts all of them.");
    out
}

/// What the three things box says when it is empty. With no dependency fix First nothing is due
/// first; otherwise no code problem is, and the dependency fixes that are say so.
pub(crate) fn nothing_first_sentence(dependency_fixes_first: usize) -> String {
    match dependency_fixes_first {
        0 => "No fix is due first this run.".to_string(),
        k => format!(
            "No code problem is due first this run. {} due first; see Dependencies.",
            noun(k, "dependency fix is", "dependency fixes are")
        ),
    }
}

/// "and 3 more": the line under a list that shows only its first entries. `more` is the number of
/// entries left out and `words` what the template adds after the number.
pub(crate) fn more_line(more: usize, words: &str) -> String {
    if more == 0 {
        return String::new();
    }
    format!("and {} {words}", n(more))
}

#[cfg(test)]
mod plural_tests {
    use super::*;

    /// The one plural helper at 0, 1 and 2, and with a thousands comma (#1223).
    #[test]
    fn a_count_of_one_takes_the_singular_and_every_other_count_the_plural() {
        assert_eq!(noun(0, "file", "files"), "0 files");
        assert_eq!(noun(1, "file", "files"), "1 file");
        assert_eq!(noun(2, "file", "files"), "2 files");
        assert_eq!(noun(2_793, "file", "files"), "2,793 files");
        assert_eq!(word(0, "was", "were"), "were");
        assert_eq!(word(1, "was", "were"), "was");
        assert_eq!(word(2, "was", "were"), "were");
    }
}

#[cfg(test)]
mod grid_note_tests {
    use super::*;
    use crate::report_export::ReportCounts;

    /// The grid's note agrees in number and verb with the count, and has no comma before "and".
    #[test]
    fn the_grid_note_agrees_with_the_count() {
        let mut one = ReportCounts::default();
        one.problems.needs_decision_by_severity.low = 1;
        assert_eq!(
            grid_left_out(&one),
            "Not in this grid: 1 low problem that needs a decision first. The cover counts all of them."
        );
        let mut two = ReportCounts::default();
        two.problems.needs_decision_by_severity.low = 2;
        assert_eq!(
            grid_left_out(&two),
            "Not in this grid: 2 low problems that need a decision first. The cover counts all of them."
        );
        let mut both = ReportCounts::default();
        both.problems.needs_decision_by_severity.low = 2;
        both.problems.information_only_by_severity.medium = 1;
        let note = grid_left_out(&both);
        assert_eq!(
            note,
            "Not in this grid: 2 low problems that need a decision first and 1 medium problem that is information only. The cover counts all of them."
        );
        assert!(!note.contains(", and") && !note.contains(['\u{2014}', '\u{2013}']));
    }

    /// What the box says when it is empty: nothing is due first, or only dependency fixes are.
    #[test]
    fn the_empty_box_sentence_names_the_dependency_fixes_that_are_due_first() {
        use crate::report_export::classification::total_hours_label_of;
        assert_eq!(
            total_hours_label_of(&[], 0),
            "No fix is due first this run."
        );
        assert_eq!(
            total_hours_label_of(&[], 1),
            "No code problem is due first this run. 1 dependency fix is due first; see Dependencies."
        );
        assert_eq!(
            total_hours_label_of(&[], 2),
            "No code problem is due first this run. 2 dependency fixes are due first; see Dependencies."
        );
        for n in 0..3 {
            let s = total_hours_label_of(&[], n);
            assert!(
                !s.contains(['\u{2014}', '\u{2013}']) && !s.contains(", and"),
                "{s}"
            );
        }
    }
}

#[cfg(test)]
mod ruled_out_wording_tests {
    use super::*;
    use crate::report_export::ReportCounts;
    use crate::xlsx_export::vocabulary::RULED_OUT;

    fn counts(problems: usize, needs_decision: usize, ruled_out: usize) -> ReportCounts {
        let mut c = ReportCounts::default();
        c.rows.total = problems + ruled_out;
        c.rows.problem = problems;
        c.rows.ruled_out = ruled_out;
        c.problems.total = problems;
        c.problems.needs_decision = needs_decision;
        c.problems.for_action = problems - needs_decision;
        c
    }

    /// A released package says where the ruled out rows are kept, not that they were left out.
    #[test]
    fn the_released_narrative_says_the_ruled_out_rows_are_listed_on_their_sheet() {
        let text = narrative(&counts(5, 0, 31), ReviewState::Reviewed);
        let want = format!(
            "31 source rows were ruled out after review; each is listed with the reason on the {RULED_OUT} sheet."
        );
        assert!(text.contains(&want), "{text}");
        assert!(!text.contains("left out of this report"), "{text}");
        let one = narrative(&counts(5, 0, 1), ReviewState::Reviewed);
        assert!(
            one.contains(&format!(
                "1 source row was ruled out after review; it is listed with the reason on the {RULED_OUT} sheet."
            )),
            "{one}"
        );
    }

    /// A released package's next steps read finished: no "so far", no decision count.
    #[test]
    fn released_next_steps_have_no_so_far_and_no_decision_count() {
        // Whatever needs_decision says: a released client package never prints the count.
        for c in [counts(213, 0, 21), counts(0, 0, 4), counts(9, 3, 2)] {
            let text = next_steps(&c, false, ReviewState::Reviewed, false);
            assert!(!text.contains("so far"), "{text}");
            assert!(!text.contains("need a reviewer's decision"), "{text}");
            assert!(!text.contains("needs a reviewer's decision"), "{text}");
            assert!(text.contains("Second, a retest"), "{text}");
        }
        let none = next_steps(&counts(0, 0, 4), false, ReviewState::Reviewed, false);
        assert!(
            none.contains(" This run produced no problems. Second"),
            "a released package with no problems says so, count free: {none}"
        );
    }

    /// A draft and an internal package keep stating the count; a released client package does not.
    #[test]
    fn drafts_and_internal_packages_keep_the_decision_count() {
        let draft = next_steps(&counts(5, 0, 0), false, ReviewState::Raw, false);
        assert!(
            draft.contains("0 of 5 problems need a reviewer's decision"),
            "{draft}"
        );
        let open = next_steps(&counts(5, 2, 3), false, ReviewState::Reviewed, true);
        assert!(
            open.contains("2 of 5 problems need a reviewer's decision"),
            "{open}"
        );
        assert!(
            open.contains("3 source rows are ruled out so far."),
            "{open}"
        );
        // A released client package never states it, even with decisions open.
        let released = next_steps(&counts(5, 2, 3), false, ReviewState::Reviewed, false);
        assert!(!released.contains("reviewer's decision"), "{released}");
        assert!(!released.contains("so far"), "{released}");
        assert!(states_decision_count(ReviewState::Raw, false));
        assert!(states_decision_count(ReviewState::Reviewed, true));
        assert!(!states_decision_count(ReviewState::Reviewed, false));
    }
}
