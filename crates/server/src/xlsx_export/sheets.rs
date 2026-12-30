//! The sheets of the client workbook.
//!
//! # Fold map (which old sheet became which)
//!
//! | Old sheet | New sheet |
//! |---|---|
//! | Remediation plan | Fix plan |
//! | All Findings, the Primary rows of Sites, the per-area sheets (one for each area) | All problems (the Area column filters what a per-area sheet showed) |
//! | Every row of Sites | All source rows |
//! | Held rows (the held-for-review part of All Findings) | Needs a decision |
//! | Conventions | Your conventions |
//! | Deviations | Departures |
//! | Dependencies | Dependencies (its coverage notes moved to Not checked) |
//! | Coverage: the per-rule table and the Rules applied block | Rules checked |
//! | Coverage: the could-not-complete, not-run and not-reviewed blocks | Not checked |
//! | Patterns across services | Patterns across services |
//! | False Positives, Thrown out by the engine | Ruled out |
//! | Index | Start here (the counts and the cover facts) and Glossary (the legend) |
//! | Tree | How problems were grouped |
//! | Decisions | Reviewer decisions |
//!
//! Every name comes from [`super::vocabulary`]; nothing here spells a sheet or a shared column
//! for itself.

use crate::report_export::rule_results::{GapKind, RuleResult};
use camerata_api_types::checks;
use std::collections::{BTreeMap, HashMap};

use rust_xlsxwriter::{Color, Workbook, XlsxError};

use super::subgroups::FixFacts;
use super::tables::{Cell, Col, Table};
use super::vocabulary as v;
use super::{
    flagged_here_notes, kind_sheet, rule_title, severity_rank, site_list_cell, site_locations,
    title_case, CappedSheet, ConventionRow, CoverageRow, DepRow, DeviationGroupRow, FindingRow,
    Formats, KindSheet, NotAssessedRow, RulesAppliedRow, SiteParent, SiteRow,
};
use crate::report_export::Disposition;
use crate::report_export::{ToolNote, ToolNoteKind};
use crate::review_tree::{place_list, FixClass, Listed, Standing};

// ── Which rows are problems, and in what order ──────────────────────────────────────────

/// One place of the All problems sheet: the row that stands for it and every row at it, whatever
/// the rule. Nothing is dropped: the rows behind the representative are on All source rows and
/// their rules are listed on the place's own row.
pub(super) struct PlaceRows<'a> {
    /// The row that heads the place: the row that carries the others (the engine's best-ranked
    /// row there), or the first of its rows in export order when none carries.
    pub rep: &'a FindingRow,
    /// Every row at the place, the representative first.
    pub members: Vec<&'a FindingRow>,
}

/// THE seam for the problems of every sheet except All source rows: one entry for each place
/// (repo, file and line), listing every row there. A committed secret that six rules flag at one
/// line is one place, one row, six rules. Only All source rows repeats a problem.
pub(super) fn place_rows(rows: &[FindingRow]) -> Vec<PlaceRows<'_>> {
    // THE place rule groups the rows: the same function the counts object and the PDF's grid use.
    // Only which row STANDS for the place differs here.
    crate::review_tree::places_of(
        rows.iter()
            .filter(|r| !r.is_fp && kind_sheet(r) == KindSheet::Findings),
    )
    .into_iter()
    .map(|p| {
        let mut members = p.members;
        // The row that stands for the place is the one the engine ranks first (D2): the row the
        // others name in `carried_by`, so All problems, the review and the machine files agree
        // on who carries what. A place with no carrier is stood for by its first row with no
        // closing ruling (#333: an Ignored row ruled out by name hands the place to the next
        // rule, as the review and the machine files do), else its first row. The place is as
        // severe as its worst row whichever row carries it.
        let carrier = members
            .iter()
            .position(|r| {
                r.facts.carried_by.is_empty()
                    && members
                        .iter()
                        .any(|o| o.facts.carried_by == r.facts.site_id)
            })
            .or_else(|| {
                members.iter().position(|r| {
                    !matches!(
                        r.disposition_kind,
                        Some(Disposition::Ignored | Disposition::AwaitsClient)
                    )
                })
            });
        if let Some(at) = carrier {
            let head = members.remove(at);
            members.insert(0, head);
        }
        PlaceRows {
            rep: members[0],
            members,
        }
    })
    .collect()
}

/// The class of every place of `rows`, by the one place rule: the class the counts object, All
/// problems and every Fix take for the place. Keyed by [`crate::review_tree::place_key`].
pub(super) fn place_classes(
    rows: &[FindingRow],
) -> HashMap<(String, String, usize, String), FixClass> {
    place_rows(rows)
        .into_iter()
        .map(|p| {
            let (repo, path, line, rule) = crate::review_tree::place_key(
                &p.rep.repo,
                &p.rep.path,
                p.rep.line,
                &p.rep.rule_id,
                &p.rep.place_subject,
            );
            (
                (repo.to_string(), path.to_string(), line, rule.to_string()),
                crate::review_tree::class_of_place(p.members.iter().map(|m| m.bucket)),
            )
        })
        .collect()
}

/// THE predicate for "to do": a row is to do while its change is still to make, that is while no
/// reviewer, baseline record or waiver has accepted it (not the same as open, which only says no
/// closing ruling stands on the row; see `review_tree/places.rs`, "Open and to do"). A place that
/// waits for a decision is still a change to make (it is marked as needing a decision on the
/// plan), so a Fix is to do when any of its rows is (or it has a dependency advisory). An open
/// question that nobody settled is the exception: it names no change yet
/// ([`is_unsettled_question`]). The release gate mirrors it once, from the rows.
pub(super) fn row_is_to_do(row: &FindingRow) -> bool {
    !row.disposition_kind.is_some_and(Disposition::is_accepted) && !is_unsettled_question(row)
}

/// Whether the row is an open question nobody settled. It is no change to make, so no Fix, Task or
/// ticket holds it: it is listed on Needs a decision and counted there.
pub(super) fn is_unsettled_question(row: &FindingRow) -> bool {
    crate::review_tree::questions::is_unsettled(&row.rule_id, row.bucket)
}

/// [`row_is_to_do`] for a dependency advisory (#1691): its upgrade is still to make while no
/// reviewer, baseline record or waiver has accepted it.
pub(super) fn dep_is_to_do(dep: &DepRow) -> bool {
    dep.places.standing == Standing::ToDo
}

/// The Fixes that are fixes to do: those with a row to do ([`row_is_to_do`]) on All problems or an
/// advisory on Dependencies, including a Fix whose places wait for a decision (#626: the plan lists
/// it, marked as needing a decision, and the headline counts it). A Fix that holds only
/// conventions, or only rules that could not be completed, is no fix; nor is one whose places are
/// all accepted. The Fix plan, the tickets, the PDF's top three and the counts all keep the Fixes
/// in this set and no others, so a ticket is a plan row.
pub(super) fn fixes_with_problems(
    rows: &[FindingRow],
    sorted_deps: &[DepRow],
) -> std::collections::HashSet<String> {
    let mut ids: std::collections::HashSet<String> = place_rows(rows)
        .into_iter()
        .flat_map(|p| {
            p.members
                .into_iter()
                .filter(|r| row_is_to_do(r))
                .map(|r| r.facts.fix_id.clone())
        })
        .filter(|id| !id.is_empty())
        .collect();
    // An accepted advisory is no change to make, like any other accepted row; a Fix of only such
    // advisories is not a Fix to do.
    ids.extend(
        sorted_deps
            .iter()
            .filter(|d| dep_is_to_do(d))
            .map(|d| d.facts.fix_id.clone())
            .filter(|id| !id.is_empty()),
    );
    ids
}

/// Everything the sheets need to know about each other, worked out once: where a problem sits on
/// each sheet, so a link on one sheet can name a row of another.
pub(super) struct Layout<'a> {
    pub internal: bool,
    pub multi_repo: bool,
    /// The fixes in plan order: the fixes that have problems or dependency advisories to go to.
    /// A fix that holds only conventions, or only rules that could not be completed, is not a
    /// fix and is not here.
    pub plan: Vec<&'a FixFacts>,
    /// The problems in the order All problems prints them: one for each place.
    pub problems: Vec<&'a FindingRow>,
    /// Every row at a place, the representative first, by the representative's Row id.
    pub place_members: HashMap<String, Vec<&'a FindingRow>>,
    /// The Fix ids of a place in plan order, by the representative's Row id. More than one only
    /// where two fixes share the place.
    pub place_fixes: HashMap<String, Vec<String>>,
    /// Row id to the sheet and zero-based row that stands for it.
    pub placement: HashMap<String, (String, u32)>,
    /// Fix id to its zero-based row on Fix plan, and its position in plan order.
    pub fix_at: HashMap<String, (u32, usize)>,
    /// Fix id to the first row of its places on All problems.
    pub first_problem_of_fix: HashMap<String, u32>,
    /// Fix id to every row on All problems (each place's members) that belongs to it, in the
    /// order All problems lists them.
    pub rows_of_fix: HashMap<String, Vec<&'a FindingRow>>,
    /// Rule id to the first row of its problems on All problems.
    pub first_problem_of_rule: HashMap<String, u32>,
    /// Fix id to the first row on Dependencies of an advisory still to fix (never an accepted,
    /// carried or waived one).
    pub first_dep_of_fix: HashMap<String, u32>,
    /// Rule id to the Row id of its first convention row, for rules that only hold conventions.
    pub convention_place_of_rule: HashMap<String, String>,
    /// Rules that hold rows which could not be completed.
    pub not_checked_rules: std::collections::HashSet<String>,
    /// The Tasks of the plan, in the order of the first Fix of each (#690). Every Fix of `plan`
    /// is in exactly one.
    pub tasks: Vec<super::tasks::TaskFacts>,
    /// Fix id to the position of its Task in `tasks`.
    pub task_of_fix: std::collections::BTreeMap<String, usize>,
    /// #488: the package shows framework references (a finding it lists has one), so All
    /// problems and Fix plan carry the Framework references column and All problems carries the
    /// disclaimer in a row above its header.
    pub framework_references: bool,
}

impl<'a> Layout<'a> {
    pub(super) fn new(
        rows: &'a [FindingRow],
        all_groups: &'a [FixFacts],
        sorted_deps: &[DepRow],
        internal: bool,
        multi_repo: bool,
    ) -> Self {
        let places = place_rows(rows);
        // A fix is a fix only when something on All problems or Dependencies belongs to it.
        let with_problems = fixes_with_problems(rows, sorted_deps);
        let mut first_dep_of_fix = HashMap::new();
        for (i, d) in sorted_deps.iter().enumerate() {
            if !d.facts.fix_id.is_empty() && dep_is_to_do(d) {
                first_dep_of_fix
                    .entry(d.facts.fix_id.clone())
                    .or_insert(i as u32 + 1);
            }
        }
        let plan: Vec<&FixFacts> = all_groups
            .iter()
            .filter(|g| with_problems.contains(g.id.as_str()))
            .collect();
        let tasks = super::tasks::tasks_of(&plan);
        let task_of_fix = super::tasks::task_of_fix(&plan, &tasks);
        let fix_at: HashMap<String, (u32, usize)> = plan
            .iter()
            .enumerate()
            .map(|(i, g)| (g.id.clone(), (i as u32 + 1, i)))
            .collect();
        // A place's fixes, in plan order; a place in no fix of the plan has none.
        let mut place_fixes: HashMap<String, Vec<String>> = HashMap::new();
        for p in &places {
            let mut ids: Vec<&str> = p
                .members
                .iter()
                .map(|r| r.facts.fix_id.as_str())
                .filter(|id| fix_at.contains_key(*id))
                .collect();
            ids.sort_by_key(|id| fix_at[*id].1);
            ids.dedup();
            place_fixes.insert(
                p.rep.facts.site_id.clone(),
                ids.into_iter().map(str::to_string).collect(),
            );
        }
        let mut sorted: Vec<&PlaceRows> = places.iter().collect();
        sorted.sort_by_key(|p| {
            fix_order_key(
                p.rep,
                crate::review_tree::class_of_place(p.members.iter().map(|m| m.bucket)),
                &place_fixes[&p.rep.facts.site_id],
                &fix_at,
                &plan,
            )
        });
        let mut problems: Vec<&'a FindingRow> = Vec::with_capacity(sorted.len());
        let mut place_members: HashMap<String, Vec<&'a FindingRow>> = HashMap::new();
        for p in &sorted {
            problems.push(p.rep);
            place_members.insert(p.rep.facts.site_id.clone(), p.members.clone());
        }
        let mut convention_place_of_rule = HashMap::new();
        let mut not_checked_rules = std::collections::HashSet::new();
        for r in rows.iter().filter(|r| !r.is_fp) {
            match kind_sheet(r) {
                KindSheet::Conventions => {
                    convention_place_of_rule
                        .entry(r.rule_id.clone())
                        .or_insert_with(|| r.facts.site_id.clone());
                }
                KindSheet::Coverage => {
                    not_checked_rules.insert(r.rule_id.clone());
                }
                KindSheet::Findings => {}
            }
        }
        let framework_references =
            super::shows_framework_references(&rows.iter().collect::<Vec<_>>());
        // The rows above All problems' header: its notes (the framework references disclaimer).
        let problems_top = all_problems_notes(framework_references).len() as u32;
        let mut placement = HashMap::new();
        let mut first_problem_of_fix = HashMap::new();
        let mut rows_of_fix: HashMap<String, Vec<&'a FindingRow>> = HashMap::new();
        let mut first_problem_of_rule = HashMap::new();
        for (i, row) in problems.iter().enumerate() {
            let at = problems_top + i as u32 + 1;
            for member in &place_members[&row.facts.site_id] {
                placement
                    .entry(member.facts.site_id.clone())
                    .or_insert((v::ALL_PROBLEMS.to_string(), at));
                if !member.facts.fix_id.is_empty() {
                    first_problem_of_fix
                        .entry(member.facts.fix_id.clone())
                        .or_insert(at);
                    #[cfg(test)]
                    crate::review_tree::work_count::tick(
                        crate::review_tree::work_count::Site::TreeAssembly,
                    );
                    rows_of_fix
                        .entry(member.facts.fix_id.clone())
                        .or_default()
                        .push(*member);
                }
                // A row fitted to a library rule is a problem of that rule (#696).
                first_problem_of_rule
                    .entry(member.counted_rule_id().to_string())
                    .or_insert(at);
            }
        }
        Self {
            internal,
            multi_repo,
            plan,
            problems,
            place_members,
            place_fixes,
            placement,
            fix_at,
            first_problem_of_fix,
            rows_of_fix,
            first_problem_of_rule,
            first_dep_of_fix,
            convention_place_of_rule,
            not_checked_rules,
            tasks,
            task_of_fix,
            framework_references,
        }
    }
}

/// The sort key of a place: the class of its first fix, the position of that fix in the plan,
/// then the worst severity first. A place in no fix of the plan sorts by its own class.
fn fix_order_key(
    row: &FindingRow,
    place: FixClass,
    fixes: &[String],
    fix_at: &HashMap<String, (u32, usize)>,
    plan: &[&FixFacts],
) -> (FixClass, usize, u8, u8, String, String, usize) {
    let (class, position) = match fixes.first().and_then(|id| fix_at.get(id)) {
        Some((_, i)) => (plan[*i].class, *i),
        None => (place, usize::MAX),
    };
    (
        class,
        position,
        severity_rank(&row.severity),
        crate::report_export::provenance_tier_rank(&row.citation_kind),
        row.repo.clone(),
        row.path.clone(),
        row.line,
    )
}

/// The Fix order word of a place on All problems: its own class, by the one place rule over every
/// row at the place.
fn place_order_word(members: &[&FindingRow]) -> &'static str {
    v::place_class_label(crate::review_tree::class_of_place(
        members.iter().map(|m| m.bucket),
    ))
}

// ── Row cells, assembled by header ──────────────────────────────────────────────────────

/// The cells of one row keyed by their header, so a column list can be changed without a cell
/// landing in the wrong column.
#[derive(Default)]
pub(super) struct RowCells(Vec<(String, Cell)>);

impl RowCells {
    pub(super) fn put(&mut self, header: &str, cell: Cell) -> &mut Self {
        self.0.retain(|(h, _)| h != header);
        self.0.push((header.to_string(), cell));
        self
    }

    fn get(&self, header: &str) -> Option<&Cell> {
        self.0.iter().find(|(h, _)| h == header).map(|(_, c)| c)
    }

    /// The cells in `cols` order; a column with no cell is empty.
    pub(super) fn assemble(&self, cols: &[Col]) -> Vec<Cell> {
        cols.iter()
            .map(|c| self.get(&c.header).cloned().unwrap_or(Cell::Empty))
            .collect()
    }
}

fn yes(b: bool) -> Cell {
    if b {
        Cell::text(v::YES)
    } else {
        Cell::Empty
    }
}

fn line_cell(line: usize) -> Cell {
    if line == 0 {
        Cell::text(v::WHOLE_FILE)
    } else {
        Cell::Num(line as f64)
    }
}

/// What a reader sees for the engine's provenance label: Camerata's own check, a model's reading
/// or an outside tool's pass.
pub(super) fn source_label(provenance: &str) -> String {
    use crate::report_export::how_checked as h;
    if let Some(tool) = provenance.strip_prefix(h::TOOL_PREFIX) {
        // Our own code's rows for a person to judge carry its name; it is no outside tool.
        if tool == crate::onboard::ARCH_PREVIEW_TOOL {
            v::SOURCE_DETERMINISTIC.to_string()
        } else {
            format!("{}{tool}", v::SOURCE_TOOL_PREFIX)
        }
    } else if provenance == h::DETERMINISTIC {
        v::SOURCE_DETERMINISTIC.to_string()
    } else if provenance == h::REVIEWER {
        v::REVIEWER.to_string()
    } else if provenance.is_empty() {
        String::new()
    } else {
        v::SOURCE_MODEL_REVIEWED.to_string()
    }
}

/// The confidence as a reader sees it: High, or Low when the review was unsure.
fn confidence_label(raw: &str) -> String {
    match raw {
        "" => String::new(),
        "needs-review" => "Low".to_string(),
        other => title_case(other),
    }
}

/// Whether a row has a decision: any disposition but none yet, or a severity the reviewer set
/// themselves. The counts and the Decision so far cell both read it, so they cannot disagree.
pub(super) fn row_is_decided(row: &FindingRow) -> bool {
    row.disposition_kind
        .is_some_and(|d| d != Disposition::Unresolved)
        || reviewers_own(row).is_some()
}

/// The words of a row with no decision record that the reviewer settled all the same: they set its
/// severity, or they wrote it. The label is [`crate::report_export::row_disposition_label`]'s.
fn reviewers_own(row: &FindingRow) -> Option<&'static str> {
    if row.disposition_kind != Some(Disposition::Unresolved) {
        return None;
    }
    [v::SEVERITY_SET_BY_REVIEWER, v::ADDED_BY_REVIEWER]
        .into_iter()
        .find(|words| row.disposition_label.starts_with(words))
}

/// The Decision so far cell of a row: what was decided, or that nobody decided it on its own. A
/// ruled out row says so on its own sheet.
pub(super) fn decision_cell(row: &FindingRow) -> String {
    let decided = decision_so_far(row);
    if decided.is_empty() && !row.is_fp {
        v::nothing_decided(usize::from(is_edited(row)), 1, ["rule", "rules"])
    } else {
        decided
    }
}

/// Whether the reviewer edited the row and decided nothing: it says so instead of claiming that
/// nobody reviewed it.
pub(super) fn is_edited(row: &FindingRow) -> bool {
    v::is_edited_not_decided(&row.disposition_label)
}

/// Whether the row waits for a reviewer's decision: it stands on Needs a decision, or it is a
/// convention to consider that nobody decided. The bucket says it, so a decided row never waits,
/// however unsure the engine was of it.
fn waits_for_a_decision(row: &FindingRow) -> bool {
    matches!(row.bucket, "held" | "informational")
}

/// What a reviewer has already decided about a problem, in plain words. An open problem has no
/// decision yet.
pub(super) fn decision_so_far(row: &FindingRow) -> String {
    if !row.facts.merged_into.is_empty() {
        return row.disposition_label.clone();
    }
    match row.disposition_kind {
        // What the reviewer set or wrote is their decision, though the row carries no record.
        None | Some(Disposition::Unresolved) => reviewers_own(row).unwrap_or_default().to_string(),
        Some(Disposition::Confirmed) if row.check.is_some() => {
            camerata_api_types::checks::CONFIRMED_DEPENDS.to_string()
        }
        Some(Disposition::Confirmed) => v::CONFIRMED_BY_REVIEWER.to_string(),
        Some(_) => row.disposition_label.clone(),
    }
}

/// Why a problem waits for a reviewer's ruling. Empty for a problem that does not.
fn why_waiting(row: &FindingRow, internal: bool) -> String {
    if !waits_for_a_decision(row) {
        return String::new();
    }
    // The row's own reason when the report states one (the PDF prints the same words); otherwise
    // the sentence for the bucket the row sits in.
    let mut why = match (&row.why_waiting, row.bucket) {
        (Some(own), _) => own.clone(),
        (None, "held") => "The review was unsure, or no published standard backs it, so a \
                           reviewer must rule before you act on it."
            .to_string(),
        (None, "informational") => {
            "It reads as a convention to consider, so a reviewer must decide whether it applies \
             to your code."
                .to_string()
        }
        (None, _) => {
            "The review was unsure it is a real problem, so a reviewer must rule on it.".to_string()
        }
    };
    if internal && !row.held.is_empty() {
        why.push_str(&format!(" Held because: {}.", row.held));
    }
    why
}

/// The rules a problem breaks: its own rule first, then each other rule that flagged the same
/// place, as titles.
fn rules_cell(row: &FindingRow) -> Cell {
    let mut lines = vec![row.rule_title.clone()];
    if !row.also_legacy.is_empty() {
        lines.push(row.also_legacy.clone());
    }
    Cell::wrap(lines.join("\n"))
}

/// Every rule id behind a row: its own, the ones collapsed into it and the ones absorbed. A row
/// fitted to a library rule (#696) is listed under that rule, with the finder's own name for it
/// as detail, and so is a made-up id merged into the row whose own rows were fitted (#742).
fn rule_id_list(row: &FindingRow) -> Vec<String> {
    let mut ids = vec![row.rule_ids_entry(&row.rule_id)];
    // The first entry may be the combined "LIB (filed by the finder as X)" text, so the row's own
    // id and the counted id are skipped by name, not found by `contains`.
    let merged = row
        .flagged_by
        .iter()
        .map(|b| b.rule_id.as_str())
        .chain(row.also_locations.iter().map(|l| l.rule_id.as_str()))
        .chain(row.also_match_ids.iter().map(String::as_str));
    for id in merged {
        if id.is_empty() || id == row.rule_id || id == row.counted_rule_id() {
            continue;
        }
        let entry = row.rule_ids_entry(id);
        if !ids.contains(&entry) {
            ids.push(entry);
        }
    }
    ids
}

fn rule_ids_cell(row: &FindingRow) -> Cell {
    Cell::wrap(rule_id_list(row).join(", "))
}

/// The other places of `row`, then the notes that name a place without counting it: the same key
/// flagged elsewhere, and last the place a row at `here` was compared with (#1776).
fn also_found_cell(row: &FindingRow, here: &[&FindingRow], places: Vec<String>) -> String {
    let listed = places
        .into_iter()
        .skip(usize::from(!row.path.is_empty()))
        .chain(flagged_here_notes(row))
        .collect::<Vec<_>>();
    let mut cell = site_list_cell(&listed);
    if !row.same_credential_note.is_empty() {
        if !cell.is_empty() {
            cell.push('\n');
        }
        cell.push_str(&row.same_credential_note);
    }
    for line in distinct(
        here.iter()
            .filter_map(|r| r.compared_with.as_ref().map(|c| c.text())),
    ) {
        if !cell.is_empty() {
            cell.push('\n');
        }
        cell.push_str(&line);
    }
    cell
}

// ── Problems ────────────────────────────────────────────────────────────────────────────

fn problem_cols(lay: &Layout, waiting: bool) -> Vec<Col> {
    let mut cols = vec![
        Col::plain(v::H_FIX_ORDER, 10.0),
        Col::plain(v::H_SEVERITY, 10.0),
        Col::plain(v::H_PROBLEM, 60.0),
        Col::plain(v::H_FILE, 40.0),
        Col::plain(v::H_LINE, 10.0),
        Col::plain(v::H_REPO, 18.0),
        Col::plain(v::H_RULES, 40.0),
        Col::plain(v::H_AREA, 18.0),
        Col::plain(v::H_WHY_BUSINESS, 50.0),
        Col::plain(v::H_WHY_TECHNICAL, 50.0),
        Col::plain(v::H_WHAT_TO_DO_HERE, 70.0),
        Col::plain(v::H_FIX_TYPE, 14.0),
        Col::plain(v::H_EFFORT, 10.0),
        Col::plain(v::H_ESTIMATED_HOURS, 16.0),
        Col::plain(v::H_CONFIDENCE, 12.0),
        Col::plain(v::H_REVIEWED_IN_PERSON, 12.0),
        Col::plain(v::H_NEEDS_A_DECISION, 12.0),
        Col::plain(v::H_DECISION_SO_FAR, 30.0),
        Col::plain(checks::COLUMN_CHECK_FIRST, 50.0).only_when_used(),
        Col::plain(checks::COLUMN_WHAT_IT_CHANGES, 50.0).only_when_used(),
    ];
    if waiting {
        cols.push(Col::plain(v::H_WHY_IT_IS_WAITING, 60.0));
    }
    cols.extend([
        Col::plain(v::H_SOURCE, 16.0),
        Col::plain(v::H_STANDARD_CITED, 34.0),
    ]);
    if lay.framework_references {
        cols.push(Col::plain(v::H_FRAMEWORK_REFERENCES, 40.0));
    }
    cols.extend([
        Col::plain(v::H_CODE_SEEN, 60.0),
        Col::plain(v::H_MORE_DETAIL, 60.0),
        Col::plain(v::H_FIX, 36.0),
        Col::plain(v::H_PLACES, 8.0),
        Col::plain(v::H_ALSO_FOUND_AT, 44.0).only_when_used(),
        Col::plain(v::H_SEVERITY_NOTE, 44.0),
    ]);
    cols.extend([
        Col::technical(v::H_ROW_ID, 18.0),
        Col::technical(v::H_FIX_ID, 30.0),
        Col::technical(v::H_RULE_IDS, 30.0),
        Col::technical(v::H_KIND, 18.0),
        Col::technical(v::H_STATUS, 18.0),
        Col::technical(v::H_CARRIED_FROM, 14.0).only_when_used(),
        Col::technical(v::H_REVIEW_LEVEL, 30.0),
        Col::technical(v::H_MERGED_INTO, 18.0).only_when_used(),
        Col::technical(v::H_REVIEWER_EDITED, 10.0),
        Col::technical(v::H_EDIT_IDS, 22.0),
        Col::technical(v::H_CITATION_LINKS, 34.0),
    ]);
    if lay.internal {
        cols.extend([
            Col::technical(v::H_REVIEW_FLAGS, 36.0),
            Col::technical(v::H_HELD, 40.0),
            Col::technical(v::H_ESCALATED, 10.0),
            Col::technical(v::POSSIBLE_FALSE_POSITIVE, 40.0),
            Col::technical(v::POSSIBLE_DUPLICATE_OF, 28.0),
        ]);
        for h in crate::report_export::row_facts::INTERNAL_TRIAGE_HEADERS {
            cols.push(Col::technical(h, 28.0));
        }
    }
    cols
}

fn problem_cells(row: &FindingRow, lay: &Layout) -> RowCells {
    let mut c = RowCells::default();
    // A row that is not a problem (a convention, a row that could not be completed) has no order.
    let order = if !row.is_fp && kind_sheet(row) == KindSheet::Findings {
        place_order_word(&[row])
    } else {
        ""
    };
    c.put(v::H_FIX_ORDER, Cell::text(order))
        .put(v::H_SEVERITY, Cell::Severity(row.severity.clone()))
        .put(v::H_PROBLEM, Cell::wrap(&row.headline))
        .put(v::H_FILE, Cell::text(&row.path))
        .put(v::H_LINE, line_cell(row.line))
        .put(v::H_REPO, Cell::text(&row.repo))
        .put(v::H_RULES, rules_cell(row))
        .put(v::H_AREA, Cell::text(&row.category))
        .put(v::H_WHY_BUSINESS, Cell::wrap(&row.why_business))
        .put(v::H_WHY_TECHNICAL, Cell::wrap(&row.why_technical))
        .put(v::H_WHAT_TO_DO_HERE, Cell::wrap(what_to_do_here(row, &[])))
        .put(v::H_FIX_TYPE, Cell::text(&row.fix_type))
        .put(v::H_EFFORT, Cell::text(&row.effort))
        .put(v::H_ESTIMATED_HOURS, Cell::text(&row.est_hours))
        .put(
            v::H_CONFIDENCE,
            Cell::text(confidence_label(&row.confidence)),
        )
        .put(
            v::H_REVIEWED_IN_PERSON,
            yes(row.facts.review_level == "personally_reviewed"),
        )
        .put(v::H_NEEDS_A_DECISION, yes(waits_for_a_decision(row)))
        .put(v::H_DECISION_SO_FAR, Cell::wrap(decision_cell(row)))
        .put(checks::COLUMN_CHECK_FIRST, check_first_cell(&[row]))
        .put(checks::COLUMN_WHAT_IT_CHANGES, answers_cell(&[row]))
        .put(
            v::H_WHY_IT_IS_WAITING,
            Cell::wrap(why_waiting(row, lay.internal)),
        )
        .put(v::H_SOURCE, Cell::text(source_label(&row.provenance)))
        .put(v::H_STANDARD_CITED, Cell::wrap(&row.citation_label))
        .put(
            v::H_FRAMEWORK_REFERENCES,
            Cell::wrap(references_cell(&[row])),
        )
        .put(v::H_CODE_SEEN, Cell::Mono(row.snippet.clone()))
        .put(v::H_MORE_DETAIL, Cell::wrap(&row.detail))
        .put(v::H_PLACES, Cell::Num(row.site_count as f64))
        .put(
            v::H_ALSO_FOUND_AT,
            Cell::wrap(also_found_cell(row, &[row], site_locations(row))),
        )
        .put(v::H_SEVERITY_NOTE, Cell::wrap(&row.severity_adjustments))
        .put(v::H_ROW_ID, Cell::text(&row.facts.site_id))
        .put(v::H_FIX_ID, Cell::text(&row.facts.fix_id))
        .put(v::H_RULE_IDS, rule_ids_cell(row))
        .put(v::H_KIND, Cell::text(row.kind.tag()))
        .put(v::H_STATUS, Cell::text(&row.status))
        .put(v::H_CARRIED_FROM, Cell::text(&row.carried_from))
        .put(
            v::H_REVIEW_LEVEL,
            Cell::text(v::review_level_words(&row.facts.review_level)),
        )
        .put(v::H_MERGED_INTO, Cell::text(&row.facts.merged_into))
        .put(v::H_REVIEWER_EDITED, yes(row.reviewer_edited))
        .put(v::H_EDIT_IDS, Cell::text(row.edit_ids.join(", ")))
        .put(v::H_CITATION_LINKS, Cell::wrap(&row.citation_urls));
    if let Some((fix_row, at)) = lay.fix_at.get(&row.facts.fix_id) {
        c.put(
            v::H_FIX,
            Cell::link(v::FIX_PLAN, *fix_row, &lay.plan[*at].label),
        );
    }
    if lay.internal {
        c.put(v::H_REVIEW_FLAGS, Cell::wrap(&row.review_flags))
            .put(v::H_HELD, Cell::wrap(&row.held))
            .put(v::H_ESCALATED, yes(row.facts.escalated))
            .put(
                v::POSSIBLE_FALSE_POSITIVE,
                Cell::wrap(v::possible_false_positive_cell(
                    row.possible_false_positive.as_ref(),
                )),
            )
            .put(
                v::POSSIBLE_DUPLICATE_OF,
                Cell::wrap(v::possible_duplicate_cell(&row.possible_duplicate_names)),
            );
        if let Some(triage) = &row.internal_triage {
            for (h, cell) in crate::report_export::row_facts::INTERNAL_TRIAGE_HEADERS
                .iter()
                .zip(triage.cells())
            {
                c.put(h, Cell::wrap(cell));
            }
        }
    }
    c
}

/// Distinct non-empty strings in the order they come.
fn distinct<I: IntoIterator<Item = String>>(items: I) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.is_empty() && !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// What to check first at a place, each check once.
fn check_first_cell(members: &[&FindingRow]) -> Cell {
    let asked = members
        .iter()
        .filter_map(|r| Some(r.check()?.what_and_how()));
    Cell::wrap(distinct(asked).join("\n\n"))
}

/// What the answers change, a line for each. Where the place has several checks, each one's lines
/// stand under its question.
fn answers_cell(members: &[&FindingRow]) -> Cell {
    let mut found: Vec<&crate::report_export::checks::CheckInFiles> = Vec::new();
    for check in members.iter().filter_map(|r| r.check()) {
        if !found.contains(&check) {
            found.push(check);
        }
    }
    let several = found.len() > 1;
    let blocks: Vec<String> = found
        .iter()
        .map(|c| {
            let lines = c.answer_lines().join("\n");
            if several {
                format!("{}\n{lines}", c.question)
            } else {
                lines
            }
        })
        .collect();
    Cell::wrap(blocks.join("\n\n"))
}

fn effort_order(effort: &str) -> u8 {
    match effort {
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

/// What the decisions of the rules at one place add up to: that nobody decided it while none is
/// made, the words all share, Mixed when they differ, and both counts while some rule is still
/// undecided.
pub(super) fn place_decision(members: &[&FindingRow]) -> String {
    let said: Vec<String> = members.iter().map(|r| decision_so_far(r)).collect();
    let decided: Vec<&String> = said.iter().filter(|d| !d.is_empty()).collect();
    let edited = members.iter().filter(|r| is_edited(r)).count();
    // Two problems under one rule are two problems, not two rules.
    let rules: std::collections::BTreeSet<&str> =
        members.iter().map(|r| r.counted_rule_id()).collect();
    let words = if rules.len() == members.len() {
        ["rule", "rules"]
    } else {
        ["problem", "problems"]
    };
    if decided.is_empty() {
        return v::nothing_decided(edited, said.len(), words);
    }
    let alike = decided.iter().all(|d| **d == *decided[0]);
    if decided.len() == said.len() {
        return if alike {
            decided[0].clone()
        } else {
            v::MIXED_SEE_RULES.to_string()
        };
    }
    let state = if alike {
        decided[0].clone()
    } else {
        v::DECIDED.to_string()
    };
    v::partly_decided(decided.len(), edited, said.len(), words, &state)
}

/// "What to do here" of a place: the text of the row whose heading the sheet prints, then what the
/// other rules at the place ask for. Where there are several, each one stands under the name of its
/// rule, the first too (#1772). A problem with no text at all says so.
fn what_to_do_here(rep: &FindingRow, members: &[&FindingRow]) -> String {
    use crate::report_export::heading_fix;
    let text_of = |r: &FindingRow| -> String {
        r.fix_specific
            .clone()
            .or_else(|| r.fix.clone())
            .unwrap_or_default()
    };
    let others = members
        .iter()
        .copied()
        .filter(|r| r.facts.site_id != rep.facts.site_id);
    let own = text_of(rep);
    // A second problem of the same rule has its own fix. Where the heading's row has none, that
    // text says that it is not the heading's, as in the PDF's list.
    let of_other = |r: &FindingRow| {
        let text = text_of(r);
        if own.trim().is_empty() && !text.trim().is_empty() && r.rule_title == rep.rule_title {
            heading_fix::for_another_problem(heading_fix::own_part(&r.rule_title, &text))
        } else {
            text
        }
    };
    let parts: Vec<(String, String)> = std::iter::once((rep.rule_title.clone(), own.clone()))
        .chain(others.map(|r| (r.rule_title.clone(), of_other(r))))
        .collect();
    let text = heading_fix::join_fixes(parts.iter().map(|(r, t)| (r.as_str(), t.as_str())));
    if text.is_empty() {
        return v::NO_FIX_WRITTEN.to_string();
    }
    text
}

/// The rows of a place whose headline or detail the representative row does not already say.
pub(super) fn other_problems<'a>(
    rep: &FindingRow,
    members: &[&'a FindingRow],
) -> Vec<&'a FindingRow> {
    let mut said = vec![(&rep.headline, &rep.detail)];
    members
        .iter()
        .copied()
        .filter(|r| {
            let says = (&r.headline, &r.detail);
            let new = r.facts.site_id != rep.facts.site_id && !said.contains(&says);
            if new {
                said.push(says);
            }
            new
        })
        .collect()
}

/// The cells of a place on All problems: those of its representative row, with everything the
/// other rules at the place add. One place is one row whatever the number of rules at it.
fn place_cells(rep: &FindingRow, lay: &Layout) -> RowCells {
    let mut c = problem_cells(rep, lay);
    let members: &[&FindingRow] = lay
        .place_members
        .get(&rep.facts.site_id)
        .map_or(&[], Vec::as_slice);
    let fixes: &[String] = lay
        .place_fixes
        .get(&rep.facts.site_id)
        .map_or(&[], Vec::as_slice);
    // The place's own class word, from every row at the place.
    if !members.is_empty() {
        c.put(v::H_FIX_ORDER, Cell::text(place_order_word(members)));
    }
    if let Some((fix_row, at)) = fixes.first().and_then(|id| lay.fix_at.get(id)) {
        c.put(
            v::H_FIX,
            Cell::link(v::FIX_PLAN, *fix_row, &lay.plan[*at].label),
        );
    }
    if !fixes.is_empty() {
        c.put(v::H_FIX_ID, Cell::text(fixes.join(", ")));
    }
    if members.len() < 2 {
        return c;
    }
    // The place is as severe as its worst rule, whichever row carries it: the carrier is the row
    // the engine ranks first (a defect over a departure, a security row over a hygiene row), and
    // that row may not be the most severe one.
    if let Some(worst) = members.iter().min_by_key(|r| severity_rank(&r.severity)) {
        c.put(v::H_SEVERITY, Cell::Severity(worst.severity.clone()));
    }
    // The other problems here, each with its own words: one row stands for the place, and no
    // problem of it may vanish behind that row's headline and detail.
    let others = other_problems(rep, members);
    if !others.is_empty() {
        let named = |line: &dyn Fn(&FindingRow) -> String| {
            others.iter().map(|r| line(r)).collect::<Vec<_>>()
        };
        let headlines = named(&|r| v::also_here(&r.severity, &r.headline));
        let details = named(&|r| {
            format!("{}\n{}", v::also_here(&r.severity, &r.headline), r.detail)
                .trim_end()
                .to_string()
        });
        c.put(
            v::H_PROBLEM,
            Cell::wrap(format!("{}\n{}", rep.headline, headlines.join("\n"))),
        )
        .put(
            v::H_MORE_DETAIL,
            Cell::wrap(
                std::iter::once(rep.detail.clone())
                    .chain(details)
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        );
    }
    let notes = distinct(members.iter().map(|r| r.severity_adjustments.clone()));
    c.put(v::H_SEVERITY_NOTE, Cell::wrap(notes.join("\n")));
    // And as actionable as its worst kind: a defect among its rows makes the place a defect,
    // whichever row the engine ranks first.
    if let Some(defect) = members.iter().find(|r| r.kind.tag() == "defect") {
        c.put(v::H_KIND, Cell::text(defect.kind.tag()));
    }
    // One line for each rule, by its id: two rules can share a title.
    let mut seen_rules: Vec<&str> = Vec::new();
    let mut titles: Vec<String> = Vec::new();
    for r in members {
        if !seen_rules.contains(&r.counted_rule_id()) {
            seen_rules.push(r.counted_rule_id());
            titles.push(r.rule_title.clone());
        }
    }
    let also = distinct(members.iter().map(|r| r.also_legacy.clone()));
    c.put(
        v::H_RULES,
        Cell::wrap(
            titles
                .into_iter()
                .chain(also)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    );
    let ids = distinct(members.iter().flat_map(|r| rule_id_list(r)));
    c.put(v::H_RULE_IDS, Cell::wrap(ids.join(", ")));
    // Everywhere a rule of this row was found, and the same list by name.
    let places = place_list(members.iter().map(|r| &r.places), Listed::Found);
    let named = super::place_labels(members, &places);
    c.put(v::H_PLACES, Cell::Num(places.len() as f64)).put(
        v::H_ALSO_FOUND_AT,
        Cell::wrap(also_found_cell(rep, members, named)),
    );
    // #488: every framework item a rule at the place relates to, as the Rules cell lists every
    // rule there.
    c.put(
        v::H_FRAMEWORK_REFERENCES,
        Cell::wrap(references_cell(members)),
    );
    c.put(
        v::H_AREA,
        Cell::text(distinct(members.iter().map(|r| r.category.clone())).join(", ")),
    );
    c.put(
        v::H_WHAT_TO_DO_HERE,
        Cell::wrap(what_to_do_here(rep, members)),
    );
    if let Some(biggest) = members.iter().max_by_key(|r| effort_order(&r.effort)) {
        c.put(v::H_EFFORT, Cell::text(&biggest.effort))
            .put(v::H_ESTIMATED_HOURS, Cell::text(&biggest.est_hours));
    }
    c.put(
        v::H_REVIEWED_IN_PERSON,
        yes(members
            .iter()
            .any(|r| r.facts.review_level == "personally_reviewed")),
    )
    .put(
        v::H_NEEDS_A_DECISION,
        yes(members.iter().any(|r| waits_for_a_decision(r))),
    )
    .put(v::H_DECISION_SO_FAR, Cell::wrap(place_decision(members)))
    .put(checks::COLUMN_CHECK_FIRST, check_first_cell(members))
    .put(checks::COLUMN_WHAT_IT_CHANGES, answers_cell(members))
    .put(
        v::H_WHY_IT_IS_WAITING,
        Cell::wrap(distinct(members.iter().map(|r| why_waiting(r, lay.internal))).join("\n")),
    )
    .put(
        v::H_STANDARD_CITED,
        Cell::wrap(distinct(members.iter().map(|r| r.citation_label.clone())).join("\n")),
    )
    .put(
        v::H_CITATION_LINKS,
        Cell::wrap(
            distinct(
                members
                    .iter()
                    .flat_map(|r| r.citation_urls.lines().map(str::to_string)),
            )
            .join("\n"),
        ),
    )
    .put(
        v::H_REVIEWER_EDITED,
        yes(members.iter().any(|r| r.reviewer_edited)),
    )
    .put(
        v::H_EDIT_IDS,
        Cell::text(distinct(members.iter().flat_map(|r| r.edit_ids.clone())).join(", ")),
    );
    if lay.internal {
        c.put(
            v::H_REVIEW_FLAGS,
            Cell::wrap(distinct(members.iter().map(|r| r.review_flags.clone())).join("; ")),
        )
        .put(
            v::H_HELD,
            Cell::wrap(distinct(members.iter().map(|r| r.held.clone())).join("\n")),
        )
        .put(
            v::H_ESCALATED,
            yes(members.iter().any(|r| r.facts.escalated)),
        )
        .put(
            v::POSSIBLE_FALSE_POSITIVE,
            Cell::wrap(
                distinct(
                    members.iter().map(|r| {
                        v::possible_false_positive_cell(r.possible_false_positive.as_ref())
                    }),
                )
                .join("; "),
            ),
        )
        .put(
            v::POSSIBLE_DUPLICATE_OF,
            Cell::wrap(
                distinct(
                    members
                        .iter()
                        .map(|r| v::possible_duplicate_cell(&r.possible_duplicate_names)),
                )
                .join("; "),
            ),
        );
    }
    c
}

/// The framework references of `rows` for one workbook cell (#488): every reference of every row,
/// each once, in the order every surface lists them, one label per line. Empty when none has one.
pub(super) fn references_cell(rows: &[&FindingRow]) -> String {
    let mut refs: Vec<crate::framework_refs::FrameworkReference> = Vec::new();
    for r in rows
        .iter()
        .flat_map(|row| row.framework_references.iter().flatten())
    {
        if !refs.iter().any(|seen| seen.label == r.label) {
            refs.push(r.clone());
        }
    }
    if let Ok(registry) = crate::framework_refs::registry() {
        crate::framework_refs::sort(&mut refs, registry);
    }
    let labels = crate::framework_refs::labels(&refs);
    super::listed_cell(&labels, crate::framework_refs::CELL_SEPARATOR, "references")
}

/// The fixed sentences above All problems' header: the framework references disclaimer of #487
/// when the package shows references, else none.
pub(super) fn all_problems_notes(framework_references: bool) -> Vec<String> {
    if framework_references {
        vec![camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER.to_string()]
    } else {
        Vec::new()
    }
}

fn problems_table(name: &str, rows: &[&FindingRow], lay: &Layout, waiting: bool) -> Table {
    let cols = problem_cols(lay, waiting);
    let mut table = Table::new(name, cols);
    table.frozen_cols = 3;
    for row in rows {
        table.rows.push(place_cells(row, lay).assemble(&table.cols));
    }
    table.empty_note = Some(
        if waiting {
            "Nothing waits for a decision: every problem can be acted on as it stands."
        } else {
            "No problems were found in this inspection."
        }
        .to_string(),
    );
    table
}

/// The All problems sheet.
pub(super) fn all_problems_table(lay: &Layout) -> Table {
    let mut table = problems_table(v::ALL_PROBLEMS, &lay.problems, lay, false);
    table.notes_above = all_problems_notes(lay.framework_references);
    table
}

/// The Needs a decision sheet: the problems a reviewer must rule on, in the order All problems
/// prints them.
pub(super) fn needs_a_decision_table(lay: &Layout) -> Table {
    let waiting: Vec<&FindingRow> = lay
        .problems
        .iter()
        .copied()
        .filter(|r| {
            // A place needs a decision when ANY row there is held, whatever heads it. A place
            // that is only information only is its own class and is not listed here.
            lay.place_members.get(&r.facts.site_id).is_some_and(|m| {
                crate::review_tree::class_of_place(m.iter().map(|x| x.bucket))
                    == FixClass::NeedsDecision
            })
        })
        .collect();
    problems_table(v::NEEDS_A_DECISION, &waiting, lay, true)
}

// ── The fix plan ────────────────────────────────────────────────────────────────────────

/// The text of the Fix plan link to a dependency Fix: how many advisories are still to fix.
pub(super) fn dependency_go_text(advisories: usize) -> String {
    let word = if advisories == 1 {
        "advisory"
    } else {
        "advisories"
    };
    format!("{advisories} {word}")
}

pub(super) fn fix_plan_table(lay: &Layout, no_tree_note: &str) -> Table {
    let mut table = Table::new(
        v::FIX_PLAN,
        vec![
            Col::plain(v::H_ORDER, 8.0),
            Col::plain(v::H_FIX, 40.0),
            Col::plain(v::H_FIX_ORDER, 10.0),
            Col::plain(v::H_TASK, 40.0),
            Col::plain(v::H_WHAT_IS_WRONG, 60.0),
            Col::plain(v::H_WHY_BUSINESS, 50.0),
            Col::plain(v::H_WHY_TECHNICAL, 50.0),
            Col::plain(v::H_WHAT_TO_DO, 60.0),
            Col::plain(v::H_GENERAL_ADVICE, 50.0),
            Col::plain(v::H_SEVERITY, 10.0),
            Col::plain(v::H_COVERS, 30.0),
            Col::plain(v::H_EFFORT, 9.0),
            Col::plain(v::H_ESTIMATED_HOURS, 20.0),
            Col::plain(v::H_PLACES, 8.0),
            Col::plain(v::H_AREAS, 18.0),
            Col::plain(v::H_RULES, 44.0),
            Col::plain(v::H_FRAMEWORK_REFERENCES, 40.0),
            Col::plain(v::H_FOLDERS, 44.0),
            Col::plain(v::H_REVIEWED_BY, 36.0),
            Col::plain(v::H_DECISION_SO_FAR, 36.0),
            Col::plain(checks::COLUMN_CHECK_FIRST, 30.0).only_when_used(),
            Col::plain(v::H_SHARES_PLACES_WITH, 36.0),
            Col::plain(v::H_SAME_CHANGE_IN, 36.0).only_when_used(),
            Col::plain(v::H_GO_TO_PLACES, 16.0),
            Col::technical(v::H_FIX_ID, 20.0),
            Col::technical(v::H_TASK_ID, 20.0),
        ],
    );
    if !lay.framework_references {
        table.cols.retain(|c| c.header != v::H_FRAMEWORK_REFERENCES);
    }
    table.frozen_cols = 2;
    for (i, g) in lay.plan.iter().enumerate() {
        // The Task of the Fix: a link to its row on the Tasks sheet.
        let task = lay.task_of_fix.get(&g.id).map(|t| (*t, &lay.tasks[*t]));
        let reviewed = reviewed_by_cell(&g.review_levels);
        let go = match lay.first_problem_of_fix.get(&g.id) {
            Some(row) => Cell::link(v::ALL_PROBLEMS, *row, v::places_count(g.to_do_places.len())),
            None => match lay.first_dep_of_fix.get(&g.id) {
                Some(row) => Cell::link(
                    v::DEPENDENCIES,
                    *row,
                    // The advisories still to fix, as listed on the Dependencies sheet: not the
                    // places (`to_do_places`), which count one package in a lockfile once.
                    dependency_go_text(g.covers_advisories),
                ),
                None => Cell::Empty,
            },
        };
        // The reviewer's summary is for the reviewer: no client column is filled from it.
        let what_is_wrong = g.cause.clone();
        let mut cells = RowCells::default();
        cells
            .put(v::H_ORDER, Cell::Num((i + 1) as f64))
            .put(v::H_FIX, Cell::wrap(&g.label))
            .put(v::H_FIX_ORDER, Cell::text(v::fix_class_label(g.class)))
            .put(v::H_WHAT_IS_WRONG, Cell::wrap(what_is_wrong))
            .put(v::H_WHY_BUSINESS, Cell::wrap(&g.why_business))
            .put(v::H_WHY_TECHNICAL, Cell::wrap(&g.why_technical))
            .put(v::H_WHAT_TO_DO, Cell::wrap(g.what_to_do()))
            .put(v::H_GENERAL_ADVICE, Cell::wrap(g.general_advice_cell()))
            .put(
                v::H_SEVERITY,
                Cell::Severity(g.severity.to_ascii_lowercase()),
            )
            .put(v::H_COVERS, Cell::wrap(&g.covers))
            .put(v::H_EFFORT, Cell::text(&g.effort))
            .put(
                v::H_ESTIMATED_HOURS,
                Cell::text(crate::report_export::estimate::words(&g.effort)),
            )
            .put(v::H_PLACES, Cell::Num(g.to_do_places.len() as f64))
            .put(v::H_AREAS, Cell::text(&g.category))
            .put(
                v::H_RULES,
                Cell::wrap(
                    g.rules
                        .iter()
                        .map(|r| r.line(g.to_do_places.len()))
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
            )
            .put(
                v::H_FRAMEWORK_REFERENCES,
                Cell::wrap(references_cell(
                    lay.rows_of_fix.get(&g.id).map_or(&[], Vec::as_slice),
                )),
            )
            .put(v::H_FOLDERS, Cell::wrap(g.folders.join("\n")))
            .put(v::H_REVIEWED_BY, Cell::wrap(reviewed))
            .put(v::H_DECISION_SO_FAR, Cell::wrap(&g.decision))
            .put(
                checks::COLUMN_CHECK_FIRST,
                Cell::wrap(crate::report_export::checks::places_cell(
                    &g.checks.iter().collect::<Vec<_>>(),
                    &g.to_do_places,
                )),
            )
            .put(v::H_SHARES_PLACES_WITH, Cell::wrap(g.shares.join("\n")))
            .put(v::H_SAME_CHANGE_IN, Cell::wrap(g.siblings.join("\n")))
            .put(v::H_GO_TO_PLACES, go)
            .put(v::H_FIX_ID, Cell::text(&g.id));
        if let Some((at, task)) = task {
            cells
                .put(v::H_TASK, Cell::link(v::TASKS, at as u32 + 1, &task.title))
                .put(v::H_TASK_ID, Cell::text(&task.id));
        }
        table.rows.push(cells.assemble(&table.cols));
    }
    if lay.plan.is_empty() {
        table.empty_note = Some(if no_tree_note.is_empty() {
            "Nothing needs fixing in this inspection.".to_string()
        } else {
            no_tree_note.to_string()
        });
    }
    table
}

/// How the places of a Fix were reviewed: each review level in words with its number of places,
/// the strongest first. The rule group a place was reviewed with is part of its level's own name,
/// so the places of several groups are one number.
pub(super) fn reviewed_by_cell(levels: &BTreeMap<String, usize>) -> String {
    let mut counts: Vec<(u8, &str, usize)> = Vec::new();
    for (level, n) in levels {
        let words = v::review_level_words(level);
        if words.is_empty() {
            continue;
        }
        match counts.iter_mut().find(|(_, w, _)| *w == words) {
            Some((_, _, total)) => *total += n,
            None => counts.push((super::subgroups::level_strength(level), words, *n)),
        }
    }
    counts.sort_by_key(|(strength, _, _)| std::cmp::Reverse(*strength));
    counts
        .iter()
        .map(|(_, words, n)| format!("{n} {}", words.to_lowercase()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The Tasks sheet (#690): one row for each Task, in the order of the plan, with the Fixes it
/// covers, how many they are and their highest severity. The ticket file has the same rows. This
/// is where a Task opens to its Fixes: the Fix list names each, and the link goes to the first on
/// the Fix plan, which opens each Fix to its problems and places.
pub(super) fn tasks_table(lay: &Layout, no_tree_note: &str) -> Table {
    let mut table = Table::new(
        v::TASKS,
        vec![
            Col::plain(v::H_ORDER, 8.0),
            Col::plain(v::H_TASK, 50.0),
            Col::plain(v::H_FIX_ORDER, 10.0),
            Col::plain(v::H_SEVERITY, 10.0),
            Col::plain(v::H_FIXES, 8.0),
            Col::plain(v::H_PLACES, 8.0),
            Col::plain(v::H_ESTIMATE, 26.0),
            Col::plain(v::H_REPO, 30.0),
            Col::plain(v::H_AREA, 18.0),
            Col::plain(checks::COLUMN_CHECK_FIRST, 30.0).only_when_used(),
            Col::plain(v::H_WHAT_TO_DO, 60.0),
            Col::plain(v::H_FIX_LIST, 70.0),
            Col::plain(v::H_GO_TO_FIX, 16.0),
            Col::technical(v::H_TASK_ID, 20.0),
            Col::technical(v::H_FIX_IDS, 20.0),
        ],
    );
    table.frozen_cols = 2;
    for (i, task) in lay.tasks.iter().enumerate() {
        let fixes: Vec<&FixFacts> = task.fixes.iter().map(|at| lay.plan[*at]).collect();
        let several_repos = task.repos.len() > 1;
        let go = match lay.fix_at.get(&fixes[0].id) {
            Some((row, _)) => Cell::link(
                v::FIX_PLAN,
                *row,
                crate::report_export::counts_prose::noun(fixes.len(), "Fix", "Fixes"),
            ),
            None => Cell::Empty,
        };
        let mut cells = RowCells::default();
        cells
            .put(v::H_ORDER, Cell::Num((i + 1) as f64))
            .put(v::H_TASK, Cell::wrap(&task.title))
            .put(v::H_FIX_ORDER, Cell::text(v::fix_class_label(task.class)))
            .put(
                v::H_SEVERITY,
                Cell::Severity(task.severity.to_ascii_lowercase()),
            )
            .put(v::H_FIXES, Cell::Num(fixes.len() as f64))
            .put(
                v::H_ESTIMATE,
                Cell::text(super::tickets::estimate_of(&fixes)),
            )
            .put(v::H_PLACES, Cell::Num(task.places.len() as f64))
            .put(v::H_REPO, Cell::wrap(task.repos.join("\n")))
            .put(v::H_AREA, Cell::text(&task.area))
            .put(
                checks::COLUMN_CHECK_FIRST,
                Cell::wrap(crate::report_export::checks::places_cell(
                    &fixes.iter().flat_map(|g| &g.checks).collect::<Vec<_>>(),
                    &task.places,
                )),
            )
            .put(v::H_WHAT_TO_DO, Cell::wrap(&task.what_to_do))
            .put(
                v::H_FIX_LIST,
                Cell::wrap(site_list_cell(
                    &fixes
                        .iter()
                        .map(|g| {
                            let repo = if several_repos {
                                super::tasks::repo_of(g)
                            } else {
                                String::new()
                            };
                            v::task_fix_line(
                                &repo,
                                &g.label,
                                &g.id,
                                &g.severity,
                                g.to_do_places.len(),
                            )
                        })
                        .collect::<Vec<_>>(),
                )),
            )
            .put(v::H_GO_TO_FIX, go)
            .put(v::H_TASK_ID, Cell::text(&task.id))
            .put(
                v::H_FIX_IDS,
                // The release gate reads this cell against the tickets, cut the same way.
                Cell::wrap(super::listed_cell(
                    &fixes.iter().map(|g| g.id.clone()).collect::<Vec<_>>(),
                    "\n",
                    "Fix ids",
                )),
            );
        table.rows.push(cells.assemble(&table.cols));
    }
    if lay.tasks.is_empty() {
        table.empty_note = Some(if no_tree_note.is_empty() {
            "Nothing needs fixing in this inspection.".to_string()
        } else {
            no_tree_note.to_string()
        });
    }
    table
}

// ── Conventions and departures ──────────────────────────────────────────────────────────

pub(super) fn conventions_table(rows: &[ConventionRow], lay: &Layout) -> Table {
    let mut cols = vec![
        Col::plain(v::H_AREA, 18.0),
        Col::plain(v::H_WHAT_WE_CHECKED, 50.0),
        Col::plain(v::H_WHAT_YOUR_CODE_DOES, 50.0),
        Col::plain(v::H_HOW_CONSISTENTLY, 36.0),
        Col::plain(v::H_PLACES_LOOKED_AT, 10.0),
        Col::plain(v::H_RULE, 40.0),
        Col::plain(v::H_MORE_DETAIL, 60.0),
        Col::plain(v::H_ALSO_FOUND_AT, 36.0).only_when_used(),
        Col::plain(v::H_DECISION_SO_FAR, 36.0),
    ];
    if lay.multi_repo {
        cols.push(Col::plain(v::H_REPO, 30.0));
    }
    cols.extend([
        Col::technical(v::H_ROW_ID, 18.0),
        Col::technical(v::H_RULE_ID, 28.0),
    ]);
    let mut table = Table::new(v::YOUR_CONVENTIONS, cols);
    table.frozen_cols = 2;
    for row in rows {
        let what_it_does = if row.convention_label.is_empty() {
            if row.patterns_in_use.is_empty() {
                row.headline.clone()
            } else {
                row.patterns_in_use.clone()
            }
        } else {
            row.convention_label.clone()
        };
        let mut c = RowCells::default();
        c.put(v::H_AREA, Cell::text(&row.category))
            .put(v::H_WHAT_WE_CHECKED, Cell::wrap(&row.headline))
            .put(v::H_WHAT_YOUR_CODE_DOES, Cell::wrap(what_it_does))
            .put(v::H_HOW_CONSISTENTLY, Cell::wrap(&row.status))
            .put(v::H_PLACES_LOOKED_AT, Cell::Num(row.sites as f64))
            .put(v::H_RULE, Cell::wrap(&row.rule_title))
            .put(v::H_MORE_DETAIL, Cell::wrap(&row.detail))
            .put(
                v::H_ALSO_FOUND_AT,
                Cell::wrap(site_list_cell(&row.also_found_items)),
            )
            .put(v::H_DECISION_SO_FAR, Cell::wrap(&row.decision))
            .put(v::H_REPO, Cell::text(&row.repo))
            .put(v::H_ROW_ID, Cell::text(&row.place_id))
            .put(v::H_RULE_ID, Cell::text(&row.rule_id));
        table.rows.push(c.assemble(&table.cols));
    }
    table.empty_note = Some(
        "This inspection derived no conventions. A convention is listed here only when your code \
         follows one, or when it demonstrably has none."
            .to_string(),
    );
    table
}

pub(super) fn departures_table(groups: &[DeviationGroupRow], lay: &Layout) -> Table {
    let mut cols = vec![
        Col::plain(v::H_AREA, 18.0),
        Col::plain(v::H_CONVENTION, 44.0),
        Col::plain(v::H_CONVENTION_SOURCE, 44.0),
        Col::plain(v::H_PLACES_DEPARTING, 14.0),
        Col::plain(v::H_PLACES_CHECKED, 14.0),
        Col::plain(v::H_WORST_SEVERITY, 16.0),
        Col::plain(v::H_WHERE, 44.0),
        Col::plain(v::H_WHAT_TO_DO, 50.0),
        Col::plain(v::H_FIX_TYPE, 14.0),
        Col::plain(v::H_RULE, 40.0),
    ];
    if lay.multi_repo {
        cols.push(Col::plain(v::H_REPO, 30.0));
    }
    cols.push(Col::technical(v::H_RULE_ID, 28.0));
    let mut table = Table::new(v::DEPARTURES, cols);
    table.frozen_cols = 2;
    for g in groups {
        let mut c = RowCells::default();
        c.put(v::H_AREA, Cell::text(&g.category))
            .put(v::H_CONVENTION, Cell::wrap(&g.convention_label))
            .put(v::H_CONVENTION_SOURCE, Cell::wrap(&g.standard_note))
            .put(v::H_PLACES_DEPARTING, Cell::Num(g.deviating_sites as f64))
            .put(
                v::H_PLACES_CHECKED,
                match g.assessed_sites {
                    Some(n) => Cell::Num(n as f64),
                    None => Cell::text("not counted"),
                },
            )
            .put(
                v::H_WORST_SEVERITY,
                Cell::Severity(g.worst_severity.to_ascii_lowercase()),
            )
            .put(v::H_WHERE, Cell::wrap(site_list_cell(&g.locations)))
            .put(v::H_WHAT_TO_DO, Cell::wrap(&g.recommended_fix))
            .put(v::H_FIX_TYPE, Cell::text(&g.fix_type))
            .put(v::H_RULE, Cell::wrap(&g.rule_title))
            .put(v::H_REPO, Cell::text(&g.repo))
            .put(v::H_RULE_ID, Cell::text(&g.rule_id));
        table.rows.push(c.assemble(&table.cols));
    }
    table.empty_note =
        Some("No departures from your own conventions were identified in this inspection.".into());
    table
}

// ── Dependencies ────────────────────────────────────────────────────────────────────────

/// The dependency rows in the order the sheet prints them.
pub(super) fn sorted_deps(deps: &[DepRow]) -> Vec<DepRow> {
    let mut sorted = deps.to_vec();
    sorted.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| a.package.cmp(&b.package))
    });
    sorted
}

fn dep_action(row: &DepRow) -> String {
    if row.action.is_empty() {
        row.fixed_version
            .as_deref()
            .map(|v| format!("Upgrade to >= {v}."))
            .unwrap_or_default()
    } else {
        row.action.clone()
    }
}

pub(super) fn dependencies_table(
    sorted: &[DepRow],
    empty_note: String,
    audited_note: Option<String>,
) -> Table {
    let mut table = Table::new(
        v::DEPENDENCIES,
        vec![
            Col::plain(v::H_PACKAGE, 30.0),
            Col::plain(v::H_ADVISORY, 60.0),
            Col::plain(v::H_SEVERITY, 12.0),
            Col::plain(v::H_DEPENDENCY_SCOPE, 18.0),
            Col::plain(v::H_SEVERITY_NOTE, 44.0),
            Col::plain(v::H_REPO, 18.0),
            Col::plain(v::H_FIXED_IN, 14.0),
            Col::plain(v::H_WHAT_TO_DO, 48.0),
            Col::plain(v::H_FILE, 30.0),
            Col::plain(v::H_REVIEWED_IN_PERSON, 12.0),
            Col::plain(v::H_DECISION_SO_FAR, 30.0),
            Col::technical(v::H_ROW_ID, 18.0),
            Col::technical(v::H_FIX_ID, 30.0),
            Col::technical(v::H_REVIEW_LEVEL, 30.0),
            Col::technical(v::H_REVIEWER_EDITED, 10.0),
            Col::technical(v::H_EDIT_IDS, 22.0),
        ],
    );
    for row in sorted {
        let mut c = RowCells::default();
        c.put(v::H_PACKAGE, Cell::text(&row.package))
            .put(v::H_ADVISORY, Cell::wrap(&row.advisory))
            .put(v::H_SEVERITY, Cell::Severity(row.severity.clone()))
            .put(v::H_DEPENDENCY_SCOPE, Cell::text(title_case(&row.scope)))
            .put(v::H_SEVERITY_NOTE, Cell::wrap(&row.severity_adjustments))
            .put(v::H_REPO, Cell::text(&row.repo))
            .put(
                v::H_FIXED_IN,
                Cell::text(
                    row.fixed_version
                        .as_deref()
                        .unwrap_or(if row.fixed_unknown {
                            "(see the advisory)"
                        } else {
                            "(no patch yet)"
                        }),
                ),
            )
            .put(v::H_WHAT_TO_DO, Cell::wrap(dep_action(row)))
            .put(v::H_FILE, Cell::text(&row.path))
            .put(
                v::H_REVIEWED_IN_PERSON,
                yes(row.facts.review_level == "personally_reviewed"),
            )
            .put(v::H_DECISION_SO_FAR, Cell::wrap(&row.disposition_label))
            .put(v::H_ROW_ID, Cell::text(&row.facts.site_id))
            .put(v::H_FIX_ID, Cell::text(&row.facts.fix_id))
            .put(
                v::H_REVIEW_LEVEL,
                Cell::text(v::review_level_words(&row.facts.review_level)),
            )
            .put(v::H_REVIEWER_EDITED, yes(row.reviewer_edited))
            .put(v::H_EDIT_IDS, Cell::text(row.edit_ids.join(", ")));
        table.rows.push(c.assemble(&table.cols));
    }
    table.empty_note = Some(empty_note);
    table.header_note = audited_note;
    table
}

// ── What we checked ─────────────────────────────────────────────────────────────────────

/// Whether the gaps of a rule are all in repos where a model did work on it: then no repo is one
/// where the rule was "not reviewed".
fn worked_on_everywhere(by_repo: &[super::CoverageRepoCell]) -> bool {
    use crate::report_export::tool_not_run::IN_PART_LABEL;
    use camerata_api_types::not_checked::NOT_REVIEWED_PREFIX;
    let any = |label: &str| by_repo.iter().any(|c| c.result.starts_with(label));
    any(IN_PART_LABEL) && !any(NOT_REVIEWED_PREFIX)
}

/// The Result of a rule with no place to show, from what the ledger says of it. A rule that is
/// not clean never reads as clean: the reason of a gap is on Not checked.
fn result_without_places(result: RuleResult) -> &'static str {
    match result {
        RuleResult::Clean => "Clean",
        RuleResult::Found => "Found, see the problems",
        RuleResult::NotShownClean => v::NOTHING_TO_REPORT_NOT_CLEAN,
        RuleResult::PartlyChecked | RuleResult::NotChecked => {
            "Not fully checked, see the Not checked sheet"
        }
        RuleResult::NothingToCheck => "Nothing to check here",
    }
}

pub(super) fn rules_checked_table(
    coverage: &[CoverageRow],
    applied: &[RulesAppliedRow],
    areas_applied: &[crate::report_export::coverage_gaps::RepoNoteJson],
    lay: &Layout,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Table {
    let mut table = Table::new(
        v::RULES_CHECKED,
        vec![
            Col::plain(v::H_AREA, 18.0),
            Col::plain(v::H_RULE, 60.0),
            Col::plain(v::H_RESULT, 24.0),
            Col::plain(v::H_HOW_WE_CHECKED, 18.0),
            Col::plain(v::H_STANDARD_CITED, 40.0),
            Col::plain(v::H_ALTERNATIVE_APPLIED, 40.0),
            Col::plain(v::H_EVIDENCE, 44.0),
            Col::plain(v::H_GO_TO_FIX, 30.0),
            Col::technical(v::H_RULE_ID, 28.0),
        ],
    );
    table.frozen_cols = 2;
    let mut picks: BTreeMap<&str, Vec<&RulesAppliedRow>> = BTreeMap::new();
    for a in applied {
        picks.entry(a.rule_id.as_str()).or_default().push(a);
    }
    for row in coverage {
        // A result in words, not a bare integer: "0" does not say whether the rule was clean or
        // never ran, and the never-ran rules are named on Not checked.
        let has_problems = lay.first_problem_of_rule.contains_key(&row.rule_id);
        let could_not_finish = !has_problems && lay.not_checked_rules.contains(&row.rule_id);
        let mut result = if row.findings_count == 0 && could_not_finish {
            "Could not be completed".to_string()
        } else if row.findings_count == 0 {
            result_without_places(row.result).to_string()
        } else if !has_problems && lay.convention_place_of_rule.contains_key(&row.rule_id) {
            // A convention is what the code does, not a place with a problem.
            "Convention noted, no problem".to_string()
        } else {
            format!(
                "Found {} {}",
                row.findings_count,
                if row.findings_count == 1 {
                    "place"
                } else {
                    "places"
                }
            )
        };
        if row.not_fully_checked && (row.findings_count > 0 || could_not_finish) {
            result.push_str("\nNot fully checked, see the Not checked sheet");
        }
        if let Some(why) = row
            .why_not_clean
            .as_ref()
            .filter(|_| row.findings_count == 0)
        {
            result.push_str(&format!("\n{why}"));
        }
        if !row.by_repo.is_empty() {
            let everywhere = row.by_repo.iter().all(|c| c.result == "Clean");
            if row.findings_count == 0 && row.result == RuleResult::Clean && !everywhere {
                result = "Clean where it applies".to_string();
            } else if row.findings_count == 0
                && row.result == RuleResult::PartlyChecked
                && !could_not_finish
                && !worked_on_everywhere(&row.by_repo)
            {
                result = "Not reviewed in every service".to_string();
            }
            for cell in &row.by_repo {
                result.push_str(&format!("\n{}: {}", cell.repo, cell.result));
            }
        }
        let applied_here = picks.get(row.rule_id.as_str());
        let multi_pick = applied_here.is_some_and(|p| p.iter().any(|a| !a.repo.is_empty()));
        let chosen = applied_here
            .map(|p| {
                p.iter()
                    .map(|a| {
                        if multi_pick {
                            format!("{}: {}", a.repo, a.chosen)
                        } else {
                            a.chosen.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        let evidence = applied_here
            .map(|p| {
                p.iter()
                    .filter(|a| !a.evidence.is_empty())
                    .map(|a| {
                        if multi_pick {
                            format!("{}: {}", a.repo, a.evidence)
                        } else {
                            a.evidence.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        let go_to_fix = if let Some(g) = lay.plan.iter().find(|g| g.rule_id == row.rule_id) {
            let at = lay.fix_at.get(&g.id).map_or(0, |(r, _)| *r);
            Cell::link(v::FIX_PLAN, at, &g.label)
        } else if let Some(at) = lay.first_problem_of_rule.get(&row.rule_id) {
            Cell::link(v::ALL_PROBLEMS, *at, "See the problems")
        } else if let Some((sheet, at)) = lay
            .convention_place_of_rule
            .get(&row.rule_id)
            .and_then(|place| lay.placement.get(place))
        {
            Cell::link(sheet, *at, "See the convention")
        } else {
            Cell::Empty
        };
        let mut c = RowCells::default();
        c.put(v::H_AREA, Cell::text(&row.category))
            .put(v::H_RULE, Cell::wrap(&row.title))
            .put(v::H_RESULT, Cell::wrap(result))
            .put(v::H_HOW_WE_CHECKED, Cell::text(&row.how_checked))
            .put(v::H_STANDARD_CITED, Cell::wrap(&row.citation_label))
            .put(v::H_ALTERNATIVE_APPLIED, Cell::wrap(chosen))
            .put(v::H_EVIDENCE, Cell::wrap(evidence))
            .put(v::H_GO_TO_FIX, go_to_fix)
            .put(v::H_RULE_ID, Cell::text(&row.rule_id));
        table.rows.push(c.assemble(&table.cols));
    }
    // A rule an alternative was chosen for but that is not in the checked list still gets its
    // row, so the choice and its evidence are never lost.
    let listed: std::collections::HashSet<&str> =
        coverage.iter().map(|r| r.rule_id.as_str()).collect();
    for (rule_id, picks) in &picks {
        if listed.contains(rule_id) {
            continue;
        }
        let multi_pick = picks.iter().any(|a| !a.repo.is_empty());
        let join = |f: &dyn Fn(&RulesAppliedRow) -> &str| {
            picks
                .iter()
                .filter(|a| !f(a).is_empty())
                .map(|a| {
                    if multi_pick {
                        format!("{}: {}", a.repo, f(a))
                    } else {
                        f(a).to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut c = RowCells::default();
        c.put(
            v::H_AREA,
            Cell::text(crate::report_export::category_for(rule_id, corpus)),
        )
        .put(v::H_RULE, Cell::wrap(rule_title(rule_id, corpus)))
        .put(v::H_RESULT, Cell::text("Alternative chosen"))
        .put(v::H_ALTERNATIVE_APPLIED, Cell::wrap(join(&|a| &a.chosen)))
        .put(v::H_EVIDENCE, Cell::wrap(join(&|a| &a.evidence)))
        .put(v::H_RULE_ID, Cell::text(*rule_id));
        table.rows.push(c.assemble(&table.cols));
    }
    // #855: the areas whose rules ran on each repo, one row per repo after the rules. A positive
    // statement, so it sits here and never on Not checked. A run with no rule rows still says
    // so first, above these rows.
    let no_rules = "No rules were recorded as checked for this inspection.";
    if table.rows.is_empty() && !areas_applied.is_empty() {
        let mut c = RowCells::default();
        c.put(v::H_RULE, Cell::wrap(no_rules));
        table.rows.push(c.assemble(&table.cols));
    }
    for note in areas_applied {
        let areas = note
            .text
            .strip_prefix(v::RULES_APPLIED_AREA)
            .and_then(|t| t.strip_prefix(": "))
            .unwrap_or(&note.text);
        let mut c = RowCells::default();
        c.put(v::H_AREA, Cell::text(v::RULES_APPLIED_AREA))
            .put(v::H_RULE, Cell::wrap(&note.repo))
            .put(v::H_RESULT, Cell::wrap(areas));
        table.rows.push(c.assemble(&table.cols));
    }
    table.empty_note = Some(no_rules.into());
    table
}

/// The Patterns across services sheet: one row for each rule the services answer differently,
/// one column for each service.
pub(super) fn patterns_table(patterns: &crate::report_export::PatternsAcrossServicesJson) -> Table {
    let mut cols = vec![Col::plain(v::H_WHAT_WE_CHECKED, 56.0)];
    for repo in &patterns.repos {
        cols.push(Col::plain(repo, 34.0));
    }
    cols.push(Col::technical(v::H_RULE_ID, 28.0));
    let mut table = Table::new(v::PATTERNS_ACROSS_SERVICES, cols);
    table.header_note = Some(patterns.note.clone());
    for row in &patterns.rows {
        let mut cells = vec![Cell::wrap(&row.statement)];
        for repo in &patterns.repos {
            let label = row
                .cells
                .iter()
                .find(|cell| &cell.repo == repo)
                .map(|cell| crate::report_export::pattern_cell_label(&cell.state))
                .unwrap_or_default();
            cells.push(Cell::wrap(label));
        }
        cells.push(Cell::text(&row.rule_id));
        table.rows.push(cells);
    }
    table.empty_note =
        Some("No rule was found violated in one service and clean in another.".into());
    table
}

/// The rows the engine threw out and kept, for an internal export.
pub(super) fn engine_discards(
    discarded: &[crate::onboard::Finding],
) -> Vec<(String, String, usize, String, String, String)> {
    discarded
        .iter()
        .map(|f| {
            (
                crate::report_export::defect_headline(&f.detail, &f.rule_id),
                f.path.clone(),
                f.line,
                f.rule_id.clone(),
                crate::engine_discard::reason_of(f)
                    .unwrap_or("")
                    .to_string(),
                f.repo.clone(),
            )
        })
        .collect()
}

pub(super) fn ruled_out_table(
    ruled_out: &[&FindingRow],
    engine: &[(String, String, usize, String, String, String)],
) -> Table {
    let mut table = Table::new(
        v::RULED_OUT,
        vec![
            Col::plain(v::H_PROBLEM, 60.0),
            Col::plain(v::H_FILE, 40.0),
            Col::plain(v::H_LINE, 10.0),
            Col::plain(v::H_RULE, 40.0),
            Col::plain(v::H_RULED_OUT_BY, 16.0),
            Col::plain(v::H_REASON, 60.0),
            Col::technical(v::H_ROW_ID, 18.0),
            Col::technical(v::H_RULE_ID, 28.0),
        ],
    );
    table.frozen_cols = 1;
    for row in ruled_out {
        let mut c = RowCells::default();
        c.put(v::H_PROBLEM, Cell::wrap(&row.headline))
            .put(v::H_FILE, Cell::text(&row.path))
            .put(v::H_LINE, line_cell(row.line))
            .put(v::H_RULE, Cell::wrap(&row.rule_title))
            .put(v::H_RULED_OUT_BY, Cell::text(v::REVIEWER))
            .put(v::H_REASON, Cell::wrap(&row.fp_reason))
            .put(v::H_ROW_ID, Cell::text(&row.facts.site_id))
            // A fitted row is the library rule's, with the made-up id as detail (#742).
            .put(v::H_RULE_ID, Cell::text(row.rule_ids_entry(&row.rule_id)));
        table.rows.push(c.assemble(&table.cols));
    }
    for (headline, path, line, rule_id, reason, _repo) in engine {
        let mut c = RowCells::default();
        c.put(v::H_PROBLEM, Cell::wrap(headline))
            .put(v::H_FILE, Cell::text(path))
            .put(v::H_LINE, line_cell(*line))
            .put(v::H_RULE, Cell::wrap(rule_id))
            .put(v::H_RULED_OUT_BY, Cell::text(v::ENGINE))
            .put(v::H_REASON, Cell::wrap(reason))
            .put(v::H_RULE_ID, Cell::text(rule_id));
        table.rows.push(c.assemble(&table.cols));
    }
    table.empty_note = Some("Nothing was ruled out in this inspection.".into());
    table
}

/// What the Not checked sheet lists, collected from every place the inspection records a gap.
pub(super) struct NotChecked<'a> {
    pub not_assessed: &'a [NotAssessedRow],
    pub rules_not_run: &'a [crate::report_export::rule_results::RuleGap],
    pub tool_notes: &'a [ToolNote],
    pub dependency_notes: &'a [String],
    pub excluded_mechanical: &'a [String],
    pub gaps: &'a crate::report_export::CoverageGapsJson,
}

pub(super) fn not_checked_table(n: &NotChecked, corpus: Option<&camerata_rules::RuleSet>) -> Table {
    let mut table = Table::new(
        v::NOT_CHECKED,
        vec![
            Col::plain(v::H_GAP, 30.0),
            Col::plain(v::H_WHAT, 60.0),
            Col::plain(v::H_WHY, 60.0),
            Col::plain(v::H_REPO, 24.0),
            Col::plain(v::H_RULE, 40.0),
            Col::plain(v::H_MORE_DETAIL, 60.0),
            Col::technical(v::H_RULE_ID, 28.0),
        ],
    );
    let mut push =
        |gap: &str, what: &str, why: &str, repo: &str, rule: &str, detail: &str, rule_id: &str| {
            let mut c = RowCells::default();
            c.put(v::H_GAP, Cell::text(gap))
                .put(v::H_WHAT, Cell::wrap(what))
                .put(v::H_WHY, Cell::wrap(why))
                .put(v::H_REPO, Cell::text(repo))
                .put(v::H_RULE, Cell::wrap(rule))
                .put(v::H_MORE_DETAIL, Cell::wrap(detail))
                .put(v::H_RULE_ID, Cell::text(rule_id));
            table.rows.push(c.assemble(&table.cols));
        };
    for r in n.not_assessed {
        // The row's own statement is the "what"; the rule it belongs to has its own column.
        push(
            v::GAP_RULE_COULD_NOT_COMPLETE,
            &r.headline,
            &r.why,
            &r.repo,
            &r.rule_title,
            &r.detail,
            &r.rule_id,
        );
    }
    for gap in n.rules_not_run {
        push(
            match gap.kind {
                GapKind::PartOfFiles => v::GAP_RULE_PART_OF_FILES,
                GapKind::InPart => v::GAP_RULE_IN_PART,
                GapKind::NotRun => v::GAP_RULE_NOT_RUN,
                GapKind::NothingToCheck => v::GAP_NOTHING_TO_CHECK,
            },
            &rule_title(&gap.rule_id, corpus),
            &gap.reason,
            "",
            "",
            "",
            &gap.rule_id,
        );
    }
    for rid in n.excluded_mechanical {
        push(
            v::GAP_LEFT_TO_CI,
            &rule_title(rid, corpus),
            "This rule was not checked in this inspection.",
            "",
            "",
            "",
            rid,
        );
    }
    for note in n.tool_notes {
        let kind = match note.kind {
            ToolNoteKind::DidNotRun => v::GAP_TOOL_NOTE,
            ToolNoteKind::LeftPlacesOut => v::GAP_PLACES_LEFT_OUT,
            ToolNoteKind::NotFinished => v::GAP_CHECK_NOT_FINISHED,
            ToolNoteKind::Coverage => v::GAP_TOOL_COVERAGE,
        };
        push(kind, &note.text, "", "", "", "", "");
    }
    for note in n.dependency_notes {
        push(v::GAP_DEPENDENCY, note, "", "", "", "", "");
    }
    let g = n.gaps;
    // #855: each stack read under the general rules only, then the selected rules that were not
    // applied for their language (#1787). What each repo was checked against
    // ("Rules applied") is on Rules checked: it is not a gap.
    for (kind, notes) in [
        (v::GAP_GENERAL_RULES_ONLY, &g.general_rules_only),
        (v::GAP_SELECTED_NOT_APPLIED, &g.selected_rules_not_applied),
    ] {
        for note in notes {
            push(kind, &note.text, "", &note.repo, "", "", "");
        }
    }
    for line in g
        .failed_ai_passes
        .iter()
        .chain(&g.dependency_gaps)
        .chain(&g.file_limit_notes)
        .chain(g.skipped_summary.iter())
        .chain(g.evidence_note.iter())
    {
        push(v::GAP_REVIEW_PASS, line, "", "", "", "", "");
    }
    if let Some(note) = &g.scope_limited_note {
        push(v::GAP_RULE_SCOPE, note, "", "", "", "", "");
        for rule in &g.scope_limited_rules {
            push(
                v::GAP_RULE_SCOPE,
                &rule_title(&rule.rule_id, corpus),
                &format!("Scope: {}", rule.scope),
                "",
                "",
                &format!(
                    "Checked {} of {} files ({}).",
                    rule.files_checked,
                    rule.files_total,
                    if rule.changed_files_only {
                        "files changed since the earlier inspection"
                    } else {
                        "all files"
                    }
                ),
                &rule.rule_id,
            );
        }
    }
    for skipped in &g.skipped_files {
        push(
            v::GAP_FILE_NOT_READ,
            &skipped.path,
            &skipped.reason,
            &skipped.repo,
            "",
            &skipped.size,
            "",
        );
    }
    if let Some(note) = &g.skipped_beyond_cap_note {
        push(v::GAP_FILE_NOT_READ, note, "", "", "", "", "");
    }
    // #855: each type nothing reads or lists, with how many files; the files are listed above.
    for note in &g.unrecognized_types {
        push(v::GAP_FILE_NOT_READ, &note.text, "", &note.repo, "", "", "");
    }
    table.empty_note = Some("Everything in scope was checked.".into());
    // Above the table and not rows of it: Start here prints how many rows this sheet has, and what
    // no inspection covers is not something this one left out.
    table.notes_above = crate::report_export::OUTSIDE_THE_INSPECTION
        .map(str::to_string)
        .to_vec();
    table
}

// ── All source rows ─────────────────────────────────────────────────────────────────────

/// The banner of the All source rows sheet: its title and the first line.
pub(super) fn source_banner() -> (String, String) {
    (
        format!("{} (complete record)", v::ALL_SOURCE_ROWS),
        "Raw record. Every row the engine produced, including the collapsed source rows behind a \
         merged problem. A problem can be listed several times here. Every other sheet shows it \
         once."
            .to_string(),
    )
}

pub(super) fn source_rows_tables(
    sources: &[SiteRow],
    lay: &Layout,
    corpus: Option<&camerata_rules::RuleSet>,
    chunk: usize,
    names: &[String],
) -> Vec<Table> {
    let mut cols = vec![
        Col::plain(v::H_ROW_ROLE, 18.0),
        Col::plain(v::H_FOUND_HOW_MANY_WAYS, 12.0),
        Col::plain(v::H_REPRESENTED_BY, 24.0),
        Col::plain(v::H_SHOWN_ON, 22.0),
    ];
    cols.extend(problem_cols(lay, false));
    let mut ways: HashMap<&str, usize> = HashMap::new();
    for s in sources {
        *ways.entry(s.facts.site_id.as_str()).or_default() += 1;
    }
    let pages: Vec<&[SiteRow]> = if sources.is_empty() {
        vec![&[]]
    } else {
        sources.chunks(chunk).collect()
    };
    let mut out = Vec::new();
    for (page, name) in pages.iter().zip(names) {
        let mut table = Table::new(name, cols.clone());
        table.banner = Some(source_banner());
        table.frozen_cols = 1;
        for s in *page {
            let site = s;
            // A row behind a problem carries only what is its own: its place, rule and code.
            // The problem's fix, cited standard and long text are on its Primary row, and
            // repeating them for each of thousands of absorbed places would bury the sheet.
            let mut c = match (s.parent, site.site_type == v::ROLE_PRIMARY) {
                (SiteParent::Problem(row), true) => problem_cells(row, lay),
                (SiteParent::Dependency(dep), _) => dep_source_cells(dep),
                (SiteParent::Problem(_), false) => {
                    let mut lean = RowCells::default();
                    lean.put(v::H_ROW_ID, Cell::text(&site.facts.site_id))
                        .put(v::H_FIX_ID, Cell::text(&site.facts.fix_id))
                        .put(
                            v::H_REVIEW_LEVEL,
                            Cell::text(v::review_level_words(&site.facts.review_level)),
                        );
                    lean
                }
            };
            let represented = match lay.placement.get(&site.facts.site_id) {
                Some((sheet, row)) => Cell::link(sheet, *row, sheet),
                None => Cell::Empty,
            };
            c.put(v::H_ROW_ROLE, Cell::text(site.site_type))
                .put(
                    v::H_FOUND_HOW_MANY_WAYS,
                    Cell::Num(ways.get(site.facts.site_id.as_str()).copied().unwrap_or(1) as f64),
                )
                .put(v::H_REPRESENTED_BY, represented)
                .put(v::H_SHOWN_ON, Cell::text(site.listed_on))
                .put(
                    v::H_SEVERITY,
                    Cell::Severity(site.severity.to_ascii_lowercase()),
                )
                .put(v::H_PROBLEM, Cell::wrap(&site.headline))
                .put(v::H_FILE, Cell::text(&site.path))
                .put(v::H_LINE, line_cell(site.line))
                .put(v::H_REPO, Cell::text(&site.repo))
                .put(v::H_CODE_SEEN, Cell::Mono(site.snippet.clone()))
                .put(v::H_RULES, Cell::wrap(source_rule_title(s, corpus)))
                .put(v::H_RULE_IDS, Cell::text(source_rule_ids(s)));
            table.rows.push(c.assemble(&table.cols));
        }
        table.empty_note = Some("No source rows were produced.".into());
        out.push(table);
    }
    out
}

/// The Rules cell of a source row: the rule its place counts under (#742). The row's own place
/// reads as its row does on All problems; a place merged into it under a made-up id that was
/// fitted reads as the library rule.
fn source_rule_title(site: &SiteRow, corpus: Option<&camerata_rules::RuleSet>) -> String {
    match site.parent {
        SiteParent::Problem(row) if site.rule_id == row.rule_id => {
            if row.fitted_from().is_some() {
                row.rule_title.clone()
            } else {
                rule_title(&site.rule_id, corpus)
            }
        }
        SiteParent::Problem(row) => rule_title(row.counted_id_of(&site.rule_id), corpus),
        SiteParent::Dependency(_) => rule_title(&site.rule_id, corpus),
    }
}

/// The Rule ids cell of a source row: a made-up id that was fitted is listed under its library
/// rule, with the made-up id as detail, as on All problems (#742).
fn source_rule_ids(site: &SiteRow) -> String {
    match site.parent {
        SiteParent::Problem(row) => row.rule_ids_entry(&site.rule_id),
        SiteParent::Dependency(_) => site.rule_id.clone(),
    }
}

fn dep_source_cells(dep: &DepRow) -> RowCells {
    let mut c = RowCells::default();
    let area = crate::report_export::category_for(crate::dep_audit::DEP_AUDIT_RULE_ID, None);
    c.put(v::H_AREA, Cell::text(&area))
        .put(v::H_SOURCE, Cell::text(v::SOURCE_DETERMINISTIC))
        .put(v::H_WHAT_TO_DO_HERE, Cell::wrap(dep_action(dep)))
        .put(
            v::H_REVIEWED_IN_PERSON,
            yes(dep.facts.review_level == "personally_reviewed"),
        )
        .put(v::H_ROW_ID, Cell::text(&dep.facts.site_id))
        .put(v::H_FIX_ID, Cell::text(&dep.facts.fix_id))
        .put(
            v::H_REVIEW_LEVEL,
            Cell::text(v::review_level_words(&dep.facts.review_level)),
        )
        .put(v::H_REVIEWER_EDITED, yes(dep.reviewer_edited))
        .put(v::H_EDIT_IDS, Cell::text(dep.edit_ids.join(", ")))
        .put(v::H_KIND, Cell::text("dependency_advisory"));
    c
}

// ── Glossary ────────────────────────────────────────────────────────────────────────────

/// The first block of the Glossary sheet: the Key terms heading with its line, then each key
/// term with its plain wording.
pub(crate) fn key_term_rows() -> Vec<[String; 3]> {
    let mut rows = vec![[
        v::KEY_TERMS.to_string(),
        v::KEY_TERMS_SHEET_INTRO.to_string(),
        String::new(),
    ]];
    rows.extend(v::key_terms().into_iter().map(|(term, plain)| {
        [
            term.to_string(),
            plain.to_string(),
            v::KEY_TERMS.to_string(),
        ]
    }));
    rows
}

/// The Key terms diagram at the top of the Glossary sheet (#743), drawn in cells: the heading with
/// the package's own counts (the PDF's `key_terms_diagram.counts_line`), then each box of
/// [`v::key_terms_diagram`] in reading order, set in by [`v::KEY_TERMS_DIAGRAM_STEP`] for each box that holds
/// it, then the lines on rules and on the shape it draws. Every row after the heading names the heading in its last
/// column, as each key term names Key terms, so a filter on that column keeps the picture whole.
pub(crate) fn key_terms_diagram_rows(
    counts: &crate::report_export::ReportCounts,
) -> Vec<Vec<Cell>> {
    let heading = || Cell::wrap(v::KEY_TERMS_DIAGRAM);
    let mut rows = vec![vec![
        heading(),
        Cell::wrap(crate::report_export::counts_prose::key_terms_diagram_line(
            counts,
        )),
        Cell::Empty,
    ]];
    let diagram = v::key_terms_diagram();
    for (depth, b) in diagram.flatten(0) {
        rows.push(vec![
            Cell::wrap(format!(
                "{}{}",
                v::KEY_TERMS_DIAGRAM_STEP.repeat(depth),
                b.term
            )),
            Cell::wrap(b.note),
            heading(),
        ]);
    }
    for line in [
        v::KEY_TERMS_DIAGRAM_RULES_LINE,
        v::KEY_TERMS_DIAGRAM_SHAPE_LINE,
    ] {
        rows.push(vec![Cell::Empty, Cell::wrap(line), heading()]);
    }
    rows
}

pub(super) fn glossary_table(
    internal: bool,
    framework_references: bool,
    open_checks: bool,
    counts: &crate::report_export::ReportCounts,
) -> Table {
    let mut table = Table::new(
        v::GLOSSARY,
        vec![
            Col::plain(v::H_TERM, 30.0),
            Col::plain(v::H_PLAIN_MEANING, 90.0),
            Col::plain(v::H_WHERE_YOU_MEET_IT, 50.0),
        ],
    );
    let internal_entries: &[v::GlossaryEntry] = if internal {
        v::INTERNAL_GLOSSARY_ENTRIES
    } else {
        &[]
    };
    // The Key terms diagram first, with the package's own counts, then the short glossary: the
    // key terms in plain words, under their heading. The same picture and list are the PDF's Key
    // terms page.
    table.rows.extend(key_terms_diagram_rows(counts));
    for row in key_term_rows() {
        table.rows.push(row.into_iter().map(Cell::wrap).collect());
    }
    // The framework surfaces' rows only where the package shows them (#488, #490).
    let framework_entries: &[v::GlossaryEntry] = if framework_references {
        v::FRAMEWORK_GLOSSARY_ENTRIES
    } else {
        &[]
    };
    for e in v::GLOSSARY_ENTRIES
        .iter()
        .chain(framework_entries)
        .chain(internal_entries)
    {
        table.rows.push(vec![
            Cell::wrap(e.term),
            Cell::wrap(e.meaning),
            Cell::wrap(e.where_you_meet_it),
        ]);
    }
    // Only a package that has an open check speaks of one.
    if open_checks {
        table.rows.push(vec![
            Cell::wrap(checks::COLUMN_CHECK_FIRST),
            Cell::wrap(checks::GLOSSARY),
            Cell::wrap([v::ALL_PROBLEMS, v::FIX_PLAN, v::TASKS].join(", ")),
        ]);
    }
    table
}

// ── Start here ──────────────────────────────────────────────────────────────────────────

/// The facts the Start here sheet states about the inspection, in the words of the PDF cover.
pub(super) struct StartFacts<'a> {
    pub report: &'a crate::onboard::ScanReport,
    pub opts: &'a crate::report_export::ReportOptions,
    /// The scorecard, the rows the PDF prints.
    pub scorecard: Vec<crate::report_export::CategoryRowJson>,
    /// The vulnerable packages by severity, which the scorecard's Total counts too.
    pub advisories: [usize; 4],
    /// How many rows each sheet holds, in reading order.
    pub counts: Vec<(String, usize)>,
    /// The counts object: the scorecard's Total prints its figures.
    pub totals: &'a crate::report_export::ReportCounts,
    /// The hours of all critical work and of everything marked First, as the PDF says them.
    pub work_lines: Vec<String>,
    /// When the package is made, as the PDF cover prints it.
    pub package_made_on: String,
    /// The one line that says what the rules checked came to.
    pub coverage_summary: String,
    /// Every model stage of the run and its model: the same list the PDF data and
    /// `json/inspection.json` carry ([`crate::report_export::model_stages()`]).
    pub model_stages: &'a crate::report_export::ModelStagesJson,
    /// On an internal workbook: the rows flagged as possible false positives and how many of
    /// them are decided. `None` on a client workbook, which never mentions the flag.
    pub possible_false_positives: Option<(usize, usize)>,
    /// On an internal workbook: the fixes that may duplicate another and how many of them are
    /// decided. `None` on a client workbook, which never mentions the hint.
    pub possible_duplicates: Option<(usize, usize)>,
}

pub(crate) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The cover's code volume line: lines of code, by language, and by repo for several repos.
pub(super) fn code_volume_label(report: &crate::onboard::ScanReport) -> Option<String> {
    if report.code_lines == 0 {
        return None;
    }
    let mut base = format!(
        "{} {} of code",
        thousands(report.code_lines),
        if report.code_lines == 1 {
            "line"
        } else {
            "lines"
        }
    );
    if !report.code_lines_by_language.is_empty() {
        base.push_str(&format!(
            " ({})",
            report
                .code_lines_by_language
                .iter()
                .map(|l| format!("{}: {}", l.language, thousands(l.lines)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if report.repos.len() > 1 && !report.volume_by_repo.is_empty() {
        base.push_str(&format!(
            ". By repo: {}",
            report
                .volume_by_repo
                .iter()
                .map(|r| format!("{}: {}", r.repo, thousands(r.lines)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Some(base)
}

/// Problems by area and severity (critical, high, medium, low): each place is counted in every
/// area where a rule fired at it, at the worst severity of that area's rules there. A place with
/// rules from several areas is in each of them; the counts object counts each place once.
pub(crate) fn problem_counts<'a>(
    rows: impl Iterator<Item = &'a FindingRow>,
) -> BTreeMap<String, [usize; 4]> {
    let slot = |severity: &str| match severity {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    };
    // The place is the one place key (a whole-file problem is a place of its own rule).
    type Key = (String, String, usize, String, String);
    let mut worst: BTreeMap<Key, usize> = BTreeMap::new();
    for r in rows.filter(|r| !r.is_fp && kind_sheet(r) == KindSheet::Findings) {
        let (repo, path, line, rule) =
            crate::review_tree::place_key(&r.repo, &r.path, r.line, &r.rule_id, &r.place_subject);
        let key = (
            repo.to_string(),
            path.to_string(),
            line,
            rule.to_string(),
            r.category.clone(),
        );
        let s = slot(&r.severity);
        let e = worst.entry(key).or_insert(s);
        *e = (*e).min(s);
    }
    let mut by_area: BTreeMap<String, [usize; 4]> = BTreeMap::new();
    for ((_, _, _, _, area), s) in worst {
        by_area.entry(area).or_insert([0; 4])[s] += 1;
    }
    by_area
}

pub(super) fn write_start_here(
    wb: &mut Workbook,
    fmts: &Formats,
    facts: &StartFacts,
) -> Result<(), XlsxError> {
    let mut ws = CappedSheet::new(wb.add_worksheet());
    ws.set_name(v::START_HERE)?;
    let _ = ws.set_tab_color(Color::from(v::tab_color_of(v::START_HERE)));
    ws.set_column_width(0, 34.0)?;
    ws.set_column_width(1, 90.0)?;
    for c in 2..6u16 {
        ws.set_column_width(c, 12.0)?;
    }
    ws.set_column_width(6, 16.0)?;
    let link_fmt = rust_xlsxwriter::Format::new()
        .set_font_color("#0563C1")
        .set_underline(rust_xlsxwriter::FormatUnderline::Single);
    let wrap = fmts.cell(None, true, false);

    let mut r = 0u32;
    // An internal export of an incomplete run says so above everything (PO ruling on #582).
    if let Some(marking) = &fmts.marking {
        ws.write_text_with_format(r, 0, marking, &Formats::marking_format())?;
        r += fmts.marking_rows();
    }
    ws.write_text_with_format(r, 0, v::WORKBOOK_TITLE, &fmts.title)?;
    r += 2;
    let opts = facts.opts;
    if !opts.project_title.is_empty() {
        ws.write_text(r, 0, &opts.project_title)?;
        r += 1;
    }
    let client = crate::report_export::clean_client_name(&opts.client_name);
    if !client.is_empty() {
        ws.write_text(r, 0, format!("{} {client}", v::P_PREPARED_FOR))?;
        r += 1;
    }
    if !opts.prepared_by.is_empty() {
        ws.write_text(r, 0, format!("{} {}", v::P_PREPARED_BY, opts.prepared_by))?;
        r += 1;
    }
    r += 1;
    ws.write_text_with_format(
        r,
        0,
        "This file holds the detail behind your report. Begin with the Fix plan: one row for \
         each fix, in the order to do them. Click a sheet name below to open it; every sheet has \
         a link back to this page.",
        &wrap,
    )?;
    ws.set_row_height(r, 48)?;
    r += 2;

    // ── The sheets, each linked, with what it is and how many rows it holds ──
    ws.write_text_with_format(r, 0, "Where everything is", &fmts.section_title)?;
    r += 1;
    for (c, h) in [v::H_SHEET, v::H_WHAT_IT_IS, v::H_ROWS].iter().enumerate() {
        ws.write_text_with_format(r, c as u16, *h, &fmts.header)?;
    }
    r += 1;
    let mut last_group: Option<v::SheetGroup> = None;
    for info in &v::SHEETS {
        let Some((name, count)) = facts.counts.iter().find(|(n, _)| n == info.name) else {
            continue; // a sheet this workbook does not hold
        };
        if last_group != Some(info.group) {
            ws.write_text_with_format(r, 0, info.group.heading(), &fmts.bold)?;
            r += 1;
            last_group = Some(info.group);
        }
        if name == v::START_HERE {
            ws.write_text(r, 0, name)?;
        } else {
            ws.write_link_with_format(r, 0, &super::tables::link_target(name, 0), name, &link_fmt)?;
        }
        ws.write_text_with_format(r, 1, info.purpose, &wrap)?;
        if name != v::START_HERE {
            ws.write_number(r, 2, *count as f64)?;
        }
        r += 1;
    }
    r += 1;

    // ── The headline: Tasks by severity (#690), then the Fixes they cover (#626) ──
    ws.write_text_with_format(r, 0, v::TASKS_BY_SEVERITY, &fmts.section_title)?;
    r += 1;
    for (c, h) in ["", "Critical", "High", "Medium", "Low", "Total"]
        .iter()
        .enumerate()
    {
        ws.write_text_with_format(r, c as u16, *h, &fmts.header)?;
    }
    r += 1;
    {
        let by = &facts.totals.tasks.by_severity;
        ws.write_text_with_format(r, 0, v::TASKS_ROW, &fmts.bold)?;
        for (i, count) in [by.critical, by.high, by.medium, by.low].iter().enumerate() {
            ws.write_number_with_format(r, (i + 1) as u16, *count as f64, &fmts.bold)?;
        }
        ws.write_number_with_format(r, 5, by.sum() as f64, &fmts.bold)?;
        r += 1;
    }
    {
        let by = &facts.totals.fixes.by_severity;
        // The Fixes the Tasks cover, a level down: not bold, so the Tasks row is the headline.
        ws.write_text(r, 0, v::FIXES_ROW)?;
        for (i, count) in [by.critical, by.high, by.medium, by.low].iter().enumerate() {
            ws.write_number(r, (i + 1) as u16, *count as f64)?;
        }
        ws.write_number(r, 5, by.sum() as f64)?;
        r += 1;
        let apart = crate::report_export::counts_prose::fix_not_counted_phrase(facts.totals);
        if !apart.is_empty() {
            ws.write_text(r, 0, v::FIXES_NOT_COUNTED)?;
            ws.write_text(r, 1, &apart)?;
            r += 1;
        }
        ws.write_text(r, 0, v::TASKS_BY_SEVERITY_NOTE)?;
        r += 1;
        let depend = facts.totals.problems.depend_on_a_check;
        if depend > 0 {
            ws.write_text(r, 0, checks::PROBLEMS_THAT_DEPEND)?;
            ws.write_number(r, 1, depend as f64)?;
            r += 1;
        }
        // The hours of all critical work and of everything marked First, as the PDF says them.
        for line in &facts.work_lines {
            ws.write_text(r, 0, line)?;
            r += 1;
        }
        r += 1;
    }

    // ── The scorecard ──
    ws.write_text_with_format(r, 0, "Scorecard", &fmts.section_title)?;
    r += 1;
    let headers = [
        v::H_AREA,
        "Critical",
        "High",
        "Medium",
        "Low",
        "Total",
        v::H_AREA_STATUS,
    ];
    for (c, h) in headers.iter().enumerate() {
        ws.write_text_with_format(r, c as u16, *h, &fmts.header)?;
    }
    r += 1;
    // Each place once, as the counts object has them, and each vulnerable package once.
    let totals = {
        let by = &facts.totals.problems.by_severity;
        let [critical, high, medium, low] = facts.advisories;
        [
            by.critical + critical,
            by.high + high,
            by.medium + medium,
            by.low + low,
        ]
    };
    for row in &facts.scorecard {
        ws.write_text(r, 0, &row.category)?;
        let counts = [row.critical, row.high, row.medium, row.low];
        for (i, count) in counts.iter().enumerate() {
            ws.write_number(r, (i + 1) as u16, *count as f64)?;
        }
        ws.write_number(r, 5, counts.iter().sum::<usize>() as f64)?;
        ws.write_text(r, 6, &row.status)?;
        r += 1;
    }
    ws.write_text_with_format(r, 0, "Total", &fmts.bold)?;
    for (i, total) in totals.iter().enumerate() {
        ws.write_number_with_format(r, (i + 1) as u16, *total as f64, &fmts.bold)?;
    }
    let total = totals.iter().sum::<usize>();
    ws.write_number_with_format(r, 5, total as f64, &fmts.bold)?;
    r += 1;
    let areas = crate::report_export::rule_results::problems_of_all_areas(&facts.scorecard);
    let twice = v::areas_add_up_line(areas, total);
    if !twice.is_empty() {
        ws.write_text(r, 0, &twice)?;
        r += 1;
    }
    r += 1;

    // ── About the inspection, in the words of the PDF cover ──
    let report = facts.report;
    ws.write_text_with_format(r, 0, "About this inspection", &fmts.section_title)?;
    r += 1;
    ws.write_text(r, 0, v::P_REPOS_INSPECTED)?;
    ws.write_text(r, 1, report.repos.join(", "))?;
    r += 1;
    for aref in &report.provenance.audited_refs {
        let sha = aref
            .sha
            .as_deref()
            .map(|s| s.chars().take(7).collect::<String>())
            .unwrap_or_else(|| "no commit recorded".to_string());
        let branch = aref.branch.as_deref().unwrap_or("unknown branch");
        let dirty = if aref.dirty { " (dirty)" } else { "" };
        ws.write_text(r, 0, &aref.repo)?;
        ws.write_text(r, 1, format!("{sha} on {branch}{dirty}"))?;
        r += 1;
    }
    ws.write_text(r, 0, v::P_FILES_SCANNED)?;
    ws.write_text(
        r,
        1,
        format!(
            "{} ({} excluded as noise)",
            thousands(report.files_scanned),
            thousands(report.files_excluded)
        ),
    )?;
    r += 1;
    ws.write_text(r, 0, v::P_FILE_TYPES)?;
    let types = crate::onboard::files::inspected_types();
    let mut chars = types.chars();
    let sentence_case: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    ws.write_text(r, 1, sentence_case)?;
    r += 1;
    if let Some(volume) = code_volume_label(report) {
        ws.write_text(r, 0, v::P_CODE_VOLUME)?;
        ws.write_text(r, 1, volume)?;
        r += 1;
    }
    ws.write_text(r, 0, v::P_GENERATED)?;
    // The scan time, the same string the PDF cover prints.
    ws.write_text(
        r,
        1,
        crate::report_export::generated_at_label(&report.provenance),
    )?;
    r += 1;
    ws.write_text(r, 0, v::P_PACKAGE_MADE_ON)?;
    ws.write_text(r, 1, &facts.package_made_on)?;
    r += 1;
    // #584: each model stage and the model it ran on, the PDF's list, one row a stage. The note
    // (no model used, or an older run) sits beside the heading.
    ws.write_text(r, 0, v::P_MODELS_BY_STAGE)?;
    if let Some(note) = &facts.model_stages.note {
        ws.write_text(r, 1, note)?;
    }
    r += 1;
    for stage in &facts.model_stages.stages {
        ws.write_text(r, 0, &stage.label)?;
        ws.write_text(r, 1, &stage.detail)?;
        r += 1;
    }
    ws.write_text(r, 0, v::P_WHAT_WE_CHECKED)?;
    ws.write_text(r, 1, &facts.coverage_summary)?;
    r += 1;
    // An inspection finished by a rerun or recheck on another build names both builds and what
    // ran again: the same sentence "How this was done" carries in the PDF.
    if let Some(rerun) = report.ledger.rerun() {
        ws.write_text(r, 0, v::P_HOW_THIS_WAS_DONE)?;
        ws.write_text_with_format(r, 1, rerun.report_sentence(), &wrap)?;
        ws.set_row_height(r, 80)?;
        r += 1;
    }
    // What a person read and the review budget: the PDF's words, so a blank Reviewed in person
    // cell is explained.
    ws.write_text(r, 0, v::H_REVIEWED_IN_PERSON)?;
    ws.write_text(r, 1, v::review_line(&facts.totals.review))?;
    if let Some((flagged, decided)) = facts.possible_false_positives {
        r += 1;
        ws.write_text(r, 0, v::P_POSSIBLE_FALSE_POSITIVES)?;
        ws.write_text(
            r,
            1,
            v::possible_false_positive_count_line(flagged, decided),
        )?;
    }
    if let Some((hinted, decided)) = facts.possible_duplicates {
        r += 1;
        ws.write_text(r, 0, v::P_POSSIBLE_DUPLICATES)?;
        ws.write_text(r, 1, v::possible_duplicate_count_line(hinted, decided))?;
    }
    Ok(())
}

#[cfg(test)]
mod key_terms_diagram_tests {
    use super::*;

    /// #743: the Glossary draws the diagram as an outline, each box set in under the box that
    /// holds it, so the cells show the same nesting the PDF's boxes do.
    #[test]
    fn the_glossary_sets_each_diagram_box_in_under_the_box_that_holds_it() {
        let rows = key_terms_diagram_rows(&crate::report_export::ReportCounts::default());
        let terms: Vec<String> = rows
            .iter()
            .filter_map(|r| match (&r[0], &r[2]) {
                (Cell::Wrap(term), Cell::Wrap(_)) => Some(term.clone()),
                _ => None,
            })
            .collect();
        let at =
            |depth: usize, term: &str| format!("{}{term}", v::KEY_TERMS_DIAGRAM_STEP.repeat(depth));
        assert_eq!(
            terms,
            vec![
                at(0, v::TASK),
                at(1, v::H_FIX),
                at(2, v::H_PROBLEM),
                at(3, v::TERM_PLACE),
                at(2, v::H_PROBLEM),
                at(3, v::TERM_PLACE),
                at(1, v::H_FIX),
                at(2, v::H_PROBLEM),
                at(3, v::TERM_PLACE),
            ]
        );
        assert!(
            !v::KEY_TERMS_DIAGRAM_STEP.is_empty() && v::KEY_TERMS_DIAGRAM_STEP.trim().is_empty()
        );
    }
}
