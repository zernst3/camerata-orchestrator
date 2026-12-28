//! Places that use a way which the rule calls always wrong.
//!
//! Such a place is wrong in every app, so nothing that is decided about the accepted ways of the
//! rule speaks for it (owner's decisions of December 26 and 27, 2026):
//!
//! - its row is a fault and never a mere difference in style ([`is_at_a_wrong_way`]);
//! - it has a row whatever the standard is, also when the code is split between the ways, when the
//!   reviewer accepts one of them and when the choice is left to the client ([`stands_alone`]);
//! - the engine only counts the ways, so its own row starts at the highest severity that the rule's
//!   text names and waits for a person ([`make_wrong`]);
//! - a row that already reports the place takes the place of the engine's: a problem of the agent
//!   under another rule ([`give_way`]) or a row of a check ([`gives_way_to`]). That row stays as it is,
//!   its severity too: somebody rated the place there.
//!
//! One case has no row for each place: when the wrong way is what the app does, one row says so for
//! the whole app ([`is_reported_for_the_app`], [`row_for_the_app`]).

use super::*;

/// Whether the place of `row` uses a way that the rule calls always wrong. This is the one place that
/// decides it: the finder asks here whether a problem stays under the rule, and [`tag`] which kind a
/// row gets.
///
/// The engine's own row names its way. For any other row it is each way with a place inside the
/// row's lines or, when no way lists one, the only other way in use ([`option_of_row`]). A row whose
/// way is not known names none.
pub(crate) fn is_at_a_wrong_way(row: &Finding, c: &RuleConvention) -> bool {
    let names_wrong = |id: &str| {
        c.options
            .iter()
            .any(|o| o.option_id == id && is_wrong_way(c, o))
    };
    if let Some((option, _)) = place_capture(row) {
        return names_wrong(option);
    }
    let (lo, hi) = row_range(row);
    let path = plain_path(&row.path);
    let is_listed = c
        .options
        .iter()
        .filter(|o| is_wrong_way(c, o))
        .flat_map(|o| &o.places)
        .any(|p| plain_path(&p.path) == path && (lo..=hi).contains(&p.line));
    is_listed
        || match option_of_row(row, c) {
            (Some(option), OptionBasis::OnlyOther) => names_wrong(&option),
            _ => false,
        }
}

pub(crate) fn is_wrong_way(c: &RuleConvention, o: &OptionCensus) -> bool {
    crate::choice_rules::is_fault(&c.rule_id, &o.option_id, o.violates)
}

/// Whether one row already says for the whole app that it takes the wrong way `o`: most of the
/// places use it, or it was the standard of the inspection. Every row under the rule then carries
/// `o` as the way it was judged by, so this holds after a reviewer's ruling too.
fn is_reported_for_the_app(c: &RuleConvention, rows: &[Finding], o: &OptionCensus) -> bool {
    let id = Some(o.option_id.as_str());
    o.violates
        && (c.observed_option_id.as_deref() == id
            || c.standard.option_id.as_deref() == id
            || rows.iter().any(|r| {
                r.repo == c.repo
                    && same_rule(&r.rule_id, &c.rule_id)
                    && !is_engine_departure(r)
                    && r.evaluated_option_id.as_deref() == id
            }))
}

/// Whether the places of `o` have rows of their own although the standard does not ask for them:
/// the way is always wrong. A rule that only notes which way the app does it reports nothing.
pub(super) fn stands_alone(c: &RuleConvention, rows: &[Finding], o: &OptionCensus) -> bool {
    !c.note_only && is_wrong_way(c, o) && !is_reported_for_the_app(c, rows, o)
}

/// Whether the finder's `row` says that its place uses the wrong way `o`. A fault that the rule's
/// text names is about the fault, so it says that only of a place the agent listed.
pub(super) fn tells_of(c: &RuleConvention, row: &Finding, o: &OptionCensus) -> bool {
    let (option, basis) = option_for_standard(row, c, &c.standard);
    option.as_deref() == Some(o.option_id.as_str())
        && (basis == OptionBasis::Listed || !is_named_fault_of(row, &c.rule_id))
}

/// Whether `row` already reports the place `p` of the wrong way `o`: a finder's problem cited to the
/// rule that covers the line, or a row of a check under the rule on the same line. A problem under
/// another rule that is about another way of this one says something else.
pub(super) fn reports_place(
    c: &RuleConvention,
    o: &OptionCensus,
    p: &CensusPlace,
    row: &Finding,
) -> bool {
    if row.repo != c.repo
        || plain_path(&row.path) != plain_path(&p.path)
        || is_engine_departure(row)
        || is_info_kind(row)
        || crate::engine_discard::is_discarded(row)
    {
        return false;
    }
    let is_own = same_rule(&row.rule_id, &c.rule_id);
    if !is_finder_row(row) {
        return is_own && row.line == p.line;
    }
    let (lo, hi) = row_range(row);
    (lo..=hi).contains(&p.line) && cites_rule(row, &c.rule_id) && (is_own || tells_of(c, row, o))
}

/// Whether a row that is not the engine's reports a place of a wrong way. Beside it nobody may say
/// that the rule has no departure.
pub(super) fn is_reported_at_a_place(c: &RuleConvention, rows: &[Finding]) -> bool {
    c.options
        .iter()
        .filter(|o| !c.note_only && is_wrong_way(c, o))
        .any(|o| (o.places.iter()).any(|p| rows.iter().any(|row| reports_place(c, o, p, row))))
}

/// Name the rule on the problems that already report a place of a wrong way under another rule, so the
/// place has one row and not two: the engine's own row gives way. The problem keeps its severity and
/// the rule that it is filed under. The agent looked at the place and rated it by the rules' texts,
/// this one among them, and the engine only knows the highest severity that the text can mean.
///
/// Runs once, at the scan, before [`departure_rows`]: a ruling of the reviewer changes no row that
/// somebody else wrote.
pub(crate) fn give_way(rows: &mut [Finding], c: &RuleConvention) {
    let ways: Vec<&OptionCensus> = c
        .options
        .iter()
        .filter(|o| {
            is_wrong_way(c, o)
                && (option_status(c, &c.standard, &o.option_id) == PlaceStatus::Departs
                    || stands_alone(c, rows, o))
        })
        .collect();
    for row in rows.iter_mut() {
        let is_about = is_finder_row(row)
            && row.repo == c.repo
            && cites_rule(row, &c.rule_id)
            && !same_rule(&row.rule_id, &c.rule_id)
            && !crate::engine_discard::is_discarded(row)
            && ways.iter().any(|o| tells_of(c, row, o));
        if is_about && !row.also_matches.iter().any(|r| same_rule(r, &c.rule_id)) {
            row.also_matches.push(c.rule_id.clone());
        }
    }
}

/// `f` under the rule it would stand under if the agent had not said that a rule names its very fault.
///
/// A problem that is cited to several rules and has no note comes from an inspection that was saved
/// before there was one. Nobody knows whether it stands where it does only by the statement, so it is
/// taken as if: it is filed under another of its rules. Then the row for the whole app stays, which can
/// be a row too many and never one too few. The next full inspection writes the note.
fn without_the_statement(f: &Finding) -> Finding {
    let mut f = f.clone();
    let cited = f.captures.get(FINDER_RULES_CAPTURE);
    let mut cited = cited.into_iter().flat_map(|c| c.split(',')).map(str::trim);
    let note = f.captures.get(FINDER_RULE_BY_ITSELF_CAPTURE);
    let by_itself = note
        .map(String::as_str)
        .or_else(|| cited.find(|r| !r.is_empty() && !same_rule(r, &f.rule_id)));
    let Some(rule) = by_itself.filter(|r| !same_rule(r, &f.rule_id)) else {
        return f;
    };
    f.rule_id = rule.to_string();
    f.captures.remove(FINDER_NAMED_FAULT_CAPTURE);
    f
}

/// The engine's `row` that speaks for the whole app because most of the code takes a wrong way, or
/// `None` when the problems of the agent say it already.
///
/// It goes only when the problems say it as they are filed in the report, and would say it without the
/// agent's statement that a rule names their fault too: a problem that only stands under a rule by the
/// statement speaks there for its own places, and one that stands elsewhere by it speaks for nothing
/// here. Else a rule that most of the code breaks has no row.
pub(crate) fn row_for_the_app(
    row: Finding,
    c: &RuleConvention,
    rows: &[Finding],
) -> Option<Finding> {
    let is_of_the_rule = |f: &&Finding| is_finder_row(f) && cites_rule(f, &c.rule_id);
    let by_themselves: Vec<Finding> = rows
        .iter()
        .filter(is_of_the_rule)
        .map(without_the_statement)
        .collect();
    row_beside(row.clone(), c, &by_themselves).or_else(|| row_beside(row, c, rows))
}

/// [`row_for_the_app`] beside `rows` as they are. A problem that is filed under the rule says it, when it
/// is about this way: it tells of it or covers a place of it. One about another way of the rule says
/// something else. The ones under other rules do only when they report every place of the way. In all
/// other cases the row stays and names a place that none of them reports.
fn row_beside(mut row: Finding, c: &RuleConvention, rows: &[Finding]) -> Option<Finding> {
    let citing: Vec<&Finding> = rows
        .iter()
        .filter(|r| {
            is_finder_row(r)
                && r.repo == c.repo
                && cites_rule(r, &c.rule_id)
                && !crate::engine_discard::is_discarded(r)
        })
        .collect();
    if citing.is_empty() {
        return Some(row);
    }
    if c.note_only {
        return None;
    }
    let mut own = citing.iter().filter(|r| same_rule(&r.rule_id, &c.rule_id));
    let way = (c.options.iter()).find(|o| row.evaluated_option_id.as_ref() == Some(&o.option_id));
    let Some(o) = way else {
        return own.next().is_none().then_some(row);
    };
    let is_about_it =
        |r: &Finding| tells_of(c, r, o) || o.places.iter().any(|p| reports_place(c, o, p, r));
    if own.any(|r| is_about_it(r)) {
        return None;
    }
    let is_told = |p: &CensusPlace| citing.iter().any(|r| reports_place(c, o, p, r));
    // A problem beyond the list tells of a counted place that isn't listed, never of a listed one.
    let told_beyond_the_list: HashSet<(&str, usize)> = citing
        .iter()
        .filter(|r| tells_of(c, r, o) && !o.places.iter().any(|p| reports_place(c, o, p, r)))
        .map(|r| (plain_path(&r.path), r.line))
        .collect();
    let places_known = o.places.len() + told_beyond_the_list.len();
    if o.places.iter().all(is_told) && o.count.unwrap_or(o.places.len()) <= places_known {
        return None;
    }
    if let Some(p) = o.places.iter().find(|p| p.checked && !is_told(p)) {
        row.path.clone_from(&p.path);
        row.line = p.line;
        row.snippet = format!("{}:{}", p.path, p.line);
        row.located = true;
    }
    Some(row)
}

/// Whether `f` is the engine's own row about a place that is always wrong.
pub(crate) fn is_wrong_way_row(f: &Finding) -> bool {
    is_engine_departure(f) && f.kind == Some(FindingKind::Defect)
}

/// Whether one of the two rows is the engine's held row at a place of a wrong way and the other one
/// an asserted row of the same rule on the same line. The engine asks there only because nobody
/// looked at the place, so the two are one fault, as severe as the asserted row says. A fault that the
/// rule's text names stays a row of its own.
pub(crate) fn gives_way_to(a: &Finding, b: &Finding) -> bool {
    let yields = |note: &Finding, other: &Finding| {
        is_wrong_way_row(note)
            && crate::ai_audit::is_held_row(note)
            && !is_engine_departure(other)
            && !crate::ai_audit::is_held_row(other)
            && !is_info_kind(other)
            && !is_named_fault_of(other, &note.rule_id)
    };
    a.repo == b.repo
        && a.path == b.path
        && a.line == b.line
        && same_rule(&a.rule_id, &b.rule_id)
        && (yields(a, b) || yields(b, a))
}

/// Why the engine's own row at a place of a way that is always wrong waits for a person.
const WRONG_WAY_HELD: &str =
    "The inspection found this place by the way it uses. That way is always \
    wrong, but how serious it is here was not looked at, so the problem starts at the highest \
    severity that the rule names. Check whether that severity fits this place.";

/// What a row says after it has named the wrong way.
const WRONG_EVERYWHERE: &str = "That is a fault in every app, whatever the rest of the code does.";

/// Turn the engine's own row into one about a place that is always wrong, when it is: it says what
/// is wrong and not how the rest of the code does it, it is a fault, and it starts at the highest
/// severity that the rule's text names and waits for a person. The engine only counts the ways. It
/// doesn't know which case of the text a place is, and in doubt a severity is rather too high than
/// too low (owner's decision of December 27, 2026). A rule that names no severity, and a report from
/// before the record held one, leave the row low.
pub(crate) fn make_wrong(f: &mut Finding, c: &RuleConvention) {
    if !is_at_a_wrong_way(f, c) {
        return;
    }
    f.kind = Some(FindingKind::Defect);
    f.detail = match place_capture(f) {
        // The snippet of a row about several places says how many there are and which way they use.
        Some((_, Some(_))) => format!("{} {WRONG_EVERYWHERE}", f.snippet),
        Some((option, None)) => {
            format!(
                "This place uses \"{}\". {WRONG_EVERYWHERE}",
                label_of(c, option)
            )
        }
        None => return,
    };
    if c.counted_earlier {
        say_the_rest_was_counted_earlier(f);
    }
    let Some(severity) = &c.wrong_way_severity else {
        return;
    };
    f.severity.clone_from(severity);
    f.needs_review = true;
    f.captures.insert(
        FINDER_UNSURE_WHY_CAPTURE.to_string(),
        WRONG_WAY_HELD.to_string(),
    );
}

#[cfg(test)]
mod tests;
