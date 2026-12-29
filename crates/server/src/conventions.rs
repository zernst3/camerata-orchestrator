//! The convention model for rules with options (design 2026-11-20, sections 3 to 5 and 9).
//!
//! One [`RuleConvention`] record holds the facts of a (repo, rule with options): the options, the
//! places the scan recorded for each, and what the finder's directive was. One pure resolver turns
//! those facts plus the reviewer's rulings into rows and labels. The scan runs it with no rulings;
//! the overlay runs it again only for a rule that has a ruling, so an inspection nobody ruled on is
//! unchanged. Nothing here reads a file, calls a model or touches a store.
//!
//! Words used everywhere: place, option, observed convention, standard, proposal, departure, open
//! question.

use std::collections::{BTreeMap, HashSet};

use camerata_api_types::audit::{
    CensusPlace, ConventionObservedKind, DeviationKind, FinderRowRef, FindingKind,
    NoConventionKind, ObservedOptionUsage, OptionBasis, OptionCensus, PlaceStatus, Proposal,
    ProposalBasis, RuleConvention, StandardSource, StandardState,
};
use camerata_api_types::decisions::{StandardChoice, StandardRuling};

use crate::ai_audit::agent_finder::reply::{
    FINDER_END_LINE_CAPTURE, FINDER_NAMED_FAULT_CAPTURE, FINDER_PROBLEM_CAPTURE,
    FINDER_RULES_CAPTURE, FINDER_RULE_BY_ITSELF_CAPTURE, FINDER_START_LINE_CAPTURE,
    FINDER_UNSURE_WHY_CAPTURE,
};
use crate::onboard::Finding;

mod wrong_ways;
pub(crate) use wrong_ways::{
    give_way, gives_way_to, is_at_a_wrong_way, is_wrong_way, is_wrong_way_row, make_wrong,
    row_for_the_app,
};

/// The capture an engine departure row carries: the option id of the place it stands for. A
/// remainder row (places that were counted but not listed) carries `option~K`. A bookkeeping key
/// (`ai_audit::BOOKKEEPING_CAPTURE_KEYS`) and an overlay key
/// (`report_export::overlay::OVERLAY_CAPTURE_KEYS`).
pub const CONVENTION_PLACE_CAPTURE: &str = "convention-place";

/// What [`resolve`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResolveOutcome {
    /// Engine rows removed (departure rows and information rows that no longer hold).
    pub removed: usize,
    /// Rows added.
    pub added: usize,
    /// Whether anything about the rows changed (a row added or removed, a kind rewritten).
    pub changed: bool,
}

fn same_rule(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn plain_path(p: &str) -> &str {
    p.trim_start_matches("./")
}

/// A row an agent wrote (the finder's own problem or a place of one).
pub fn is_finder_row(f: &Finding) -> bool {
    f.captures.contains_key(FINDER_PROBLEM_CAPTURE)
}

/// Whether the finder row names `rule` among the rules it was cited to, or is keyed to it.
pub fn cites_rule(f: &Finding, rule: &str) -> bool {
    same_rule(&f.rule_id, rule)
        || f.captures
            .get(FINDER_RULES_CAPTURE)
            .is_some_and(|c| c.split(',').any(|r| same_rule(r.trim(), rule)))
}

/// The lines a finder row covers: its line to its end line. A row that was moved down to its quote
/// inside the lines the model named still covers all of them.
pub(crate) fn row_range(f: &Finding) -> (usize, usize) {
    let end = f
        .captures
        .get(FINDER_END_LINE_CAPTURE)
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(f.line)
        .max(f.line);
    let start = f
        .captures
        .get(FINDER_START_LINE_CAPTURE)
        .and_then(|v| v.parse::<usize>().ok())
        .map_or(f.line, |line| line.min(f.line));
    (start, end)
}

/// The place a convention-place capture stands for: the option and, for a remainder row, the
/// number of places it stands for.
pub(crate) fn place_capture(f: &Finding) -> Option<(&str, Option<usize>)> {
    let v = f.captures.get(CONVENTION_PLACE_CAPTURE)?;
    match v.split_once('~') {
        Some((option, k)) => Some((option, k.parse().ok())),
        None => Some((v.as_str(), None)),
    }
}

/// How many places a departure row stands for: one, or what a remainder row says.
pub(crate) fn stands_for(f: &Finding) -> usize {
    place_capture(f).and_then(|(_, k)| k).unwrap_or(1)
}

/// Which option a finder row's place follows, worked out and never stored as a guess:
/// 1. `Listed`: a recorded place of an option has the same path and its line inside the row's
///    line range.
/// 2. `OnlyOther`: no match, and exactly one option other than the judged one has a count above
///    zero. A place that breaks the judged option must follow that one.
/// 3. `Unknown`: neither.
pub fn option_of_row(row: &Finding, c: &RuleConvention) -> (Option<String>, OptionBasis) {
    let (lo, hi) = row_range(row);
    let path = plain_path(&row.path);
    for o in &c.options {
        if o.places
            .iter()
            .any(|p| plain_path(&p.path) == path && p.line >= lo && p.line <= hi)
        {
            return (Some(o.option_id.clone()), OptionBasis::Listed);
        }
    }
    if let Some(judged) = &c.judged_option_id {
        let others: Vec<&OptionCensus> = c
            .options
            .iter()
            .filter(|o| &o.option_id != judged && o.count.unwrap_or(0) > 0)
            .collect();
        if let [only] = others.as_slice() {
            return (Some(only.option_id.clone()), OptionBasis::OnlyOther);
        }
    }
    (None, OptionBasis::Unknown)
}

/// Whether a recorded place of `option` conforms to the standard, departs from it, or follows
/// the rule's default while the standard is only observed and differs from it (A2). Under a rule
/// that only notes which way the app does it, no place ever departs: this is the one place that
/// decides it, and every departure the engine makes asks here.
pub fn option_status(c: &RuleConvention, s: &StandardState, option: &str) -> PlaceStatus {
    option_status_of(s, c.default_option_id.as_deref(), c.note_only, option)
}

/// Whether a finder row citing the rule departs from the standard. A row whose option is not
/// known is never a departure unless the standard IS the judged option (then it broke it by
/// definition): it is the finder's own problem.
pub fn finder_status(c: &RuleConvention, s: &StandardState, option: Option<&str>) -> PlaceStatus {
    let Some(standard) = &s.option_id else {
        return PlaceStatus::NoStandard;
    };
    if !c.note_only && c.judged_option_id.as_deref() == Some(standard.as_str()) {
        return PlaceStatus::Departs;
    }
    match option {
        Some(o) => option_status(c, s, o),
        None => PlaceStatus::NoStandard,
    }
}

/// The first option with a recorded place inside the row's line range that departs from the
/// standard, when there is a standard.
fn departing_listed_option<'a>(
    c: &'a RuleConvention,
    s: &StandardState,
    row: &Finding,
) -> Option<&'a OptionCensus> {
    s.option_id.as_ref()?;
    let (lo, hi) = row_range(row);
    let path = plain_path(&row.path);
    c.options.iter().find(|o| {
        option_status(c, s, &o.option_id) == PlaceStatus::Departs
            && o.places.iter().any(|p| {
                plain_path(&p.path) == path
                    && (lo..=hi).contains(&p.line)
                    && right_way_at(c, s, o, p).is_none()
            })
    })
}

/// The option a finder row stands for, judged for the standard in force: the option of
/// [`option_of_row`], except that a row whose range holds places of several options is labeled
/// with the one that departs, never with the standard itself. A place that is listed under a right
/// way as well ([`right_way_at`]) is a place of that one.
pub fn option_for_standard(
    row: &Finding,
    c: &RuleConvention,
    s: &StandardState,
) -> (Option<String>, OptionBasis) {
    let (option, basis) = option_of_row(row, c);
    if let Some(dep) = departing_listed_option(c, s, row) {
        if option.as_deref() != Some(dep.option_id.as_str()) {
            return (Some(dep.option_id.clone()), OptionBasis::Listed);
        }
        return (option, basis);
    }
    let (lo, hi) = row_range(row);
    let right = c
        .options
        .iter()
        .find(|o| option.as_deref() == Some(o.option_id.as_str()))
        .and_then(|o| {
            o.places
                .iter()
                .filter(|p| {
                    plain_path(&p.path) == plain_path(&row.path) && (lo..=hi).contains(&p.line)
                })
                .find_map(|p| right_way_at(c, s, o, p))
        });
    match right {
        Some(o) => (Some(o.option_id.clone()), OptionBasis::Listed),
        None => (option, basis),
    }
}

/// Whether a finder row citing the rule departs from the standard, judged from the row itself.
/// A row whose line range holds recorded places of more than one option cannot be said to follow
/// the standard just because one of them does: when any of those options departs, the row is a
/// departure, so the departing place inside it is never taken as covered by a conforming row.
pub fn row_status(c: &RuleConvention, s: &StandardState, row: &Finding) -> PlaceStatus {
    if departing_listed_option(c, s, row).is_some() {
        return PlaceStatus::Departs;
    }
    let (option, basis) = option_for_standard(row, c, s);
    if is_named_fault_of(row, &c.rule_id) {
        // The fault is what the rule's text names, not the way: only a listed place says anything
        // about the way.
        return match option.filter(|_| basis == OptionBasis::Listed) {
            Some(o) => option_status(c, s, &o),
            None => PlaceStatus::NoStandard,
        };
    }
    finder_status(c, s, option.as_deref())
}

/// Whether the row reports a fault that the text of `rule` names itself, and stays under it for
/// that reason ([`FINDER_NAMED_FAULT_CAPTURE`]).
pub(crate) fn is_named_fault_of(row: &Finding, rule: &str) -> bool {
    row.captures
        .get(FINDER_NAMED_FAULT_CAPTURE)
        .is_some_and(|r| same_rule(r, rule))
}

/// Whether the row holds a problem that the finder wrote: its own row, or the row of a check that is
/// one with a fault the rule's text names. The engine's own row about a way is none.
pub(crate) fn is_the_finders_problem(row: &Finding) -> bool {
    !is_engine_departure(row) && (is_finder_row(row) || is_named_fault_of(row, &row.rule_id))
}

fn label_of<'a>(c: &'a RuleConvention, option: &'a str) -> &'a str {
    c.options
        .iter()
        .find(|o| o.option_id == option)
        .map_or(option, |o| o.label.as_str())
}

/// The standard's option, when it is a real option that does not describe the rule's own defect.
pub(crate) fn usable_standard(c: &RuleConvention) -> Option<&OptionCensus> {
    let id = c.standard.option_id.as_deref()?;
    c.options
        .iter()
        .find(|o| o.option_id == id)
        .filter(|o| !o.violates)
}

pub(crate) fn standard_sentence(label: &str, source: StandardSource) -> String {
    match source {
        StandardSource::Reviewer => format!("The convention set by the reviewer is \"{label}\"."),
        StandardSource::RuleDefault => format!("The rule's default is \"{label}\"."),
        StandardSource::EarlierChoice => {
            format!("The option your project chose earlier is \"{label}\".")
        }
        StandardSource::MostCommon => format!("Most places follow \"{label}\"."),
        _ => format!("Most of the code follows \"{label}\"."),
    }
}

/// When the counts of `c` were made, for a record that holds counts of an earlier inspection.
fn when_counted(c: &RuleConvention) -> Option<&'static str> {
    c.counted_earlier.then_some(if c.read_again_only {
        "in an earlier rescan"
    } else {
        "in the earlier inspection"
    })
}

/// Whether two thirds of the places follow the way `label` even when every place that was counted
/// and is not listed does it another way: a listed place is in a file that is there as it was
/// read. The count itself can be too high, but what most of the code does is known.
fn most_places_are_seen_to_follow(c: &RuleConvention, label: &str) -> bool {
    let Some(assessed) = c.assessed_places else {
        return false;
    };
    let Some(way) = c.options.iter().find(|o| o.label == label) else {
        return false;
    };
    let seen = way.places.iter().filter(|p| p.checked).count();
    let of_other_ways: usize = c
        .options
        .iter()
        .filter(|o| o.option_id != way.option_id)
        .map(|o| o.count.unwrap_or(0).max(o.places.len()))
        .sum();
    // Places of a way that nobody named are in the total alone.
    let others = of_other_ways.max(assessed.saturating_sub(way.count.unwrap_or(0)));
    seen > 0 && seen * 3 >= (seen + others) * 2
}

/// [`standard_sentence`] of the way `label` as far as the counts of `c` go: a way seen in the code
/// is said of the code that was counted, and of the time it was counted.
pub(crate) fn way_sentence(c: &RuleConvention, label: &str) -> String {
    let (who, follow) = match c.standard.source {
        StandardSource::Observed | StandardSource::None => ("Most of the code", "follows"),
        StandardSource::MostCommon => ("Most places", "follow"),
        set => return standard_sentence(label, set),
    };
    let who = match (c.read_again_only, follow) {
        (false, _) => who.to_string(),
        (true, "follow") => format!("{who} in the code read again"),
        (true, _) => format!("{who} read again"),
    };
    match when_counted(c).filter(|_| !most_places_are_seen_to_follow(c, label)) {
        Some(when) => format!("{who} followed \"{label}\" {when}."),
        None => format!("{who} {follow} \"{label}\"."),
    }
}

/// Every sentence a row can have about the way `label` as the one seen in the code.
pub(crate) fn way_sentences(label: &str) -> Vec<String> {
    let mut all = Vec::new();
    for source in [StandardSource::Observed, StandardSource::MostCommon] {
        for (read_again_only, counted_earlier) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let c = RuleConvention {
                read_again_only,
                counted_earlier,
                standard: StandardState {
                    source,
                    ..StandardState::default()
                },
                ..RuleConvention::default()
            };
            all.push(way_sentence(&c, label));
        }
    }
    all
}

/// The departure row of one place: the place's own path, line and line of code. A scan row and an
/// overlay row for one place have the same rule id and snippet, hence the same site key.
pub fn departure_row(
    repo: &str,
    rule_id: &str,
    place: &CensusPlace,
    option_id: &str,
    option_label: &str,
    standard: &str,
) -> Finding {
    let mut f = Finding {
        repo: repo.to_string(),
        path: plain_path(&place.path).to_string(),
        line: place.line,
        rule_id: rule_id.to_string(),
        severity: "low".to_string(),
        snippet: place.text.trim().to_string(),
        detail: format!("This place uses \"{option_label}\". {standard}"),
        located: true,
        ..Finding::default()
    };
    f.captures
        .insert(CONVENTION_PLACE_CAPTURE.to_string(), option_id.to_string());
    crate::onboard::redact::redact_finding(&mut f);
    f
}

/// A departure row made at the place of a finder row that departs but is keyed to another rule.
fn departure_row_at_finder(
    c: &RuleConvention,
    row: &Finding,
    option: Option<&str>,
    standard_label: &str,
) -> Finding {
    let detail = match option {
        Some(o) => format!(
            "This place uses \"{}\". {}",
            label_of(c, o),
            way_sentence(c, standard_label)
        ),
        None => format!(
            "This place does not follow \"{standard_label}\". {}",
            way_sentence(c, standard_label)
        ),
    };
    let mut f = Finding {
        repo: c.repo.clone(),
        path: row.path.clone(),
        line: row.line,
        rule_id: c.rule_id.clone(),
        severity: "low".to_string(),
        snippet: row.snippet.clone(),
        detail,
        located: row.located,
        ..Finding::default()
    };
    f.captures.insert(
        CONVENTION_PLACE_CAPTURE.to_string(),
        option.unwrap_or_default().to_string(),
    );
    f
}

const NOT_RECORDED_WHERE: &str = "This inspection did not record where.";

/// `f`, a row of counted places that are not listed, says whose count it is. A rescan cannot look
/// for such places: nobody knows where they are. The snippet stays, since a decision hangs on it.
pub(crate) fn say_the_rest_was_counted_earlier(f: &mut Finding) {
    for (now, then) in [
        ("1 more place follows \"", "1 more place followed \""),
        (" more places follow \"", " more places followed \""),
    ] {
        f.detail = f.detail.replacen(now, then, 1);
    }
    f.detail = f.detail.replacen(
        &format!(". {NOT_RECORDED_WHERE}"),
        " in the earlier inspection. This rescan did not look for them.",
        1,
    );
}

/// The one row with no location for places that were counted but not listed.
fn remainder_row(
    c: &RuleConvention,
    option: &OptionCensus,
    k: usize,
    standard_label: &str,
) -> Finding {
    let places = if k == 1 { "place" } else { "places" };
    let verb = if k == 1 { "follows" } else { "follow" };
    let mut f = Finding {
        repo: c.repo.clone(),
        path: String::new(),
        line: 0,
        rule_id: c.rule_id.clone(),
        severity: "low".to_string(),
        snippet: format!(
            "{k} more {places} {verb} \"{}\". {NOT_RECORDED_WHERE}",
            option.label
        ),
        detail: format!(
            "{k} more {places} {verb} \"{}\". {NOT_RECORDED_WHERE} {}",
            option.label,
            way_sentence(c, standard_label)
        ),
        located: false,
        ..Finding::default()
    };
    if c.counted_earlier {
        say_the_rest_was_counted_earlier(&mut f);
    }
    f.captures.insert(
        CONVENTION_PLACE_CAPTURE.to_string(),
        format!("{}~{k}", option.option_id),
    );
    f
}

/// The snippet of the problem needing a decision for a listed place that could not be checked.
/// It names the rule, the option and the line, so the row's key (which is made from the snippet)
/// belongs to that place and option: a decision on it never moves to another place after the
/// reviewer rules again.
fn held_place_snippet(rule: &str, option_label: &str, line: usize) -> String {
    format!("This listed place could not be checked for {rule} (option \"{option_label}\", line {line}).")
}

/// The problem needing a decision for a listed place that could not be checked against the file.
/// An empty `title` names the rule by its id alone.
pub fn held_place_row(
    repo: &str,
    rule: &str,
    title: &str,
    option_label: &str,
    place: &CensusPlace,
) -> Finding {
    let rule_name = if title.is_empty() {
        rule.to_string()
    } else {
        format!("{title} ({rule})")
    };
    let mut row = Finding {
        repo: repo.to_string(),
        path: plain_path(&place.path).to_string(),
        line: place.line,
        rule_id: crate::ai_audit::OPEN_QUESTION_RULE.to_string(),
        severity: "low".to_string(),
        snippet: held_place_snippet(rule, option_label, place.line),
        detail: format!(
            "A place could not be checked{}A reviewer listed this place as using \"{option_label}\" for {rule_name}, but it could not be found in the file. It needs a decision.",
            crate::ai_audit::HEADLINE_SEP,
        ),
        needs_review: true,
        located: false,
        ..Finding::default()
    };
    crate::onboard::redact::redact_finding(&mut row);
    row
}

/// Whether `rows` already hold the question for this unchecked place of `rule` and `option`.
/// The snippet names the rule exactly, so `X-1` never matches `X-10`.
fn has_held_place_row(
    rows: &[Finding],
    repo: &str,
    rule: &str,
    option_label: &str,
    place: &CensusPlace,
) -> bool {
    let snippet = held_place_snippet(rule, option_label, place.line);
    rows.iter().any(|r| {
        r.repo == repo
            && r.rule_id == crate::ai_audit::OPEN_QUESTION_RULE
            && r.snippet == snippet
            && plain_path(&r.path) == plain_path(&place.path)
            && r.line == place.line
    })
}

/// A held question for every listed place that could not be checked and whose option departs from
/// the standard of `c` or is always wrong, unless `rows` already hold it. A place that cannot be
/// checked has no code to show, so it cannot be a departure row: it is a question for the reviewer,
/// and it is made from the standard in force (not only at scan time), so a place that only departs
/// once the reviewer rules on the rule is never left out (no open violations). `title` is the
/// rule's title, or empty.
pub fn held_place_rows(
    c: &RuleConvention,
    rows: &[Finding],
    title: &str,
) -> Vec<(String, Finding)> {
    let mut out = Vec::new();
    for o in &c.options {
        if option_status(c, &c.standard, &o.option_id) != PlaceStatus::Departs
            && !wrong_ways::stands_alone(c, rows, o)
        {
            continue;
        }
        for p in o.places.iter().filter(|p| !p.checked) {
            let made: Vec<Finding> = out
                .iter()
                .map(|(_, f): &(String, Finding)| f.clone())
                .collect();
            if has_held_place_row(rows, &c.repo, &c.rule_id, &o.label, p)
                || has_held_place_row(&made, &c.repo, &c.rule_id, &o.label, p)
            {
                continue;
            }
            out.push((
                o.label.clone(),
                held_place_row(&c.repo, &c.rule_id, title, &o.label, p),
            ));
        }
    }
    out
}

/// The rows an engine check found under a rule that the no-convention filter set aside at scan
/// time (a rule with no convention emits no per-site problems), brought back once the reviewer has
/// set a standard: nothing the engine found stays out of sight (no open violations). A set-aside
/// row at a place a recorded place or a departing finder row already covers needs nothing. For
/// any other, a departure when the standard is the option the finder was judged against (the row
/// broke it by definition), else a held question: which option the place follows is not known.
/// Errs toward duplicates. A rule that only notes sets no standard to break, and nothing is set
/// aside under it (`crate::note_only`).
pub fn set_aside_rows(c: &RuleConvention, rows: &[Finding], discarded: &[Finding]) -> Vec<Finding> {
    if c.note_only {
        return Vec::new();
    }
    let Some(standard) = usable_standard(c) else {
        return Vec::new();
    };
    let departs_judged = c.judged_option_id.as_deref() == Some(standard.option_id.as_str());
    let mut out: Vec<Finding> = Vec::new();
    for d in discarded {
        if d.repo != c.repo
            || crate::engine_discard::reason_of(d) != Some(crate::engine_discard::NO_CONVENTION)
            || !same_rule(crate::rule_fit::unmarked_rule_id(&d.rule_id), &c.rule_id)
        {
            continue;
        }
        let path = plain_path(&d.path);
        let listed = c.options.iter().any(|o| {
            o.places
                .iter()
                .any(|p| plain_path(&p.path) == path && p.line == d.line)
        });
        let by_finder = rows.iter().any(|r| {
            is_finder_row(r)
                && r.repo == c.repo
                && cites_rule(r, &c.rule_id)
                && plain_path(&r.path) == path
                && row_range(r).0 <= d.line
                && d.line <= row_range(r).1
                && row_status(c, &c.standard, r) == PlaceStatus::Departs
        });
        if listed || by_finder {
            continue;
        }
        let row = if departs_judged {
            let mut f = departure_row_at_finder(c, d, None, &standard.label);
            f.captures
                .insert(CONVENTION_PLACE_CAPTURE.to_string(), String::new());
            f
        } else {
            let mut f = Finding {
                repo: c.repo.clone(),
                path: path.to_string(),
                line: d.line,
                rule_id: crate::ai_audit::OPEN_QUESTION_RULE.to_string(),
                severity: "low".to_string(),
                snippet: format!(
                    "An automatic check found a problem at this place ({}, line {}). It was held for review because the rule had no convention yet.",
                    c.rule_id, d.line
                ),
                detail: format!(
                    "An automatic check found a problem at this place{}It was held for review because {} had no convention yet. The convention is now \"{}\", and this place was not counted, so it needs a decision.",
                    crate::ai_audit::HEADLINE_SEP,
                    c.rule_id,
                    standard.label
                ),
                needs_review: true,
                located: false,
                ..Finding::default()
            };
            crate::onboard::redact::redact_finding(&mut f);
            f
        };
        let dup = out.iter().chain(rows).any(|r| {
            (&r.repo, &r.path, r.line, &r.snippet, &r.rule_id)
                == (&row.repo, &row.path, row.line, &row.snippet, &row.rule_id)
        });
        if !dup {
            out.push(row);
        }
    }
    out
}

/// Whether `f` is one of the convention engine's own departure rows.
pub(crate) fn is_engine_departure(f: &Finding) -> bool {
    f.captures.contains_key(CONVENTION_PLACE_CAPTURE)
}

pub(crate) fn is_info_kind(f: &Finding) -> bool {
    matches!(
        f.kind,
        Some(FindingKind::ConventionObserved(_) | FindingKind::NoConvention(_))
    )
}

/// Whether nobody stands behind the standard: it is the rule's own default, or, for a rule that has
/// none, the way with the most places. Either is the standard only because no way holds two thirds
/// of the places and no person chose one.
pub(crate) fn nobody_chose(s: &StandardState) -> bool {
    matches!(
        s.source,
        StandardSource::RuleDefault | StandardSource::MostCommon
    )
}

/// Whether the engine's departure row `f` says no more than that its place uses another way than
/// a standard that [`nobody_chose`], a way that the rule accepts. Most of the code does not follow
/// that standard either, so under a rule that describes a choice such a place is right.
/// The caller knows whether the rule describes one. A way that is always wrong, or that has a
/// limit, is no accepted way, and a row that names no way keeps its place.
pub(crate) fn only_differs_from_default(c: &RuleConvention, f: &Finding) -> bool {
    nobody_chose(&c.standard)
        && place_capture(f).is_some_and(|(option, _)| {
            c.options
                .iter()
                .any(|o| o.option_id == option && is_accepted_way(c, o))
        })
}

fn is_accepted_way(c: &RuleConvention, o: &OptionCensus) -> bool {
    crate::choice_rules::is_accepted(&c.rule_id, &o.option_id, o.violates)
}

/// How many places use another way than the standard, a way that the rule accepts, and have no row
/// among `rows` that says so. A place that could not be checked says nothing about the code, and a
/// place that is always wrong is no other way of doing it. Neither is a place that is listed under a
/// right way as well ([`right_way_at`]). A row that a reviewer ruled out still says that its place had
/// one.
pub(crate) fn places_done_another_way(c: &RuleConvention, rows: &[Finding]) -> usize {
    let s = &c.standard;
    let departures: Vec<&Finding> = rows
        .iter()
        .filter(|f| f.repo == c.repo && same_rule(&f.rule_id, &c.rule_id))
        .filter(|f| is_engine_departure(f) || matches!(f.kind, Some(FindingKind::Deviation(_))))
        .collect();
    let stands_at = |f: &Finding, p: &CensusPlace| {
        let (lo, hi) = row_range(f);
        plain_path(&f.path) == plain_path(&p.path) && (lo..=hi).contains(&p.line)
    };
    (c.options.iter())
        .filter(|o| option_status(c, s, &o.option_id) == PlaceStatus::Departs)
        .filter(|o| is_accepted_way(c, o))
        .map(|o| {
            let is_accounted_for = |p: &&CensusPlace| {
                !p.checked
                    || right_way_at(c, s, o, p).is_some()
                    || departures.iter().any(|f| stands_at(f, p))
            };
            let listed = o.places.iter().filter(is_accounted_for).count();
            // The rows about places that the record does not list.
            let not_listed: usize = (departures.iter())
                .filter(|f| !o.places.iter().any(|p| stands_at(f, p)))
                .filter(|f| option_of_departure(f, c).as_deref() == Some(&o.option_id))
                .map(|f| stands_for(f))
                .sum();
            let all = o.count.unwrap_or(o.places.len()).max(o.places.len());
            all.saturating_sub(listed + not_listed)
        })
        .sum()
}

/// The way that a row of a departure is about.
fn option_of_departure(f: &Finding, c: &RuleConvention) -> Option<String> {
    match place_capture(f) {
        Some((option, _)) => Some(option.to_string()),
        None => option_for_standard(f, c, &c.standard).0,
    }
}

/// The other way under which the place `p` of the way `o` is listed too, when that one does not
/// depart from the standard. Both ways are right there, so the place is no departure, has no row and
/// counts once, for the right way. That holds for a way that the rule accepts only: one that is
/// always wrong or has a limit is reported wherever it is.
fn right_way_at<'a>(
    c: &'a RuleConvention,
    s: &StandardState,
    o: &OptionCensus,
    p: &CensusPlace,
) -> Option<&'a OptionCensus> {
    if !p.checked || !is_accepted_way(c, o) {
        return None;
    }
    let is_same = |q: &CensusPlace| {
        q.checked && q.line == p.line && plain_path(&q.path) == plain_path(&p.path)
    };
    c.options
        .iter()
        .filter(|w| w.option_id != o.option_id && !wrong_ways::is_wrong_way(c, w))
        .filter(|w| match option_status(c, s, &w.option_id) {
            PlaceStatus::Conforms => true,
            // Between the standard and the rule's default the place counts for the standard.
            PlaceStatus::FollowsRuleDefault => {
                option_status(c, s, &o.option_id) == PlaceStatus::Departs
            }
            PlaceStatus::Departs | PlaceStatus::NoStandard => false,
        })
        .find(|w| w.places.iter().any(is_same))
}

/// How many places of the way `o` are listed under a right way as well and count there
/// ([`right_way_at`]).
fn counted_elsewhere_of(c: &RuleConvention, o: &OptionCensus) -> usize {
    (o.places.iter())
        .filter(|p| right_way_at(c, &c.standard, o, p).is_some())
        .count()
}

/// How many of the counted places are none that somebody looked at and that counts here: a question
/// of its own ([`open_places`]), or a place that was counted under two right ways.
pub(crate) fn places_counted_beyond(c: &RuleConvention) -> usize {
    let twice: usize = c.options.iter().map(|o| counted_elsewhere_of(c, o)).sum();
    open_places(c) + twice
}

/// The departure rows the standard of `c` asks for, given the rows now in the report
/// (section 3), and the rows about places that are always wrong, which no standard is asked for
/// ([`wrong_ways`]). Deterministic order: option, path, line.
pub fn departure_rows(c: &RuleConvention, rows: &[Finding]) -> Vec<Finding> {
    let standard = usable_standard(c);
    let standard_label = standard.map(|o| o.label.clone()).unwrap_or_default();
    let s = &c.standard;
    let departs = |o: &OptionCensus| {
        standard.is_some() && option_status(c, s, &o.option_id) == PlaceStatus::Departs
    };
    // A wrong way whose places have rows here, with or without a standard.
    let is_wrong = |o: &OptionCensus| {
        wrong_ways::is_wrong_way(c, o) && (departs(o) || wrong_ways::stands_alone(c, rows, o))
    };
    let citing: Vec<&Finding> = rows
        .iter()
        .filter(|r| is_finder_row(r) && r.repo == c.repo && cites_rule(r, &c.rule_id))
        .collect();
    let mut out: Vec<(String, String, usize, Finding)> = Vec::new();
    // Departing finder rows keyed to another rule: a departure row at their own place.
    let mut finder_by_option: BTreeMap<String, usize> = BTreeMap::new();
    for row in &citing {
        let (option, _) = option_for_standard(row, c, s);
        let at_wrong = (c.options.iter()).any(|o| is_wrong(o) && wrong_ways::tells_of(c, row, o));
        let row_departs = standard.is_some() && row_status(c, s, row) == PlaceStatus::Departs;
        if !row_departs && !at_wrong {
            continue;
        }
        if let Some(o) = &option {
            let listed = c
                .options
                .iter()
                .find(|x| &x.option_id == o)
                .is_some_and(|x| {
                    let (lo, hi) = row_range(row);
                    x.places.iter().any(|p| {
                        plain_path(&p.path) == plain_path(&row.path) && p.line >= lo && p.line <= hi
                    })
                });
            if !listed {
                *finder_by_option.entry(o.clone()).or_default() += 1;
            }
        }
        // The agent listed the place under the standard, so it is no other way of doing it. What the
        // row reports stands in the row itself, under the rule it is keyed to.
        let uses_the_standard =
            standard.is_some_and(|o| option.as_deref() == Some(o.option_id.as_str()));
        // At a place that is always wrong the problem itself reports the fault ([`give_way`]).
        if !same_rule(&row.rule_id, &c.rule_id) && !uses_the_standard && !at_wrong {
            let f = departure_row_at_finder(c, row, option.as_deref(), &standard_label);
            out.push((
                option.clone().unwrap_or_default(),
                f.path.clone(),
                f.line,
                f,
            ));
        }
    }
    // Recorded places that depart or are always wrong and that no other row covers.
    for o in &c.options {
        let is_wrong = is_wrong(o);
        if !departs(o) && !is_wrong {
            continue;
        }
        for p in &o.places {
            if !p.checked {
                // The scan held an unchecked place as a question of its own.
                continue;
            }
            if right_way_at(c, s, o, p).is_some() {
                continue;
            }
            // Only a finder row that itself departs covers a departing place: a conforming row
            // that happens to span it must not hide it. Nor does a row about another way of the
            // rule cover a place that is no accepted way, when all it says under the rule is that
            // other way: that row may go again ([`only_differs_from_default`]).
            let is_accepted = is_accepted_way(c, o);
            let reported = is_wrong && rows.iter().any(|r| wrong_ways::reports_place(c, o, p, r));
            let covered = reported
                || citing.iter().any(|r| {
                    let (lo, hi) = row_range(r);
                    plain_path(&r.path) == plain_path(&p.path)
                        && p.line >= lo
                        && p.line <= hi
                        && row_status(c, s, r) == PlaceStatus::Departs
                        && (is_accepted
                            || same_rule(&r.rule_id, &c.rule_id)
                            || option_for_standard(r, c, s).0.as_deref() == Some(&o.option_id))
                });
            if covered {
                continue;
            }
            let f = departure_row(
                &c.repo,
                &c.rule_id,
                p,
                &o.option_id,
                &o.label,
                &way_sentence(c, &standard_label),
            );
            out.push((o.option_id.clone(), f.path.clone(), f.line, f));
        }
        // Places counted but not listed (over the cap, or an old report): one row with no
        // location for each option, so nothing departs out of sight.
        if let Some(n) = o.count {
            let accounted =
                o.places.len() + finder_by_option.get(&o.option_id).copied().unwrap_or(0);
            let k = n.saturating_sub(accounted);
            if k > 0 {
                let f = remainder_row(c, o, k, &standard_label);
                out.push((o.option_id.clone(), String::new(), 0, f));
            }
        }
    }
    out.sort_by(|a, b| (&a.0, &a.1, a.2, &a.3.snippet).cmp(&(&b.0, &b.1, b.2, &b.3.snippet)));
    let mut made: Vec<Finding> = out.into_iter().map(|(_, _, _, f)| f).collect();
    for f in &mut made {
        wrong_ways::make_wrong(f, c);
    }
    made
}

/// Set the kinds, counts and place statuses of every rule's rows from its standard. The scan and
/// the overlay both end here. Replaces `assign_deviation_kinds` for the agent finder.
pub fn tag(rows: &mut [Finding], conventions: &mut [RuleConvention]) {
    for c in conventions.iter_mut() {
        let s = c.standard.clone();
        // Place statuses.
        for o in &mut c.options {
            let status = option_status_of(
                &s,
                c.default_option_id.as_deref(),
                c.note_only,
                &o.option_id,
            );
            for p in &mut o.places {
                p.status = status;
            }
        }
        // Every finder row citing the rule, with what was worked out for it.
        let mut refs: Vec<FinderRowRef> = Vec::new();
        let mut departing: Vec<usize> = Vec::new();
        let mut not_departing: Vec<usize> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if !is_finder_row(row) || row.repo != c.repo || !cites_rule(row, &c.rule_id) {
                continue;
            }
            let (option, basis) = option_for_standard(row, c, &s);
            let status = row_status(c, &s, row);
            refs.push(FinderRowRef {
                site_key: row.site_key.clone(),
                path: row.path.clone(),
                line: row.line,
                note: row.snippet.clone(),
                keyed_rule_id: row.rule_id.clone(),
                option_id: option,
                option_basis: basis,
                status,
            });
            if same_rule(&row.rule_id, &c.rule_id) {
                if status == PlaceStatus::Departs {
                    departing.push(i);
                } else {
                    not_departing.push(i);
                }
            }
        }
        c.finder_rows = refs;
        // A keyed finder row that does not depart is the finder's own problem again.
        for i in not_departing {
            if matches!(rows[i].kind, Some(FindingKind::Deviation(_))) {
                rows[i].kind = Some(FindingKind::Defect);
            }
        }
        let Some(standard) = usable_standard(c).cloned() else {
            c.standard.departing_places = 0;
            c.standard.conforming_places = 0;
            continue;
        };
        // The numerator: every departing row keyed to the rule, a remainder row for the places it
        // stands for, plus each absorbed place.
        let mut deviating = 0usize;
        let mut counted: Vec<usize> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            // A row that says that a check had no file to look at is no place.
            let no_place =
                is_info_kind(row) || matches!(row.kind, Some(FindingKind::NotAssessed(_)));
            if row.repo != c.repo || no_place {
                continue;
            }
            let own = same_rule(&row.rule_id, &c.rule_id);
            let absorbed = row
                .also_locations
                .iter()
                .filter(|l| same_rule(&l.rule_id, &c.rule_id))
                .count();
            if !own {
                deviating += absorbed;
                continue;
            }
            if is_finder_row(row) && !departing.contains(&i) {
                deviating += absorbed;
                continue;
            }
            deviating += stands_for(row) + absorbed;
            counted.push(i);
        }
        c.standard.departing_places = deviating;
        c.standard.conforming_places = standard.count.unwrap_or(0);
        if deviating == 0 {
            continue;
        }
        // Counts that can be too high are no "n of m".
        let is_current = !c.counted_earlier;
        let beyond = places_counted_beyond(c);
        let assessed = c
            .assessed_places
            .filter(|_| is_current)
            .map(|t| t.saturating_sub(beyond).max(deviating));
        for i in counted {
            if crate::ai_audit::is_objective_fault_row(&rows[i])
                || is_named_fault_of(&rows[i], &c.rule_id)
            {
                continue;
            }
            if is_at_a_wrong_way(&rows[i], c) {
                // Also when an earlier version of the engine had called it a difference.
                rows[i].kind = Some(FindingKind::Defect);
                continue;
            }
            rows[i].kind = Some(FindingKind::Deviation(DeviationKind {
                deviating_sites: deviating,
                assessed_sites: assessed,
                convention_option_id: Some(standard.option_id.clone()),
                convention_label: standard.label.clone(),
                standard_source: Some(s.source),
                differs_from_default: s.differs_from_default.clone(),
                following_sites: standard.count.filter(|_| is_current),
            }));
            rows[i].evaluated_option_id = Some(standard.option_id.clone());
        }
    }
}

fn option_status_of(
    s: &StandardState,
    default: Option<&str>,
    note_only: bool,
    option: &str,
) -> PlaceStatus {
    let Some(standard) = &s.option_id else {
        return PlaceStatus::NoStandard;
    };
    if option == standard {
        PlaceStatus::Conforms
    } else if note_only {
        PlaceStatus::NoStandard
    } else if s.source == StandardSource::Observed && default == Some(option) {
        PlaceStatus::FollowsRuleDefault
    } else {
        PlaceStatus::Departs
    }
}

/// The ruling in force for (repo, rule): the latest one not withdrawn. The caller has already
/// narrowed the list to the inspection being read.
pub fn effective_ruling<'a>(
    rulings: &'a [StandardRuling],
    repo: &str,
    rule_id: &str,
) -> Option<&'a StandardRuling> {
    rulings
        .iter()
        .rev()
        .find(|r| r.is_active() && r.repo == repo && same_rule(&r.rule_id, rule_id))
}

/// Every ruling of one inspection, the withdrawn ones too: what the overlay needs to know when a
/// row became what it is ([`crate::report_export::apply_overlay_under_rules`]).
pub fn rulings_ever_for_run(rulings: &[StandardRuling], run_id: &str) -> Vec<StandardRuling> {
    rulings
        .iter()
        .filter(|r| r.run_id == run_id)
        .cloned()
        .collect()
}

/// The live rulings of one inspection: a ruling never applies to another.
pub fn rulings_for_run(rulings: &[StandardRuling], run_id: &str) -> Vec<StandardRuling> {
    rulings
        .iter()
        .filter(|r| r.is_active() && r.run_id == run_id)
        .cloned()
        .collect()
}

fn site_key_free(f: &Finding, taken: &HashSet<String>) -> String {
    (0..)
        .map(|ordinal| {
            camerata_api_types::site_key::site_key(
                &f.repo, &f.path, &f.rule_id, &f.snippet, ordinal,
            )
        })
        .find(|k| !taken.contains(k))
        .unwrap_or_default()
}

/// The standard a ruling sets for `c`, or `None` when the ruling does not hold for the rule (an
/// option that is not on it, or that describes its defect).
fn standard_of_ruling(c: &RuleConvention, ruling: &StandardRuling) -> Option<StandardState> {
    match &ruling.choice {
        StandardChoice::LeaveToClient => Some(StandardState {
            left_to_client: true,
            ruling_id: Some(ruling.id.clone()),
            ..StandardState::default()
        }),
        StandardChoice::Accept { option_id } => {
            let o = c
                .options
                .iter()
                .find(|o| &o.option_id == option_id && !o.violates)?;
            let differs = c
                .default_option_id
                .as_deref()
                .filter(|d| *d != o.option_id)
                .map(|d| label_of(c, d).to_string());
            Some(StandardState {
                option_id: Some(o.option_id.clone()),
                source: StandardSource::Reviewer,
                ruling_id: Some(ruling.id.clone()),
                differs_from_default: differs,
                ..StandardState::default()
            })
        }
    }
}

/// Apply the reviewer's rulings to the rows. Only a rule that has a ruling is touched. For each:
/// set the standard, remove the engine's departure rows and information rows for the rule, add
/// the departure rows and the information row the new standard asks for, then tag. A ruling is about
/// the accepted ways only, so the rows about places that are always wrong are written again under
/// each one ([`wrong_ways`]).
pub fn resolve(
    rows: &mut Vec<Finding>,
    conventions: &mut [RuleConvention],
    rulings: &[StandardRuling],
) -> ResolveOutcome {
    resolve_with_discarded(rows, conventions, rulings, &[])
}

/// [`resolve`], also bringing back the rows the scan set aside under a rule that had no
/// convention (`discarded` is the report's set-aside list, which is left as it is).
pub fn resolve_with_discarded(
    rows: &mut Vec<Finding>,
    conventions: &mut [RuleConvention],
    rulings: &[StandardRuling],
    discarded: &[Finding],
) -> ResolveOutcome {
    let mut outcome = ResolveOutcome::default();
    let keyed = rows.iter().any(|r| !r.site_key.is_empty());
    let mut ruled: Vec<usize> = Vec::new();
    for (i, c) in conventions.iter().enumerate() {
        if effective_ruling(rulings, &c.repo, &c.rule_id).is_some() {
            ruled.push(i);
        }
    }
    if ruled.is_empty() {
        return outcome;
    }
    // Deterministic order: repo, rule.
    ruled.sort_by(|a, b| {
        (&conventions[*a].repo, &conventions[*a].rule_id)
            .cmp(&(&conventions[*b].repo, &conventions[*b].rule_id))
    });
    for i in ruled {
        let c = &mut conventions[i];
        let Some(ruling) = effective_ruling(rulings, &c.repo, &c.rule_id) else {
            continue;
        };
        let Some(new_standard) = standard_of_ruling(c, ruling) else {
            continue;
        };
        c.standard = new_standard;
        let before = rows.len();
        rows.retain(|r| {
            !(r.repo == c.repo
                && same_rule(&r.rule_id, &c.rule_id)
                && (is_engine_departure(r) || is_info_kind(r)))
        });
        outcome.removed += before - rows.len();
        let mut new_rows = departure_rows(c, rows);
        // An unchecked place that departs under this ruling and that the scan did not hold (it
        // had no standard then, or the place followed the rule's default) becomes a held
        // question now, so no departure is left out of sight.
        let held: Vec<Finding> = held_place_rows(c, rows, "")
            .into_iter()
            .map(|(_, f)| f)
            .collect();
        let aside = set_aside_rows(c, rows, discarded);
        let held_any = open_places(c) > 0 || !aside.is_empty();
        new_rows.extend(held);
        new_rows.extend(aside);
        if let Some(standard) = usable_standard(c) {
            let any_departure = !new_rows.is_empty()
                || held_any
                || has_departing_finder_row(c, rows)
                || wrong_ways::is_reported_at_a_place(c, rows);
            if !any_departure && standard.count.unwrap_or(0) > 0 {
                new_rows.push(observed_row(c, standard));
            }
        } else if c.standard.left_to_client {
            new_rows.push(open_question_row(c));
        }
        if keyed {
            let mut taken: HashSet<String> = rows.iter().map(|r| r.site_key.clone()).collect();
            for f in &mut new_rows {
                f.site_key = site_key_free(f, &taken);
                taken.insert(f.site_key.clone());
            }
        }
        if c.note_only {
            let own = HashSet::from([c.rule_id.to_ascii_uppercase()]);
            crate::note_only::word_notes(&mut new_rows, &own);
        }
        outcome.added += new_rows.len();
        rows.extend(new_rows);
    }
    tag(rows, conventions);
    outcome.changed = true;
    outcome
}

/// How many places of the way `o` are questions of their own: listed, not found in the file, and of
/// a way that departs from the standard ([`held_place_rows`]). Nobody saw what the code does there,
/// so no sentence may count such a place as one that was checked or that does it another way.
fn open_places_of(c: &RuleConvention, o: &OptionCensus) -> usize {
    if option_status(c, &c.standard, &o.option_id) != PlaceStatus::Departs {
        return 0;
    }
    o.places.iter().filter(|p| !p.checked).count()
}

/// [`open_places_of`] over every way of the rule.
fn open_places(c: &RuleConvention) -> usize {
    c.options.iter().map(|o| open_places_of(c, o)).sum()
}

/// Whether a finder row cited to the rule breaks its current standard. It counts under whichever rule
/// it is keyed to: beside it nobody may say that the code follows the standard without a violation.
pub(crate) fn has_departing_finder_row(c: &RuleConvention, rows: &[Finding]) -> bool {
    rows.iter().any(|r| {
        is_finder_row(r)
            && r.repo == c.repo
            && cites_rule(r, &c.rule_id)
            && (row_status(c, &c.standard, r) == PlaceStatus::Departs
                || is_named_fault_of(r, &c.rule_id))
    })
}

/// The end of the sentence about a convention every place follows.
const ZERO_VIOLATIONS: &str = "Zero violations were observed in this inspection.";
/// The same end as an inspection saved before that wording wrote it.
const ZERO_VIOLATIONS_BEFORE: &str = "Zero violations were observed this scan.";

/// What an inspection says about a convention that has no departure. `others` places follow another
/// option, so only with none of them is the convention followed "consistently".
pub(crate) fn followed_sentence(
    label: &str,
    rule_id: &str,
    followed: usize,
    others: usize,
) -> String {
    if others == 0 {
        format!("The codebase consistently follows \"{label}\" for {rule_id}. {ZERO_VIOLATIONS}")
    } else if followed > others {
        format!("The codebase mostly follows \"{label}\" for {rule_id}.")
    } else {
        format!("Part of the codebase follows \"{label}\" for {rule_id}.")
    }
}

/// The text of a convention row whose convention `departing` places depart from: it neither says
/// "consistently" nor that nothing was found, and it says where the exceptions are. The rows of a
/// convention and of its departures come from different checks, so only the export knows both.
/// `departing` is 0 for a heading, which gets no sentence more.
pub(crate) fn with_departures(text: &str, departing: usize) -> String {
    let text = text
        .replace(ZERO_VIOLATIONS_BEFORE, "")
        .replace(ZERO_VIOLATIONS, "")
        .replace("codebase consistently follows", "codebase mostly follows");
    let text = text.trim();
    match departing {
        0 => text.to_string(),
        1 => format!("{text} 1 place departs from it and is listed on the Departures sheet."),
        n => format!("{text} {n} places depart from it and are listed on the Departures sheet."),
    }
}

/// [`followed_sentence`] as far as the counts of `c` go. That nothing else was found stays true
/// whenever it was counted.
fn followed_sentence_of(
    c: &RuleConvention,
    label: &str,
    rule_id: &str,
    followed: usize,
    others: usize,
) -> String {
    match when_counted(c).filter(|_| others > 0) {
        None => followed_sentence(label, rule_id, followed, others),
        Some(when) if followed > others => {
            format!("The codebase mostly followed \"{label}\" for {rule_id} {when}.")
        }
        Some(when) => format!("Part of the codebase followed \"{label}\" for {rule_id} {when}."),
    }
}

/// `f`, the row about the way of `c`, says what `c` counted, in place of what it said before.
pub(crate) fn say_what_is_followed(
    f: &mut Finding,
    c: &RuleConvention,
    label: &str,
    (followed, others): (usize, usize),
) {
    let is = followed_sentence_of(c, label, &f.rule_id, followed, others);
    for counted_earlier in [false, true] {
        for read_again_only in [false, true] {
            let before = RuleConvention {
                counted_earlier,
                read_again_only,
                ..RuleConvention::default()
            };
            for (followed, others) in [(1, 0), (2, 1), (1, 1)] {
                let was = followed_sentence_of(&before, label, &f.rule_id, followed, others);
                if was != is && f.detail.contains(&was) {
                    f.detail = f.detail.replace(&was, &is);
                    return;
                }
            }
        }
    }
}

/// The places of a rule that follow another option than the convention.
pub(crate) struct OtherPlaces {
    /// They follow the rule's own default, beside an observed standard (A2: no departure).
    by_default: usize,
    another: usize,
    /// When they were counted, if not now.
    when: Option<&'static str>,
    /// Listed and not found in the file: each is a question of its own ([`open_places_of`]).
    open: usize,
    /// Listed under a right way as well, where they count ([`right_way_at`]).
    twice_by_default: usize,
    twice_another: usize,
}

impl OtherPlaces {
    /// Counted, not read off the departures: an option can be counted without a listed place.
    pub(crate) fn beside(c: &RuleConvention, standard: &OptionCensus) -> Self {
        // How many places the ways hold, and how many of them count elsewhere.
        let places_of = |by_default: bool| -> (usize, usize) {
            c.options
                .iter()
                .filter(|o| o.option_id != standard.option_id)
                .filter(|o| {
                    let status = option_status(c, &c.standard, &o.option_id);
                    (status == PlaceStatus::FollowsRuleDefault) == by_default
                })
                .map(|o| {
                    let looked_at = o.count.unwrap_or(0).saturating_sub(open_places_of(c, o));
                    let twice = counted_elsewhere_of(c, o).min(looked_at);
                    (looked_at - twice, twice)
                })
                .fold((0, 0), |sum, of| (sum.0 + of.0, sum.1 + of.1))
        };
        let (by_default, twice_by_default) = places_of(true);
        let (another, twice_another) = places_of(false);
        Self {
            by_default,
            another,
            open: open_places(c),
            twice_by_default,
            twice_another,
            when: when_counted(c),
        }
    }

    /// The same places as an earlier version of the engine counted them, for the text of an
    /// inspection saved then: every place under each way that lists it and, when
    /// `with_questions`, a place nobody could check as one that does it another way.
    fn before(&self, with_questions: bool) -> Self {
        let open = if with_questions { self.open } else { 0 };
        Self {
            by_default: self.by_default + self.twice_by_default,
            another: self.another + self.twice_another + open,
            open: self.open - open,
            twice_by_default: 0,
            twice_another: 0,
            when: self.when,
        }
    }

    /// The places somebody looked at that do it another way.
    pub(crate) fn total(&self) -> usize {
        self.by_default + self.another
    }

    /// The places that could not be checked.
    pub(crate) fn open(&self) -> usize {
        self.open
    }

    /// The places that are not known to follow the convention.
    pub(crate) fn not_following(&self) -> usize {
        self.total() + self.open
    }

    pub(crate) fn sentences(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(when) = self.when {
            let places = |n: usize| if n == 1 { "place" } else { "places" };
            if self.by_default > 0 {
                out.push(format!(
                    "{} {} followed the rule's default instead {when}, which is not counted as a \
                     departure.",
                    self.by_default,
                    places(self.by_default)
                ));
            }
            if self.another > 0 {
                out.push(format!(
                    "{} {} did it another way {when}.",
                    self.another,
                    places(self.another)
                ));
            }
        }
        let is_now = self.when.is_none();
        match self.by_default {
            _ if !is_now => {}
            0 => {}
            1 => out.push(
                "1 place follows the rule's default instead, which is not counted as a departure."
                    .to_string(),
            ),
            n => out.push(format!(
                "{n} places follow the rule's default instead, which is not counted as a departure."
            )),
        }
        match self.another {
            _ if !is_now => {}
            0 => {}
            1 => out.push("1 place does it another way.".to_string()),
            n => out.push(format!("{n} places do it another way.")),
        }
        match self.open {
            0 => {}
            1 => out.push("1 place could not be checked and is a question of its own.".to_string()),
            n => out.push(format!(
                "{n} places could not be checked and are questions of their own."
            )),
        }
        out
    }
}

/// The end of "N of the M places checked follow it", from the number on.
fn places_checked(all: usize) -> String {
    format!(" of the {all} places checked")
}

/// Fill in what a convention's row leaves out and its rule's record knows: how many places were
/// checked, how many do it another way, and whether the convention differs from the rule's
/// default. A row that called such a convention consistent gets the true sentence, whichever of
/// the two endings it was saved with ([`ZERO_VIOLATIONS_BEFORE`] is put in today's words first).
/// The scan ends here, and so does the loading of a saved inspection. A second pass changes
/// nothing.
pub(crate) fn complete_observed_rows(rows: &mut [Finding], conventions: &[RuleConvention]) {
    for f in rows.iter_mut() {
        let Some(FindingKind::ConventionObserved(kind)) = &mut f.kind else {
            continue;
        };
        if f.detail.contains(ZERO_VIOLATIONS_BEFORE) {
            f.detail = f.detail.replace(ZERO_VIOLATIONS_BEFORE, ZERO_VIOLATIONS);
        }
        let Some(c) = conventions
            .iter()
            .find(|c| c.repo == f.repo && same_rule(&c.rule_id, &f.rule_id))
        else {
            continue;
        };
        // Only for the convention the row states: a record can hold another standard.
        let Some(standard) = usable_standard(c)
            .filter(|o| o.option_id == kind.convention_option_id && o.count.is_some())
        else {
            continue;
        };
        let followed = standard.count.unwrap_or(0);
        let others = OtherPlaces::beside(c, standard);
        kind.other_places = others.total();
        kind.open_places = others.open;
        kind.checked_places = checked_places(c, followed + others.total());
        kind.differs_from_default
            .clone_from(&c.standard.differs_from_default);
        let follows =
            |others: usize| followed_sentence_of(c, &standard.label, &f.rule_id, followed, others);
        let is = follows(others.not_following());
        for with_questions in [true, false] {
            // A row saved while a question, or a place under two right ways, was counted as a place
            // done another way.
            let before = others.before(with_questions);
            if before.total() == others.total() {
                continue;
            }
            f.detail = f.detail.replace(
                &places_checked(followed + before.total()),
                &places_checked(followed + others.total()),
            );
            for sentence in before.sentences() {
                if !others.sentences().contains(&sentence) {
                    f.detail = f.detail.replace(&format!(" {sentence}"), "");
                }
            }
            f.detail = f.detail.replace(&follows(before.not_following()), &is);
        }
        if others.not_following() == 0 {
            continue;
        }
        f.detail = f.detail.replace(&follows(0), &is);
        for sentence in others.sentences() {
            if !f.detail.contains(&sentence) {
                f.detail = format!("{} {sentence}", f.detail.trim_end());
            }
        }
    }
}

/// How many places were checked, for the row about a way. `None` when the count can be too high.
fn checked_places(c: &RuleConvention, counted: usize) -> Option<usize> {
    (!c.counted_earlier).then_some(counted)
}

/// [`observed_row`] of the standard of `c`, when a recorded place still follows it.
pub(crate) fn followed_row(c: &RuleConvention) -> Option<Finding> {
    let standard = usable_standard(c).filter(|o| o.places.iter().any(|p| p.checked))?;
    Some(observed_row(c, standard))
}

/// The one information row of a rule whose standard is followed with no departure.
fn observed_row(c: &RuleConvention, standard: &OptionCensus) -> Finding {
    let place = standard.places.iter().find(|p| p.checked);
    let (path, line, snippet, located) = match place {
        Some(p) => (
            plain_path(&p.path).to_string(),
            p.line,
            p.text.trim().to_string(),
            true,
        ),
        None => (String::new(), 0, standard.label.clone(), false),
    };
    let followed = standard.count.unwrap_or(0);
    let others = OtherPlaces::beside(c, standard);
    let mut reason = match (c.standard.source, others.not_following()) {
        (StandardSource::Reviewer, 0) => format!(
            "Convention set by the reviewer: \"{}\". No exceptions found.",
            standard.label
        ),
        (StandardSource::Reviewer, _) if c.counted_earlier => {
            format!("Convention set by the reviewer: \"{}\".", standard.label)
        }
        (StandardSource::Reviewer, _) => format!(
            "Convention set by the reviewer: \"{}\". {followed}{} follow it.",
            standard.label,
            places_checked(followed + others.total())
        ),
        (_, others) => followed_sentence_of(c, &standard.label, &c.rule_id, followed, others),
    };
    for sentence in others.sentences() {
        reason.push(' ');
        reason.push_str(&sentence);
    }
    let mut f = Finding {
        repo: c.repo.clone(),
        path,
        line,
        rule_id: c.rule_id.clone(),
        severity: "info".to_string(),
        snippet,
        detail: reason,
        located,
        evaluated_option_id: Some(standard.option_id.clone()),
        kind: Some(FindingKind::ConventionObserved(ConventionObservedKind {
            convention_option_id: standard.option_id.clone(),
            convention_label: standard.label.clone(),
            standard_source: Some(c.standard.source),
            differs_from_default: c.standard.differs_from_default.clone(),
            other_places: others.total(),
            open_places: others.open,
            checked_places: checked_places(c, followed + others.total()),
        })),
        ..Finding::default()
    };
    crate::onboard::redact::redact_finding(&mut f);
    f
}

/// The one row of a rule the reviewer left to the client: every option and how many places follow
/// each, none suggested.
fn open_question_row(c: &RuleConvention) -> Finding {
    let observed: Vec<ObservedOptionUsage> = c
        .options
        .iter()
        .map(|o| ObservedOptionUsage {
            option_id: o.option_id.clone(),
            label: o.label.clone(),
            sites: o.count,
        })
        .collect();
    let rec = crate::ai_audit::RuleRecommendation {
        rule_id: c.rule_id.clone(),
        repo: c.repo.clone(),
        recommended_option_id: String::new(),
        recommendation_reasoning: String::new(),
        applicable: true,
        no_convention: true,
        observed_options: observed.clone(),
        assessed_sites: c.assessed_places,
        ..crate::ai_audit::RuleRecommendation::default()
    };
    let mut rows = crate::ai_audit::no_convention_findings(&c.repo, &[rec]);
    let mut f = rows.pop().unwrap_or_default();
    f.kind = Some(FindingKind::NoConvention(NoConventionKind {
        observed_options: observed,
        left_to_client: true,
    }));
    f
}

/// The rules that are split with no standard and no choice yet (A3, which Zach ruled a hard
/// hold on 2026-11-20). A rule that only notes which way the app does it is not one of them (owner's
/// decision of 2026-12-26): it reports no fault, so nothing waits for a choice. One function, so the
/// export dialog's count, the release gate's hold and the problem text all read the same set.
pub fn split_rules_without_choice(conventions: &[RuleConvention]) -> Vec<&RuleConvention> {
    conventions
        .iter()
        .filter(|c| {
            !c.note_only
                && c.standard.option_id.is_none()
                && !c.standard.left_to_client
                && c.options
                    .iter()
                    .filter(|o| o.count.unwrap_or(0) > 0)
                    .count()
                    >= 2
        })
        .collect()
}

/// Build the records of a report saved before the convention model from what it has (section 9),
/// then tag its rows. With records already, only the rows of followed conventions are completed
/// ([`complete_observed_rows`]); a report with no rule that has options is left alone. The rows keep their rule id, site key and any decision; only their kind can change.
///
/// A row that said only that nobody settled it gets its problem as its headline here too, so the
/// review shows it as the package does ([`crate::ai_audit::agent_finder::unsettled`]).
pub fn upgrade(report: &mut crate::onboard::ScanReport) {
    for f in &mut report.findings {
        crate::ai_audit::agent_finder::unsettled::in_todays_words(f);
    }
    if !report.conventions.is_empty() {
        complete_observed_rows(&mut report.findings, &report.conventions);
        return;
    }
    let recs: Vec<crate::ai_audit::RuleRecommendation> =
        if report.recommendations_by_repo.is_empty() {
            let mut v: Vec<_> = report.recommendations.values().cloned().collect();
            v.sort_by(|a, b| a.rule_id.cmp(&b.rule_id));
            v
        } else {
            report.recommendations_by_repo.clone()
        };
    if recs.is_empty() {
        // No convention was counted, but a row can still hold the older ending.
        complete_observed_rows(&mut report.findings, &[]);
        return;
    }
    let mut out: Vec<RuleConvention> = Vec::new();
    for rec in recs.iter().filter(|r| r.applicable) {
        let Some(rule) = report
            .proposed_rules
            .iter()
            .find(|p| same_rule(&p.id, &rec.rule_id))
        else {
            continue;
        };
        if rule.options.len() < 2 {
            continue;
        }
        let repo = if rec.repo.is_empty() {
            report.repos.first().cloned().unwrap_or_default()
        } else {
            rec.repo.clone()
        };
        let counts: BTreeMap<&str, Option<usize>> = rec
            .observed_options
            .iter()
            .map(|o| (o.option_id.as_str(), o.sites))
            .collect();
        let options: Vec<OptionCensus> = rule
            .options
            .iter()
            .map(|o| OptionCensus {
                option_id: o.id.clone(),
                label: o.label.clone(),
                violates: o.violates,
                count: counts.get(o.id.as_str()).copied().flatten(),
                places: Vec::new(),
            })
            .collect();
        let default = rule.default_option.clone();
        let observed = (!rec.no_convention && !rec.recommended_option_id.is_empty())
            .then(|| rec.recommended_option_id.clone());
        let mut c = RuleConvention {
            repo,
            rule_id: rec.rule_id.clone(),
            default_option_id: default.clone(),
            judged_option_id: default.clone(),
            observed_option_id: observed.clone(),
            assessed_places: rec.assessed_sites,
            places_recorded: false,
            options,
            standard: StandardState::default(),
            finder_rows: Vec::new(),
            ..RuleConvention::default()
        };
        c.standard = match &observed {
            Some(o) => StandardState {
                option_id: Some(o.clone()),
                source: StandardSource::Observed,
                differs_from_default: default
                    .as_deref()
                    .filter(|d| *d != o)
                    .map(|d| label_of(&c, d).to_string()),
                ..StandardState::default()
            },
            None => StandardState {
                proposal: default.as_ref().map(|d| Proposal {
                    option_id: d.clone(),
                    basis: ProposalBasis::RuleDefault,
                }),
                ..StandardState::default()
            },
        };
        out.push(c);
    }
    tag(&mut report.findings, &mut out);
    complete_observed_rows(&mut report.findings, &out);
    report.conventions = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_api_types::decisions::StandardRuling;

    const RULE: &str = "ARCH-PARALLEL-INDEPENDENT-1";
    const REPO: &str = "acme/app";

    fn opt(id: &str, label: &str, count: Option<usize>, places: &[(&str, usize)]) -> OptionCensus {
        OptionCensus {
            option_id: id.into(),
            label: label.into(),
            violates: false,
            count,
            places: places
                .iter()
                .map(|(p, l)| CensusPlace {
                    path: (*p).into(),
                    line: *l,
                    text: format!("code at {p}:{l}"),
                    checked: true,
                    status: PlaceStatus::NoStandard,
                })
                .collect(),
        }
    }

    /// The Hearth parallel rule: default and judged "par", observed "seq", 4 of 5.
    fn hearth(places_recorded: bool) -> RuleConvention {
        RuleConvention {
            repo: REPO.into(),
            rule_id: RULE.into(),
            default_option_id: Some("par".into()),
            judged_option_id: Some("par".into()),
            observed_option_id: Some("seq".into()),
            assessed_places: Some(5),
            places_recorded,
            options: vec![
                opt("par", "Run in parallel", Some(1), &[]),
                opt("seq", "Sequential awaits by default", Some(4), &[]),
            ],
            standard: StandardState {
                option_id: Some("seq".into()),
                source: StandardSource::Observed,
                differs_from_default: Some("Run in parallel".into()),
                ..StandardState::default()
            },
            finder_rows: Vec::new(),
            ..RuleConvention::default()
        }
    }

    /// A finder row at `path:line` cited to the rule, keyed to `keyed`.
    fn finder(path: &str, line: usize, keyed: &str, n: u32) -> Finding {
        let mut f = Finding {
            repo: REPO.into(),
            path: path.into(),
            line,
            rule_id: keyed.into(),
            severity: "medium".into(),
            snippet: format!("problem {n} at {path}"),
            detail: "d".into(),
            located: true,
            ..Finding::default()
        };
        f.captures
            .insert(FINDER_PROBLEM_CAPTURE.into(), n.to_string());
        f.captures
            .insert(FINDER_RULES_CAPTURE.into(), format!("{RULE},{keyed}"));
        f.site_key = camerata_api_types::site_key::site_key(REPO, path, keyed, &f.snippet, 0);
        f
    }

    fn four_rows() -> Vec<Finding> {
        vec![
            finder("app/listings/page.tsx", 17, "SPIRIT-OPTIMIZE-1", 34),
            finder("app/admin/page.tsx", 27, "SPIRIT-OPTIMIZE-1", 67),
            finder("app/bookings/[id]/page.tsx", 24, "SPIRIT-OPTIMIZE-1", 68),
            finder("app/api/checkout/route.ts", 16, "SPIRIT-OPTIMIZE-1", 69),
        ]
    }

    fn ruling(choice: StandardChoice) -> StandardRuling {
        StandardRuling {
            id: "std-1".into(),
            repo: REPO.into(),
            rule_id: RULE.into(),
            choice,
            reason: String::new(),
            decided_by: "z".into(),
            decided_at: "t".into(),
            run_id: "run".into(),
            engine_version: "1".into(),
            revoked_at: None,
        }
    }

    fn accept(id: &str) -> StandardRuling {
        ruling(StandardChoice::Accept {
            option_id: id.into(),
        })
    }

    /// A row that reports a fault which the rule's text names is no deviation, wherever it stands. At
    /// a listed place its way is still known; at any other it says nothing about a way, also when the
    /// rule was judged against the standard itself.
    #[test]
    fn a_named_fault_is_no_deviation_and_says_nothing_about_a_way_nobody_listed() {
        for (marked, line, status) in [
            (true, 4, PlaceStatus::Departs),
            (true, 9, PlaceStatus::NoStandard),
            (false, 4, PlaceStatus::Departs),
            (false, 9, PlaceStatus::Departs),
        ] {
            let mut c = hearth(true);
            c.options[1] = opt("seq", "Sequential awaits", Some(1), &[("app/a.ts", 4)]);
            c.standard = StandardState {
                option_id: Some("par".into()),
                source: StandardSource::EarlierChoice,
                ..StandardState::default()
            };
            let mut row = finder("app/a.ts", line, RULE, 1);
            row.severity = "critical".into();
            if marked {
                row.captures
                    .insert(FINDER_NAMED_FAULT_CAPTURE.into(), RULE.into());
            }
            let (mut rows, mut records) = (vec![row], vec![c]);
            tag(&mut rows, &mut records);
            let at = format!("marked {marked}, line {line}");
            let is_deviation = matches!(rows[0].kind, Some(FindingKind::Deviation(_)));
            assert_eq!(is_deviation, !marked, "{at}");
            assert_eq!(records[0].finder_rows[0].status, status, "{at}");
            assert_eq!(
                records[0].standard.departing_places,
                usize::from(status == PlaceStatus::Departs),
                "{at}"
            );
        }
    }

    fn departures(rows: &[Finding]) -> Vec<&Finding> {
        rows.iter()
            .filter(|f| f.rule_id == RULE && matches!(f.kind, Some(FindingKind::Deviation(_))))
            .collect()
    }

    #[test]
    fn option_of_row_is_listed_then_only_other_then_unknown() {
        let mut c = hearth(true);
        c.options[1].places = opt("seq", "s", Some(4), &[("a.ts", 10)]).places;
        let mut row = finder("a.ts", 9, "X", 1);
        row.captures
            .insert(FINDER_END_LINE_CAPTURE.into(), "11".into());
        assert_eq!(
            option_of_row(&row, &c),
            (Some("seq".into()), OptionBasis::Listed)
        );
        let elsewhere = finder("b.ts", 3, "X", 2);
        assert_eq!(
            option_of_row(&elsewhere, &c),
            (Some("seq".into()), OptionBasis::OnlyOther)
        );
        // Three options in use: no single other one.
        c.options.push(opt("third", "Third", Some(2), &[]));
        assert_eq!(option_of_row(&elsewhere, &c), (None, OptionBasis::Unknown));
    }

    #[test]
    fn a_finder_row_at_a_place_that_follows_the_observed_standard_is_not_a_departure() {
        let mut c = vec![hearth(false)];
        let mut rows = four_rows();
        tag(&mut rows, &mut c);
        assert!(departures(&rows).is_empty());
        assert_eq!(c[0].finder_rows.len(), 4);
        assert!(
            c[0].finder_rows
                .iter()
                .all(|r| r.status == PlaceStatus::Conforms
                    && r.option_basis == OptionBasis::OnlyOther)
        );
        assert!(departure_rows(&c[0], &rows).is_empty());
    }

    #[test]
    fn a_place_following_the_rule_default_is_never_a_departure_while_the_standard_is_only_observed()
    {
        let mut c = hearth(true);
        c.options[0].places = opt("par", "p", Some(1), &[("a.ts", 1)]).places;
        c.options[1].places = opt("seq", "s", Some(4), &[("b.ts", 2)]).places;
        let mut cs = vec![c];
        let mut rows = Vec::new();
        tag(&mut rows, &mut cs);
        assert_eq!(
            cs[0].options[0].places[0].status,
            PlaceStatus::FollowsRuleDefault
        );
        assert_eq!(cs[0].options[1].places[0].status, PlaceStatus::Conforms);
        assert!(departure_rows(&cs[0], &rows)
            .iter()
            .all(|r| r.path != "a.ts"));
        // Once the reviewer accepts "seq", the default departs.
        let mut rows = Vec::new();
        resolve(&mut rows, &mut cs, &[accept("seq")]);
        assert!(rows
            .iter()
            .any(|r| r.path == "a.ts" && matches!(r.kind, Some(FindingKind::Deviation(_)))));
    }

    /// Most of the code uses "par", and two places use "seq": one with a problem that the reviewer
    /// wrote under the rule, one without. `marked`: the rule file calls "seq" a fault.
    fn two_places_beside_the_usual_way(marked: bool) -> (Vec<Finding>, Vec<RuleConvention>) {
        let mut c = hearth(true);
        c.options[0].count = Some(8);
        c.options[1] = opt(
            "seq",
            "One after the other",
            Some(2),
            &[("a.ts", 5), ("b.ts", 9)],
        );
        c.options[1].violates = marked;
        c.standard.option_id = Some("par".into());
        let mut written = finder("a.ts", 5, RULE, 1);
        written.severity = "high".into();
        (vec![written], vec![c])
    }

    /// The owner's decision of December 26, 2026: a way that the rule marks as a fault never counts
    /// as a mere difference in style. It is read from the record, whatever the rule.
    #[test]
    fn a_place_of_a_marked_fault_is_a_fault_and_never_a_departure() {
        // What a scan and `resolve` do: the rows of the places that no problem covers, made anew,
        // then the kinds.
        let run = |rows: &mut Vec<Finding>, cs: &mut Vec<RuleConvention>| {
            rows.retain(|r| !is_engine_departure(r));
            let more = departure_rows(&cs[0], rows);
            rows.extend(more);
            tag(rows, cs);
        };
        for marked in [true, false] {
            let (mut rows, mut cs) = two_places_beside_the_usual_way(marked);
            // The second run finds rows that an earlier version had tagged as departures.
            for earlier in [false, true] {
                if earlier {
                    let (mut old_rows, mut old) = two_places_beside_the_usual_way(false);
                    run(&mut old_rows, &mut old);
                    assert_eq!(departures(&old_rows).len(), 2, "{old_rows:?}");
                    rows = old_rows;
                }
                run(&mut rows, &mut cs);
                let at = format!("marked: {marked}, from an earlier version: {earlier}");
                assert_eq!(rows.len(), 2, "{at}: {rows:?}");
                for row in &rows {
                    let is_fault = row.kind == Some(FindingKind::Defect);
                    let is_departure = matches!(row.kind, Some(FindingKind::Deviation(_)));
                    assert_eq!((is_fault, is_departure), (marked, !marked), "{at}: {row:?}");
                }
                // Its own severity stays, and the places are counted as before.
                assert!(rows
                    .iter()
                    .any(|r| r.path == "a.ts" && r.severity == "high"));
                assert_eq!(cs[0].standard.departing_places, 2, "{at}");
            }
        }
    }

    #[test]
    fn a_row_is_at_a_wrong_way_only_when_its_way_is_known() {
        let (_, cs) = two_places_beside_the_usual_way(true);
        let mut c = cs[0].clone();
        // Not listed, and "seq" is the only other way in use.
        let elsewhere = finder("c.ts", 3, RULE, 2);
        c.judged_option_id = Some("par".into());
        assert!(is_at_a_wrong_way(&elsewhere, &c));
        // A third way in use: nobody knows which one it is.
        c.options
            .push(opt("third", "Third", Some(2), &[("a.ts", 6)]));
        assert!(!is_at_a_wrong_way(&elsewhere, &c));
        // Listed under the accepted third way, and with the marked place in its lines as well.
        let mut listed = finder("a.ts", 6, RULE, 3);
        assert!(!is_at_a_wrong_way(&listed, &c));
        listed
            .captures
            .insert(FINDER_START_LINE_CAPTURE.into(), "4".into());
        assert!(is_at_a_wrong_way(&listed, &c));
    }

    /// The engine counts the ways and can't rate a place, so its row at a way that is always wrong
    /// starts at the rule's highest severity and waits for a person. After a person's choice the
    /// rows come out the same. A place of an accepted way stays low, and so does every row of a
    /// report from before the record held a severity.
    #[test]
    fn the_engines_row_at_a_wrong_way_starts_high_and_is_held() {
        let record = |severity: Option<&str>| {
            let mut c = hearth(true);
            c.options = vec![
                opt("par", "Run in parallel", Some(8), &[]),
                opt("seq", "One after the other", Some(1), &[("a.ts", 4)]),
                // One place is listed and two more were only counted.
                opt("lost", "Started and forgotten", Some(3), &[("b.ts", 9)]),
            ];
            c.options[2].violates = true;
            c.standard = StandardState {
                option_id: Some("par".into()),
                source: StandardSource::Observed,
                ..StandardState::default()
            };
            c.wrong_way_severity = severity.map(str::to_string);
            c
        };
        let seen = |rows: &[Finding]| -> Vec<(String, String, bool)> {
            rows.iter()
                .map(|f| (f.path.clone(), f.severity.clone(), f.needs_review))
                .collect()
        };
        let row = |path: &str, severity: &str, held: bool| (path.into(), severity.into(), held);
        for (severity, expect) in [
            (Some("high"), ("high", true)),
            (Some("critical"), ("critical", true)),
            (None, ("low", false)),
        ] {
            let c = record(severity);
            let rows = departure_rows(&c, &[]);
            let wanted = vec![
                row("", expect.0, expect.1),
                row("b.ts", expect.0, expect.1),
                row("a.ts", "low", false),
            ];
            assert_eq!(seen(&rows), wanted, "{severity:?}: {rows:?}");
            for f in &rows {
                let why = f.captures.get(FINDER_UNSURE_WHY_CAPTURE);
                assert_eq!(why.is_some(), f.needs_review, "{f:?}");
            }
            let mut resolved = Vec::new();
            resolve(&mut resolved, &mut [c], &[accept("par")]);
            assert_eq!(seen(&resolved), wanted, "{severity:?}: {resolved:?}");
            assert_eq!(resolved[1].kind, Some(FindingKind::Defect));
        }
    }

    #[test]
    fn accepting_the_judged_option_makes_the_four_finder_places_departures() {
        let mut cs = vec![hearth(false)];
        let mut rows = four_rows();
        let out = resolve(&mut rows, &mut cs, &[accept("par")]);
        assert!(out.changed);
        let dep = departures(&rows);
        assert_eq!(dep.len(), 4, "{rows:?}");
        for d in &dep {
            let FindingKind::Deviation(k) = d.kind.clone().unwrap() else {
                panic!()
            };
            assert_eq!(k.standard_source, Some(StandardSource::Reviewer));
            assert_eq!(k.convention_label, "Run in parallel");
            assert_eq!((k.deviating_sites, k.assessed_sites), (4, Some(5)));
        }
        // The four finder rows are unchanged.
        assert!(
            rows.iter()
                .filter(|f| f.rule_id == "SPIRIT-OPTIMIZE-1")
                .count()
                == 4
        );
        // Applying twice gives the same keys.
        let mut again = four_rows();
        let mut cs2 = vec![hearth(false)];
        resolve(&mut again, &mut cs2, &[accept("par")]);
        let keys =
            |r: &[Finding]| -> Vec<String> { r.iter().map(|f| f.site_key.clone()).collect() };
        assert_eq!(keys(&rows), keys(&again));
    }

    #[test]
    fn with_no_rulings_nothing_changes_and_a_withdrawn_one_equals_none() {
        let mut cs = vec![hearth(false)];
        let mut rows = four_rows();
        let out = resolve(&mut rows, &mut cs, &[]);
        assert!(!out.changed);
        assert_eq!(rows, four_rows());
        let mut withdrawn = accept("par");
        withdrawn.revoked_at = Some("t".into());
        let out = resolve(&mut rows, &mut cs, &[withdrawn]);
        assert!(!out.changed);
        assert_eq!(rows, four_rows());
    }

    fn trigger_env() -> RuleConvention {
        RuleConvention {
            repo: REPO.into(),
            rule_id: "ARCH-TRIGGER-ENV-1".into(),
            default_option_id: Some("git-ref".into()),
            judged_option_id: Some("git-ref".into()),
            observed_option_id: None,
            assessed_places: Some(2),
            places_recorded: true,
            options: vec![
                opt("git-ref", "Git ref", Some(1), &[("ci.yml", 3)]),
                opt("manual", "Manual", Some(1), &[("deploy.yml", 8)]),
            ],
            standard: StandardState {
                proposal: Some(Proposal {
                    option_id: "git-ref".into(),
                    basis: ProposalBasis::RuleDefault,
                }),
                ..StandardState::default()
            },
            finder_rows: Vec::new(),
            ..RuleConvention::default()
        }
    }

    #[test]
    fn accepting_on_a_split_swaps_the_open_row_for_one_departure_and_leave_to_client_keeps_one_question(
    ) {
        let mut no_conv = Finding {
            repo: REPO.into(),
            rule_id: "ARCH-TRIGGER-ENV-1".into(),
            severity: "info".into(),
            snippet: "x".into(),
            kind: Some(FindingKind::NoConvention(NoConventionKind {
                observed_options: vec![],
                left_to_client: false,
            })),
            ..Finding::default()
        };
        no_conv.site_key = "nk".into();
        let mut rows = vec![no_conv.clone()];
        let mut cs = vec![trigger_env()];
        let mut r = accept("git-ref");
        r.rule_id = "ARCH-TRIGGER-ENV-1".into();
        resolve(&mut rows, &mut cs, &[r]);
        assert!(!rows
            .iter()
            .any(|f| matches!(f.kind, Some(FindingKind::NoConvention(_)))));
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].path, "deploy.yml");
        assert_eq!(cs[0].standard.conforming_places, 1);

        let mut rows = vec![no_conv];
        let mut cs = vec![trigger_env()];
        let mut l = ruling(StandardChoice::LeaveToClient);
        l.rule_id = "ARCH-TRIGGER-ENV-1".into();
        resolve(&mut rows, &mut cs, &[l]);
        assert_eq!(rows.len(), 1);
        match &rows[0].kind {
            Some(FindingKind::NoConvention(k)) => assert!(k.left_to_client),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn places_counted_but_not_listed_become_one_row_with_no_location() {
        let mut c = hearth(true);
        c.options[1] = opt(
            "seq",
            "Sequential",
            Some(15),
            &[
                ("a.ts", 1),
                ("a.ts", 2),
                ("a.ts", 3),
                ("a.ts", 4),
                ("a.ts", 5),
                ("a.ts", 6),
                ("a.ts", 7),
                ("a.ts", 8),
                ("a.ts", 9),
                ("a.ts", 10),
            ],
        );
        c.assessed_places = Some(16);
        let mut cs = vec![c];
        let mut rows = Vec::new();
        resolve(&mut rows, &mut cs, &[accept("par")]);
        let rem: Vec<_> = rows.iter().filter(|f| f.path.is_empty()).collect();
        assert_eq!(rem.len(), 1);
        assert!(
            rem[0].snippet.starts_with("5 more places follow"),
            "{}",
            rem[0].snippet
        );
        assert_eq!(cs[0].standard.departing_places, 15);
    }

    /// #1129: the remainder row is client text (the workbook, the JSON and the PDF print its
    /// snippet and detail), so it says "inspection", never "scan".
    #[test]
    fn a_remainder_row_says_the_inspection_did_not_record_where() {
        let mut c = hearth(true);
        c.options[1] = opt("seq", "Sequential", Some(3), &[("a.ts", 1)]);
        c.assessed_places = Some(4);
        let mut cs = vec![c];
        let mut rows = Vec::new();
        resolve(&mut rows, &mut cs, &[accept("par")]);
        let rem: Vec<_> = rows.iter().filter(|f| f.path.is_empty()).collect();
        assert_eq!(rem.len(), 1, "{rows:?}");
        assert_eq!(
            rem[0].snippet,
            "2 more places follow \"Sequential\". This inspection did not record where."
        );
        assert!(
            rem[0].detail.starts_with(
                "2 more places follow \"Sequential\". This inspection did not record where. "
            ),
            "{}",
            rem[0].detail
        );
    }

    fn old_report() -> crate::onboard::ScanReport {
        let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
        let view = |id: &str, label: &str| crate::onboard::RuleOptionView {
            id: id.into(),
            label: label.into(),
            directive: "d".into(),
            why: String::new(),
            violates: false,
        };
        let mut p = |id: &str, def: &str, opts: Vec<crate::onboard::RuleOptionView>| {
            let mut v = serde_json::json!({"id": id, "title": id, "kind": "review", "verification": "draft", "scope": "repo-local", "enforcement_point": "content", "repos": [], "placement": "p", "finding_count": 0, "recommended": false});
            v["default_option"] = serde_json::json!(def);
            let mut pr: crate::onboard::ProposedRule = serde_json::from_value(v).unwrap();
            pr.options = opts;
            report.proposed_rules.push(pr);
        };
        p(
            RULE,
            "par",
            vec![
                view("par", "Run in parallel"),
                view("seq", "Sequential awaits by default"),
            ],
        );
        p(
            "ARCH-TRIGGER-ENV-1",
            "git-ref",
            vec![view("git-ref", "Git ref"), view("manual", "Manual")],
        );
        report.recommendations_by_repo = vec![
            crate::ai_audit::RuleRecommendation {
                rule_id: RULE.into(),
                repo: REPO.into(),
                recommended_option_id: "seq".into(),
                assessed_sites: Some(5),
                ..crate::ai_audit::RuleRecommendation::default()
            },
            crate::ai_audit::RuleRecommendation {
                rule_id: "ARCH-TRIGGER-ENV-1".into(),
                repo: REPO.into(),
                recommended_option_id: "git-ref".into(),
                no_convention: true,
                assessed_sites: Some(2),
                observed_options: vec![
                    ObservedOptionUsage {
                        option_id: "git-ref".into(),
                        label: "Git ref".into(),
                        sites: Some(1),
                    },
                    ObservedOptionUsage {
                        option_id: "manual".into(),
                        label: "Manual".into(),
                        sites: Some(1),
                    },
                ],
                ..crate::ai_audit::RuleRecommendation::default()
            },
        ];
        // The saved rows: keyed to the rule, tagged as departures from "sequential".
        for mut f in four_rows() {
            f.rule_id = RULE.into();
            f.site_key = camerata_api_types::site_key::site_key(REPO, &f.path, RULE, &f.snippet, 0);
            f.kind = Some(FindingKind::Deviation(DeviationKind {
                deviating_sites: 4,
                assessed_sites: Some(5),
                convention_option_id: Some("seq".into()),
                convention_label: "Sequential awaits by default".into(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }));
            report.findings.push(f);
        }
        report
    }

    #[test]
    fn upgrading_an_old_report_keeps_the_keys_and_stops_calling_the_rows_deviations() {
        let mut report = old_report();
        let keys: Vec<String> = report.findings.iter().map(|f| f.site_key.clone()).collect();
        upgrade(&mut report);
        assert_eq!(report.conventions.len(), 2);
        assert!(report.conventions.iter().all(|c| !c.places_recorded));
        assert_eq!(
            keys,
            report
                .findings
                .iter()
                .map(|f| f.site_key.clone())
                .collect::<Vec<_>>()
        );
        assert!(report
            .findings
            .iter()
            .all(|f| f.kind == Some(FindingKind::Defect)));
        let hearth = report
            .conventions
            .iter()
            .find(|c| c.rule_id == RULE)
            .unwrap();
        assert!(hearth
            .finder_rows
            .iter()
            .all(|r| r.option_basis == OptionBasis::Unknown));
        let env = report
            .conventions
            .iter()
            .find(|c| c.rule_id == "ARCH-TRIGGER-ENV-1")
            .unwrap();
        assert_eq!(
            env.standard.proposal.as_ref().unwrap().basis,
            ProposalBasis::RuleDefault
        );
    }

    #[test]
    fn upgrade_then_accept_makes_the_same_four_keys_departures() {
        let mut report = old_report();
        let keys: Vec<String> = report.findings.iter().map(|f| f.site_key.clone()).collect();
        upgrade(&mut report);
        let mut rows = report.findings.clone();
        resolve(&mut rows, &mut report.conventions, &[accept("par")]);
        let dep: Vec<String> = departures(&rows)
            .iter()
            .map(|f| f.site_key.clone())
            .collect();
        assert_eq!(dep.len(), 4);
        for k in &keys {
            assert!(dep.contains(k), "{k}");
        }
    }

    #[test]
    fn upgrade_of_the_trigger_env_shape_plus_accept_gives_one_row_with_no_location() {
        let mut report = old_report();
        report.findings.clear();
        upgrade(&mut report);
        let mut rows = Vec::new();
        let mut r = accept("git-ref");
        r.rule_id = "ARCH-TRIGGER-ENV-1".into();
        resolve(&mut rows, &mut report.conventions, &[r]);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(rows[0].path.is_empty());
        assert!(rows[0]
            .snippet
            .starts_with("1 more place follows \"Manual\""));
    }

    /// A rule that only notes: two thirds use one way, others another, and nothing departs. Not
    /// for a listed place, a counted one, one that could not be checked or a finder's own row, and
    /// not after the reviewer accepted a way either. The note stays.
    #[test]
    fn under_a_note_only_rule_nothing_departs_and_the_note_stays() {
        let mut c = hearth(true);
        c.standard.option_id = Some("par".into());
        c.options[1] = opt("seq", "One by one", Some(4), &[("b.ts", 2), ("b.ts", 9)]);
        c.options[1].places[1].checked = false;
        assert!(!departure_rows(&c, &four_rows()).is_empty(), "the control");
        c.note_only = true;
        for judged in [Some("seq".to_string()), Some("par".to_string()), None] {
            c.judged_option_id = judged;
            assert_eq!(departure_rows(&c, &four_rows()), Vec::new());
            assert_eq!(held_place_rows(&c, &[], "t"), Vec::new());
        }
        let mut set_aside = four_rows()[0].clone();
        set_aside.rule_id = RULE.into();
        crate::engine_discard::mark(&mut set_aside, crate::engine_discard::NO_CONVENTION);
        for option in ["par", "seq"] {
            let mut cs = vec![c.clone()];
            let mut rows = Vec::new();
            resolve_with_discarded(
                &mut rows,
                &mut cs,
                &[accept(option)],
                std::slice::from_ref(&set_aside),
            );
            assert_eq!(rows.len(), 1, "{option}: {rows:?}");
            assert!(
                matches!(rows[0].kind, Some(FindingKind::ConventionObserved(_))),
                "{rows:?}"
            );
            assert!(rows[0].detail.ends_with(crate::note_only::NOTE), "{rows:?}");
            assert_eq!(cs[0].standard.departing_places, 0);
        }
    }

    /// Design section 3: a finder row whose option is unknown departs only when the standard IS the
    /// judged option (it broke that option by definition); against any other standard it is the
    /// finder's own problem and stays so.
    #[test]
    fn a_finder_row_with_an_unknown_option_departs_only_from_the_judged_option() {
        let three = || {
            let mut c = hearth(false);
            c.observed_option_id = None;
            c.standard = StandardState::default();
            c.options = vec![
                opt("par", "Run in parallel", Some(1), &[]),
                opt("seq", "Sequential awaits by default", Some(2), &[]),
                opt("third", "Third way", Some(2), &[]),
            ];
            c
        };
        let row = || vec![finder("elsewhere.ts", 5, RULE, 1)];
        assert_eq!(
            option_of_row(&row()[0], &three()),
            (None, OptionBasis::Unknown)
        );
        // The standard is the judged option: the row departs.
        let (mut rows, mut cs) = (row(), vec![three()]);
        resolve(&mut rows, &mut cs, &[accept("par")]);
        let is_departure = |rows: &[Finding]| {
            rows.iter().any(|r| {
                r.path == "elsewhere.ts" && matches!(r.kind, Some(FindingKind::Deviation(_)))
            })
        };
        assert!(is_departure(&rows), "{rows:?}");
        assert_eq!(cs[0].finder_rows[0].status, PlaceStatus::Departs);
        // The standard is another option: the row is the finder's own problem again.
        let (mut rows, mut cs) = (row(), vec![three()]);
        resolve(&mut rows, &mut cs, &[accept("seq")]);
        assert!(!is_departure(&rows), "{rows:?}");
        assert_eq!(cs[0].finder_rows[0].status, PlaceStatus::NoStandard);
    }

    #[test]
    fn a_split_with_no_choice_is_counted_once_by_the_shared_function() {
        let split = vec![trigger_env(), hearth(false)];
        assert_eq!(split_rules_without_choice(&split).len(), 1);
        let mut left = trigger_env();
        left.standard.left_to_client = true;
        assert!(split_rules_without_choice(&[left]).is_empty());
        let mut noted = trigger_env();
        noted.note_only = true;
        assert!(split_rules_without_choice(&[noted]).is_empty());
    }

    fn unchecked(mut o: OptionCensus) -> OptionCensus {
        for p in &mut o.places {
            p.checked = false;
            p.text = String::new();
        }
        o
    }

    fn held_for<'a>(rows: &'a [Finding], path: &str, line: usize) -> Vec<&'a Finding> {
        rows.iter()
            .filter(|f| f.rule_id == "AI-OPEN-QUESTION" && f.path == path && f.line == line)
            .collect()
    }

    /// Review item 1: a split has no standard at scan time, so a listed place that could not be
    /// checked got no held question. Once the reviewer accepts the other option it departs, and
    /// it must come back as a held question (not vanish into the remainder count).
    #[test]
    fn an_unchecked_place_that_departs_after_accepting_on_a_split_becomes_a_held_question() {
        let mut c = trigger_env();
        c.options[1] = unchecked(c.options[1].clone());
        let mut rows = Vec::new();
        let mut cs = vec![c];
        let mut r = accept("git-ref");
        r.rule_id = "ARCH-TRIGGER-ENV-1".into();
        resolve(&mut rows, &mut cs, &[r]);
        assert_eq!(held_for(&rows, "deploy.yml", 8).len(), 1, "{rows:?}");
        assert!(
            rows.iter().all(|f| !f.path.is_empty()),
            "no remainder: {rows:?}"
        );
        assert!(
            !rows
                .iter()
                .any(|f| matches!(f.kind, Some(FindingKind::ConventionObserved(_)))),
            "a departure exists, so the rule is not 'followed with zero violations': {rows:?}"
        );
    }

    /// Review item 1, the A2 case: a place of the rule's default is no departure while the standard
    /// is only observed; the reviewer then accepts the observed option and it departs.
    #[test]
    fn an_unchecked_rule_default_place_becomes_a_held_question_after_accepting_the_observed_option()
    {
        let mut c = hearth(true);
        c.options[0] = unchecked(opt("par", "Run in parallel", Some(1), &[("x.ts", 3)]));
        c.options[1] = opt(
            "seq",
            "Sequential awaits by default",
            Some(4),
            &[("a.ts", 1)],
        );
        let mut rows = Vec::new();
        let mut cs = vec![c];
        resolve(&mut rows, &mut cs, &[accept("seq")]);
        assert_eq!(held_for(&rows, "x.ts", 3).len(), 1, "{rows:?}");
        // Asked twice (the scan already holds it): still one.
        let mut again = rows.clone();
        let mut cs2 = cs.clone();
        resolve(&mut again, &mut cs2, &[accept("seq")]);
        assert_eq!(held_for(&again, "x.ts", 3).len(), 1, "{again:?}");
    }

    /// Review item 2: a conforming finder row whose line range also holds a place of a departing
    /// option must not hide that place.
    #[test]
    fn a_conforming_finder_row_does_not_swallow_a_departing_place_in_its_range() {
        let mut c = hearth(true);
        c.options = vec![
            opt(
                "seq",
                "Sequential awaits by default",
                Some(1),
                &[("a.ts", 10)],
            ),
            opt("par", "Run in parallel", Some(1), &[("a.ts", 11)]),
        ];
        c.assessed_places = Some(2);
        let mut row = finder("a.ts", 10, "SPIRIT-OPTIMIZE-1", 1);
        row.captures.insert(
            crate::ai_audit::agent_finder::reply::FINDER_END_LINE_CAPTURE.into(),
            "12".into(),
        );
        let mut rows = vec![row];
        let mut cs = vec![c];
        resolve(&mut rows, &mut cs, &[accept("seq")]);
        assert_eq!(
            cs[0].finder_rows[0].status,
            PlaceStatus::Departs,
            "{:?}",
            cs[0].finder_rows
        );
        assert!(
            rows.iter().any(|f| f.rule_id == RULE
                && f.captures.contains_key(CONVENTION_PLACE_CAPTURE)
                && f.path == "a.ts"),
            "the departing place is still a row: {rows:?}"
        );
    }

    /// Review item 14: the information row of an observed standard says "consistently, zero
    /// violations" only when no place follows the rule's default instead.
    #[test]
    fn the_observed_row_does_not_claim_consistency_beside_places_of_the_rule_default() {
        let c = hearth(true);
        let standard = c.options[1].clone();
        let text = observed_row(&c, &standard).detail;
        assert!(
            !text.contains("consistently") && !text.contains("Zero violations"),
            "{text}"
        );
        assert!(
            text.contains("1 place follows the rule's default instead"),
            "{text}"
        );
        let mut clean = hearth(true);
        clean.options[0].count = Some(0);
        let text = observed_row(&clean, &clean.options[1].clone()).detail;
        assert!(text.contains("consistently follows"), "{text}");
    }

    /// A report saved while every such row was called consistent.
    #[test]
    fn loading_a_saved_inspection_corrects_a_convention_that_was_called_consistent() {
        let c = hearth(true);
        let mut row = observed_row(&c, &c.options[1].clone());
        row.detail = format!(
            "{} Reported so the convention can be adopted. 4 of the 5 places checked follow \"{}\".",
            followed_sentence(&c.options[1].label, RULE, 4, 0),
            c.options[1].label
        );
        let Some(FindingKind::ConventionObserved(kind)) = &mut row.kind else {
            panic!("{row:?}");
        };
        kind.other_places = 0;
        kind.checked_places = None;
        kind.differs_from_default = None;
        let mut report = old_report();
        report.findings = vec![row];
        report.conventions = vec![c];
        upgrade(&mut report);
        let row = report.findings[0].clone();
        assert!(
            !row.detail.contains("consistently") && !row.detail.contains("Zero violations"),
            "{}",
            row.detail
        );
        assert!(
            row.detail
                .contains("1 place follows the rule's default instead"),
            "{}",
            row.detail
        );
        let Some(FindingKind::ConventionObserved(kind)) = &row.kind else {
            panic!("{row:?}");
        };
        assert_eq!((kind.other_places, kind.checked_places), (1, Some(5)));
        assert_eq!(
            kind.differs_from_default.as_deref(),
            Some("Run in parallel")
        );
        upgrade(&mut report);
        assert_eq!(report.findings[0], row, "a second load changes nothing");
    }

    /// The sentence word for word as an older inspection saved it.
    fn saved_before(label: &str) -> String {
        format!(
            "The codebase consistently follows \"{label}\" for {RULE}. Zero violations were \
             observed this scan. Reported so the convention can be adopted as an explicit decision \
             and enforced going forward."
        )
    }

    /// The older ending is corrected like today's: a place that does it another way means the
    /// convention is not followed consistently.
    #[test]
    fn a_saved_row_with_the_older_ending_is_corrected_too() {
        let c = hearth(true);
        let mut row = observed_row(&c, &c.options[1].clone());
        row.detail = saved_before(&c.options[1].label);
        let mut report = old_report();
        report.findings = vec![row];
        report.conventions = vec![c.clone()];
        upgrade(&mut report);
        let detail = report.findings[0].detail.clone();
        assert!(
            !detail.contains("consistently") && !detail.contains("Zero violations"),
            "{detail}"
        );
        assert!(
            detail.starts_with(&followed_sentence(&c.options[1].label, RULE, 4, 1)),
            "{detail}"
        );
        assert!(!detail.contains("scan"), "{detail}");
        upgrade(&mut report);
        assert_eq!(
            report.findings[0].detail, detail,
            "a second load changes nothing"
        );
    }

    /// With every place following it, the sentence stands and only its ending is put in today's
    /// words; the same for a row whose rule has no record.
    #[test]
    fn the_older_ending_reads_in_todays_words_when_the_sentence_is_true() {
        let mut c = hearth(true);
        c.options[0].count = Some(0);
        let mut row = observed_row(&c, &c.options[1].clone());
        row.detail = saved_before(&c.options[1].label);
        let today = followed_sentence(&c.options[1].label, RULE, 4, 0);
        for records in [vec![c], Vec::new()] {
            let mut rows = vec![row.clone()];
            complete_observed_rows(&mut rows, &records);
            assert!(rows[0].detail.starts_with(&today), "{}", rows[0].detail);
            assert!(!rows[0].detail.contains("scan"), "{}", rows[0].detail);
        }
    }

    #[test]
    fn a_convention_that_every_place_follows_keeps_its_words() {
        let mut c = hearth(true);
        c.options[0].count = Some(0);
        let mut rows = vec![observed_row(&c, &c.options[1].clone())];
        let detail = rows[0].detail.clone();
        complete_observed_rows(&mut rows, &[c]);
        assert_eq!(rows[0].detail, detail);
        assert!(detail.contains("consistently follows"), "{detail}");
    }

    /// A row saved while a listed place that is not in the file was counted as one that does it
    /// another way.
    #[test]
    fn loading_a_saved_inspection_tells_a_question_from_a_place_done_another_way() {
        let mut c = hearth(true);
        c.options[0].count = Some(0);
        let mut queue = opt("queue", "Work goes to a queue", Some(1), &[("gone.ts", 99)]);
        queue.places[0].checked = false;
        c.options.push(queue);
        let label = c.options[1].label.clone();
        let mut row = observed_row(&c, &c.options[1].clone());
        row.detail = format!(
            "{} 4 of the 5 places checked follow \"{label}\". 1 place does it another way.",
            followed_sentence(&label, RULE, 4, 1),
        );
        let mut rows = vec![row];
        complete_observed_rows(&mut rows, &[c.clone()]);
        let detail = rows[0].detail.clone();
        assert_eq!(
            detail,
            format!(
                "The codebase mostly follows \"{label}\" for {RULE}. 4 of the 4 places checked \
                 follow \"{label}\". 1 place could not be checked and is a question of its own."
            )
        );
        complete_observed_rows(&mut rows, &[c]);
        assert_eq!(rows[0].detail, detail, "a second load changes nothing");
    }

    /// Two places of the standard, and one of them is listed under another accepted way too. `wrong`
    /// lists it under a way that is always wrong as well.
    fn listed_twice(wrong: bool) -> RuleConvention {
        let mut c = hearth(true);
        c.options = vec![
            opt("queue", "Work goes to a queue", Some(1), &[("a.ts", 4)]),
            opt("par", "Run in parallel", Some(0), &[]),
            opt(
                "seq",
                "One after the other",
                Some(2),
                &[("a.ts", 4), ("a.ts", 9)],
            ),
        ];
        if wrong {
            let mut lost = opt("lost", "Started and forgotten", Some(1), &[("a.ts", 4)]);
            lost.violates = true;
            c.options.push(lost);
        }
        c.assessed_places = Some(3);
        c
    }

    /// A place that is listed under the followed way and under another accepted one is right, so it
    /// has no row, and no sentence counts it as one that is done another way.
    #[test]
    fn a_place_listed_under_a_right_way_too_has_no_row_and_counts_once() {
        let mut c = listed_twice(false);
        for source in [StandardSource::Observed, StandardSource::Reviewer] {
            c.standard.source = source;
            assert!(departure_rows(&c, &[]).is_empty());
            assert_eq!(places_done_another_way(&c, &[]), 0);
            assert_eq!(places_counted_beyond(&c), 1);
            let row = observed_row(&c, &c.options[2]);
            assert!(!row.detail.contains("another way"), "{}", row.detail);
            let Some(FindingKind::ConventionObserved(kind)) = &row.kind else {
                panic!("{row:?}")
            };
            assert_eq!((kind.other_places, kind.checked_places), (0, Some(2)));
        }
        // A problem of another rule there says nothing about the way.
        let rows = [finder("a.ts", 4, "OTHER-1", 1)];
        assert!(departure_rows(&c, &rows).is_empty());
        // One more place of the other way is counted, and only that one.
        c.options[0] = opt("queue", "Work goes to a queue", Some(2), &[("a.ts", 4)]);
        assert_eq!(departure_rows(&c, &[]).len(), 1, "the one with no place");
        assert_eq!(places_done_another_way(&c, &[]), 1);
        let detail = observed_row(&c, &c.options[2]).detail;
        assert!(
            detail.ends_with(" 1 place does it another way."),
            "{detail}"
        );
    }

    #[test]
    fn a_wrong_place_that_is_listed_under_a_right_way_too_keeps_its_row() {
        let mut c = listed_twice(true);
        for standard in [Some("seq"), Some("queue"), None] {
            c.standard.option_id = standard.map(str::to_string);
            let rows = departure_rows(&c, &[]);
            let wrong: Vec<usize> = (rows.iter().filter(|f| is_wrong_way_row(f)))
                .map(|f| f.line)
                .collect();
            assert_eq!(wrong, [4], "{standard:?}: {rows:?}");
        }
    }

    /// A row saved while such a place was counted under both ways gets the true sentence.
    #[test]
    fn loading_a_saved_inspection_counts_a_place_under_two_ways_once() {
        let c = listed_twice(false);
        let label = c.options[2].label.clone();
        let mut row = observed_row(&c, &c.options[2]);
        row.detail = format!(
            "{} 2 of the 3 places checked follow \"{label}\". 1 place does it another way.",
            followed_sentence(&label, RULE, 2, 1),
        );
        let mut rows = vec![row];
        for load in ["first", "second"] {
            complete_observed_rows(&mut rows, std::slice::from_ref(&c));
            assert_eq!(
                rows[0].detail,
                format!(
                    "{} 2 of the 2 places checked follow \"{label}\".",
                    followed_sentence(&label, RULE, 2, 0)
                ),
                "{load} load"
            );
        }
    }

    /// An option can be counted without a listed place, so nothing departs in a row of its own.
    #[test]
    fn the_observed_row_names_every_place_that_is_done_another_way() {
        let mut c = hearth(true);
        c.options
            .push(opt("queue", "Work goes to a queue", Some(2), &[]));
        c.assessed_places = Some(7);
        let seq = c.options[1].clone();
        let row = observed_row(&c, &seq);
        assert!(!row.detail.contains("consistently"), "{}", row.detail);
        assert!(
            row.detail.contains("2 places do it another way."),
            "{}",
            row.detail
        );
        let Some(FindingKind::ConventionObserved(kind)) = &row.kind else {
            panic!("{row:?}");
        };
        assert_eq!(kind.other_places, 3);
        // The same when the reviewer set the convention: every other option departs from it.
        c.standard.source = StandardSource::Reviewer;
        let text = observed_row(&c, &seq).detail;
        assert!(!text.contains("No exceptions found"), "{text}");
        assert!(
            text.contains("4 of the 7 places checked follow it."),
            "{text}"
        );
        // With a minority on the standard, not even "mostly" is true.
        let few = followed_sentence("A", "R-1", 2, 4);
        assert!(few.starts_with("Part of the codebase follows"), "{few}");
    }

    /// #1129: the client reads this row, and the report calls the work an inspection.
    #[test]
    fn the_observed_row_says_zero_violations_in_this_inspection() {
        let mut clean = hearth(true);
        clean.options[0].count = Some(0);
        let text = observed_row(&clean, &clean.options[1].clone()).detail;
        assert!(
            text.ends_with("Zero violations were observed in this inspection."),
            "{text}"
        );
    }

    fn set_aside(path: &str, line: usize) -> Finding {
        let mut f = Finding {
            repo: REPO.into(),
            path: path.into(),
            line,
            rule_id: "ARCH-TRIGGER-ENV-1".into(),
            severity: "medium".into(),
            snippet: format!("detector row at {path}:{line}"),
            detail: "d".into(),
            located: true,
            ..Finding::default()
        };
        crate::engine_discard::mark(&mut f, crate::engine_discard::NO_CONVENTION);
        f
    }

    fn accept_env(option: &str) -> StandardRuling {
        let mut r = accept(option);
        r.rule_id = "ARCH-TRIGGER-ENV-1".into();
        r
    }

    /// The rule's own id can start with `AI-`: its set-aside rows come back too.
    #[test]
    fn library_ai_rule_rows_that_were_set_aside_come_back() {
        let id = "AI-APP-FAILURE-HANDLED-1";
        for row_id in [id.to_string(), format!("AI-{id}")] {
            let mut aside = set_aside("elsewhere.yml", 20);
            aside.rule_id = row_id;
            let mut convention = trigger_env();
            convention.rule_id = id.into();
            let mut ruling = accept("git-ref");
            ruling.rule_id = id.into();
            let (mut rows, mut cs) = (Vec::new(), vec![convention]);
            resolve_with_discarded(&mut rows, &mut cs, &[ruling], &[aside]);
            assert!(rows.iter().any(|f| f.path == "elsewhere.yml"), "{rows:?}");
        }
    }

    /// Round 2 item 3: a detector row the scan set aside (no convention) at a place the census never
    /// counted comes back when the reviewer accepts: a departure when the accepted option is the
    /// judged one, else a held question. A place the census listed is not made twice.
    #[test]
    fn a_set_aside_detector_row_comes_back_after_accepting() {
        let aside = vec![set_aside("elsewhere.yml", 20), set_aside("deploy.yml", 8)];
        // The judged option (git-ref) is accepted: a departure at the place.
        let (mut rows, mut cs) = (Vec::new(), vec![trigger_env()]);
        resolve_with_discarded(&mut rows, &mut cs, &[accept_env("git-ref")], &aside);
        let at = |rows: &[Finding], p: &str| {
            rows.iter()
                .filter(|f| f.path == p)
                .cloned()
                .collect::<Vec<_>>()
        };
        let back = at(&rows, "elsewhere.yml");
        assert_eq!(back.len(), 1, "{rows:?}");
        assert!(back[0].captures.contains_key(CONVENTION_PLACE_CAPTURE));
        // Round 3 item 1: another rule's row at the same place and snippet is not this row.
        let other = Finding {
            repo: REPO.into(),
            path: "elsewhere.yml".into(),
            line: 20,
            rule_id: "OTHER-1".into(),
            snippet: "detector row at elsewhere.yml:20".into(),
            ..Finding::default()
        };
        let (mut rows2, mut cs2) = (vec![other], vec![trigger_env()]);
        resolve_with_discarded(&mut rows2, &mut cs2, &[accept_env("git-ref")], &aside);
        assert!(
            rows2
                .iter()
                .any(|f| f.rule_id == "ARCH-TRIGGER-ENV-1" && f.path == "elsewhere.yml"),
            "the departure is not dropped as a duplicate of another rule's row: {rows2:?}"
        );
        assert!(
            matches!(back[0].kind, Some(FindingKind::Deviation(_))),
            "{:?}",
            back[0].kind
        );
        // The listed place (deploy.yml:8, option manual) is its own departure row, once.
        assert_eq!(at(&rows, "deploy.yml").len(), 1, "{rows:?}");
        // Another option is accepted: the place's option is not known, so a held question.
        let (mut rows, mut cs) = (Vec::new(), vec![trigger_env()]);
        resolve_with_discarded(&mut rows, &mut cs, &[accept_env("manual")], &aside);
        let back = at(&rows, "elsewhere.yml");
        assert_eq!(back.len(), 1, "{rows:?}");
        assert_eq!(back[0].rule_id, "AI-OPEN-QUESTION");
        assert!(back[0].needs_review);
        assert!(
            back[0]
                .snippet
                .starts_with("An automatic check found a problem at this place (")
                && back[0]
                    .snippet
                    .ends_with("It was held for review because the rule had no convention yet."),
            "{}",
            back[0].snippet
        );
        assert!(!back[0].detail.contains("set aside") && !back[0].snippet.contains("set aside"));
        assert!(!back[0].site_key.is_empty() || !rows.iter().any(|r| !r.site_key.is_empty()));
    }

    /// Round 2 item 4: a held question's key belongs to its place and option, so after the reviewer
    /// rules again a decision never moves to a different place; and rule ids match exactly.
    #[test]
    fn held_question_keys_follow_the_place_and_the_rule_matches_exactly() {
        let mut c = trigger_env();
        c.options[0] = unchecked(opt("git-ref", "Git ref", Some(1), &[("f.ts", 12)]));
        c.options[1] = unchecked(opt("manual", "Manual", Some(1), &[("f.ts", 9)]));
        let key_at = |accepted: &str, line: usize| {
            // A keyed report: one unrelated row with a key, so the rows made get keys too.
            let keyed = Finding {
                site_key: "unrelated".into(),
                ..Finding::default()
            };
            let (mut rows, mut cs) = (vec![keyed], vec![c.clone()]);
            let mut r = accept(accepted);
            r.rule_id = "ARCH-TRIGGER-ENV-1".into();
            resolve(&mut rows, &mut cs, &[r]);
            rows.iter()
                .find(|f| f.rule_id == "AI-OPEN-QUESTION" && f.line == line)
                .map(|f| f.site_key.clone())
        };
        // Accept git-ref: the place at line 9 (manual) is held. Accept manual: the place at line 12.
        let mut ruled = c.clone();
        ruled.standard = StandardState {
            option_id: Some("git-ref".into()),
            source: StandardSource::Reviewer,
            ..StandardState::default()
        };
        let held = held_place_rows(&ruled, &[], "");
        assert!(
            held.iter().any(|(_, f)| f.snippet
                == "This listed place could not be checked for ARCH-TRIGGER-ENV-1 (option \"Manual\", line 9)."),
            "{:?}",
            held.iter().map(|(_, f)| f.snippet.clone()).collect::<Vec<_>>()
        );
        let nine = key_at("git-ref", 9).expect("held at 9");
        let twelve = key_at("manual", 12).expect("held at 12");
        assert_ne!(nine, twelve, "different places never share a key");
        assert_eq!(Some(nine), key_at("git-ref", 9), "and a key is stable");
        // X-1 is not X-10.
        let mut other = c.clone();
        other.rule_id = "ARCH-TRIGGER-ENV-10".into();
        let held_for_10 = held_place_rows(&other, &[], "");
        let made = held_place_rows(&c, &[], "");
        let none_missing = held_place_rows(
            &c,
            &held_for_10
                .iter()
                .map(|(_, f)| f.clone())
                .collect::<Vec<_>>(),
            "",
        );
        assert_eq!(
            made.len(),
            none_missing.len(),
            "a row of X-10 does not stand for X-1"
        );
    }

    /// Round 2 item 5: a row whose range holds places of two options is labeled with the one that
    /// departs, never with the standard.
    #[test]
    fn a_mixed_range_row_is_labeled_with_the_departing_option() {
        let mut c = hearth(true);
        c.options = vec![
            opt(
                "seq",
                "Sequential awaits by default",
                Some(1),
                &[("a.ts", 10)],
            ),
            opt("par", "Run in parallel", Some(1), &[("a.ts", 11)]),
        ];
        c.assessed_places = Some(2);
        let mut row = finder("a.ts", 10, "SPIRIT-OPTIMIZE-1", 1);
        row.captures
            .insert(FINDER_END_LINE_CAPTURE.into(), "12".into());
        let (mut rows, mut cs) = (vec![row], vec![c]);
        resolve(&mut rows, &mut cs, &[accept("seq")]);
        let dep = rows
            .iter()
            .find(|f| f.rule_id == RULE && f.captures.contains_key(CONVENTION_PLACE_CAPTURE))
            .expect("a departure row");
        assert_eq!(dep.captures[CONVENTION_PLACE_CAPTURE], "par");
        assert!(
            dep.detail.contains("uses \"Run in parallel\""),
            "{}",
            dep.detail
        );
        assert_eq!(cs[0].finder_rows[0].option_id.as_deref(), Some("par"));
    }
}
