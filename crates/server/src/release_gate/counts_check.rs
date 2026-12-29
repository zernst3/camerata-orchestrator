//! The gate's check of every count in the package (single counts, work order B; design section
//! 5.7). [`counts_problems`](super::consistency::counts_problems) calls it.
//!
//! The recount works from the archive's JSON files with its own small tally. It does NOT call
//! `report_counts` or `places_of`: a check that calls the code it checks proves nothing. The only
//! thing it shares with the object is the data type [`ReportCounts`], used as a plain container.
//!
//! Checks (numbers are the design's):
//!
//! 1. The recount equals the object in `json/inspection.json`, field by field.
//! 2. The identities hold, on the recount and on the object (restated here, not called).
//! 3. Every surface equals the object: the PDF data's `counts`, the cover, the grid, the
//!    methodology fields the template prints as "problems" and "need a decision", the Key terms
//!    diagram's counts and sentence in the PDF data and on the Glossary sheet (#743), the Start
//!    here row counts, the rows of each sheet and `tickets.csv`.
//! 4. Every count sentence in the PDF data equals the sentence rebuilt from the recount.
//! 5. No stray number: every integer in an executive summary override is a value of the object.
//! 6. (work order D, flag off, not built: it needs the status words D introduces.)
//! 7. (work order D, flag off) Every folded row names its head in `carried_by`.

use camerata_api_types::package_paths::{
    ALL_FINDINGS_JSON, DEPENDENCIES_JSON, FALSE_POSITIVES_JSON, INSPECTION_JSON,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;

use super::archive::Grid;
use super::reading::{json_of, Rows};
use super::report::Problem;
use crate::report_export::counts_prose;
use crate::report_export::{AuditReportJson, ReportCounts};
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;

const COUNTS: &str = "counts";

/// Which of the design's checks run. Checks 1 to 5 run today; 7 belongs to work order D and is
/// off until D switches it on.
#[derive(Debug, Clone, Copy, Default)]
pub struct CountsChecks {
    /// Check 7 (work order D): every folded row names its head in `carried_by`.
    pub folded_rows_name_their_head: bool,
}

pub(super) fn problem(file: &str, location: &str, message: impl AsRef<str>) -> Problem {
    Problem::new(file, location, message, None)
}

pub(super) fn text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// The gate's own place key for a JSON row: (repo, path, line), and for a whole-file problem
/// (line 0) the rule id as well, so whole-file problems of different rules are separate places.
/// A dependency advisory row also has its package after the rule id (`place_subject`, empty or
/// missing in an export that predates it), the same key `review_tree::place_key` makes.
pub(super) fn place_key_of(row: &Value) -> (String, String, String, String) {
    let line = text(row, "line");
    let rule = if line == "0" {
        let subject = text(row, "place_subject");
        if subject.is_empty() {
            text(row, "rule_id")
        } else {
            format!("{}\n{subject}", text(row, "rule_id"))
        }
    } else {
        String::new()
    };
    (text(row, "repo"), text(row, "path"), line, rule)
}

/// Whether a dependency row is no change to make: a suppressed `status` (carried by the baseline
/// or waived inline) or a reviewer who accepted it (#1691). A row of an export that predates the
/// two fields has neither and is still to do.
pub(super) fn is_suppressed_row(row: &Value) -> bool {
    crate::finding_status::is_suppressed(&text(row, "status"))
        || matches!(
            text(row, "disposition_kind").as_str(),
            "Ignored" | "BaselineAccepted" | "WaivedInline"
        )
}

/// Whether the row is an open question that still waits for a decision: the gate's own reading of
/// the row's rule and bucket.
fn is_unsettled_question(row: &Value) -> bool {
    text(row, "rule_id") == "AI-OPEN-QUESTION" && text(row, "bucket") == "held"
}

/// Whether a problem row is a change still to make: no reviewer, baseline record or waiver
/// accepted it, and it is no open question that waits for a decision.
pub(super) fn is_change(row: &Value) -> bool {
    !matches!(
        text(row, "disposition_kind").as_str(),
        "Ignored" | "BaselineAccepted" | "WaivedInline"
    ) && !is_unsettled_question(row)
}

/// Whether the files say of the row that nobody decided it, in the one wording for that.
fn is_undecided(row: &Value) -> bool {
    v::is_undecided(&text(row, "disposition_label"))
}

/// Whether the files say of the row that the reviewer edited it and decided nothing.
fn is_edited(row: &Value) -> bool {
    v::is_edited_not_decided(&text(row, "disposition_label"))
}

fn cannot_recount(file: &str, why: impl AsRef<str>) -> Problem {
    problem(
        file,
        COUNTS,
        format!(
            "the counts cannot be recounted from the package: {}",
            why.as_ref()
        ),
    )
}

/// A dataset of the archive that must be a JSON array of rows. Missing or any other shape is a
/// problem (fail closed): the recount works from these files, so a package that cannot be
/// recounted is not a package that passes.
pub(super) fn array_of(entries: &Entries, name: &str) -> Result<Rows, Problem> {
    let Some(bytes) = entries.get(name) else {
        return Err(cannot_recount(name, "the file is missing"));
    };
    match json_of(bytes) {
        Ok(doc) if doc.is_array() => Ok(Rows::of(doc)),
        Ok(_) => Err(cannot_recount(name, "the file is not a JSON array of rows")),
        Err(e) => Err(cannot_recount(
            name,
            format!("the file does not parse ({e})"),
        )),
    }
}

pub(super) fn severity_slot(s: &str) -> usize {
    match s {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

/// The rows of the dependencies file by severity: critical, high, medium, low. The scorecard counts
/// them in the Security row (#1789).
pub(super) fn advisories_by_severity(entries: &Entries) -> [usize; 4] {
    let mut counts = [0; 4];
    for row in array_of(entries, DEPENDENCIES_JSON)
        .unwrap_or_default()
        .iter()
    {
        counts[severity_slot(row["severity"].as_str().unwrap_or_default())] += 1;
    }
    counts
}

/// The recount, from the archive's own files, with a tally written for this check alone. A file
/// it needs that is missing or of the wrong shape is a problem, never a pass (fail closed).
pub(super) fn recount(
    entries: &Entries,
    report: &AuditReportJson,
) -> Result<ReportCounts, Vec<Problem>> {
    let mut failures = Vec::new();
    let mut take = |name: &str| match array_of(entries, name) {
        Ok(rows) => rows,
        Err(p) => {
            failures.push(p);
            Rows::default()
        }
    };
    let live = take(ALL_FINDINGS_JSON);
    let ruled_out = take(FALSE_POSITIVES_JSON);
    let deps = take(DEPENDENCIES_JSON);
    let read = match entries.get(INSPECTION_JSON).map(|b| json_of(b)) {
        Some(Ok(doc)) if doc.is_null() => Err("it holds nothing (`null`)".to_string()),
        Some(Ok(doc)) => Ok(doc),
        Some(Err(e)) => Err(format!("the file does not parse ({e})")),
        None => Err("the file is missing".to_string()),
    };
    let findings_json: Arc<Value> = read.unwrap_or_else(|why| {
        failures.push(cannot_recount(INSPECTION_JSON, why));
        Arc::new(Value::Null)
    });
    let mut list = |key: &str, why: &str| {
        let list = findings_json.get(key).and_then(Value::as_array);
        if list.is_none() && !findings_json.is_null() {
            failures.push(cannot_recount(INSPECTION_JSON, why));
        }
        list
    };
    let fixes = list("fixes", "it has no fixes array to count the fixes from");
    let tasks = list("tasks", "it has no tasks array to count the Tasks from");
    let (Some(fixes), Some(tasks), true) = (fixes, tasks, failures.is_empty()) else {
        return Err(failures);
    };

    let is_problem = |r: &&Value| {
        crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&text(r, "kind").as_str())
    };
    let problem_rows: Vec<&Value> = live.iter().filter(is_problem).collect();

    let mut c = ReportCounts::default();
    c.rows.dependency = deps.len();
    c.rows.ruled_out = ruled_out.len();
    c.rows.problem = problem_rows.len();
    c.rows.convention = live
        .iter()
        .filter(|r| {
            matches!(
                text(r, "kind").as_str(),
                "convention_observed" | "no_convention"
            )
        })
        .count();
    c.rows.not_checked = live
        .iter()
        .filter(|r| text(r, "kind") == "not_assessed")
        .count();
    c.rows.tool_preview = live
        .iter()
        .filter(|r| text(r, "provenance").starts_with("Preview:"))
        .count();
    c.rows.total = live.len() + ruled_out.len() + deps.len();

    let mut at: BTreeMap<(String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for r in &problem_rows {
        at.entry(place_key_of(r)).or_default().push(r);
    }
    c.problems.total = at.len();
    for members in at.values() {
        c.rows.folded += members.len() - 1;
        let worst = members
            .iter()
            .map(|m| severity_slot(&text(m, "severity")))
            .min()
            .unwrap_or(3);
        let sev = ["critical", "high", "medium", "low"][worst.min(3)];
        c.problems.by_severity.add(sev);
        let buckets: Vec<String> = members.iter().map(|m| text(m, "bucket")).collect();
        let known = ["do_now", "do_next", "plan", "informational", "accepted"];
        // Fail closed: a held row, or a bucket nobody knows, needs a decision.
        if buckets.iter().any(|b| !known.contains(&b.as_str())) {
            c.problems.needs_decision += 1;
            c.problems.needs_decision_by_severity.add(sev);
        } else if buckets.iter().any(|b| b == "do_now") {
            c.problems.for_action += 1;
            c.problems.first += 1;
        } else if buckets.iter().any(|b| b == "do_next") {
            c.problems.for_action += 1;
            c.problems.next += 1;
        } else if buckets.iter().any(|b| b == "plan") {
            c.problems.for_action += 1;
            c.problems.later += 1;
        } else if buckets.iter().any(|b| b == "informational") {
            c.problems.information_only += 1;
            c.problems.information_only_by_severity.add(sev);
        } else {
            c.problems.accepted += 1;
        }
        if members
            .iter()
            .any(|m| m.get("escalated").and_then(Value::as_bool) == Some(true))
        {
            c.problems.escalated += 1;
        }
        if members
            .iter()
            .any(|m| super::checks_check::question_of(m).is_some())
        {
            c.problems.depend_on_a_check += 1;
        }
        // A place a person read: any row there carries the review level `personally_reviewed`,
        // which is what the workbook's "Reviewed in person" cell says.
        if members
            .iter()
            .any(|m| text(m, "review_level") == camerata_api_types::review::PERSONALLY_REVIEWED)
        {
            c.review.reviewed_in_person += 1;
        }
    }

    // Fail closed: each open place of another rule that a ruled-out row carries, and that no
    // problem row already holds, is a problem that needs a decision, at the severity of
    // the ruled-out row that carries it.
    let mut beside: BTreeSet<(String, String, String, String)> = BTreeSet::new();
    for site in findings_json
        .get("open_beside_ruled_out")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = place_key_of(site);
        if !at.contains_key(&key) && beside.insert(key) {
            c.problems.total += 1;
            c.problems.needs_decision += 1;
            c.problems.by_severity.add(&text(site, "severity"));
            c.problems
                .needs_decision_by_severity
                .add(&text(site, "severity"));
            c.problems.beside_ruled_out += 1;
        }
    }

    c.fixes.total = fixes.len();
    // A Fix is to do while a place of it is still to change: a problem row a reviewer, a baseline
    // record or a waiver has not accepted, or any advisory not suppressed. A place that waits for a
    // decision is still to change: the plan lists it, marked as needing a decision (#626).
    let to_do: BTreeSet<String> = problem_rows
        .iter()
        .copied()
        .filter(|r| is_change(r))
        .chain(deps.iter().filter(|d| !is_suppressed_row(d)))
        .map(|r| text(r, "fix_id"))
        .filter(|id| !id.is_empty())
        .collect();
    c.fixes.to_do = fixes
        .iter()
        .filter(|f| to_do.contains(&text(f, "id")))
        .count();
    // The Fixes by severity (#626): the Fixes to do, each at the severity the plan prints, which is
    // the worst of its places still to fix (a problem row not accepted, or an advisory not
    // suppressed), or, with none, the worst of every row it holds. The gate's own tally, from the
    // rows' `fix_id` and `severity`. A Fix with a problem and nothing left to do is accepted.
    #[derive(Default)]
    struct Held {
        /// The worst severity among the places of the Fix still to do (the producer's "to do":
        /// a problem row not accepted, or an advisory not suppressed), never "open", which only
        /// decides the head of a place.
        to_do: Option<usize>,
        live: Option<usize>,
        has_problem: bool,
    }
    let worse = |slot: &mut Option<usize>, rank: usize| {
        *slot = Some(slot.map_or(rank, |s| s.min(rank)));
    };
    let mut by_fix: BTreeMap<String, Held> = BTreeMap::new();
    for r in live.iter() {
        let id = text(r, "fix_id");
        if id.is_empty() {
            continue;
        }
        let held = by_fix.entry(id).or_default();
        worse(&mut held.live, severity_slot(&text(r, "severity")));
        if is_problem(&r) {
            // A question nobody settled is neither work nor an accepted risk.
            held.has_problem |= !is_unsettled_question(r);
            if is_change(r) {
                worse(&mut held.to_do, severity_slot(&text(r, "severity")));
            }
        }
    }
    for d in deps.iter() {
        let id = text(d, "fix_id");
        if id.is_empty() {
            continue;
        }
        let held = by_fix.entry(id).or_default();
        held.has_problem = true;
        worse(&mut held.live, severity_slot(&text(d, "severity")));
        if !is_suppressed_row(d) {
            worse(&mut held.to_do, severity_slot(&text(d, "severity")));
        }
    }
    // The severity rank of each Fix to do, for the Tasks below.
    let mut rank_of_fix: BTreeMap<String, usize> = BTreeMap::new();
    for f in fixes {
        let id = text(f, "id");
        let Some(held) = by_fix.get(&id) else {
            continue;
        };
        if to_do.contains(&id) {
            let rank = held.to_do.or(held.live).unwrap_or(3);
            rank_of_fix.insert(id.clone(), rank.min(3));
            c.fixes
                .by_severity
                .add(["critical", "high", "medium", "low"][rank.min(3)]);
        } else if held.has_problem && held.to_do.is_none() {
            c.fixes.accepted += 1;
        }
    }

    // The Tasks (#690), from the `tasks` list of the inspection file: how many there are, how many
    // cover several Fixes, and each once at the highest severity among its Fixes, which is the
    // gate's own tally of the rows above and never the severity the list states. A Fix the rows
    // do not know counts at low, so a Task that names one cannot pass as worse than it is; the
    // Task checks refuse it by name ([`super::tasks_check`]).
    for t in tasks {
        let ids: Vec<String> = t
            .get("fix_ids")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        c.tasks.total += 1;
        if ids.len() > 1 {
            c.tasks.of_several_fixes += 1;
            c.tasks.fixes_in_those += ids.len();
        }
        let rank = ids
            .iter()
            .map(|id| rank_of_fix.get(id).copied().unwrap_or(3))
            .min()
            .unwrap_or(3);
        c.tasks
            .by_severity
            .add(["critical", "high", "medium", "low"][rank]);
    }

    c.other.files_scanned = report.cover.files_scanned;
    c.other.repositories = report.cover.repos.len();
    // Rules checked is a fact of the scan, not of any row: it cannot be recounted from the
    // archive, so the recount takes the object's own figure and the check compares the rest.
    // [`super::rule_claim`] compares both rule figures with the ledger and the coverage file.
    c.other.rules_checked = report.counts.other.rules_checked;
    c.other.rules_with_gap = report.counts.other.rules_with_gap;
    // Found in the client's repository at scan time; no row in the package can recount it.
    c.other.client_suppressions_found = report.counts.other.client_suppressions_found;
    c.other.client_suppression_places = report.counts.other.client_suppression_places.clone();
    c.other.client_suppression_places_not_listed =
        report.counts.other.client_suppression_places_not_listed;
    // The review budget is a setting of the run and whether every major and unsure row was
    // decided is the gate's own check ([`super::needs_decision`]): neither can be recounted from
    // the archive, so the recount takes the object's figures and the check compares the rest.
    c.review.review_budget = report.counts.review.review_budget;
    // The claim may still be false on its face: a row the files mark unsure that nobody decided.
    c.review.every_major_and_unsure_decided = report.counts.review.every_major_and_unsure_decided
        && !live.iter().filter(|r| is_undecided(r)).any(|r| {
            r.get("needs_review").and_then(Value::as_bool) == Some(true)
                || text(r, "bucket") == "held"
        });
    c.review.waiting_for_a_decision = c.problems.needs_decision - c.problems.beside_ruled_out;
    let conventions = || {
        live.iter().filter(|r| {
            matches!(
                text(r, "kind").as_str(),
                "convention_observed" | "no_convention"
            )
        })
    };
    let untouched = |r: &Value| is_undecided(r) && !is_edited(r);
    let untouched_places = at
        .values()
        .filter(|members| members.iter().any(|m| untouched(m)))
        .count();
    let undecided_places = at
        .values()
        .filter(|members| members.iter().any(|m| is_undecided(m)))
        .count();
    c.review.not_individually_reviewed = crate::report_export::UndecidedCounts::of(
        untouched_places,
        deps.iter().filter(|d| untouched(d)).count(),
        conventions().filter(|r| untouched(r)).count(),
    );
    c.review.edited_not_decided = crate::report_export::UndecidedCounts::edited(
        undecided_places - untouched_places,
        deps.iter().filter(|d| is_edited(d)).count(),
        conventions().filter(|r| is_edited(r)).count(),
    );
    let for_the_client = |r: &Value| v::waits_for_the_client(&text(r, "disposition_label"));
    c.review.waiting_for_the_client = crate::report_export::UndecidedCounts::for_the_client(
        at.values()
            .filter(|members| members.iter().any(|m| for_the_client(m)))
            .count(),
        deps.iter().filter(|d| for_the_client(d)).count(),
        conventions().filter(|r| for_the_client(r)).count(),
    );
    // A row fitted to a library rule names it in `fitted_rule_id` and counts under it (#696).
    c.other.rules_with_problems = problem_rows
        .iter()
        .map(|r| match text(r, "fitted_rule_id") {
            fitted if !fitted.is_empty() => fitted,
            _ => text(r, "rule_id"),
        })
        .collect::<BTreeSet<_>>()
        .len();
    Ok(c)
}

/// The identities of the design, restated here with the gate's own arithmetic (it does not call
/// `ReportCounts::identity_failures`: a check that calls the code it checks proves nothing).
/// The list of those that do not hold.
fn identity_failures(c: &ReportCounts) -> Vec<&'static str> {
    let (r, p) = (&c.rows, &c.problems);
    let sev = &p.by_severity;
    let mut out = Vec::new();
    if r.total != r.dependency + r.ruled_out + r.problem + r.convention + r.not_checked {
        out.push(
            "source rows are not dependency + ruled out + problem + convention + not checked rows",
        );
    }
    if p.total != p.needs_decision + p.for_action + p.accepted + p.information_only {
        out.push("problems are not needs a decision + for action + accepted + information only");
    }
    if r.problem + p.beside_ruled_out != p.total + r.folded {
        out.push("problem rows and places beside a ruled out row are not problems + rows at a shared place");
    }
    if p.for_action != p.first + p.next + p.later {
        out.push("for action is not first + next + later");
    }
    if p.total != sev.critical + sev.high + sev.medium + sev.low {
        out.push("problems are not critical + high + medium + low");
    }
    if c.fixes.to_do != c.fixes.by_severity.sum() {
        out.push("Fixes by severity do not add up to the Fixes to do");
    }
    // Every Fix to do is in exactly one Task (#690): a Task of several Fixes stands for that many
    // Fixes and every other Task for one.
    let t = &c.tasks;
    if t.total + t.fixes_in_those != c.fixes.to_do + t.of_several_fixes
        || t.of_several_fixes > t.total
        || t.fixes_in_those < 2 * t.of_several_fixes
    {
        out.push("the Fixes to do are not each in exactly one Task");
    }
    let by = &t.by_severity;
    if t.total != by.critical + by.high + by.medium + by.low {
        out.push("Tasks by severity do not add up to the Tasks");
    }
    out
}

/// The object as `(path, value)` leaves, for comparing two objects field by field.
fn leaves(c: &ReportCounts) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    fn walk(prefix: &str, v: &Value, out: &mut Vec<(String, u64)>) {
        match v {
            Value::Object(map) => {
                for (k, x) in map {
                    let p = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    walk(&p, x, out);
                }
            }
            Value::Number(n) => out.push((prefix.to_string(), n.as_u64().unwrap_or(u64::MAX))),
            _ => {}
        }
    }
    walk(
        "",
        &serde_json::to_value(c).unwrap_or(Value::Null),
        &mut out,
    );
    out
}

/// Fields where two counts objects differ, as `(path, left, right)`.
fn differences(left: &ReportCounts, right: &ReportCounts) -> Vec<(String, u64, u64)> {
    let r: BTreeMap<String, u64> = leaves(right).into_iter().collect();
    leaves(left)
        .into_iter()
        .filter_map(|(k, a)| {
            let b = r.get(&k).copied().unwrap_or(u64::MAX);
            (a != b).then_some((k, a, b))
        })
        .collect()
}

/// Every integer written in `sentence`, with thousands commas removed.
fn integers_in(sentence: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let chars: Vec<char> = sentence.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            let mut digits = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_digit()
                    || (chars[i] == ',' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()))
            {
                if chars[i] != ',' {
                    digits.push(chars[i]);
                }
                i += 1;
            }
            let glued = (start > 0 && chars[start - 1].is_alphanumeric())
                || (i < chars.len() && chars[i].is_alphanumeric());
            if !glued {
                if let Ok(v) = digits.parse() {
                    out.push(v);
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

/// The Key terms diagram's sentence read by its own numbers (#743), apart from the formatter that
/// prints it: the integers in the sentence, in order, are the recount's Tasks, Fixes to do and
/// problems. The sentence is also compared string for string with the one rebuilt by
/// `key_terms_diagram_line`, but a formatter that read the wrong field would print and expect the
/// same wrong number, so the numbers are held to the recount on their own.
fn diagram_numbers_problem(printed: &str, want: &ReportCounts) -> Option<String> {
    let wanted = [
        want.tasks.total as u64,
        want.fixes.to_do as u64,
        want.problems.total as u64,
    ];
    let stated = integers_in(printed);
    (stated != wanted).then(|| {
        format!(
            "the sentence states the numbers {stated:?} and the counts give {wanted:?} (Tasks, Fixes, problems)"
        )
    })
}

/// The column that is filled in every data row of a sheet (and never holds the note an empty
/// sheet carries in its first column), found by its header name.
fn key_header(sheet: &str) -> Option<&'static str> {
    match sheet {
        v::ALL_PROBLEMS | v::NEEDS_A_DECISION => Some(v::H_SEVERITY),
        v::FIX_PLAN => Some(v::H_FIX_ID),
        v::TASKS => Some(v::H_TASK_ID),
        v::DEPENDENCIES => Some(v::H_ADVISORY),
        v::YOUR_CONVENTIONS => Some(v::H_HOW_CONSISTENTLY),
        _ => None,
    }
}

/// The data rows of a workbook sheet: the rows after the header with the sheet's key column
/// filled. The header is found by name, as the older checks find theirs. `Err` when the sheet or
/// its key column is not there.
pub(super) fn sheet_rows(xlsx: &[u8], sheet: &str) -> Result<usize, String> {
    let key = key_header(sheet).ok_or_else(|| format!("no key column is known for {sheet:?}"))?;
    let grid = super::archive::sheet_grid(xlsx, sheet)?;
    let header = grid
        .first()
        .ok_or_else(|| format!("the {sheet} sheet is empty"))?;
    let col = header
        .iter()
        .position(|h| h == key)
        .ok_or_else(|| format!("the {sheet} sheet has no {key:?} column"))?;
    Ok(grid
        .iter()
        .skip(1)
        .filter(|r| r.get(col).is_some_and(|c| !c.is_empty()))
        .count())
}

/// The row count Start here states for `sheet` (its third column).
fn start_here_count(grid: &[Vec<String>], sheet: &str) -> Option<usize> {
    grid.iter()
        .find(|row| row.first().is_some_and(|c| c == sheet))
        .and_then(|row| row.get(2))
        .and_then(|t| t.parse::<f64>().ok())
        .map(|x| x as usize)
}

pub(super) fn counts_problems_with(
    entries: &Entries,
    report: &AuditReportJson,
    checks: CountsChecks,
) -> Vec<Problem> {
    let recounted = match recount(entries, report) {
        Ok(c) => c,
        Err(refusals) => return refusals,
    };
    let mut problems = Vec::new();

    // 1. The recount equals the object in json/inspection.json, and the PDF data's object equals both.
    let findings_json = entries.get(INSPECTION_JSON).and_then(|b| json_of(b).ok());
    match findings_json
        .as_ref()
        .and_then(|v| v.get("counts"))
        .and_then(|c| serde_json::from_value::<ReportCounts>(c.clone()).ok())
    {
        None => problems.push(problem(
            INSPECTION_JSON,
            COUNTS,
            concat!(
                camerata_api_types::pkg_inspection_json!(),
                " has no counts object"
            ),
        )),
        Some(object) => {
            for (field, printed, want) in differences(&object, &recounted) {
                problems.push(problem(
                    INSPECTION_JSON,
                    &format!("counts.{field}"),
                    format!(
                        "{INSPECTION_JSON} states {printed} and the files in the package give {want}"
                    ),
                ));
            }
            for (field, pdf, json) in differences(&report.counts, &object) {
                problems.push(problem(
                    "PDF data",
                    &format!("counts.{field}"),
                    format!("the PDF data states {pdf} and {INSPECTION_JSON} states {json}"),
                ));
            }
        }
    }

    // 1b. Every field of json/inspection.json `summary` equals the recount.
    problems.extend(summary_problems(findings_json.as_deref(), &recounted));
    problems.extend(more_line_problems(report, &recounted));

    // 2. The identities, on the recount and on the object (the gate's own arithmetic).
    for failure in identity_failures(&recounted) {
        problems.push(problem(ALL_FINDINGS_JSON, "identities", failure));
    }
    if let Some(object) = findings_json
        .as_ref()
        .and_then(|v| v.get("counts"))
        .and_then(|c| serde_json::from_value::<ReportCounts>(c.clone()).ok())
    {
        for failure in identity_failures(&object) {
            problems.push(problem(INSPECTION_JSON, "identities", failure));
        }
    }

    // 3. Every surface equals the object (the recount is the reference).
    let want = &recounted;
    let stats = &report.cover.stats;
    for (name, printed, w) in [
        // The cover states Tasks (#690): each once, at its highest severity.
        ("critical", stats.critical, want.tasks.by_severity.critical),
        ("high", stats.high, want.tasks.by_severity.high),
        ("medium", stats.medium, want.tasks.by_severity.medium),
        ("low", stats.low, want.tasks.by_severity.low),
        ("accepted", stats.accepted, want.fixes.accepted),
        (
            "dependency_advisories",
            stats.dependency_advisories,
            want.rows.dependency,
        ),
    ] {
        if printed != w {
            problems.push(problem(
                "PDF data",
                &format!("cover.stats.{name}"),
                format!("the cover states {printed} and the counts give {w}"),
            ));
        }
    }
    let grid_cells: usize = report
        .priority_grid
        .rows
        .iter()
        .flat_map(|r| &r.cells)
        .map(|c| c.findings.len())
        .sum();
    if grid_cells != want.problems.for_action {
        problems.push(problem(
            "PDF data",
            "priority_grid",
            format!(
                "the grid holds {grid_cells} problems and the counts give {} for action",
                want.problems.for_action
            ),
        ));
    }
    // The cover strip, the grid's notes and the grid's counts are the sentences rebuilt from the
    // recount, string for string.
    for (location, printed, expected) in [
        (
            "cover.strip",
            report.cover.strip.clone(),
            counts_prose::cover_strip(want),
        ),
        (
            "priority_grid.accepted_line",
            report.priority_grid.accepted_line.clone(),
            counts_prose::grid_accepted_line(want),
        ),
        (
            "priority_grid.left_out",
            report.priority_grid.left_out.clone(),
            counts_prose::grid_left_out(want),
        ),
        (
            "methodology.reconciliation",
            report.methodology.reconciliation.clone(),
            counts_prose::methodology_line(want, report.review_state),
        ),
        (
            "key_terms_diagram.counts_line",
            report.key_terms_diagram.counts_line.clone(),
            counts_prose::key_terms_diagram_line(want),
        ),
    ] {
        if printed != expected {
            problems.push(problem(
                "PDF data",
                location,
                format!("the PDF data reads {printed:?} and the counts give {expected:?}"),
            ));
        }
    }
    if let Some(message) = diagram_numbers_problem(&report.key_terms_diagram.counts_line, want) {
        problems.push(problem(
            "PDF data",
            "key_terms_diagram.counts_line",
            message,
        ));
    }
    for (name, printed, w) in [
        (
            "accepted_count",
            report.priority_grid.accepted_count,
            want.problems.accepted,
        ),
        (
            "informational_count",
            report.priority_grid.informational_count,
            want.problems.information_only,
        ),
        (
            "held_count",
            report.priority_grid.held_count,
            want.problems.needs_decision,
        ),
    ] {
        if printed != w {
            problems.push(problem(
                "PDF data",
                &format!("priority_grid.{name}"),
                format!("the grid states {printed} and the counts give {w}"),
            ));
        }
    }
    // The Key terms diagram (#743): the Tasks of the cover, the Fixes to do (each in one Task)
    // and every problem.
    let diagram = &report.key_terms_diagram.counts;
    for (name, printed, w) in [
        ("tasks", diagram.tasks, want.tasks.total),
        ("fixes", diagram.fixes, want.fixes.to_do),
        ("problems", diagram.problems, want.problems.total),
    ] {
        if printed != w {
            problems.push(problem(
                "PDF data",
                &format!("key_terms_diagram.counts.{name}"),
                format!("the Key terms diagram states {printed} and the counts give {w}"),
            ));
        }
    }
    let grid_total: usize = report
        .priority_grid
        .rows
        .iter()
        .flat_map(|row| row.cells.iter())
        .map(|cell| cell.count)
        .sum();
    if grid_total != want.problems.for_action {
        problems.push(problem(
            "PDF data",
            "priority_grid.cells",
            format!(
                "the grid's cells add up to {grid_total} and the counts give {} problems for action",
                want.problems.for_action
            ),
        ));
    }
    problems.extend(workbook_problems(entries, want));
    problems.extend(order_problems(entries, report, want));
    // The Tasks: the tickets, the Tasks sheet, the Fix plan's Task column, the inspection file's
    // list and the PDF's Tasks section are one list, and every Fix to do is in exactly one (#690).
    problems.extend(super::tasks_check::problems(entries, report, want));
    // The open checks: the sheet, the tickets, the data file and the PDF ask the same questions.
    problems.extend(super::checks_check::problems(entries, report));

    // 4. Count sentences equal the ones rebuilt from the recount.
    let summary = &report.executive_summary;
    if !summary.is_override {
        let expected = counts_prose::narrative(want, report.review_state);
        if summary.narrative != expected {
            problems.push(problem(
                "PDF data",
                "executive_summary.narrative",
                format!(
                    "the narrative reads {:?} and the counts give {expected:?}",
                    summary.narrative
                ),
            ));
        }
    }
    // The first paragraph: rebuilt from the recount, with the numbers it states of its own. Those
    // are of critical and high severity, so there are never more of them than such problems.
    {
        use crate::report_export::opening;
        let (said, serious) = (&summary.opening, &want.problems.by_severity);
        let expected = if summary.is_override {
            opening::last_sentence(want).to_string()
        } else {
            opening::opening(want, summary.exposure, summary.critical_first)
        };
        if *said != expected {
            problems.push(problem(
                "PDF data",
                "executive_summary.opening",
                format!("the first paragraph reads {said:?} and the counts give {expected:?}"),
            ));
        }
        if summary.exposure.sum() > serious.critical + serious.high {
            problems.push(problem(
                "PDF data",
                "executive_summary.exposure",
                format!(
                    "{:?} is more than the {} critical and high severity problems",
                    summary.exposure,
                    serious.critical + serious.high
                ),
            ));
        }
    }
    let next_steps = &report.methodology.next_steps;
    let expected = counts_prose::decision_sentence(want);
    if counts_prose::states_decision_count(report.review_state, report.internal) {
        if !next_steps.contains(&expected) {
            problems.push(problem(
                "PDF data",
                "methodology.next_steps",
                format!("the next steps do not state {expected:?}; they read {next_steps:?}"),
            ));
        }
    } else {
        // A released client package: the next steps equal the rebuilt sentence, which states no
        // decision count and no "so far".
        let rebuilt = counts_prose::next_steps(
            want,
            report.cover.repos.len() > 1,
            report.review_state,
            report.internal,
        );
        if *next_steps != rebuilt {
            problems.push(problem(
                "PDF data",
                "methodology.next_steps",
                format!("a released package's next steps read {next_steps:?} and the counts give {rebuilt:?}"),
            ));
        }
    }

    // 5. No stray number in an override.
    if summary.is_override {
        let values: BTreeSet<u64> = leaves(want).into_iter().map(|(_, x)| x).collect();
        for number in integers_in(&summary.narrative) {
            if !values.contains(&number) {
                problems.push(problem(
                    "PDF data",
                    "executive_summary.narrative",
                    format!("the summary text states {number}, which is no count of this package; the operator fixes the text"),
                ));
            }
        }
    }

    // 6. (work order D) A row a baseline record or a waiver closed needs a reviewer's decision.
    problems.extend(accepted_rows_without_a_decision_problems(entries));

    // 7. (work order D) Every folded row names its head.
    if checks.folded_rows_name_their_head {
        problems.extend(folded_rows_problems(entries));
    }
    problems
}

/// The workbook part of check 3: the rows of each sheet and the row count Start here states for
/// it equal the counts. Fail closed: a missing stem, workbook, sheet, key column or Start here row
/// is a problem, never a skip.
fn workbook_problems(entries: &Entries, want: &ReportCounts) -> Vec<Problem> {
    let Some(stem) = super::consistency::package_stem(entries) else {
        return vec![problem(
            "package",
            "workbook",
            "the package does not hold exactly one PDF, so its workbook cannot be found to count its rows",
        )];
    };
    let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&xlsx_name) else {
        return vec![problem(
            &xlsx_name,
            "workbook",
            "the workbook is missing, so its rows cannot be counted",
        )];
    };
    let start = match super::archive::sheet_grid(xlsx, v::START_HERE) {
        Ok(grid) => grid,
        Err(e) => {
            return vec![problem(
                &xlsx_name,
                "sheet \"Start here\"",
                format!("the Start here sheet cannot be read: {e}"),
            )]
        }
    };
    let mut problems = Vec::new();
    for (sheet, w) in [
        (v::ALL_PROBLEMS, want.problems.total),
        (v::NEEDS_A_DECISION, want.problems.needs_decision),
        (v::FIX_PLAN, want.fixes.to_do),
        (v::TASKS, want.tasks.total),
        (v::DEPENDENCIES, want.rows.dependency),
        (v::YOUR_CONVENTIONS, want.rows.convention),
    ] {
        match sheet_rows(xlsx, sheet) {
            Ok(rows) if rows != w => problems.push(problem(
                &xlsx_name,
                &format!("sheet \"{sheet}\" rows"),
                format!("the sheet lists {rows} rows and the counts give {w}"),
            )),
            Ok(_) => {}
            Err(e) => problems.push(problem(
                &xlsx_name,
                &format!("sheet \"{sheet}\" rows"),
                format!("the rows of the sheet cannot be counted: {e}"),
            )),
        }
        match start_here_count(&start, sheet) {
            Some(said) if said != w => problems.push(problem(
                &xlsx_name,
                &format!("sheet \"Start here\" row count, sheet {sheet}"),
                format!("Start here states {said} and the counts give {w}"),
            )),
            Some(_) => {}
            None => problems.push(problem(
                &xlsx_name,
                &format!("sheet \"Start here\" row count, sheet {sheet}"),
                format!("Start here has no row count for the {sheet} sheet"),
            )),
        }
    }
    // The scorecard's Total row on Start here: the problems and the vulnerable packages by severity
    // and in all.
    let sev = &want.problems.by_severity;
    let total_row: Option<Vec<usize>> = start
        .iter()
        .find(|row| row.first().is_some_and(|c| c == "Total"))
        .map(|row| {
            (1..=5)
                .map(|i| {
                    row.get(i)
                        .and_then(|t| t.parse::<f64>().ok())
                        .map_or(usize::MAX, |x| x as usize)
                })
                .collect()
        });
    let [critical, high, medium, low] = advisories_by_severity(entries);
    let wanted = vec![
        sev.critical + critical,
        sev.high + high,
        sev.medium + medium,
        sev.low + low,
        want.problems.total + critical + high + medium + low,
    ];
    match total_row {
        Some(printed) if printed != wanted => problems.push(problem(
            &xlsx_name,
            "sheet \"Start here\" scorecard Total",
            format!("the scorecard Total states {printed:?} and the counts give {wanted:?}"),
        )),
        Some(_) => {}
        None => problems.push(problem(
            &xlsx_name,
            "sheet \"Start here\" scorecard Total",
            "Start here has no scorecard Total row",
        )),
    }
    // The headline block on Start here: the Tasks by severity and in all (#690). The row is the
    // first under the block's title, because the sheet list above it has a row of the same name.
    let tasks = &want.tasks.by_severity;
    let wanted_tasks = vec![
        tasks.critical,
        tasks.high,
        tasks.medium,
        tasks.low,
        tasks.sum(),
    ];
    let tasks_row: Option<Vec<usize>> = start
        .iter()
        .skip_while(|row| row.first().is_none_or(|c| c != v::TASKS_BY_SEVERITY))
        .find(|row| row.first().is_some_and(|c| c == v::TASKS_ROW))
        .map(|row| {
            (1..=5)
                .map(|i| {
                    row.get(i)
                        .and_then(|t| t.parse::<f64>().ok())
                        .map_or(usize::MAX, |x| x as usize)
                })
                .collect()
        });
    match tasks_row {
        Some(printed) if printed != wanted_tasks => problems.push(problem(
            &xlsx_name,
            &format!("sheet \"Start here\" {}", v::TASKS_BY_SEVERITY),
            format!(
                "the {} row states {printed:?} and the counts give {wanted_tasks:?}",
                v::TASKS_ROW
            ),
        )),
        Some(_) => {}
        None => problems.push(problem(
            &xlsx_name,
            &format!("sheet \"Start here\" {}", v::TASKS_BY_SEVERITY),
            format!(
                "Start here has no {} row under {}",
                v::TASKS_ROW,
                v::TASKS_BY_SEVERITY
            ),
        )),
    }
    // The Fixes those Tasks cover, by severity and in all (#626).
    let fixes = &want.fixes.by_severity;
    let wanted_fixes = vec![
        fixes.critical,
        fixes.high,
        fixes.medium,
        fixes.low,
        fixes.sum(),
    ];
    let fixes_row: Option<Vec<usize>> = start
        .iter()
        .find(|row| row.first().is_some_and(|c| c == v::FIXES_ROW))
        .map(|row| {
            (1..=5)
                .map(|i| {
                    row.get(i)
                        .and_then(|t| t.parse::<f64>().ok())
                        .map_or(usize::MAX, |x| x as usize)
                })
                .collect()
        });
    match fixes_row {
        Some(printed) if printed != wanted_fixes => problems.push(problem(
            &xlsx_name,
            "sheet \"Start here\" Fixes by severity",
            format!("the Fixes row states {printed:?} and the counts give {wanted_fixes:?}"),
        )),
        Some(_) => {}
        None => problems.push(problem(
            &xlsx_name,
            "sheet \"Start here\" Fixes by severity",
            "Start here has no Fixes row",
        )),
    }
    // The Fixes the headline leaves out, in words (#626): the row is there when there are any.
    let apart = counts_prose::fix_not_counted_phrase(want);
    let printed_apart: Option<String> = start
        .iter()
        .find(|row| row.first().is_some_and(|c| c == v::FIXES_NOT_COUNTED))
        .map(|row| row.get(1).cloned().unwrap_or_default());
    match (apart.is_empty(), printed_apart) {
        (true, None) => {}
        (false, Some(printed)) if printed == apart => {}
        (_, printed) => problems.push(problem(
            &xlsx_name,
            "sheet \"Start here\" Not counted above",
            format!(
                "Start here states {printed:?} for the Fixes not counted and the counts give {apart:?}"
            ),
        )),
    }
    // The Key terms diagram at the top of the Glossary sheet (#743): its heading row states the
    // counts in the words rebuilt from the recount.
    problems.extend(glossary_diagram_problems(xlsx, &xlsx_name, want));
    // The Not checked sheet lists a row for each rule that could not be completed.
    match not_checked_rule_rows(xlsx) {
        Ok(rows) if rows != want.rows.not_checked => problems.push(problem(
            &xlsx_name,
            &format!("sheet \"{}\" rows", v::NOT_CHECKED),
            format!(
                "the sheet lists {rows} rules that could not be completed and the counts give {}",
                want.rows.not_checked
            ),
        )),
        Ok(_) => {}
        Err(e) => problems.push(problem(
            &xlsx_name,
            &format!("sheet \"{}\" rows", v::NOT_CHECKED),
            format!("the rows of the sheet cannot be counted: {e}"),
        )),
    }
    problems
}

/// The Glossary sheet's Key terms diagram (#743) states the counts rebuilt from the recount. Fail
/// closed: a Glossary sheet that cannot be read, or one with no diagram, is a problem.
fn glossary_diagram_problems(xlsx: &[u8], xlsx_name: &str, want: &ReportCounts) -> Vec<Problem> {
    let location = format!("sheet \"{}\" {}", v::GLOSSARY, v::KEY_TERMS_DIAGRAM);
    let grid = match super::archive::sheet_grid(xlsx, v::GLOSSARY) {
        Ok(grid) => grid,
        Err(e) => {
            return vec![problem(
                xlsx_name,
                &location,
                format!("the {} sheet cannot be read: {e}", v::GLOSSARY),
            )]
        }
    };
    let expected = counts_prose::key_terms_diagram_line(want);
    match grid
        .iter()
        .find(|row| row.first().is_some_and(|c| c == v::KEY_TERMS_DIAGRAM))
    {
        None => vec![problem(
            xlsx_name,
            &location,
            format!(
                "the {} sheet has no {:?} row to state the counts",
                v::GLOSSARY,
                v::KEY_TERMS_DIAGRAM
            ),
        )],
        Some(row) => {
            let printed = row.get(1).cloned().unwrap_or_default();
            let mut found = Vec::new();
            if printed != expected {
                found.push(problem(
                    xlsx_name,
                    &location,
                    format!(
                        "the Key terms diagram states {printed:?} and the counts give {expected:?}"
                    ),
                ));
            }
            if let Some(message) = diagram_numbers_problem(&printed, want) {
                found.push(problem(xlsx_name, &location, message));
            }
            found
        }
    }
}

/// The rows of the Not checked sheet that stand for a rule that could not be completed.
fn not_checked_rule_rows(xlsx: &[u8]) -> Result<usize, String> {
    let grid = super::archive::sheet_grid(xlsx, v::NOT_CHECKED)?;
    let header = grid
        .first()
        .ok_or_else(|| format!("the {} sheet is empty", v::NOT_CHECKED))?;
    let col = header
        .iter()
        .position(|h| h == v::H_GAP)
        .ok_or_else(|| format!("the {} sheet has no {:?} column", v::NOT_CHECKED, v::H_GAP))?;
    Ok(grid
        .iter()
        .skip(1)
        .filter(|r| {
            r.get(col)
                .is_some_and(|c| c == v::GAP_RULE_COULD_NOT_COMPLETE)
        })
        .count())
}

/// Every "and N more" line of the PDF data is the line the counts and the shown list give: the
/// dependency, escalation and patterns lines recomputed exactly; the Fix plan and Departures lines
/// (whose totals the object does not carry) may only be there when their list is full.
fn more_line_problems(report: &AuditReportJson, want: &ReportCounts) -> Vec<Problem> {
    use crate::report_export::{PDF_MAX_DEPARTURES, PDF_MAX_SERIOUS_PROBLEMS, PDF_MAX_TASK_LINES};
    let mut out = Vec::new();
    let mut expect = |location: &str, printed: &str, expected: String| {
        if printed != expected {
            out.push(problem(
                "PDF data",
                location,
                format!("the PDF data states {printed:?} and the counts give {expected:?}"),
            ));
        }
    };
    let line = |n: usize, sheet: &str| {
        if n == 0 {
            String::new()
        } else {
            v::more_in_sheet(n, sheet)
        }
    };
    let snapshot = &report.dependency_snapshot;
    expect(
        "dependency_snapshot.more_line",
        &snapshot.more_line,
        line(
            want.rows.dependency.saturating_sub(snapshot.worst.len()),
            v::DEPENDENCIES,
        ),
    );
    let esc = &report.escalations;
    expect(
        "escalations.more_line",
        &esc.more_line,
        line(
            esc.items.len().saturating_sub(PDF_MAX_SERIOUS_PROBLEMS),
            v::FIX_PLAN,
        ),
    );
    if let Some(p) = &report.patterns_across_services {
        expect(
            "patterns_across_services.more_line",
            &p.more_line,
            line(
                p.rows.len().saturating_sub(p.summary_lines.len()),
                v::PATTERNS_ACROSS_SERVICES,
            ),
        );
    }
    // The Tasks section lists the critical and high Tasks up to its cap and counts the rest.
    let listed = want.tasks.by_severity.critical + want.tasks.by_severity.high;
    expect(
        "tasks.more_line",
        &report.tasks.more_line,
        line(listed.saturating_sub(PDF_MAX_TASK_LINES), v::TASKS),
    );
    // The total of this one is not in the object: a line is only possible when the list is
    // full, and it must be a well formed "and N more" line for its sheet.
    let conv = &report.conventions;
    if !conv.more_line.is_empty() {
        let well_formed =
            (1..100_000usize).any(|n| conv.more_line == v::more_in_sheet(n, v::DEPARTURES));
        if conv.departures.len() < PDF_MAX_DEPARTURES || !well_formed {
            out.push(problem(
                "PDF data",
                "conventions.more_line",
                format!(
                    "the PDF data states {:?} for a list that is not full or the line is malformed",
                    conv.more_line
                ),
            ));
        }
    }
    out
}

/// Every tally of json/inspection.json `summary` equals the recount, and the retired row tallies
/// (`curated_total`, `open`) are not in the file. Fail closed: a missing summary or tally is a
/// problem.
fn summary_problems(findings_json: Option<&Value>, want: &ReportCounts) -> Vec<Problem> {
    let Some(summary) = findings_json.and_then(|v| v.get("summary")) else {
        return vec![problem(
            INSPECTION_JSON,
            "summary",
            concat!(
                camerata_api_types::pkg_inspection_json!(),
                " has no summary object"
            ),
        )];
    };
    let mut out = Vec::new();
    let expected: [(&str, usize); 8] = [
        ("candidates_reviewed", want.rows.total),
        ("excluded_false_positive", want.rows.ruled_out),
        ("held_for_review", want.problems.needs_decision),
        ("dependency_advisories", want.rows.dependency),
        ("do_now", want.problems.first),
        ("do_next", want.problems.next),
        ("plan", want.problems.later),
        ("accepted", want.problems.accepted),
    ];
    for (field, n) in expected {
        match summary.get(field).and_then(Value::as_u64) {
            Some(printed) if printed as usize == n => {}
            printed => out.push(problem(
                INSPECTION_JSON,
                &format!("summary.{field}"),
                format!(
                    "{INSPECTION_JSON} summary states {} and the counts give {n}",
                    printed.map_or("nothing".to_string(), |p| p.to_string())
                ),
            )),
        }
    }
    for retired in ["curated_total", "open"] {
        if summary.get(retired).is_some() {
            out.push(problem(
                INSPECTION_JSON,
                &format!("summary.{retired}"),
                concat!(
                    camerata_api_types::pkg_inspection_json!(),
                    " summary holds a retired row tally"
                ),
            ));
        }
    }
    out
}

/// Check 6: every row with status `carried-baseline` or `waived-inline` has a reviewer's decision
/// this session. A row nobody decided is still read as accepted by its baseline record or waiver
/// alone, which closes a problem without anyone ruling on it. The row's disposition says which:
/// `BaselineAccepted` and `WaivedInline` are the dispositions with no decision behind them. A row
/// the reviewer merged into another keeps its disposition, and the merge is the decision.
fn accepted_rows_without_a_decision_problems(entries: &Entries) -> Vec<Problem> {
    let Ok(live) = array_of(entries, ALL_FINDINGS_JSON) else {
        // The recount has already refused a package it cannot read.
        return Vec::new();
    };
    live.iter()
        .filter(|r| {
            let status = text(r, "status");
            crate::finding_status::is_carried_baseline(&status)
                || crate::finding_status::is_waived_inline(&status)
        })
        .filter(|r| {
            matches!(
                text(r, "disposition_kind").as_str(),
                "BaselineAccepted" | "WaivedInline"
            ) && text(r, "merged_into").is_empty()
        })
        .map(|r| {
            problem(
                ALL_FINDINGS_JSON,
                &format!("place {}:{}", text(r, "path"), text(r, "line")),
                format!(
                    "{} is closed by {} and no reviewer has decided it this session",
                    text(r, "rule_id"),
                    if crate::finding_status::is_waived_inline(&text(r, "status")) {
                        "a waiver comment"
                    } else {
                        "a baseline record"
                    },
                ),
            )
        })
        .collect()
}

/// Check 7: in every place with more than one open problem row, all rows but the head carry
/// `carried_by` naming the head's `site_id`. A row the reviewer ignored is under a closing ruling,
/// like a false positive: it neither carries nor is carried (#333), so it is not one of them,
/// whether or not the client confirmed the risk yet. Neither is a row a waiver comment or a baseline
/// record covers, whatever the reviewer decided on it: it is no part of the merge either
/// (`review_tree::places`).
fn folded_rows_problems(entries: &Entries) -> Vec<Problem> {
    let Ok(live) = array_of(entries, ALL_FINDINGS_JSON) else {
        // The recount has already refused a package it cannot read.
        return Vec::new();
    };
    let mut at: BTreeMap<(String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for r in live
        .iter()
        .filter(|r| {
            crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&text(r, "kind").as_str())
        })
        .filter(|r| !["Ignored", "AwaitsClient"].contains(&text(r, "disposition_kind").as_str()))
        .filter(|r| !crate::finding_status::is_suppressed(&text(r, "status")))
    {
        at.entry(place_key_of(r)).or_default().push(r);
    }
    let mut out = Vec::new();
    for (place, members) in at.iter().filter(|(_, m)| m.len() > 1) {
        let heads: BTreeSet<String> = members
            .iter()
            .map(|m| text(m, "carried_by"))
            .filter(|h| !h.is_empty())
            .collect();
        let uncarried = members
            .iter()
            .filter(|m| text(m, "carried_by").is_empty())
            .count();
        // One head, named by every other row.
        if heads.len() != 1 || uncarried != 1 {
            out.push(problem(
                ALL_FINDINGS_JSON,
                &format!("place {}:{}", place.1, place.2),
                format!(
                    "{} rows share this place and {} of them do not name the row that heads it",
                    members.len(),
                    uncarried.saturating_sub(1)
                ),
            ));
        }
    }
    out
}

// ── Fix order: the gate's own tally of the order words ─────────────────────────────────────

pub(super) const ORDER_WORDS: [&str; 6] = [
    v::FIX_ORDER_FIRST,
    v::FIX_ORDER_NEXT,
    v::FIX_ORDER_LATER,
    v::FIX_CLASS_NEEDS_DECISION,
    v::FIX_CLASS_INFORMATION_ONLY,
    v::FIX_CLASS_ACCEPTED,
];

/// The rank of an order word in print order (First is 0). `None` for a word nobody prints.
pub(super) fn word_rank(word: &str) -> Option<usize> {
    ORDER_WORDS.iter().position(|w| *w == word)
}

/// The rank of a place from the buckets of its rows: a held row or an unknown bucket needs a
/// decision whatever else is there, then the earliest row for action, then information only, then
/// accepted risk. Written here for the gate alone.
pub(super) fn place_rank(buckets: &[String]) -> usize {
    let known = ["do_now", "do_next", "plan", "informational", "accepted"];
    if buckets.iter().any(|b| !known.contains(&b.as_str())) {
        return 3;
    }
    for (bucket, rank) in [("do_now", 0), ("do_next", 1), ("plan", 2)] {
        if buckets.iter().any(|b| b == bucket) {
            return rank;
        }
    }
    if buckets.iter().any(|b| b == "informational") {
        4
    } else {
        5
    }
}

/// The order rank each Fix should print, from the rows of the package alone: the earliest place
/// for action among the places of its problem rows, else the earliest of the other classes.
/// An advisory is a place for action, First when critical or high, otherwise Later (the order of a row
/// with no effort estimate), unless the reviewer planned it for now or for later (#1691).
pub(super) fn expected_fix_ranks(live: &[Value], deps: &[Value]) -> BTreeMap<String, usize> {
    let mut at: BTreeMap<(String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for r in live.iter().filter(|r| {
        crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&text(r, "kind").as_str())
    }) {
        at.entry(place_key_of(r)).or_default().push(r);
    }
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    let mut note = |fix: String, rank: usize| {
        if !fix.is_empty() {
            let slot = out.entry(fix).or_insert(rank);
            *slot = (*slot).min(rank);
        }
    };
    for members in at.values() {
        let buckets: Vec<String> = members.iter().map(|m| text(m, "bucket")).collect();
        let rank = place_rank(&buckets);
        // A row a reviewer, a baseline record or a waiver accepted is not a change of its Fix.
        for m in members.iter().filter(|m| is_change(m)) {
            note(text(m, "fix_id"), rank);
        }
    }
    for d in deps.iter().filter(|d| !is_suppressed_row(d)) {
        let severity = text(d, "severity").to_ascii_lowercase();
        let rank = match text(d, "disposition_kind").as_str() {
            "TechDebtNow" => 0,
            "TechDebtLater" => 2,
            _ if matches!(severity.as_str(), "critical" | "high") => 0,
            _ => 2,
        };
        note(text(d, "fix_id"), rank);
    }
    out
}

/// The column of `header` in a sheet grid.
pub(super) fn column_of(grid: &[Vec<String>], header: &str) -> Option<usize> {
    grid.first()?.iter().position(|h| h == header)
}

/// Fix order, recounted. All surfaces take their order words from the rows: the All problems
/// column tallies to the problems counts, each Fix plan row carries the order its places give
/// (each Task line of the PDF is checked with the Tasks, [`super::tasks_check`]), and the
/// three-things box is empty exactly when nothing is First.
fn order_problems(
    entries: &Entries,
    report: &AuditReportJson,
    want: &ReportCounts,
) -> Vec<Problem> {
    let mut out = Vec::new();
    let (Ok(live), Ok(deps)) = (
        array_of(entries, ALL_FINDINGS_JSON),
        array_of(entries, DEPENDENCIES_JSON),
    ) else {
        // The recount has already refused a package it cannot read.
        return out;
    };
    let ranks = expected_fix_ranks(&live, &deps);

    // The three-things box is empty exactly when no problem is First.
    if report.three_things.items.is_empty() != (want.problems.first == 0) {
        out.push(problem(
            "PDF data",
            "three_things",
            format!(
                "the box lists {} things and the counts give {} problems First",
                report.three_things.items.len(),
                want.problems.first
            ),
        ));
    }

    // The workbook: the All problems column and each Fix plan row. Fail closed: a workbook,
    // sheet or column that cannot be read is a problem, never a skip.
    let Some(stem) = super::consistency::package_stem(entries) else {
        out.push(problem(
            "package",
            "fix order",
            "the package does not hold exactly one PDF, so its workbook cannot be found to check the fix order",
        ));
        return out;
    };
    let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&xlsx_name) else {
        out.push(problem(
            &xlsx_name,
            "fix order",
            "the workbook is missing, so its fix order cannot be checked",
        ));
        return out;
    };
    // A sheet's grid and the columns of it that the check reads.
    let mut sheet = |name: &str, headers: [&str; 2]| -> Option<(Grid, [usize; 2])> {
        let grid = match super::archive::sheet_grid(xlsx, name) {
            Ok(g) => g,
            Err(e) => {
                out.push(problem(
                    &xlsx_name,
                    &format!("sheet \"{name}\" fix order"),
                    format!("the sheet cannot be read to check the fix order: {e}"),
                ));
                return None;
            }
        };
        let mut at = [0usize; 2];
        for (slot, header) in at.iter_mut().zip(headers) {
            match column_of(&grid, header) {
                Some(c) => *slot = c,
                None => {
                    out.push(problem(
                        &xlsx_name,
                        &format!("sheet \"{name}\" fix order"),
                        format!("the sheet has no {header:?} column, so its fix order cannot be checked"),
                    ));
                    return None;
                }
            }
        }
        Some((grid, at))
    };
    let all = sheet(v::ALL_PROBLEMS, [v::H_FIX_ORDER, v::H_SEVERITY]);
    let plan = sheet(v::FIX_PLAN, [v::H_FIX_ORDER, v::H_FIX_ID]);
    if let Some((grid, [order, sev])) = all {
        let mut tally = [0usize; 6];
        for row in grid
            .iter()
            .skip(1)
            .filter(|r| r.get(sev).is_some_and(|c| !c.is_empty()))
        {
            match row.get(order).and_then(|w| word_rank(w)) {
                Some(rank) => tally[rank] += 1,
                None => out.push(problem(
                    &xlsx_name,
                    "sheet \"All problems\" Fix order",
                    format!(
                        "a row says {:?}, which is no order or class",
                        row.get(order)
                    ),
                )),
            }
        }
        let p = &want.problems;
        for (word, got, w) in [
            (v::FIX_ORDER_FIRST, tally[0], p.first),
            (v::FIX_ORDER_NEXT, tally[1], p.next),
            (v::FIX_ORDER_LATER, tally[2], p.later),
            (v::FIX_CLASS_NEEDS_DECISION, tally[3], p.needs_decision),
            (v::FIX_CLASS_INFORMATION_ONLY, tally[4], p.information_only),
            (v::FIX_CLASS_ACCEPTED, tally[5], p.accepted),
        ] {
            if got != w {
                out.push(problem(
                    &xlsx_name,
                    &format!("sheet \"All problems\" Fix order {word:?}"),
                    format!("the column says {word:?} {got} times and the counts give {w}"),
                ));
            }
        }
    }
    if let Some((grid, [order, id])) = plan {
        let dependency_fixes: BTreeSet<String> = deps
            .iter()
            .filter(|d| !is_suppressed_row(d))
            .map(|d| text(d, "fix_id"))
            .filter(|f| !f.is_empty())
            .collect();
        let mut dependency_fixes_first = 0usize;
        for row in grid
            .iter()
            .skip(1)
            .filter(|r| r.get(id).is_some_and(|c| !c.is_empty()))
        {
            let fix = &row[id];
            let said = row.get(order).map_or("", String::as_str);
            if said == v::FIX_ORDER_FIRST && dependency_fixes.contains(fix) {
                dependency_fixes_first += 1;
            }
            match ranks.get(fix) {
                Some(rank) if word_rank(said) == Some(*rank) => {}
                Some(rank) => out.push(problem(
                    &xlsx_name,
                    &format!("sheet \"Fix plan\", fix {fix}"),
                    format!(
                        "the row says {said:?} and the places of the fix give {:?}",
                        ORDER_WORDS[*rank]
                    ),
                )),
                None => out.push(problem(
                    &xlsx_name,
                    &format!("sheet \"Fix plan\", fix {fix}"),
                    "the row is a fix that has no place in the package",
                )),
            }
        }
        // An empty box says which dependency fixes are due first: the number is the First
        // dependency fixes on the Fix plan.
        if report.three_things.items.is_empty() {
            let expected = counts_prose::nothing_first_sentence(dependency_fixes_first);
            if report.three_things.total_hours_label != expected {
                out.push(problem(
                    "PDF data",
                    "three_things.total_hours_label",
                    format!(
                        "the empty box reads {:?} and the Fix plan gives {expected:?}",
                        report.three_things.total_hours_label
                    ),
                ));
            }
        }
    }
    out
}
