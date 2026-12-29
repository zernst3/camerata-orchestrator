use super::*;

/// Ordering rank of the severity string as the pipeline CALIBRATED it (critical > high >
/// medium > everything else).
///
/// This orders an authored string; it does not re-derive, re-weight or second-guess a
/// severity. Comparability between kinds is manufactured UPSTREAM by the rules' `max_severity`
/// ceilings, `min_severity` floors and `deviation_ceiling` — a UI that recomputed severity
/// would be a second calibration layer, which is precisely the mid-layer accretion this effort
/// exists to remove.
///
/// Public because the MANUAL column sort needs the identical ordering of the identical
/// authored string (see [`severity_sort_value`]): two rank tables for one ladder would drift,
/// and the drift would show up as the curator's own re-cut disagreeing with the default.
pub fn severity_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

/// The four calibrated severities in ladder order — the authored vocabulary this surface
/// orders, named once so [`severity_sort_values`] and its tests cannot drift from
/// [`severity_rank`].
pub const CALIBRATED_SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

/// The Severity column's CELL VALUE: the authored severity prefixed by its calibrated ladder
/// position, so that a plain LEXICOGRAPHIC sort of the cell is the CALIBRATED sort.
///
/// ## Why the sort order has to live in the cell value
///
/// chorale orders a column by exactly the `CellValue` the column's accessor returns
/// (`chorale_core::views::filtered_sorted_pairs` compares `(col.accessor)(a)` against
/// `(col.accessor)(b)`), and `chorale-core` exposes no separate sort-key hook on
/// `ColumnDef` — `sortable` is a bool, not a comparator. So for a header click to produce a
/// correct order, the cell value IS the sort key; there is nowhere else to put it.
///
/// Severity is the one Queue column whose words do not sort into their own meaning:
/// alphabetically `low` lands above `medium`, so a bare lexicographic header cut reads
/// "critical, high, low, medium" — a visibly wrong ladder in BOTH directions. Prefixing the
/// authored word with its rank makes chorale's own comparator right without standing up a
/// second, parallel sort mechanism alongside it.
///
/// ## Why this is not a second calibration layer
///
/// Nothing is re-derived, re-weighted or recomputed. The prefix is [`severity_rank`] — the
/// same ordering of the same authored string that [`queue_sort_key`] already applies — and
/// the authored word travels through verbatim. Severity's calibration still happens entirely
/// upstream (`max_severity` ceilings, `min_severity` floors, `deviation_ceiling`); a Deviation
/// and a Defect that authored the same severity get byte-identical sort values here, because
/// the kind is not an input.
///
/// ## Reading the value
///
/// Ranks are 1..=4 — single digits, so lexicographic ordering of the prefix is numeric
/// ordering, with no zero-padding needed. The authored word stays in the string so every
/// consumer that wants the severity itself can still read it, and an off-vocabulary severity
/// passes through rather than being dropped or renamed: it shares rank 4 with `low` exactly as
/// it does in the default key (`severity_rank`'s catch-all), then sub-orders alphabetically.
///
/// Display is NOT this string: the column maps each value back to its authored label through
/// chorale's badge map, and the row highlight, the CSV export and the report all read
/// `FindingView::severity` directly.
pub fn severity_sort_value(severity: &str) -> String {
    format!("{} {}", severity_rank(severity) + 1, severity)
}

/// The four calibrated severities as Severity-column cell values, in ladder order — the
/// column's multi-select filter options.
///
/// Built from [`severity_sort_value`], the same function the accessor uses, so the filter
/// vocabulary can never drift from the cell it filters. (A hand-written option list that fell
/// out of sync would silently filter every row out, which is a worse failure than a wrong
/// sort: it looks like "no findings".)
pub fn severity_sort_values() -> Vec<String> {
    CALIBRATED_SEVERITIES
        .iter()
        .map(|s| severity_sort_value(s))
        .collect()
}

/// THE CONFIDENCE COLUMN's cell value — STRUCTURED FIELDS ONLY (design §9.3).
///
/// > The "Needs review" 300px column with inline prose … Superseded by the structured
/// > `confidence` chip … a UI parsing model prose violates the same principle the backend just
/// > spent a whole pass eliminating ("structured identity, never prose").
///
/// What the column it replaces read was `in_test || needs_review || split_needs_review(detail)
/// .1.is_some()` — two structured flags OR'd with a regex over the model's own English. This
/// reads the two structured flags and the structured `confidence` field, and nothing else.
///
/// ## Why dropping the prose term loses nothing a current scan carries
///
/// `camerata_server::ai_audit::apply_verdicts` writes the `[needs review: …]` detail tag and
/// sets `needs_review` in the same pass: the tag reads `"needs review"` exactly when
/// `low_conf` is true, and `f.needs_review = low_conf` is set UNCONDITIONALLY two lines above
/// it. The two are a biconditional by construction (the server's own comment says so), so for
/// every row the pipeline produces today, `detail` carrying the marker implies `needs_review`.
/// The regex was reading a shadow of the field beside it.
///
/// A LEGACY row — one serialized before the structured fields existed, carrying the prose and
/// nothing else — now reads `unrated` here rather than `needs-review`. That is deliberate and
/// it is not a loss of disclosure: the hedge still reaches the curator, in the detail pane,
/// which is exactly where §9.3 puts it ("the reason text lives in the detail pane"). What it
/// stops doing is minting a structured-looking chip out of a sentence.
///
/// ## The values
///
/// * `test` — the finding is in test/fixture scope. Kept from the old column: `in_test` is a
///   structured flag, it answers a different question from confidence, and it is the one the
///   curator triages first.
/// * `needs-review` — calibration hedged this finding.
/// * `high` — calibration looked and did not hedge.
/// * `unrated` — calibration never saw it (the deterministic floor, preview findings) or the
///   row predates the field. NOT a synonym for `high`: "we did not judge this" and "we judged
///   it confidently" are different statements and the chip must not merge them.
pub fn confidence_tag(f: &FindingView) -> &'static str {
    if f.in_test {
        return "test";
    }
    // The structured flag and the structured field are a biconditional upstream; either one
    // alone is enough here, and taking both means a desync between them resolves toward
    // DISCLOSING the hedge rather than hiding it.
    if f.needs_review || f.confidence.as_deref() == Some("needs-review") {
        return "needs-review";
    }
    match f.confidence.as_deref() {
        Some("high") => "high",
        _ => "unrated",
    }
}

/// The Confidence column's multi-select filter vocabulary, in the order the chip ladder reads.
///
/// Built from the same closed set [`confidence_tag`] returns, so the filter cannot drift from
/// the cell it filters — the identical discipline [`severity_sort_values`] exists for, and for
/// the identical reason: a stale option list silently filters every row out and reads as "no
/// findings".
pub fn confidence_tags() -> Vec<String> {
    ["test", "needs-review", "high", "unrated"]
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// The heading an on-demand reason prompt shows (design §3, §9.2).
///
/// > Reason capture moves out of the toolbar. The two permanently visible textareas (ignore
/// > reason, FP reason) become an on-demand inline prompt that appears when the action is
/// > invoked … Same require-reason invariant, enforced at the same point.
///
/// It NAMES THE COUNT, which the two textareas it replaces never did. A textarea sitting
/// beside a selection says nothing about how many rows the button next to it will move; a
/// prompt raised BY the gesture knows, and a bulk disposition is exactly where "I thought that
/// was three rows" is expensive.
pub fn bulk_reason_heading(state: TriageState, count: usize) -> String {
    let noun = if count == 1 { "finding" } else { "findings" };
    format!(
        "Reason for \u{201c}{}\u{201d}: {count} {noun} (required)",
        state.label()
    )
}

/// The heading over the reason field of a decision on a group, a Fix or a place (`target`):
/// `Reason for "Ignored" on this place (required)`, and for a Confirm a note that is optional.
pub fn group_reason_heading(state: TriageState, target: &str) -> String {
    let (what, must) = if state.group_requires_reason() {
        ("Reason", "required")
    } else {
        ("Note", "optional")
    };
    format!(
        "{what} for \u{201c}{}\u{201d} on {target} ({must})",
        state.label()
    )
}

/// What stands in the empty reason field of a decision: who will read what is typed there.
///
/// The client package prints the reason of a False positive, and that of an Ignored as the
/// reviewer's proposal until the client accepts the risk and as the accepted risk after that. Of
/// every other decision it says only whether a reason was recorded.
pub fn reason_placeholder(state: TriageState) -> &'static str {
    match state {
        TriageState::Confirmed => "note for your own record (optional)",
        TriageState::Ignored | TriageState::FalsePositive => "why (the client reads this)",
        TriageState::TechDebt | TriageState::MergedInto | TriageState::Unresolved => {
            "why (for your own record)"
        }
    }
}

/// Ordering rank of the row's KIND within one severity band (design §5 step 3).
///
/// `Defect` before `Deviation`: an accusation of objective fault outranks an accusation of
/// inconsistency at equal severity. This mirrors the pipeline's own `kind_actionability_rank`
/// in the merge layer rather than inventing a second ranking.
///
/// A kind-less (`unspecified`) row ranks FIRST, ahead of `Defect`. It is an alarm about the
/// pipeline itself, there should be zero of them, and burying one under hundreds of real rows
/// is how an unmapped emission path survives a release. Ranking it first is also why it is not
/// "treated as a Defect": it does not share Defect's rank, badge, or disposition set.
fn kind_rank(f: &FindingView) -> u8 {
    use camerata_api_types::audit::FindingKind;
    match &f.kind {
        None => 0,
        Some(FindingKind::Defect) => 1,
        Some(FindingKind::Deviation(_)) => 2,
        // Informational kinds never enter the Queue (that is the whole point of the surface
        // split), so this arm orders nothing in practice. It is last rather than unreachable
        // so the function stays total and a routing regression degrades visibly, not by panic.
        Some(_) => 3,
    }
}

/// Deviation ratio as a sortable integer in parts-per-million, ASCENDING (design §5 step 4).
///
/// A 2-of-47 deviation is a near-unanimous convention with two clear outliers — the fastest,
/// highest-confidence decision in the queue — while 19-of-47 is drifting toward no-convention
/// and needs thought. Cheapest decisions first.
///
/// An unknown (or zero) denominator yields [`u64::MAX`] so it sorts AFTER every known ratio:
/// the producer could not count honestly, so the row cannot claim a position in the cheapness
/// ordering. Non-deviation rows yield 0, which never decides anything — [`kind_rank`] has
/// already separated them by the time this term is reached.
pub(super) fn deviation_ratio_ppm(f: &FindingView) -> u64 {
    use camerata_api_types::audit::FindingKind;
    match &f.kind {
        Some(FindingKind::Deviation(d)) => match d.assessed_sites {
            Some(assessed) if assessed > 0 => {
                (d.deviating_sites as u64).saturating_mul(1_000_000) / assessed as u64
            }
            _ => u64::MAX,
        },
        _ => 0,
    }
}

/// The Queue's default curated order (design §5), lexicographic:
///
/// 1. `status` — active before suppressed.
/// 2. `severity` — as CALIBRATED upstream; never re-derived here.
/// 3. `kind` — unspecified alarm, then Defect, then Deviation.
/// 4. deviation ratio, ascending; unknown denominators last.
/// 5. tie-break: rule id, then path, then line.
///
/// The default is opinionated; the table is not locked — chorale's column headers still
/// re-sort on demand.
pub fn queue_sort_key(f: &FindingView) -> (u8, u8, u8, u64, String, String, String, usize) {
    let enforced = if f.status == "active" && !f.preview {
        0
    } else {
        1
    };
    (
        enforced,
        severity_rank(&f.severity),
        kind_rank(f),
        deviation_ratio_ppm(f),
        f.rule_id.clone(),
        // The repo comes before the path: `src/index.ts` in two repos is two files, and the
        // order must not interleave them.
        f.repo.clone(),
        f.path.clone(),
        f.line,
    )
}

/// The value the Queue's File column shows and groups by. In a multi-repo scan the path alone
/// names no file (`src/index.ts` exists in every service), so the repo leads and two repos'
/// same-named files are two groups. A single-repo scan shows the bare path, as it always did.
pub fn file_group_label(f: &FindingView, multi_repo: bool) -> String {
    if multi_repo && !f.repo.is_empty() {
        format!("{}: {}", f.repo, f.path)
    } else {
        f.path.clone()
    }
}

/// One repo's line in the per-repo tally under the triage tabs: `acme/a: 3 to review of 12`.
pub fn repo_counts_line(repo: &str, counts: TriageCounts) -> String {
    format!(
        "{repo}: {} to review of {}",
        counts.outstanding(),
        counts.total()
    )
}

/// Where a finding lives, for a detail view: `repo: path:line`, or `path:line` when the finding
/// carries no repo.
pub fn finding_location_label(f: &FindingView) -> String {
    if f.repo.is_empty() {
        format!("{}:{}", f.path, f.line)
    } else {
        format!("{}: {}:{}", f.repo, f.path, f.line)
    }
}

/// The default finding status (`"active"`). FindingView's `#[serde(default)]` provider; lives in
/// the scan surface (re-exported here so `FindingView`'s serde attribute resolves within core).
pub use crate::scan::default_finding_status;

/// Stable identity for a finding across the triage tables and across reruns, so its
/// disposition survives table switches, re-sorts and a code edit that moves the line. It is the
/// server's site key ([`camerata_api_types::site_key`]: repo, path, rule and snippet
/// fingerprint, ordinal), read off the row; a row the server never keyed gets the ordinal-0
/// key. `camerata_server::report_export::finding_key` is the same function over the server's
/// `Finding`, and a test in the server crate pins that the two agree byte for byte.
pub fn finding_key(f: &FindingView) -> String {
    if !f.site_key.is_empty() {
        return f.site_key.clone();
    }
    camerata_api_types::site_key::site_key(&f.repo, &f.path, &f.rule_id, &f.snippet, 0)
}

/// The disposition state for a finding (Unresolved when absent from the map).
pub fn finding_state(dispositions: &HashMap<String, Disposition>, f: &FindingView) -> TriageState {
    dispositions
        .get(&finding_key(f))
        .map(|d| d.state)
        .unwrap_or(TriageState::Unresolved)
}
